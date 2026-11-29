"""HTTP API for offline machine-translation drafts.

Run as a separate process from the same image:
``python -m uvicorn app.mt_api:app --host 0.0.0.0 --port 8092``.
Request and response text is medical data and is never logged.
"""
from __future__ import annotations

import hmac
import logging
import os
from typing import Annotated

from fastapi import Depends, FastAPI, HTTPException
from fastapi.responses import JSONResponse
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import BaseModel, Field
from starlette.concurrency import run_in_threadpool

from .mt_engine import MAX_SOURCE_CHARS, MTEngine, TranslationError, default_engine

logger = logging.getLogger("gmed.mt")

app = FastAPI(title="GMED Offline Translation", version="0.1.0", docs_url=None, redoc_url=None, openapi_url=None)
_bearer = HTTPBearer(auto_error=False)
MAX_PROTECTED_ITEMS = 200
MAX_PROTECTED_ITEM_CHARS = 256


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
    if not expected:
        if _is_hosted_env():
            raise HTTPException(status_code=503, detail={"code": "service_auth_unconfigured"})
        return
    if credentials is None or credentials.scheme.lower() != "bearer":
        raise HTTPException(status_code=401, detail={"code": "unauthorized"})
    if not hmac.compare_digest(credentials.credentials, expected):
        raise HTTPException(status_code=401, detail={"code": "unauthorized"})


class TranslateRequest(BaseModel):
    text: str = Field(max_length=MAX_SOURCE_CHARS + 10_000)
    source_language: str | None = Field(default=None, max_length=16)
    target_language: str = Field(max_length=16)
    protected: list[Annotated[str, Field(max_length=MAX_PROTECTED_ITEM_CHARS)]] = Field(
        default_factory=list,
        max_length=MAX_PROTECTED_ITEMS,
    )


def get_engine() -> MTEngine:
    return default_engine()


def _error(status: int, code: str) -> JSONResponse:
    return JSONResponse(status_code=status, content={"detail": {"code": code}})


@app.get("/health")
def health() -> dict[str, str]:
    # Liveness only; loading models here would make health checks slow.
    return {"status": "ok"}


@app.post("/v1/translate", dependencies=[Depends(require_service_auth)])
async def translate(request: TranslateRequest, engine: MTEngine = Depends(get_engine)):
    try:
        result = await run_in_threadpool(
            engine.translate,
            request.text,
            request.source_language,
            request.target_language,
            request.protected,
        )
    except TranslationError as error:
        status = 503 if error.code == "model_unavailable" else 422
        if status == 503:
            logger.error("translation model unavailable: %s", error.args[0] if error.args else "?")
        return _error(status, error.code)
    except Exception as error:  # noqa: BLE001 - never echo text-bearing messages
        logger.error("translation failed: %s", type(error).__name__)
        return _error(500, "translation_failed")
    return {
        "text": result.text,
        "detected_source_language": result.detected_source_language,
        "characters": result.characters,
        "warnings": result.warnings,
    }
