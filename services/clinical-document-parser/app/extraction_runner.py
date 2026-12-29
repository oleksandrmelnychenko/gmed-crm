"""Secret-free isolated subprocess runner for untrusted document extraction.

Runs ``app.extraction.extract_document`` (``pypdf``, native C++ ``pypdfium2``,
``Pillow``, ``pytesseract``, and ``PaddleOCR``) in a child process launched via
``subprocess.Popen(..., env=sanitized_extraction_env())``. Unlike post-fork
``os.environ.pop``, passing an allowlisted ``env`` to ``execve`` ensures
``DATABASE_URL``, ``MESSAGE_ENCRYPTION_KEYS``, and other parent secrets never
enter ``/proc/<pid>/environ`` of the native document parser.
"""

from __future__ import annotations

import atexit
from dataclasses import asdict
import json
import os
import select
import signal
import struct
import subprocess
import sys
import threading
import time
from typing import Any

from .extraction import (
    OCR_DOCUMENT_TIMEOUT_SECONDS,
    ExtractionMetadata,
    ExtractionResult,
    OcrBlockMetadata,
    PageExtractionMetadata,
)
from .page_words import PageWord, PageWords
from .paddle_runtime import _WORKER_ENV_ALLOWLIST

_EXTRA_ENV_ALLOWLIST = frozenset(
    {
        "TESSDATA_PREFIX",
        "FONTCONFIG_PATH",
        "FONTCONFIG_FILE",
    }
)

_FRAME_HEADER = struct.Struct(">I")
_MAX_RESPONSE_BYTES = 32 * 1024 * 1024
_RUNNER_TIMEOUT_GRACE_SECONDS = 30.0


def sanitized_extraction_env() -> dict[str, str]:
    """Return a minimal non-secret environment for the extraction child process."""

    env = {
        key: value
        for key, value in os.environ.items()
        if (
            key in _WORKER_ENV_ALLOWLIST
            or key in _EXTRA_ENV_ALLOWLIST
            or key.startswith("PARSER_")
        )
    }
    env.setdefault("OMP_THREAD_LIMIT", "1")
    return env


def _write_frame(stream: Any, payload: bytes) -> None:
    stream.write(_FRAME_HEADER.pack(len(payload)))
    stream.write(payload)
    stream.flush()


def _read_exact(fd: int, size: int, deadline: float | None = None) -> bytes:
    # On Windows select() only accepts sockets. Python 3.12+ can instead
    # make the response pipe nonblocking and keep the same frame deadline.
    poll_pipe = os.name == "nt" and deadline is not None
    if poll_pipe:
        os.set_blocking(fd, False)
    chunks: list[bytes] = []
    remaining = size
    while remaining > 0:
        if deadline is not None:
            wait = deadline - time.monotonic()
            if wait <= 0:
                raise TimeoutError("Extraction subprocess timed out")
            if not poll_pipe:
                ready, _, _ = select.select([fd], [], [], wait)
                if not ready:
                    raise TimeoutError("Extraction subprocess timed out")
        try:
            chunk = os.read(fd, remaining)
        except BlockingIOError:
            if not poll_pipe or deadline is None:
                raise
            time.sleep(min(0.01, max(0.0, deadline - time.monotonic())))
            continue
        if not chunk:
            raise EOFError("Extraction subprocess closed stdout unexpectedly")
        chunks.append(chunk)
        remaining -= len(chunk)
    return b"".join(chunks)


def _read_frame(fd: int, max_bytes: int, deadline: float | None = None) -> bytes:
    header = _read_exact(fd, _FRAME_HEADER.size, deadline=deadline)
    (length,) = _FRAME_HEADER.unpack(header)
    if length > max_bytes:
        raise ValueError("Extraction subprocess frame exceeded maximum size")
    return _read_exact(fd, length, deadline=deadline)


def _deserialize_result(payload: dict[str, Any]) -> ExtractionResult:
    meta_raw = payload["metadata"]
    pages: list[PageExtractionMetadata] = []
    for page in meta_raw["pages"]:
        blocks = tuple(
            OcrBlockMetadata(
                block_number=int(block["block_number"]),
                bbox=tuple(int(v) for v in block["bbox"]),
                start_char=int(block["start_char"]),
                end_char=int(block["end_char"]),
                confidence=block.get("confidence"),
                word_count=int(block["word_count"]),
            )
            for block in page.get("blocks", ())
        )
        pages.append(
            PageExtractionMetadata(
                page_number=page.get("page_number"),
                source=page["source"],
                route_reason=str(page["route_reason"]),
                native_quality=page.get("native_quality"),
                native_char_count=int(page["native_char_count"]),
                ocr_confidence=page.get("ocr_confidence"),
                low_confidence_word_ratio=page.get("low_confidence_word_ratio"),
                ocr_languages=page.get("ocr_languages"),
                ocr_engine=page.get("ocr_engine"),
                orientation_rotation=int(page.get("orientation_rotation", 0)),
                deskew_angle=float(page.get("deskew_angle", 0.0)),
                word_count=int(page.get("word_count", 0)),
                blocks=blocks,
            )
        )
    metadata = ExtractionMetadata(
        page_count=int(meta_raw["page_count"]),
        text_chars=int(meta_raw["text_chars"]),
        used_ocr=bool(meta_raw["used_ocr"]),
        pages=tuple(pages),
    )
    return ExtractionResult(
        text=str(payload["text"]),
        metadata=metadata,
        page_words=tuple(
            PageWords(
                page_number=int(page["page_number"]),
                words=tuple(PageWord(**word) for word in page["words"]),
                second=tuple(PageWord(**word) for word in page["second"]),
            )
            for page in payload.get("page_words", ())
        ),
    )


class _IsolatedExtractionRuntime:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._process: subprocess.Popen[bytes] | None = None

    def _start_locked(self) -> subprocess.Popen[bytes]:
        if self._process is not None and self._process.poll() is None:
            return self._process
        self._kill_locked()
        options: dict[str, Any] = {}
        if os.name != "nt":
            options["start_new_session"] = True
        package_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        self._process = subprocess.Popen(
            [sys.executable, "-m", "app.extraction_runner"],
            cwd=package_root,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=None,
            env=sanitized_extraction_env(),
            **options,
        )
        return self._process

    def _kill_locked(self) -> None:
        proc = self._process
        self._process = None
        if proc is None:
            return
        try:
            if proc.stdin is not None:
                proc.stdin.close()
        except OSError:
            pass
        try:
            if proc.stdout is not None:
                proc.stdout.close()
        except OSError:
            pass
        if proc.poll() is None:
            if os.name != "nt":
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            else:
                try:
                    proc.kill()
                except OSError:
                    pass
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass

    def close(self) -> None:
        with self._lock:
            self._kill_locked()

    def extract(
        self,
        data: bytes,
        mime_type: str | None,
        existing_text: str | None = None,
        *,
        prefer_ocr_for_scan_pdf: bool = False,
        prefer_source_file: bool = False,
    ) -> ExtractionResult:
        request_meta = json.dumps(
            {
                "mime_type": mime_type,
                "existing_text": existing_text,
                "prefer_ocr_for_scan_pdf": prefer_ocr_for_scan_pdf,
                "prefer_source_file": prefer_source_file,
            },
            separators=(",", ":"),
        ).encode("utf-8")
        timeout = max(30.0, OCR_DOCUMENT_TIMEOUT_SECONDS + _RUNNER_TIMEOUT_GRACE_SECONDS)
        deadline = time.monotonic() + timeout

        with self._lock:
            proc = self._start_locked()
            assert proc.stdin is not None and proc.stdout is not None
            try:
                _write_frame(proc.stdin, request_meta)
                _write_frame(proc.stdin, data)
                response_bytes = _read_frame(
                    proc.stdout.fileno(),
                    _MAX_RESPONSE_BYTES,
                    deadline=deadline,
                )
            except Exception:
                self._kill_locked()
                raise

        response = json.loads(response_bytes.decode("utf-8"))
        if not response.get("ok"):
            err_type = response.get("error_type")
            err_msg = str(response.get("error") or "Document extraction failed")
            if err_type == "ValueError":
                raise ValueError(err_msg)
            raise RuntimeError(err_msg)
        return _deserialize_result(response["result"])


_RUNTIME = _IsolatedExtractionRuntime()
atexit.register(_RUNTIME.close)


def extract_document_isolated(
    data: bytes,
    mime_type: str | None,
    existing_text: str | None = None,
    *,
    prefer_ocr_for_scan_pdf: bool = False,
    prefer_source_file: bool = False,
) -> ExtractionResult:
    """Run ``extract_document`` inside the secret-free extraction child process."""

    return _RUNTIME.extract(
        data,
        mime_type,
        existing_text,
        prefer_ocr_for_scan_pdf=prefer_ocr_for_scan_pdf,
        prefer_source_file=prefer_source_file,
    )


def close_extraction_runner() -> None:
    _RUNTIME.close()


def _serve_stdio() -> int:
    from .extraction import MAX_FILE_BYTES, close_paddle_runtime, extract_document

    stdin_fd = sys.stdin.buffer.fileno()
    stdout = sys.stdout.buffer
    max_input_bytes = max(MAX_FILE_BYTES + 1024 * 1024, 32 * 1024 * 1024)
    try:
        while True:
            try:
                meta_bytes = _read_frame(stdin_fd, 4 * 1024 * 1024)
            except EOFError:
                return 0
            data = _read_frame(stdin_fd, max_input_bytes)
            meta = json.loads(meta_bytes.decode("utf-8"))
            try:
                result = extract_document(
                    data,
                    meta.get("mime_type"),
                    meta.get("existing_text"),
                    prefer_ocr_for_scan_pdf=bool(meta.get("prefer_ocr_for_scan_pdf")),
                    prefer_source_file=bool(meta.get("prefer_source_file")),
                )
                payload = json.dumps(
                    {
                        "ok": True,
                        "result": {
                            "text": result.text,
                            "metadata": asdict(result.metadata),
                            "page_words": [asdict(page) for page in result.page_words],
                        },
                    },
                    separators=(",", ":"),
                ).encode("utf-8")
            except ValueError as exc:
                payload = json.dumps(
                    {"ok": False, "error_type": "ValueError", "error": str(exc)},
                    separators=(",", ":"),
                ).encode("utf-8")
            except Exception as exc:
                payload = json.dumps(
                    {
                        "ok": False,
                        "error_type": type(exc).__name__,
                        "error": str(exc) or type(exc).__name__,
                    },
                    separators=(",", ":"),
                ).encode("utf-8")
            _write_frame(stdout, payload)
    finally:
        close_paddle_runtime()


if __name__ == "__main__":
    raise SystemExit(_serve_stdio())
