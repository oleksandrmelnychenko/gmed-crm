from __future__ import annotations

import hmac
import logging
import os

from fastapi import Depends, FastAPI, File, Form, HTTPException, UploadFile
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from starlette.concurrency import run_in_threadpool

from .extraction import extract_text
from .parser import parse_clinical_text
from .translation import with_german_translation

logger = logging.getLogger("gmed.parser")

MAX_UPLOAD_BYTES = 25 * 1024 * 1024
MAX_EXTRACTED_TEXT_CHARS = 2_000_000
READ_CHUNK_BYTES = 64 * 1024

app = FastAPI(
    title="GMED Clinical Document Parser",
    version="0.1.0",
    docs_url=None,
    redoc_url=None,
    openapi_url=None,
)
_bearer = HTTPBearer(auto_error=False)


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
    if not expected:
        if _is_hosted_env():
            raise HTTPException(status_code=503, detail="Service authentication not configured")
        return
    if credentials is None or credentials.scheme.lower() != "bearer":
        raise HTTPException(status_code=401, detail="Unauthorized")
    if not hmac.compare_digest(credentials.credentials, expected):
        raise HTTPException(status_code=401, detail="Unauthorized")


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
    try:
        text = extract_text(data, file.content_type, extracted_text)
        translated = await run_in_threadpool(with_german_translation, parse_clinical_text(text))
        return translated.model_dump()
    except ValueError as exc:
        logger.warning("document parse rejected: %s", type(exc).__name__)
        raise HTTPException(status_code=422, detail="Document could not be parsed") from exc
