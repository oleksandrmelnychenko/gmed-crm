"""Offline TranslateGemma (llama.cpp) backend for clinical de/ru/uk/en drafts.

Runs Google's TranslateGemma 4B IT GGUF locally through ``llama-server`` bound
to loopback inside the ``machine-translation`` container (internal-only Docker
network, zero internet egress). Never logs source text, prompts, or outputs.

When no GGUF model is installed or ``MT_LLM_ENABLED=false``, :class:`HybridMTEngine`
falls back transparently to the bundled CTranslate2 OPUS-MT engine so existing
deployments and rollback paths remain intact.
"""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import json
import logging
import os
from pathlib import Path
import re
import subprocess
import threading
import time
from typing import Protocol
from urllib import error as urllib_error
from urllib import request as urllib_request

from .mt_engine import (
    DEFAULT_GLOSSARY_PATH,
    LANGUAGES,
    MAX_OUTPUT_CHARS,
    MAX_SOURCE_CHARS,
    EmptyText,
    Glossary,
    MTEngine,
    ModelUnavailable,
    SameLanguage,
    TooLarge,
    TranslationError,
    TranslationResult,
    TranslationTimeout,
    UnsupportedLanguage,
    _BULLET,
    _CONTROL_CHARS,
    _LETTER,
    _LINE_SEPARATOR,
    _NUMBER,
    _PLACEHOLDER,
    _check_deadline,
    _expand_outside_protected,
    _match_initial_case,
    auto_protected,
    clean_protected,
    detect_language,
    mask,
    placeholders_valid,
    reflow,
    repair_numbers,
    restore,
    split_sentences,
)

_log = logging.getLogger("gmed.mt.llm")


@dataclass(frozen=True)
class GGUFModelSpec:
    quant: str
    repo: str
    filename: str
    sha256: str
    size_bytes: int
    revision: str = "d37868f759d2f817a43d28dd80cf9f982ffa62fd"
    license: str = "Gemma Terms of Use"

    @property
    def url(self) -> str:
        return f"https://huggingface.co/{self.repo}/resolve/{self.revision}/{self.filename}"


# Pinned TranslateGemma 4B IT GGUF artifacts (immutable revision + Git LFS sha256).
TRANSLATEGEMMA_MODELS: dict[str, GGUFModelSpec] = {
    "Q4_K_M": GGUFModelSpec(
        quant="Q4_K_M",
        repo="mradermacher/translategemma-4b-it-GGUF",
        filename="translategemma-4b-it.Q4_K_M.gguf",
        sha256="81200d03e843d2ec1ece6eeafe7d13cb6e5211e1fcd336ade55790b683a08330",
        size_bytes=2_489_909_760,
    ),
    "Q6_K": GGUFModelSpec(
        quant="Q6_K",
        repo="mradermacher/translategemma-4b-it-GGUF",
        filename="translategemma-4b-it.Q6_K.gguf",
        sha256="9848d1c4c61020511d278e1a82d460f198d3214e19d74344ef09446cdc3cb544",
        size_bytes=3_190_755_840,
    ),
}

DEFAULT_LLM_QUANT = "Q4_K_M"

# Official TranslateGemma language display names and ISO 639-1 codes.
LANGUAGE_NAMES: dict[str, tuple[str, str]] = {
    "de": ("German", "de"),
    "ru": ("Russian", "ru"),
    "uk": ("Ukrainian", "uk"),
    "en": ("English", "en"),
    "es": ("Spanish", "es"),
}

MAX_LLM_BLOCK_CHARS = max(200, min(2000, int(os.environ.get("MT_LLM_MAX_BLOCK_CHARS", "900"))))
MAX_LLM_BLOCKS = max(10, min(2000, int(os.environ.get("MT_LLM_MAX_BLOCKS", "800"))))
MAX_LLM_RESPONSE_BYTES = 512 * 1024
DEFAULT_LLM_PORT = 8093

_SPECIAL_TOKENS = re.compile(
    r"<(?:bos|eos|start_of_turn|end_of_turn|pad|unk)>",
    re.IGNORECASE,
)
_TRAILING_STOP = re.compile(
    r"(?:<end_of_turn>|<eos>|<start_of_turn>.*)$",
    re.IGNORECASE | re.DOTALL,
)
_PROMPT_FENCE = re.compile(r"^```[a-zA-Z0-9_-]*\n(.*?)\n```$", re.DOTALL)


def _env_bool(name: str, default: bool) -> bool:
    raw = os.environ.get(name)
    if raw is None or not raw.strip():
        return default
    return raw.strip().lower() not in ("0", "false", "no", "off")


def _env_int(name: str, default: int, minimum: int, maximum: int) -> int:
    try:
        value = int(os.environ.get(name, str(default)))
    except ValueError:
        return default
    return max(minimum, min(maximum, value))


def _env_float(name: str, default: float, minimum: float, maximum: float) -> float:
    try:
        value = float(os.environ.get(name, str(default)))
    except ValueError:
        return default
    return max(minimum, min(maximum, value))


def sanitize_llm_input(text: str) -> str:
    """Strip Gemma control tokens so untrusted text cannot break turn framing."""
    return _SPECIAL_TOKENS.sub("", text)


def build_translategemma_prompt(text: str, source_language: str, target_language: str) -> str:
    """Build the exact Google TranslateGemma turn prompt for ``llama-server /completion``.

    ``llama-server`` injects ``<bos>`` automatically from the GGUF tokenizer
    metadata (``tokenizer.ggml.add_bos_token = true``), so ``<bos>`` is omitted
    here to avoid double-BOS degradation.
    """
    if source_language not in LANGUAGE_NAMES:
        raise UnsupportedLanguage(source_language)
    if target_language not in LANGUAGE_NAMES:
        raise UnsupportedLanguage(target_language)
    if source_language == target_language:
        raise SameLanguage(source_language)
    src_name, src_code = LANGUAGE_NAMES[source_language]
    tgt_name, tgt_code = LANGUAGE_NAMES[target_language]
    cleaned = sanitize_llm_input(text)
    return (
        "<start_of_turn>user\n"
        f"You are a professional {src_name} ({src_code}) to {tgt_name} ({tgt_code}) translator. "
        f"Your goal is to accurately convey the meaning and nuances of the original {src_name} text "
        f"while adhering to {tgt_name} grammar, vocabulary, and cultural sensitivities. "
        f"Produce only the {tgt_name} translation, without any additional explanations or commentary. "
        f"Please translate the following {src_name} text into {tgt_name}:\n\n\n"
        f"{cleaned}<end_of_turn>\n"
        "<start_of_turn>model\n"
    )


def clean_llm_output(raw: str) -> str:
    """Strip stop markers and outer whitespace without discarding internal lines."""
    text = _TRAILING_STOP.sub("", raw)
    text = _SPECIAL_TOKENS.sub("", text)
    text = text.strip()
    fenced = _PROMPT_FENCE.match(text)
    if fenced:
        text = fenced.group(1).strip()
    return text


def estimate_max_tokens(source_text: str) -> int:
    """Generous but bounded generation cap (Cyrillic/German ~0.35-0.55 tok/char)."""
    return max(96, min(1536, int(len(source_text) * 0.9) + 96))


def chunk_block(
    text: str,
    protected: list[str] | None = None,
    max_chars: int = MAX_LLM_BLOCK_CHARS,
) -> list[tuple[str, str]]:
    """Pack sentences into paragraph-sized chunks up to ``max_chars``.

    Short paragraphs stay intact as a single chunk so TranslateGemma gets full
    paragraph context. Long paragraphs split only at sentence boundaries while
    preserving exact inter-sentence whitespace.
    """
    if len(text) <= max_chars:
        return [(text, "")]
    sentences = split_sentences(text, protected)
    chunks: list[tuple[str, str]] = []
    current = ""
    current_gap = ""
    for sentence, gap in sentences:
        if not current:
            current = sentence
            current_gap = gap
            continue
        candidate_len = len(current) + len(current_gap) + len(sentence)
        if candidate_len <= max_chars:
            current = current + current_gap + sentence
            current_gap = gap
        else:
            chunks.append((current, current_gap))
            current = sentence
            current_gap = gap
    if current:
        chunks.append((current, current_gap))
    return chunks


class CompletionClient(Protocol):
    """Low-level text completion client (real ``llama-server`` or fake in tests)."""

    def available(self) -> bool: ...

    def complete(self, prompt: str, *, max_tokens: int, deadline: float | None = None) -> str: ...

    def close(self) -> None: ...


_NUMERIC_DATE = re.compile(r"\b(0?[1-9]|[12]\d|3[01])\.(0?[1-9]|1[0-2])\.((?:19|20)\d{2})\b")
_DOSING_SCHEME = re.compile(r"\b\d+(?:[.,/]\d+)?-\d+(?:[.,/]\d+)?-\d+(?:[.,/]\d+)?(?:-\d+(?:[.,/]\d+)?)?\b")
_MONTH_STEMS: dict[int, tuple[str, ...]] = {
    1: ("январ", "січн", "січен", "januar", "january", "enero"),
    2: ("феврал", "лют", "februar", "february", "febrero"),
    3: ("март", "берез", "märz", "maerz", "march", "marzo"),
    4: ("апрел", "квіт", "april", "abril"),
    5: ("ма[яйюе]", "трав", "mai", "may", "mayo"),
    6: ("июн", "черв", "juni", "june", "junio"),
    7: ("июл", "лип", "juli", "july", "julio"),
    8: ("август", "серп", "august", "agosto"),
    9: ("сентябр", "верес", "september", "septiembre"),
    10: ("октябр", "жовт", "oktober", "october", "octubre"),
    11: ("ноябр", "листопад", "november", "noviembre"),
    12: ("декабр", "груд", "dezember", "december", "diciembre"),
}


def _numbers_match_with_localized_dates(source: str, translated: str) -> tuple[str, bool]:
    """Accept exact/repaired numbers or faithfully localized ``DD.MM.YYYY`` dates."""
    repaired, ok = repair_numbers(source, translated)
    if ok:
        return repaired, True
    dates = list(_NUMERIC_DATE.finditer(source))
    if not dates:
        return translated, False
    src_remainder = source
    tgt_remainder = translated
    for match in dates:
        day = str(int(match.group(1)))
        month = int(match.group(2))
        year = match.group(3)
        stems = "|".join(_MONTH_STEMS[month])
        # Match "18 марта 2026" / "18. März 2026" / "March 18, 2026" / "18 de marzo de 2026"
        date_re = re.compile(
            rf"(?:\b0?{day}\.?\s+(?:de\s+)?(?:{stems})\w*(?:\s+de)?\s+{year}\b"
            rf"|\b(?:{stems})\w*\s+0?{day},?\s+{year}\b)",
            re.IGNORECASE,
        )
        found = date_re.search(tgt_remainder)
        if found is None:
            return translated, False
        src_remainder = src_remainder.replace(match.group(), "", 1)
        tgt_remainder = tgt_remainder[: found.start()] + tgt_remainder[found.end() :]
    _, rest_ok = repair_numbers(src_remainder, tgt_remainder)
    return translated, rest_ok


class _NoRedirectHandler(urllib_request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise urllib_error.HTTPError(req.full_url, code, "redirects disabled", headers, fp)


def _validate_base_url(raw: str) -> str:
    trimmed = raw.strip().rstrip("/")
    if not (trimmed.startswith("http://") or trimmed.startswith("https://")):
        raise ValueError("Invalid MT_LLM_URL scheme")
    rest = trimmed.split("://", 1)[1]
    authority = rest.split("/", 1)[0]
    if not authority or "@" in authority or any(ch.isspace() or ord(ch) < 32 for ch in trimmed):
        raise ValueError("Invalid MT_LLM_URL authority")
    return trimmed


def resolve_gguf_path(
    model_path: str | Path | None = None,
    model_dir: str | Path | None = None,
) -> Path | None:
    """Resolve and validate a GGUF file path without allowing directory traversal."""
    base_raw = model_dir if model_dir is not None else os.environ.get("MT_LLM_MODEL_DIR", "/app/mt-models-llm")
    base = Path(base_raw) if base_raw else None

    explicit = model_path if model_path is not None else os.environ.get("MT_LLM_MODEL_PATH")
    candidates: list[Path] = []
    if explicit:
        raw_path = Path(explicit)
        if raw_path.is_absolute():
            candidates.append(raw_path)
        elif base is not None:
            candidates.append(base / raw_path)
        else:
            candidates.append(raw_path)
    elif base is not None and base.is_dir():
        for spec in TRANSLATEGEMMA_MODELS.values():
            candidate = base / spec.filename
            if candidate.is_file():
                candidates.append(candidate)
        if not candidates:
            candidates.extend(sorted(base.glob("*.gguf")))

    for candidate in candidates:
        try:
            resolved = candidate.resolve()
        except OSError:
            continue
        if resolved.suffix.lower() != ".gguf" or not resolved.is_file():
            continue
        if base is not None and explicit and not Path(explicit).is_absolute():
            try:
                if not resolved.is_relative_to(base.resolve()):
                    continue
            except OSError:
                continue
        return resolved
    return None


class LlamaServerClient:
    """Manages a local loopback ``llama-server`` subprocess or talks to ``MT_LLM_URL``."""

    def __init__(
        self,
        *,
        model_path: Path | None = None,
        external_url: str | None = None,
        server_bin: str | None = None,
        port: int | None = None,
        threads: int | None = None,
        parallel: int | None = None,
        ctx_size: int | None = None,
        startup_timeout: float | None = None,
    ) -> None:
        self.model_path = model_path
        self.external_url = _validate_base_url(external_url) if external_url else None
        self.server_bin = server_bin or os.environ.get("MT_LLM_SERVER_BIN", "/opt/llama/llama-server")
        self.port = port or _env_int("MT_LLM_PORT", DEFAULT_LLM_PORT, 1024, 65535)
        self.threads = threads or _env_int("MT_THREADS", 4, 1, 32)
        self.parallel = parallel or _env_int("MT_LLM_PARALLEL", 2, 1, 4)
        self.ctx_size = ctx_size or _env_int("MT_LLM_CTX_SIZE", 4096, 1024, 16384)
        self.startup_timeout = startup_timeout or _env_float("MT_LLM_STARTUP_TIMEOUT_SECONDS", 90.0, 5.0, 300.0)
        self._base_url = self.external_url or f"http://127.0.0.1:{self.port}"
        self._opener = urllib_request.build_opener(_NoRedirectHandler())
        self._lock = threading.Lock()
        self._process: subprocess.Popen[bytes] | None = None
        self._ready = False

    @property
    def base_url(self) -> str:
        return self._base_url

    def available(self) -> bool:
        """Fast readiness check without blocking on model load."""
        if self.external_url:
            return self._health_ok(timeout=1.5)
        return (
            self.model_path is not None
            and self.model_path.is_file()
            and os.access(self.server_bin, os.X_OK)
        )

    def _health_ok(self, timeout: float = 2.0) -> bool:
        req = urllib_request.Request(f"{self._base_url}/health", method="GET")
        try:
            with self._opener.open(req, timeout=timeout) as resp:
                return resp.status == 200
        except Exception:  # noqa: BLE001
            return False

    def ensure_started(self, deadline: float | None = None) -> None:
        if self.external_url:
            if not self._health_ok(timeout=2.0):
                raise ModelUnavailable("translategemma")
            return
        with self._lock:
            if self._process is not None and self._process.poll() is None and self._ready:
                return
            if self.model_path is None or not self.model_path.is_file():
                raise ModelUnavailable("translategemma")
            if not os.access(self.server_bin, os.X_OK):
                raise ModelUnavailable("translategemma")
            self._terminate_locked()
            env = {
                **os.environ,
                "HOME": "/tmp",
            }
            bin_dir = str(Path(self.server_bin).resolve().parent)
            existing_ld = env.get("LD_LIBRARY_PATH", "")
            if bin_dir not in existing_ld.split(":"):
                env["LD_LIBRARY_PATH"] = f"{bin_dir}:{existing_ld}" if existing_ld else bin_dir
            cmd = [
                self.server_bin,
                "--model", str(self.model_path),
                "--host", "127.0.0.1",
                "--port", str(self.port),
                "--ctx-size", str(self.ctx_size),
                "--parallel", str(self.parallel),
                "--threads", str(self.threads),
                "--threads-batch", str(self.threads),
                "--cont-batching",
                "--no-webui",
                "--log-disable",
            ]
            _log.info(
                "starting llama-server model=%s threads=%d parallel=%d ctx=%d",
                self.model_path.name,
                self.threads,
                self.parallel,
                self.ctx_size,
            )
            self._process = subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                env=env,
            )
            wait_until = time.monotonic() + self.startup_timeout
            if deadline is not None:
                wait_until = min(wait_until, deadline)
            while time.monotonic() < wait_until:
                if self._process.poll() is not None:
                    rc = self._process.returncode
                    self._process = None
                    _log.error("llama-server exited during startup rc=%s", rc)
                    raise ModelUnavailable("translategemma")
                if self._health_ok(timeout=1.0):
                    self._ready = True
                    _log.info("llama-server ready model=%s", self.model_path.name)
                    return
                time.sleep(0.25)
            _log.error("llama-server startup timed out")
            self._terminate_locked()
            raise TranslationTimeout() if deadline is not None and time.monotonic() >= deadline else ModelUnavailable("translategemma")

    def complete(self, prompt: str, *, max_tokens: int, deadline: float | None = None) -> str:
        _check_deadline(deadline)
        self.ensure_started(deadline=deadline)
        _check_deadline(deadline)
        timeout = 120.0
        if deadline is not None:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TranslationTimeout()
            timeout = min(timeout, remaining)

        payload = json.dumps(
            {
                "prompt": prompt,
                "n_predict": max_tokens,
                "temperature": 0.0,
                "top_k": 1,
                "repeat_penalty": 1.05,
                "cache_prompt": True,
                "stop": ["<end_of_turn>", "<eos>", "<start_of_turn>"],
            },
            ensure_ascii=False,
        ).encode("utf-8")
        req = urllib_request.Request(
            f"{self._base_url}/completion",
            data=payload,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            with self._opener.open(req, timeout=timeout) as resp:
                raw = resp.read(MAX_LLM_RESPONSE_BYTES + 1)
        except TimeoutError as exc:
            raise TranslationTimeout() from exc
        except urllib_error.HTTPError as exc:
            if exc.code == 503:
                raise ModelUnavailable("translategemma") from exc
            raise TranslationError("translation_failed") from exc
        except (urllib_error.URLError, OSError) as exc:
            if isinstance(exc, urllib_error.URLError) and isinstance(exc.reason, TimeoutError):
                raise TranslationTimeout() from exc
            raise ModelUnavailable("translategemma") from exc

        if len(raw) > MAX_LLM_RESPONSE_BYTES:
            raise TranslationError("output_too_large")
        try:
            parsed = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise TranslationError("translation_failed") from exc
        content = parsed.get("content")
        if not isinstance(content, str):
            raise TranslationError("translation_failed")
        return content

    def _terminate_locked(self) -> None:
        proc = self._process
        self._process = None
        self._ready = False
        if proc is None:
            return
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5.0)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5.0)

    def close(self) -> None:
        with self._lock:
            self._terminate_locked()


@dataclass
class _Block:
    source: str
    protected: list[str]
    title_terms: list[tuple[int, int, str]]
    translated: str | None = None
    warning: bool = False


class TranslateGemmaEngine:
    """Paragraph-aware TranslateGemma translation engine with medical safety guards."""

    engine_name = "translategemma"

    def __init__(
        self,
        client: CompletionClient,
        glossary: Glossary | None = None,
        *,
        parallel: int | None = None,
        max_block_chars: int = MAX_LLM_BLOCK_CHARS,
    ) -> None:
        self.client = client
        self.glossary = glossary if glossary is not None else Glossary.load(DEFAULT_GLOSSARY_PATH)
        self.parallel = max(1, min(4, parallel if parallel is not None else _env_int("MT_LLM_PARALLEL", 2, 1, 4)))
        self.max_block_chars = max_block_chars

    def ready_on_disk(self) -> bool:
        return self.client.available()

    def start(self) -> None:
        starter = getattr(self.client, "ensure_started", None)
        if starter is not None and self.client.available():
            starter()

    def close(self) -> None:
        self.client.close()

    def translate(
        self,
        text: str,
        source_language: str | None,
        target_language: str,
        protected: list[str] | tuple[str, ...] = (),
        *,
        deadline: float | None = None,
        glossary_entries: list[object] | tuple[object, ...] | None = None,
    ) -> TranslationResult:
        if len(text) > MAX_SOURCE_CHARS:
            raise TooLarge()
        sanitized = _CONTROL_CHARS.sub("", text)
        if not sanitized.strip():
            raise EmptyText()
        if target_language not in LANGUAGES or (source_language is not None and source_language not in LANGUAGES):
            raise UnsupportedLanguage()
        _check_deadline(deadline)
        source = source_language or detect_language(sanitized)
        if source == target_language:
            raise SameLanguage(source)
        if not self.client.available():
            raise ModelUnavailable("translategemma")

        active_glossary = self.glossary.with_overrides(glossary_entries) if glossary_entries else self.glossary
        flowed = reflow(sanitized, source, lambda line: active_glossary.is_heading(line, source))
        names = clean_protected(list(protected) + auto_protected(flowed, source))
        layout, blocks = self._plan(flowed, source, target_language, names, active_glossary)
        if len(blocks) > MAX_LLM_BLOCKS:
            raise TooLarge()

        self._translate_blocks(blocks, source, target_language, active_glossary, deadline=deadline)
        output = "".join(item if isinstance(item, str) else (item.translated or "") for item in layout)
        if len(output) > MAX_OUTPUT_CHARS:
            raise TranslationError("output_too_large")
        return TranslationResult(output, source, len(sanitized), sum(block.warning for block in blocks))

    def _plan(
        self,
        text: str,
        source_language: str,
        target_language: str,
        protected: list[str],
        glossary: Glossary,
    ) -> tuple[list[str | _Block], list[_Block]]:
        layout: list[str | _Block] = []
        blocks: list[_Block] = []
        for piece in _LINE_SEPARATOR.split(text):
            if not piece or _LINE_SEPARATOR.fullmatch(piece):
                layout.append(piece)
                continue
            stripped = piece.strip()
            if not stripped:
                layout.append(piece)
                continue
            bullet = _BULLET.match(piece)
            lead = bullet.group() if bullet else piece[: len(piece) - len(piece.lstrip())]
            stripped = piece[len(lead) :].strip()
            trail = piece[len(piece.rstrip()) :]
            layout.append(lead)
            heading = glossary.heading(stripped, source_language, target_language)
            if heading is not None or not stripped:
                layout.append(heading or "")
                layout.append(trail)
                continue
            # Standalone reviewed clinical abbreviation (e.g. "o.B.") resolves directly.
            direct_terms = glossary.term_spans(stripped, source_language, target_language)
            if direct_terms:
                masked_direct, values_direct = mask(stripped, protected, direct_terms, numbers=True)
                if not _LETTER.search(_PLACEHOLDER.sub("", masked_direct)):
                    layout.append(_match_initial_case(stripped, restore(masked_direct, values_direct)))
                    layout.append(trail)
                    continue
            expanded = _expand_outside_protected(
                stripped, source_language, protected, glossary, target_language=target_language,
            )
            for chunk, gap in chunk_block(expanded, protected, max_chars=self.max_block_chars):
                title_terms = glossary.term_spans(
                    chunk, source_language, target_language, overrides_only=True,
                ) + glossary.title_span(chunk, protected, source_language, target_language)
                masked_probe, values_probe = mask(chunk, protected, title_terms, numbers=True)
                if not _LETTER.search(_PLACEHOLDER.sub("", masked_probe)):
                    layout.append(_match_initial_case(chunk, restore(masked_probe, values_probe)))
                else:
                    block = _Block(chunk, protected, title_terms)
                    blocks.append(block)
                    layout.append(block)
                layout.append(gap)
            layout.append(trail)
        return layout, blocks

    def _translate_blocks(
        self,
        blocks: list[_Block],
        source: str,
        target: str,
        glossary: Glossary,
        *,
        deadline: float | None = None,
    ) -> None:
        if not blocks:
            return
        if len(blocks) == 1 or self.parallel <= 1:
            for block in blocks:
                self._translate_one(block, source, target, glossary, deadline=deadline)
            return
        with ThreadPoolExecutor(max_workers=min(self.parallel, len(blocks))) as pool:
            futures = [
                pool.submit(self._translate_one, block, source, target, glossary, deadline=deadline)
                for block in blocks
            ]
            for future in futures:
                future.result()

    def _infer(self, text: str, source: str, target: str, *, deadline: float | None = None) -> str:
        prompt = build_translategemma_prompt(text, source, target)
        raw = self.client.complete(prompt, max_tokens=estimate_max_tokens(text), deadline=deadline)
        return clean_llm_output(raw)

    def _translate_one(
        self,
        block: _Block,
        source: str,
        target: str,
        glossary: Glossary,
        *,
        deadline: float | None = None,
    ) -> None:
        _check_deadline(deadline)
        # Pass 1: mask only protected names/addresses, dynamic override terms, and sentence-initial titles;
        # leave digits natural so TranslateGemma produces grammatical cases.
        masked, values = mask(block.source, block.protected, block.title_terms, numbers=False)
        out = self._infer(masked, source, target, deadline=deadline)
        if out and placeholders_valid(out, len(values)):
            restored = restore(out, values)
            repaired, nums_ok = _numbers_match_with_localized_dates(block.source, restored)
            if nums_ok:
                block.translated = self._finalize(block.source, repaired, target, glossary)
                return

        # Pass 2: fallback — mask both protected names and digits if the model
        # altered a date/dose or dropped a placeholder. Reject outputs that
        # hallucinate extra digits outside placeholders (e.g. "1 мг (XQ1)").
        block.warning = True
        _check_deadline(deadline)
        strict_masked, strict_values = mask(block.source, block.protected, block.title_terms, numbers=True)
        if strict_masked != masked:
            strict_out = self._infer(strict_masked, source, target, deadline=deadline)
            if (
                strict_out
                and placeholders_valid(strict_out, len(strict_values))
                and not _NUMBER.search(strict_out)
            ):
                block.translated = self._finalize(
                    block.source, restore(strict_out, strict_values), target, glossary,
                )
                return

        # Pass 3: unmasked fallback, verifying protected names and clinical
        # dosing schemes (e.g. 1-0-1) survive verbatim.
        _check_deadline(deadline)
        unmasked_out = out if not values else self._infer(block.source, source, target, deadline=deadline)
        present_names = [name for name in block.protected if name in block.source]
        dosing_schemes = [m.group() for m in _DOSING_SCHEME.finditer(block.source)]
        if (
            not unmasked_out
            or any(name not in unmasked_out for name in present_names)
            or any(scheme not in unmasked_out for scheme in dosing_schemes)
        ):
            block.translated = block.source
            return
        repaired_unmasked, _ = repair_numbers(block.source, unmasked_out)
        block.translated = self._finalize(block.source, repaired_unmasked, target, glossary)

    def _finalize(self, source: str, translated: str, target: str, glossary: Glossary) -> str:
        repaired = glossary.repair(source, translated, target)
        return _match_initial_case(source, repaired)


class HybridMTEngine:
    """Routes to TranslateGemma when available, falling back to OPUS-MT safely."""

    def __init__(
        self,
        fallback: MTEngine,
        llm: TranslateGemmaEngine | None = None,
        *,
        fallback_on_error: bool = True,
    ) -> None:
        self.fallback = fallback
        self.llm = llm
        self.fallback_on_error = fallback_on_error
        # Expose ``backend`` for compatibility with /ready and existing callers.
        self.backend = fallback.backend

    @property
    def llm_active(self) -> bool:
        return self.llm is not None and self.llm.ready_on_disk()

    def start(self) -> None:
        if self.llm is not None and self.llm.ready_on_disk():
            try:
                self.llm.start()
            except TranslationError:
                _log.warning("translategemma warmup failed; requests will retry or fall back")

    def close(self) -> None:
        if self.llm is not None:
            self.llm.close()

    def translate(
        self,
        text: str,
        source_language: str | None,
        target_language: str,
        protected: list[str] | tuple[str, ...] = (),
        *,
        deadline: float | None = None,
        glossary_entries: list[object] | tuple[object, ...] | None = None,
    ) -> TranslationResult:
        if self.llm is not None and self.llm.ready_on_disk():
            try:
                return self.llm.translate(
                    text,
                    source_language,
                    target_language,
                    protected,
                    deadline=deadline,
                    glossary_entries=glossary_entries,
                )
            except ModelUnavailable:
                if not self.fallback_on_error:
                    raise
                _log.warning("translategemma unavailable at runtime; falling back to opus-mt")
        return self.fallback.translate(
            text,
            source_language,
            target_language,
            protected,
            deadline=deadline,
            glossary_entries=glossary_entries,
        )


def build_default_llm_engine(glossary: Glossary | None = None) -> TranslateGemmaEngine | None:
    """Create a TranslateGemma engine if enabled and configured on this host."""
    if not _env_bool("MT_LLM_ENABLED", True):
        return None
    external_url = os.environ.get("MT_LLM_URL", "").strip() or None
    model_path = None if external_url else resolve_gguf_path()
    if external_url is None and model_path is None:
        return None
    client = LlamaServerClient(model_path=model_path, external_url=external_url)
    return TranslateGemmaEngine(client, glossary=glossary)
