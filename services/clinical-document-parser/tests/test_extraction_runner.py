from __future__ import annotations

import os
import time
from unittest.mock import patch

import pytest

from app.extraction_runner import (
    _read_exact,
    close_extraction_runner,
    extract_document_isolated,
    sanitized_extraction_env,
)


def test_sanitized_extraction_env_strips_worker_secrets() -> None:
    fake_env = {
        "PATH": "/usr/bin",
        "DATABASE_URL": "postgres://secret:pw@db/gmed",
        "MESSAGE_ENCRYPTION_KEYS": "v1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        "GMED_MT_API_KEY": "super-secret-key",
        "PARSER_OCR_ENGINE": "tesseract",
        "TESSDATA_PREFIX": "/usr/share/tesseract-ocr/5/tessdata",
    }
    with patch.dict(os.environ, fake_env, clear=True):
        env = sanitized_extraction_env()
    assert env["PATH"] == "/usr/bin"
    assert env["PARSER_OCR_ENGINE"] == "tesseract"
    assert env["TESSDATA_PREFIX"] == "/usr/share/tesseract-ocr/5/tessdata"
    assert env["OMP_THREAD_LIMIT"] == "1"
    assert "DATABASE_URL" not in env
    assert "MESSAGE_ENCRYPTION_KEYS" not in env
    assert "GMED_MT_API_KEY" not in env


def test_pipe_timeout_does_not_consume_the_next_response() -> None:
    reader, writer = os.pipe()
    try:
        with pytest.raises(TimeoutError, match="subprocess timed out"):
            _read_exact(reader, 1, deadline=time.monotonic() + 0.05)
        os.write(writer, b"ok")
        assert _read_exact(reader, 2, deadline=time.monotonic() + 1) == b"ok"
    finally:
        os.close(writer)
        os.close(reader)


def test_isolated_runner_extracts_plain_text_document() -> None:
    try:
        result = extract_document_isolated(
            b"Diagnosen: Arterielle Hypertonie\nMedikation: Ramipril 5 mg 1-0-0",
            "text/plain",
            None,
            prefer_source_file=True,
        )
        assert "Arterielle Hypertonie" in result.text
        assert result.metadata.page_count >= 1
    finally:
        close_extraction_runner()
