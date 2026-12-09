"""HTTP API tests for Spanish (es) support and dynamic glossary overrides."""
from __future__ import annotations

from fastapi.testclient import TestClient
import pytest

from app import mt_api
from app.mt_engine import DEFAULT_GLOSSARY_PATH, Glossary, MTEngine


class StubBackend:
    """Deterministic MT backend stub that preserves masked placeholders."""

    def __init__(self, *, missing: set[str] | None = None) -> None:
        self.missing = set(missing or ())
        self.calls: list[tuple[str, str | None, list[str]]] = []

    def available(self, model: str) -> bool:
        return model not in self.missing

    def translate(self, model: str, texts: list[str], tag: str | None, beam_size: int) -> list[str]:
        self.calls.append((model, tag, list(texts)))
        return [f"[{model.upper()}{tag or ''}]{text}" for text in texts]


@pytest.fixture
def api_client():
    backend = StubBackend()
    shared_engine = MTEngine(backend, Glossary.load(DEFAULT_GLOSSARY_PATH))
    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: shared_engine
    yield TestClient(mt_api.app), backend, shared_engine
    mt_api.app.dependency_overrides.clear()


def test_translate_endpoint_supports_spanish_target_and_source(api_client) -> None:
    client, _backend, _engine = api_client

    de_to_es = client.post(
        "/v1/translate",
        json={
            "text": "Diagnosen:\nDie MRT zeigte eine Raumforderung.",
            "source_language": "de",
            "target_language": "es",
        },
    )
    assert de_to_es.status_code == 200
    payload = de_to_es.json()
    assert payload["detected_source_language"] == "de"
    assert payload["text"].startswith("Diagnósticos:\n")
    assert "lesión ocupante de espacio" in payload["text"]

    es_to_de = client.post(
        "/v1/translate",
        json={
            "text": "El paciente presenta fiebre desde ayer con tratamiento.",
            "source_language": None,
            "target_language": "de",
        },
    )
    assert es_to_de.status_code == 200
    assert es_to_de.json()["detected_source_language"] == "es"
    assert es_to_de.json()["text"].startswith("[ES-DE]")


def test_translate_endpoint_applies_dynamic_glossary_overrides_without_mutating_engine(api_client) -> None:
    client, _backend, _engine = api_client

    overrides = [
        {
            "entry_kind": "heading",
            "source_language": "de",
            "target_language": "es",
            "source_text": "Diagnosen",
            "target_text": "Diagnósticos personalizados",
            "case_sensitive": False,
        },
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "es",
            "source_text": "Raumforderung",
            "target_text": "masa focal (glosario)",
            "case_sensitive": False,
        },
        {
            "entry_kind": "abbreviation",
            "source_language": "de",
            "target_language": None,
            "source_text": "KHK",
            "target_text": "Koronare Herzkrankheit",
            "case_sensitive": True,
        },
        {
            "entry_kind": "rewrite",
            "source_language": "de",
            "target_language": "es",
            "source_text": "sehr auffällig",
            "target_text": "deutlich pathologisch",
            "case_sensitive": False,
        },
    ]

    with_overrides = client.post(
        "/v1/translate",
        json={
            "text": "Diagnosen:\nKHK mit Raumforderung, Befund sehr auffällig.",
            "source_language": "de",
            "target_language": "es",
            "glossary_entries": overrides,
        },
    )
    assert with_overrides.status_code == 200
    text = with_overrides.json()["text"]
    assert text.startswith("Diagnósticos personalizados:\n")
    assert "Koronare Herzkrankheit" in text
    assert "masa focal (glosario)" in text
    assert "deutlich pathologisch" in text

    # A follow-up request on the same shared engine without glossary_entries uses static baseline.
    baseline_resp = client.post(
        "/v1/translate",
        json={
            "text": "Diagnosen:\nRaumforderung.",
            "source_language": "de",
            "target_language": "es",
        },
    )
    assert baseline_resp.status_code == 200
    baseline_text = baseline_resp.json()["text"]
    assert baseline_text.startswith("Diagnósticos:\n")
    # The term starts the line here, so the engine capitalises it.
    assert "lesión ocupante de espacio" in baseline_text.lower()
    assert "masa focal (glosario)" not in baseline_text.lower()


def test_translate_endpoint_handles_regex_metacharacters_literally(api_client) -> None:
    client, _backend, _engine = api_client
    resp = client.post(
        "/v1/translate",
        json={
            "text": "Befund C+ (Grad 1) im Verlauf.",
            "source_language": "de",
            "target_language": "es",
            "glossary_entries": [
                {
                    "entry_kind": "term",
                    "source_language": "de",
                    "target_language": "es",
                    "source_text": "C+ (Grad 1)",
                    "target_text": r"Grado 1 \1 (literal)",
                    "case_sensitive": True,
                }
            ],
        },
    )
    assert resp.status_code == 200
    assert r"Grado 1 \1 (literal)" in resp.json()["text"]


def test_translate_batch_endpoint_supports_spanish_and_glossary_overrides(api_client) -> None:
    client, _backend, _engine = api_client

    resp = client.post(
        "/v1/translate/batch",
        json={
            "texts": ["Diagnosen:", "Kontrolle der Raumforderung."],
            "source_language": "de",
            "target_language": "es",
            "glossary_entries": [
                {
                    "entry_kind": "heading",
                    "source_language": "de",
                    "target_language": "es",
                    "source_text": "Diagnosen",
                    "target_text": "Diagnósticos (lote)",
                    "case_sensitive": False,
                },
                {
                    "entry_kind": "term",
                    "source_language": "de",
                    "target_language": "es",
                    "source_text": "Raumforderung",
                    "target_text": "lesión focal (lote)",
                    "case_sensitive": False,
                },
            ],
        },
    )
    assert resp.status_code == 200
    data = resp.json()
    assert data["failed"] == 0
    assert len(data["translations"]) == 2
    assert data["translations"][0]["text"] == "Diagnósticos (lote):"
    assert "lesión focal (lote)" in data["translations"][1]["text"]

    # Subsequent batch request without overrides reverts to static glossary.
    follow_up = client.post(
        "/v1/translate/batch",
        json={
            "texts": ["Diagnosen:"],
            "source_language": "de",
            "target_language": "es",
        },
    )
    assert follow_up.status_code == 200
    assert follow_up.json()["translations"][0]["text"] == "Diagnósticos:"


def test_translate_endpoints_reject_too_many_glossary_entries_and_unknown_languages(api_client) -> None:
    client, _backend, _engine = api_client

    too_many = [
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "es",
            "source_text": f"Begriff_{idx}",
            "target_text": f"termino_{idx}",
            "case_sensitive": False,
        }
        for idx in range(mt_api.MAX_GLOSSARY_ENTRIES + 1)
    ]

    r_single = client.post(
        "/v1/translate",
        json={
            "text": "Hallo Welt.",
            "source_language": "de",
            "target_language": "es",
            "glossary_entries": too_many,
        },
    )
    assert r_single.status_code == 422

    r_batch = client.post(
        "/v1/translate/batch",
        json={
            "texts": ["Hallo Welt."],
            "source_language": "de",
            "target_language": "es",
            "glossary_entries": too_many,
        },
    )
    assert r_batch.status_code == 422

    r_bad_lang = client.post(
        "/v1/translate/batch",
        json={
            "texts": ["Hallo Welt."],
            "source_language": "de",
            "target_language": "pt",
        },
    )
    assert r_bad_lang.status_code == 422
    assert r_bad_lang.json() == {"detail": {"code": "unsupported_language"}}
