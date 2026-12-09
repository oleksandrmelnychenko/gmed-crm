"""HTTP API for offline machine-translation drafts.

Run as a separate process from the same image:
``python -m uvicorn app.mt_api:app --host 0.0.0.0 --port 8092``.
Request and response text is medical data and is never logged.
"""
from __future__ import annotations

import asyncio
from concurrent.futures import ThreadPoolExecutor
from contextlib import asynccontextmanager
import hmac
import logging
import os
import threading
import time
from typing import Annotated

from fastapi import Depends, FastAPI, HTTPException, Request
from fastapi.responses import JSONResponse
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import BaseModel, Field
from starlette.concurrency import run_in_threadpool
from starlette.types import ASGIApp, Message, Receive, Scope, Send

from .mt_engine import (
    LANGUAGES,
    MAX_SOURCE_CHARS,
    MTEngine,
    SameLanguage,
    TranslationError,
    TranslationTimeout,
    UnsupportedLanguage,
    default_engine,
)
from .mt_llm import HybridMTEngine, TranslateGemmaEngine, build_default_llm_engine
from .mt_models import MODELS

logger = logging.getLogger("gmed.mt")

MAX_PROTECTED_ITEMS = 200
MAX_PROTECTED_ITEM_CHARS = 256
MAX_GLOSSARY_ENTRIES = 500
MAX_BATCH_TEXTS = 60
MAX_BATCH_ITEM_CHARS = 2000
MAX_BATCH_TOTAL_CHARS = 30_000
MAX_BODY_BYTES = int(os.environ.get("MT_MAX_BODY_BYTES", str(1024 * 1024)))
MIN_HOSTED_API_KEY_CHARS = 32
MAX_CONCURRENCY = max(1, min(4, int(os.environ.get("MT_MAX_CONCURRENCY", "2"))))
REQUEST_TIMEOUT_SECONDS = max(
    5.0, min(300.0, float(os.environ.get("MT_REQUEST_TIMEOUT_SECONDS", "160")))
)
BUSY_WAIT_SECONDS = max(
    0.0, min(5.0, float(os.environ.get("MT_BUSY_WAIT_SECONDS", "0.05")))
)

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


class _BodyTooLargeError(Exception):
    pass


class _BodySizeLimitMiddleware:
    """Reject oversized HTTP request bodies before JSON parsing allocates memory."""

    def __init__(self, app: ASGIApp) -> None:
        self.app = app

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return

        for header_name, header_value in scope.get("headers", ()):
            if header_name.lower() == b"content-length":
                try:
                    if int(header_value.decode("ascii")) > MAX_BODY_BYTES:
                        response = _error(413, "too_large")
                        await response(scope, receive, send)
                        return
                except (ValueError, UnicodeDecodeError):
                    response = _error(400, "invalid_content_length")
                    await response(scope, receive, send)
                    return

        received_bytes = 0

        async def bounded_receive() -> Message:
            nonlocal received_bytes
            message = await receive()
            if message["type"] == "http.request":
                body = message.get("body", b"")
                received_bytes += len(body)
                if received_bytes > MAX_BODY_BYTES:
                    raise _BodyTooLargeError()
            return message

        try:
            await self.app(scope, bounded_receive, send)
        except _BodyTooLargeError:
            response = _error(413, "too_large")
            await response(scope, receive, send)


_service_engine: HybridMTEngine | None = None
_service_engine_lock = threading.Lock()


def _default_service_engine() -> HybridMTEngine:
    global _service_engine
    with _service_engine_lock:
        if _service_engine is None:
            opus = default_engine()
            llm = build_default_llm_engine(glossary=opus.glossary)
            fallback_on_error = os.environ.get("MT_LLM_FALLBACK_TO_OPUS", "1").strip().lower() not in (
                "0", "false", "no", "off",
            )
            _service_engine = HybridMTEngine(opus, llm=llm, fallback_on_error=fallback_on_error)
        return _service_engine


@asynccontextmanager
async def _lifespan(_app: FastAPI):
    try:
        os.umask(0o077)
    except OSError:
        pass
    warmup = os.environ.get("MT_LLM_WARMUP", "1").strip().lower() not in ("0", "false", "no", "off")
    if warmup and get_engine not in app.dependency_overrides:
        engine = _default_service_engine()
        if engine.llm_active:
            # Warm llama-server in the background so /health answers right away.
            threading.Thread(target=engine.start, name="mt-llm-warmup", daemon=True).start()
    try:
        yield
    finally:
        with _service_engine_lock:
            if _service_engine is not None:
                _service_engine.close()


app = FastAPI(
    title="GMED Offline Translation",
    version="0.1.0",
    docs_url=None,
    redoc_url=None,
    openapi_url=None,
    lifespan=_lifespan,
)
app.add_middleware(_BodySizeLimitMiddleware)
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
    expected = os.getenv("GMED_MT_API_KEY", "").strip()
    if not expected or (_is_hosted_env() and len(expected) < MIN_HOSTED_API_KEY_CHARS):
        if _is_hosted_env():
            raise HTTPException(status_code=503, detail={"code": "service_auth_unconfigured"})
        if not expected:
            return
    if credentials is None or credentials.scheme.lower() != "bearer":
        raise HTTPException(status_code=401, detail={"code": "unauthorized"})
    if not hmac.compare_digest(credentials.credentials, expected):
        raise HTTPException(status_code=401, detail={"code": "unauthorized"})


class GlossaryEntryInput(BaseModel):
    entry_kind: str = Field(max_length=32)
    source_language: str = Field(default="de", max_length=16)
    target_language: str | None = Field(default=None, max_length=16)
    source_text: str = Field(min_length=1, max_length=256)
    target_text: str = Field(min_length=1, max_length=512)
    case_sensitive: bool = False


class TranslateRequest(BaseModel):
    text: str = Field(max_length=MAX_SOURCE_CHARS + 10_000)
    source_language: str | None = Field(default=None, max_length=16)
    target_language: str = Field(max_length=16)
    protected: list[Annotated[str, Field(max_length=MAX_PROTECTED_ITEM_CHARS)]] = Field(
        default_factory=list,
        max_length=MAX_PROTECTED_ITEMS,
    )
    glossary_entries: list[GlossaryEntryInput] = Field(
        default_factory=list,
        max_length=MAX_GLOSSARY_ENTRIES,
    )


class TranslateBatchRequest(BaseModel):
    texts: list[Annotated[str, Field(max_length=MAX_BATCH_ITEM_CHARS)]] = Field(
        max_length=MAX_BATCH_TEXTS,
    )
    source_language: str | None = Field(default=None, max_length=16)
    target_language: str = Field(max_length=16)
    protected: list[Annotated[str, Field(max_length=MAX_PROTECTED_ITEM_CHARS)]] = Field(
        default_factory=list,
        max_length=MAX_PROTECTED_ITEMS,
    )
    glossary_entries: list[GlossaryEntryInput] = Field(
        default_factory=list,
        max_length=MAX_GLOSSARY_ENTRIES,
    )


def get_engine() -> MTEngine | HybridMTEngine | TranslateGemmaEngine:
    return _default_service_engine()


def _error(
    status: int,
    code: str,
    *,
    headers: dict[str, str] | None = None,
) -> JSONResponse:
    merged_headers = {
        "Cache-Control": "no-store",
        "Pragma": "no-cache",
        "X-Content-Type-Options": "nosniff",
    }
    if headers:
        merged_headers.update(headers)
    return JSONResponse(
        status_code=status,
        content={"detail": {"code": code}},
        headers=merged_headers,
    )


@app.get("/health")
def health() -> dict[str, str]:
    # Liveness only; loading models here would make health checks slow.
    return {"status": "ok"}


@app.get("/ready")
def ready(engine=Depends(get_engine)) -> JSONResponse:
    # Fast disk-only check of model artifacts without loading into RAM.
    llm_ready = bool(getattr(engine, "llm_active", False)) or (
        isinstance(engine, TranslateGemmaEngine) and engine.ready_on_disk()
    )
    backend = getattr(engine, "backend", None)
    opus_available = [name for name in sorted(MODELS) if backend is not None and backend.available(name)]
    available = (["translategemma"] if llm_ready else []) + opus_available
    if not available:
        return JSONResponse(
            status_code=503,
            content={"status": "not_ready", "available_models": []},
        )
    return JSONResponse(
        status_code=200,
        content={
            "status": "ready",
            "engine": "translategemma" if llm_ready else "opus-mt",
            "available_models": available,
        },
    )


@app.post("/v1/translate", dependencies=[Depends(require_service_auth)])
async def translate(request: TranslateRequest, engine: MTEngine = Depends(get_engine)):
    if not await _acquire_slot():
        return _error(429, "service_busy", headers={"Retry-After": "5"})

    started = time.monotonic()
    deadline = started + REQUEST_TIMEOUT_SECONDS
    try:
        translate_kwargs: dict[str, object] = {"deadline": deadline}
        if request.glossary_entries:
            translate_kwargs["glossary_entries"] = request.glossary_entries
        async with asyncio.timeout(REQUEST_TIMEOUT_SECONDS + 2.0):
            result = await run_in_threadpool(
                engine.translate,
                request.text,
                request.source_language,
                request.target_language,
                request.protected,
                **translate_kwargs,
            )
    except (TranslationTimeout, TimeoutError):
        logger.warning(
            "mt_timeout target=%s chars=%d elapsed_ms=%d",
            request.target_language,
            len(request.text),
            int((time.monotonic() - started) * 1000),
        )
        return _error(504, "translation_timeout")
    except TranslationError as error:
        if error.code == "model_unavailable":
            status = 503
            logger.error("translation model unavailable: %s", error.args[0] if error.args else "?")
        elif error.code == "translation_timeout":
            status = 504
        else:
            status = 422
        return _error(status, error.code)
    except Exception as error:  # noqa: BLE001 - never echo text-bearing messages
        logger.error("translation failed: %s", type(error).__name__)
        return _error(500, "translation_failed")
    finally:
        _release_slot()

    logger.info(
        "mt_ok src=%s tgt=%s chars=%d warnings=%d elapsed_ms=%d",
        result.detected_source_language,
        request.target_language,
        result.characters,
        result.warnings,
        int((time.monotonic() - started) * 1000),
    )
    return {
        "text": result.text,
        "detected_source_language": result.detected_source_language,
        "characters": result.characters,
        "warnings": result.warnings,
    }


def _batch_worker_count(engine: object) -> int:
    llm = getattr(engine, "llm", None)
    if llm is not None and getattr(engine, "llm_active", False):
        return max(1, min(4, int(getattr(llm, "parallel", 1))))
    if isinstance(engine, TranslateGemmaEngine):
        return max(1, min(4, int(engine.parallel)))
    return 1


def _translate_batch_sync(
    engine,
    request: TranslateBatchRequest,
    *,
    deadline: float,
) -> tuple[list[dict[str, str | None]], int]:
    workers = _batch_worker_count(engine)

    def translate_item(source_text: str) -> tuple[dict[str, str | None], int]:
        trimmed = source_text.strip()
        if not trimmed:
            return {"source": source_text, "text": None, "detected_source_language": None}, 0
        if time.monotonic() >= deadline:
            return {"source": source_text, "text": None, "detected_source_language": None}, 1
        try:
            translate_kwargs: dict[str, object] = {"deadline": deadline}
            if request.glossary_entries:
                translate_kwargs["glossary_entries"] = request.glossary_entries
            result = engine.translate(
                trimmed,
                request.source_language,
                request.target_language,
                request.protected,
                **translate_kwargs,
            )
        except (SameLanguage, UnsupportedLanguage):
            return {"source": source_text, "text": None, "detected_source_language": None}, 0
        except (TranslationTimeout, TranslationError):
            return {"source": source_text, "text": None, "detected_source_language": None}, 1
        except Exception as error:  # noqa: BLE001 - never echo text-bearing messages
            logger.error("batch item translation failed: %s", type(error).__name__)
            return {"source": source_text, "text": None, "detected_source_language": None}, 1
        translated = result.text.strip()
        value = translated if translated and translated != trimmed else None
        return {
            "source": source_text,
            "text": value,
            "detected_source_language": result.detected_source_language,
        }, 0

    if workers <= 1 or len(request.texts) <= 1:
        results = [translate_item(item) for item in request.texts]
    else:
        with ThreadPoolExecutor(max_workers=min(workers, len(request.texts))) as pool:
            results = list(pool.map(translate_item, request.texts))
    items = [entry for entry, _ in results]
    failed = sum(flag for _, flag in results)
    return items, failed


@app.post("/v1/translate/batch", dependencies=[Depends(require_service_auth)])
async def translate_batch(request: TranslateBatchRequest, engine=Depends(get_engine)):
    if request.target_language not in LANGUAGES or (
        request.source_language is not None and request.source_language not in LANGUAGES
    ):
        return _error(422, "unsupported_language")
    if sum(len(item) for item in request.texts) > MAX_BATCH_TOTAL_CHARS:
        return _error(422, "too_large")
    if not request.texts:
        return {"translations": [], "failed": 0}

    if not await _acquire_slot():
        return _error(429, "service_busy", headers={"Retry-After": "5"})

    started = time.monotonic()
    deadline = started + REQUEST_TIMEOUT_SECONDS
    try:
        async with asyncio.timeout(REQUEST_TIMEOUT_SECONDS + 2.0):
            items, failed = await run_in_threadpool(
                _translate_batch_sync,
                engine,
                request,
                deadline=deadline,
            )
    except (TranslationTimeout, TimeoutError):
        logger.warning(
            "mt_batch_timeout target=%s items=%d elapsed_ms=%d",
            request.target_language,
            len(request.texts),
            int((time.monotonic() - started) * 1000),
        )
        return _error(504, "translation_timeout")
    finally:
        _release_slot()

    logger.info(
        "mt_batch_ok tgt=%s items=%d failed=%d elapsed_ms=%d",
        request.target_language,
        len(items),
        failed,
        int((time.monotonic() - started) * 1000),
    )
    return {"translations": items, "failed": failed}
