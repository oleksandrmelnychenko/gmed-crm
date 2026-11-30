from __future__ import annotations

import asyncio
from contextlib import asynccontextmanager
import hmac
import logging
import os
import threading
import time

from fastapi import Depends, FastAPI, File, Form, HTTPException, Request, UploadFile
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from starlette.concurrency import run_in_threadpool

from .extraction import close_paddle_runtime, extract_text
from .parser import parse_clinical_text
from .translation import with_german_translation

logger = logging.getLogger("gmed.parser")

MAX_UPLOAD_BYTES = 25 * 1024 * 1024
MAX_EXTRACTED_TEXT_CHARS = 2_000_000
READ_CHUNK_BYTES = 64 * 1024
MIN_HOSTED_API_KEY_CHARS = 32
MAX_CONCURRENCY = max(1, min(4, int(os.environ.get("PARSER_MAX_CONCURRENCY", "2"))))
REQUEST_TIMEOUT_SECONDS = max(
    5.0, min(300.0, float(os.environ.get("PARSER_REQUEST_TIMEOUT_SECONDS", "190")))
)
BUSY_WAIT_SECONDS = max(
    0.0, min(5.0, float(os.environ.get("PARSER_BUSY_WAIT_SECONDS", "0.05")))
)

_ALLOWED_TEXT_MIMES = frozenset({"text/plain"})
_ALLOWED_IMAGE_MIMES = frozenset(
    {
        "image/png",
        "image/jpeg",
        "image/jpg",
        "image/webp",
        "image/tiff",
        "image/bmp",
        "image/x-ms-bmp",
        "image/gif",
        "image/heic",
        "image/heif",
    }
)
_GENERIC_BINARY_MIMES = frozenset({"", "application/octet-stream"})

_active_lock = threading.Lock()
_active_requests = 0


async def _acquire_slot() -> bool:
    global _active_requests
    deadline = time.monotonic() + BUSY_WAIT_SECONDS
    while True:
        with _active_lock:
            if _active_requests < MAX_CONCURRENCY:
                _active_requests += 1
                return True
        if time.monotonic() >= deadline:
            return False
        await asyncio.sleep(0.01)


def _release_slot() -> None:
    global _active_requests
    with _active_lock:
        _active_requests = max(0, _active_requests - 1)


@asynccontextmanager
async def _lifespan(_app: FastAPI):
    try:
        os.umask(0o077)
    except OSError:
        pass
    try:
        yield
    finally:
        close_paddle_runtime()


app = FastAPI(
    title="GMED Clinical Document Parser",
    version="0.1.0",
    docs_url=None,
    redoc_url=None,
    openapi_url=None,
    lifespan=_lifespan,
)
_bearer = HTTPBearer(auto_error=False)


@app.middleware("http")
async def _security_headers_middleware(request: Request, call_next):
    response = await call_next(request)
    response.headers["Cache-Control"] = "no-store"
    response.headers["Pragma"] = "no-cache"
    response.headers["X-Content-Type-Options"] = "nosniff"
    return response


def _is_hosted_env() -> bool:
    for var in ("GMED_ENV", "APP_ENV", "RUST_ENV"):
        val = os.getenv(var, "").strip().lower()
        if val in ("prod", "production", "staging", "hosted"):
            return True
    return False


def require_service_auth(
    credentials: HTTPAuthorizationCredentials | None = Depends(_bearer),
) -> None:
    expected = os.getenv("GMED_PARSER_API_KEY", "").strip()
    if not expected or (_is_hosted_env() and len(expected) < MIN_HOSTED_API_KEY_CHARS):
        if _is_hosted_env():
            raise HTTPException(status_code=503, detail="Service authentication not configured")
        if not expected:
            return
    if credentials is None or credentials.scheme.lower() != "bearer":
        raise HTTPException(status_code=401, detail="Unauthorized")
    if not hmac.compare_digest(credentials.credentials, expected):
        raise HTTPException(status_code=401, detail="Unauthorized")


def _detect_magic_kind(data: bytes) -> str | None:
    head = data[:32]
    if head.lstrip(b"\xef\xbb\xbf \t\r\n").startswith(b"%PDF-"):
        return "pdf"
    if head.startswith(b"\x89PNG\r\n\x1a\n"):
        return "image/png"
    if head.startswith(b"\xff\xd8\xff"):
        return "image/jpeg"
    if len(head) >= 12 and head[:4] == b"RIFF" and head[8:12] == b"WEBP":
        return "image/webp"
    if head.startswith((b"II*\x00", b"MM\x00*")):
        return "image/tiff"
    if head.startswith(b"BM"):
        return "image/bmp"
    if head.startswith((b"GIF87a", b"GIF89a")):
        return "image/gif"
    if len(head) >= 12 and head[4:8] == b"ftyp" and head[8:12] in (
        b"heic",
        b"heix",
        b"hevc",
        b"hevx",
        b"mif1",
        b"msf1",
    ):
        return "image/heic"
    return None


def _validate_upload_signature(data: bytes, content_type: str | None) -> str:
    declared = (content_type or "").split(";", 1)[0].strip().lower()
    detected = _detect_magic_kind(data)

    if declared == "application/pdf":
        if detected != "pdf":
            raise HTTPException(status_code=415, detail="Unsupported or mismatched document type")
        return "application/pdf"

    if declared in _ALLOWED_IMAGE_MIMES:
        if detected is None or not detected.startswith("image/"):
            raise HTTPException(status_code=415, detail="Unsupported or mismatched document type")
        return detected

    if declared in _ALLOWED_TEXT_MIMES:
        if b"\x00" in data:
            raise HTTPException(status_code=415, detail="Unsupported binary content in text document")
        try:
            data.decode("utf-8")
        except UnicodeDecodeError as exc:
            raise HTTPException(status_code=415, detail="Invalid UTF-8 text document") from exc
        return "text/plain"

    if declared in _GENERIC_BINARY_MIMES:
        if detected == "pdf":
            return "application/pdf"
        if detected is not None and detected.startswith("image/"):
            return detected
        raise HTTPException(status_code=415, detail="Unsupported document type")

    raise HTTPException(status_code=415, detail="Unsupported document type")


async def _read_bounded(file: UploadFile, max_bytes: int) -> bytes:
    chunks: list[bytes] = []
    total = 0
    while True:
        chunk = await file.read(READ_CHUNK_BYTES)
        if not chunk:
            break
        total += len(chunk)
        if total > max_bytes:
            raise HTTPException(status_code=413, detail="Uploaded document exceeds size limit")
        chunks.append(chunk)
    return b"".join(chunks)


def _process_document(
    data: bytes,
    normalized_mime: str,
    extracted_text: str | None,
) -> dict:
    text = extract_text(data, normalized_mime, extracted_text)
    translated = with_german_translation(parse_clinical_text(text))
    return translated.model_dump()


@app.get("/health")
def health() -> dict[str, str]:
    return {"status": "ok"}


@app.post("/v1/parse", dependencies=[Depends(require_service_auth)])
async def parse_document(
    file: UploadFile = File(...),
    extracted_text: str | None = Form(default=None),
) -> dict:
    if extracted_text is not None and len(extracted_text) > MAX_EXTRACTED_TEXT_CHARS:
        raise HTTPException(status_code=413, detail="Extracted text exceeds size limit")
    data = await _read_bounded(file, MAX_UPLOAD_BYTES)
    if not data:
        raise HTTPException(status_code=400, detail="Empty document")
    normalized_mime = _validate_upload_signature(data, file.content_type)

    if not await _acquire_slot():
        raise HTTPException(
            status_code=429,
            detail="Parser service busy",
            headers={"Retry-After": "5"},
        )

    started = time.monotonic()
    try:
        async with asyncio.timeout(REQUEST_TIMEOUT_SECONDS):
            result = await run_in_threadpool(
                _process_document,
                data,
                normalized_mime,
                extracted_text,
            )
        logger.info(
            "parse_ok bytes=%d mime=%s elapsed_ms=%d",
            len(data),
            normalized_mime,
            int((time.monotonic() - started) * 1000),
        )
        return result
    except TimeoutError as exc:
        logger.warning(
            "parse_timeout bytes=%d mime=%s elapsed_ms=%d",
            len(data),
            normalized_mime,
            int((time.monotonic() - started) * 1000),
        )
        raise HTTPException(status_code=504, detail="Document parsing timed out") from exc
    except ValueError as exc:
        logger.warning("document parse rejected: %s", type(exc).__name__)
        raise HTTPException(status_code=422, detail="Document could not be parsed") from exc
    finally:
        _release_slot()
