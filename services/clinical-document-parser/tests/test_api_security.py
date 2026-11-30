"""Security and resilience tests for app.api (OCR) and app.mt_api (MT)."""
from __future__ import annotations

import threading
import time
from concurrent.futures import ThreadPoolExecutor

import pytest
from fastapi.testclient import TestClient

from app import api as parser_api
from app import mt_api
from app.mt_engine import DEFAULT_GLOSSARY_PATH, Glossary, MTEngine, TranslationTimeout


class _SlowOrStubBackend:
    def __init__(
        self,
        *,
        available_models: set[str] | None = None,
        delay: float = 0.0,
        entered: threading.Event | None = None,
        release: threading.Event | None = None,
        force_timeout: bool = False,
    ) -> None:
        self.available_models = available_models
        self.delay = delay
        self.entered = entered
        self.release = release
        self.force_timeout = force_timeout

    def available(self, model: str) -> bool:
        if self.available_models is None:
            return True
        return model in self.available_models

    def translate(self, model: str, texts: list[str], tag: str | None, beam_size: int) -> list[str]:
        if self.force_timeout:
            raise TranslationTimeout()
        if self.entered is not None:
            self.entered.set()
        if self.release is not None:
            self.release.wait(timeout=5.0)
        if self.delay:
            time.sleep(self.delay)
        return [f"[{model}]{text}" for text in texts]


def _engine(backend: _SlowOrStubBackend) -> MTEngine:
    return MTEngine(backend, Glossary.load(DEFAULT_GLOSSARY_PATH))


# -- OCR API (app.api) -------------------------------------------------------

def test_parser_api_disables_openapi_and_sets_no_store_headers() -> None:
    client = TestClient(parser_api.app)
    health = client.get("/health")
    assert health.status_code == 200
    assert health.headers["cache-control"] == "no-store"
    assert health.headers["x-content-type-options"] == "nosniff"
    assert client.get("/docs").status_code == 404
    assert client.get("/openapi.json").status_code == 404


def test_parser_api_rejects_short_key_in_hosted_env(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("GMED_ENV", "production")
    monkeypatch.setenv("GMED_PARSER_API_KEY", "too-short-key")
    client = TestClient(parser_api.app)
    resp = client.post(
        "/v1/parse",
        headers={"Authorization": "Bearer too-short-key"},
        files={"file": ("note.txt", b"Diagnose: Hypertonie", "text/plain")},
    )
    assert resp.status_code == 503


def test_parser_api_rejects_mismatched_and_executable_uploads(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("GMED_ENV", raising=False)
    monkeypatch.delenv("GMED_PARSER_API_KEY", raising=False)
    client = TestClient(parser_api.app)

    fake_pdf = client.post(
        "/v1/parse",
        files={"file": ("evil.pdf", b"\x7fELF\x02\x01\x01\x00", "application/pdf")},
    )
    assert fake_pdf.status_code == 415

    fake_png = client.post(
        "/v1/parse",
        files={"file": ("evil.png", b"<html><script>alert(1)</script></html>", "image/png")},
    )
    assert fake_png.status_code == 415

    binary_txt = client.post(
        "/v1/parse",
        files={"file": ("evil.txt", b"hello\x00world", "text/plain")},
    )
    assert binary_txt.status_code == 415


def test_parser_api_returns_429_when_concurrency_saturated(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("GMED_ENV", raising=False)
    monkeypatch.delenv("GMED_PARSER_API_KEY", raising=False)
    monkeypatch.setattr(parser_api, "MAX_CONCURRENCY", 1)
    monkeypatch.setattr(parser_api, "BUSY_WAIT_SECONDS", 0.05)

    entered = threading.Event()
    release = threading.Event()

    def slow_process(_data: bytes, _mime: str, _extracted: str | None) -> dict:
        entered.set()
        release.wait(timeout=5.0)
        return {"document_type": "unknown", "parser_version": "test", "candidates": [], "warnings": []}

    monkeypatch.setattr(parser_api, "_process_document", slow_process)

    client = TestClient(parser_api.app)
    with ThreadPoolExecutor(max_workers=2) as pool:
        first = pool.submit(
            client.post,
            "/v1/parse",
            files={"file": ("note.txt", b"Diagnose: Hypertonie", "text/plain")},
        )
        assert entered.wait(timeout=3.0)
        second = client.post(
            "/v1/parse",
            files={"file": ("note.txt", b"Diagnose: Hypertonie", "text/plain")},
        )
        release.set()
        first_resp = first.result(timeout=5.0)

    assert first_resp.status_code == 200
    assert second.status_code == 429
    assert second.headers.get("retry-after") == "5"


# -- MT API (app.mt_api) -----------------------------------------------------

def test_mt_api_headers_and_ready_endpoint(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("GMED_ENV", raising=False)
    monkeypatch.delenv("GMED_MT_API_KEY", raising=False)

    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: _engine(_SlowOrStubBackend(available_models=set()))
    try:
        client = TestClient(mt_api.app)
        not_ready = client.get("/ready")
        assert not_ready.status_code == 503
        assert not_ready.headers["cache-control"] == "no-store"
        assert not_ready.headers["x-content-type-options"] == "nosniff"
    finally:
        mt_api.app.dependency_overrides.clear()

    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: _engine(_SlowOrStubBackend(available_models={"de-en"}))
    try:
        client = TestClient(mt_api.app)
        ready = client.get("/ready")
        assert ready.status_code == 200
        assert ready.json()["available_models"] == ["de-en"]
    finally:
        mt_api.app.dependency_overrides.clear()


def test_mt_api_rejects_short_key_in_hosted_env(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("GMED_ENV", "production")
    monkeypatch.setenv("GMED_MT_API_KEY", "short-mt-key")
    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: _engine(_SlowOrStubBackend())
    try:
        client = TestClient(mt_api.app)
        resp = client.post(
            "/v1/translate",
            headers={"Authorization": "Bearer short-mt-key"},
            json={"text": "Guten Tag.", "source_language": "de", "target_language": "en"},
        )
        assert resp.status_code == 503
        assert resp.json()["detail"]["code"] == "service_auth_unconfigured"
    finally:
        mt_api.app.dependency_overrides.clear()


def test_mt_api_enforces_raw_body_byte_cap(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("GMED_ENV", raising=False)
    monkeypatch.delenv("GMED_MT_API_KEY", raising=False)
    monkeypatch.setattr(mt_api, "MAX_BODY_BYTES", 128)
    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: _engine(_SlowOrStubBackend())
    try:
        client = TestClient(mt_api.app)
        resp = client.post(
            "/v1/translate",
            json={"text": "A" * 512, "source_language": "de", "target_language": "en"},
        )
        assert resp.status_code == 413
        assert resp.json()["detail"]["code"] == "too_large"
        assert resp.headers["cache-control"] == "no-store"
    finally:
        mt_api.app.dependency_overrides.clear()


def test_mt_api_maps_translation_timeout_to_504(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("GMED_ENV", raising=False)
    monkeypatch.delenv("GMED_MT_API_KEY", raising=False)
    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: _engine(
        _SlowOrStubBackend(force_timeout=True)
    )
    try:
        client = TestClient(mt_api.app)
        resp = client.post(
            "/v1/translate",
            json={"text": "Guten Tag.", "source_language": "de", "target_language": "en"},
        )
        assert resp.status_code == 504
        assert resp.json()["detail"]["code"] == "translation_timeout"
    finally:
        mt_api.app.dependency_overrides.clear()


def test_mt_api_returns_429_when_concurrency_saturated(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("GMED_ENV", raising=False)
    monkeypatch.delenv("GMED_MT_API_KEY", raising=False)
    monkeypatch.setattr(mt_api, "MAX_CONCURRENCY", 1)
    monkeypatch.setattr(mt_api, "BUSY_WAIT_SECONDS", 0.05)

    entered = threading.Event()
    release = threading.Event()
    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: _engine(
        _SlowOrStubBackend(entered=entered, release=release)
    )
    try:
        client = TestClient(mt_api.app)
        with ThreadPoolExecutor(max_workers=2) as pool:
            first = pool.submit(
                client.post,
                "/v1/translate",
                json={"text": "Guten Tag.", "source_language": "de", "target_language": "en"},
            )
            assert entered.wait(timeout=3.0)
            second = client.post(
                "/v1/translate",
                json={"text": "Guten Abend.", "source_language": "de", "target_language": "en"},
            )
            release.set()
            first_resp = first.result(timeout=5.0)
        assert first_resp.status_code == 200
        assert second.status_code == 429
        assert second.json()["detail"]["code"] == "service_busy"
        assert second.headers.get("retry-after") == "5"
    finally:
        mt_api.app.dependency_overrides.clear()
