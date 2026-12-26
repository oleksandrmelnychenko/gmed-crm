from __future__ import annotations

from collections import Counter
from dataclasses import dataclass
import os
import re
import unicodedata
from typing import Literal

OCR_LOW_CONFIDENCE_THRESHOLD = float(
    os.environ.get("PARSER_OCR_LOW_CONFIDENCE_THRESHOLD", "63")
)

_WORD_PATTERN = re.compile(r"[^\W\d_]{2,}", re.UNICODE)
_NUMERIC_TOKEN_RE = re.compile(r"\d+(?:[.,/]\d+)*")
# Office exports of Calibri map its 'ti' and 'tf' ligature glyphs to these
# letters in the PDF text layer ('LabordiagnosƟk', 'Noƞallmedizin'). Neither
# letter occurs in the supported German, English, Russian or Ukrainian text.
_MISMAPPED_LIGATURES = str.maketrans({"Ɵ": "ti", "ƞ": "tf"})


@dataclass(frozen=True, slots=True)
class OcrBlockMetadata:
    """Location and confidence for one OCR block, without duplicating PHI text."""

    block_number: int
    bbox: tuple[int, int, int, int]
    start_char: int
    end_char: int
    confidence: float | None
    word_count: int


@dataclass(frozen=True, slots=True)
class PageExtractionMetadata:
    page_number: int | None
    source: Literal["native", "ocr", "native_fallback", "existing", "text"]
    route_reason: str
    native_quality: float | None
    native_char_count: int
    ocr_confidence: float | None = None
    low_confidence_word_ratio: float | None = None
    ocr_languages: str | None = None
    ocr_engine: str | None = None
    orientation_rotation: int = 0
    deskew_angle: float = 0.0
    word_count: int = 0
    blocks: tuple[OcrBlockMetadata, ...] = ()


@dataclass(frozen=True, slots=True)
class ExtractionMetadata:
    page_count: int
    text_chars: int
    used_ocr: bool
    pages: tuple[PageExtractionMetadata, ...]


@dataclass(frozen=True, slots=True)
class ExtractionResult:
    text: str
    metadata: ExtractionMetadata


@dataclass(frozen=True, slots=True)
class _TextQuality:
    score: float
    reliable: bool
    char_count: int
    word_count: int
    reason: str


@dataclass(frozen=True, slots=True)
class _OcrOutcome:
    text: str
    confidence: float | None
    low_confidence_word_ratio: float | None
    languages: str
    engine: Literal["paddle", "tesseract"]
    word_count: int
    blocks: tuple[OcrBlockMetadata, ...]
    text_quality: _TextQuality
    rotation: int = 0
    deskew_angle: float = 0.0
    timed_out: bool = False

    @property
    def combined_quality(self) -> float:
        if self.confidence is None:
            return self.text_quality.score
        return 0.65 * max(0.0, min(1.0, self.confidence / 100.0)) + 0.35 * self.text_quality.score


class _PdfPageLimitExceeded(ValueError):
    pass


class _ImagePixelLimitExceeded(ValueError):
    pass


class _ExtractedTextLimitExceeded(ValueError):
    pass


def _extract_native_page_text(page: object) -> str:
    extract = getattr(page, "extract_text")
    try:
        # pypdf's layout mode retains columns and line boundaries better than
        # its legacy plain extraction. Compare both modes so a rotated or
        # unusual content stream cannot silently lose native glyphs.
        layout_text = _normalize_extracted_text(extract(extraction_mode="layout") or "")
    except TypeError:
        return _normalize_extracted_text(extract() or "")
    except Exception:
        layout_text = ""

    try:
        legacy_text = _normalize_extracted_text(extract() or "")
    except Exception:
        return layout_text
    if not layout_text:
        return legacy_text
    layout_visible = _visible_character_count(layout_text)
    legacy_visible = _visible_character_count(legacy_text)
    if (
        legacy_visible >= layout_visible * 0.98
        and _numeric_token_counts(layout_text) != _numeric_token_counts(legacy_text)
    ):
        # Layout mode can insert kerning spaces inside dates and measurements
        # (e.g. '1 72.4' instead of '172.4'). Prefer the complete original
        # text stream when layout changes its numbers; never guess a repair.
        # The stream can be damaged too: table exports draw cells out of
        # reading order and glue them ('<= 0.4 (Tsd./µl) 0.050eosinophile',
        # '05.02.20261/2Seite'). Layout text is kept only when every numeric
        # difference is explained without changing a number.
        reconciled = _layout_text_with_stream_numbers(layout_text, legacy_text)
        return reconciled if reconciled is not None else legacy_text
    if layout_visible >= legacy_visible * 0.98:
        return layout_text
    return legacy_text


def _numeric_token_counts(text: str) -> Counter[str]:
    return Counter(_NUMERIC_TOKEN_RE.findall(text))


def _layout_text_with_stream_numbers(layout_text: str, stream_text: str) -> str | None:
    """Return layout text whose numbers agree with the content stream, or None.

    1. A layout line holding exactly the glyphs of one stream line (spacing
       aside) takes that stream line: letter-spaced headers such as
       'Te l . : 0 3 0 / 1 2' and kerning splits inside one line.
    2. Remaining stream tokens must be stream glue of separate layout cells
       ('05.02.2026' and '1/2' drawn into '05.02.20261/2'). Two layout
       numbers split only by spaces whose join occurs in a differing stream
       token are a kerning split, so the stream text is kept instead.
    """

    stream_lines: dict[str, str] = {}
    for line in stream_text.split("\n"):
        compact = re.sub(r"\s+", "", line)
        if compact:
            stream_lines.setdefault(compact, line.strip())

    repaired_lines: list[str] = []
    for line in layout_text.split("\n"):
        compact = re.sub(r"\s+", "", line)
        stream_line = stream_lines.get(compact)
        if (
            stream_line is not None
            and _numeric_token_counts(line) != _numeric_token_counts(stream_line)
            and not _glues_columns(line, stream_line)
        ):
            indent = line[: len(line) - len(line.lstrip())]
            line = indent + stream_line
        repaired_lines.append(line)
    repaired = "\n".join(repaired_lines)

    layout_counts = _numeric_token_counts(repaired)
    stream_counts = _numeric_token_counts(stream_text)
    if layout_counts == stream_counts:
        return repaired
    digit_counts = Counter(character for character in repaired if character.isdigit())
    if digit_counts != Counter(character for character in stream_text if character.isdigit()):
        return None
    stream_only = list((stream_counts - layout_counts).elements())
    if not stream_only:
        return None
    for line in repaired_lines:
        matches = list(_NUMERIC_TOKEN_RE.finditer(line))
        for left, right in zip(matches, matches[1:]):
            gap = line[left.end() : right.start()]
            # Kerning leaves a space or two; more lie between two columns, even
            # when both hold the same number ('4.8     4.8').
            if gap.strip() or len(gap) > 2:
                continue
            joined = left.group() + right.group()
            if any(joined in token for token in stream_only):
                return None
    for token in stream_only:
        # Every glued stream token must be rebuilt from layout tokens in order.
        if not _is_concatenation_of(token, layout_counts - stream_counts):
            return None
    return repaired


def _glues_columns(line: str, stream_line: str) -> bool:
    """Whether the stream runs the numbers of two separate columns together."""

    words = line.split()
    if sum(len(word) == 1 for word in words) * 2 > len(words):
        # 'T e l . :  0  3  0' is spaced letter by letter, not in columns.
        return False
    matches = list(_NUMERIC_TOKEN_RE.finditer(line))
    return any(
        len(gap := line[left.end() : right.start()]) > 2
        and not gap.strip()
        and left.group() + right.group() in stream_line
        for left, right in zip(matches, matches[1:])
    )


def _is_concatenation_of(token: str, parts: Counter[str]) -> bool:
    if not token:
        return True
    for part, count in parts.items():
        if count > 0 and token.startswith(part):
            remaining = parts.copy()
            remaining[part] -= 1
            if _is_concatenation_of(token[len(part) :], remaining):
                return True
    return False


def _weighted_confidence(values: list[tuple[float, int]]) -> float | None:
    total_weight = sum(weight for _, weight in values)
    if total_weight <= 0:
        return None
    return round(sum(value * weight for value, weight in values) / total_weight, 2)


def _empty_ocr_outcome(
    languages: str,
    *,
    engine: Literal["paddle", "tesseract"] = "tesseract",
    timed_out: bool,
) -> _OcrOutcome:
    quality = _assess_text_quality("")
    return _OcrOutcome(
        text="",
        confidence=None,
        low_confidence_word_ratio=None,
        languages=languages,
        engine=engine,
        word_count=0,
        blocks=(),
        text_quality=quality,
        timed_out=timed_out,
    )


def _replace_ocr_geometry(
    outcome: _OcrOutcome, rotation: int, deskew_angle: float
) -> _OcrOutcome:
    return _OcrOutcome(
        text=outcome.text,
        confidence=outcome.confidence,
        low_confidence_word_ratio=outcome.low_confidence_word_ratio,
        languages=outcome.languages,
        engine=outcome.engine,
        word_count=outcome.word_count,
        blocks=outcome.blocks,
        text_quality=outcome.text_quality,
        rotation=rotation,
        deskew_angle=deskew_angle,
        timed_out=outcome.timed_out,
    )


def _should_try_cyrillic_fallback(outcome: _OcrOutcome) -> bool:
    return (
        not outcome.text_quality.reliable
        or (
            outcome.confidence is not None
            and outcome.confidence < OCR_LOW_CONFIDENCE_THRESHOLD
        )
        or (outcome.low_confidence_word_ratio or 0.0) > 0.35
    )


def _should_retry_preprocessing(outcome: _OcrOutcome) -> bool:
    return bool(
        not outcome.text_quality.reliable
        or outcome.confidence is None
        or outcome.confidence < 78.0
        or (outcome.low_confidence_word_ratio or 0.0) > 0.20
    )


def _prefer_ocr(native_quality: _TextQuality, outcome: _OcrOutcome) -> bool:
    if not outcome.text.strip():
        return False
    if not native_quality.char_count:
        return True
    if outcome.text_quality.reliable and not native_quality.reliable:
        return True
    return outcome.combined_quality > native_quality.score + 0.08


def _assess_text_quality(text: str) -> _TextQuality:
    normalized = unicodedata.normalize("NFKC", text or "").strip()
    if not normalized:
        return _TextQuality(0.0, False, 0, 0, "native_text_empty")

    char_count = len(normalized)
    visible = [character for character in normalized if not character.isspace()]
    visible_count = max(1, len(visible))
    alnum_count = sum(character.isalnum() for character in visible)
    letter_count = sum(character.isalpha() for character in visible)
    digit_count = sum(character.isdigit() for character in visible)
    bad_controls = sum(
        unicodedata.category(character) == "Cc" and character not in "\n\r\t\f"
        for character in normalized
    )
    replacement_count = normalized.count("\ufffd") + normalized.count("\x00")
    words = _WORD_PATTERN.findall(normalized)
    word_count = len(words)
    very_long_words = sum(len(word) > 40 for word in words)
    line_lengths = [
        sum(not character.isspace() for character in line)
        for line in normalized.splitlines()
        if line.strip()
    ]
    fragmented_line_ratio = (
        sum(length <= 2 for length in line_lengths) / len(line_lengths)
        if line_lengths else 0.0
    )
    vertical_character_soup = len(line_lengths) >= 20 and fragmented_line_ratio >= 0.55

    alnum_ratio = alnum_count / visible_count
    letter_ratio = letter_count / visible_count
    corruption_ratio = (bad_controls + replacement_count) / visible_count
    long_word_ratio = very_long_words / max(1, word_count)
    # Clean numeric-heavy tabular pages (for example multi-date native lab
    # tables) naturally have a lower letter share because of dates, values,
    # and reference ranges. Accept them only when alphanumeric density is high,
    # real words are present, and no corrupt/control glyphs appear.
    numeric_table_readable = (
        digit_count > 0
        and word_count >= 6
        and letter_count >= 24
        and alnum_ratio >= 0.62
        and letter_ratio >= 0.18
        and corruption_ratio == 0.0
    )
    readable_character_ratio = (
        (alnum_ratio >= 0.48 and letter_ratio >= 0.38) or numeric_table_readable
    )

    length_score = min(1.0, char_count / 140.0)
    word_score = min(1.0, word_count / 16.0)
    alnum_score = min(1.0, alnum_ratio / 0.62)
    letter_score = min(1.0, letter_ratio / 0.55)
    cleanliness_score = max(
        0.0,
        1.0 - corruption_ratio * 20.0 - long_word_ratio - (0.8 if vertical_character_soup else 0.0),
    )
    score = round(
        0.22 * length_score
        + 0.22 * word_score
        + 0.21 * alnum_score
        + 0.15 * letter_score
        + 0.20 * cleanliness_score,
        4,
    )

    reliable = (
        char_count >= 18
        and letter_count >= 12
        and word_count >= 2
        and readable_character_ratio
        and corruption_ratio <= 0.01
        and long_word_ratio <= 0.20
        and not vertical_character_soup
        and score >= 0.57
    )
    if vertical_character_soup:
        reason = "native_text_has_fragmented_vertical_lines"
    elif corruption_ratio > 0.01:
        reason = "native_text_contains_corrupt_glyphs"
    elif not readable_character_ratio:
        reason = "native_text_has_low_readable_character_ratio"
    elif word_count < 2 or char_count < 18:
        reason = "native_text_too_sparse"
    elif long_word_ratio > 0.20:
        reason = "native_text_has_implausible_tokens"
    elif score < 0.57:
        reason = "native_text_failed_quality_score"
    else:
        reason = "native_text_passed_quality_checks"
    return _TextQuality(score, reliable, char_count, word_count, reason)


def _page_has_scan_like_image(page: object) -> bool:
    """Detect a likely page raster without decoding its pixels."""

    try:
        resources = page.get("/Resources")  # type: ignore[attr-defined]
        resources = resources.get_object() if hasattr(resources, "get_object") else resources
        xobjects = resources.get("/XObject") if resources else None
        xobjects = xobjects.get_object() if hasattr(xobjects, "get_object") else xobjects
        if not xobjects:
            return False
        for value in xobjects.values():
            obj = value.get_object() if hasattr(value, "get_object") else value
            if str(obj.get("/Subtype")) != "/Image":
                continue
            width = int(obj.get("/Width", 0))
            height = int(obj.get("/Height", 0))
            if width > 0 and height > 0 and width * height >= 1_000_000:
                return True
    except (AttributeError, TypeError, ValueError):
        return False
    return False


def _normalize_extracted_text(text: str) -> str:
    text = unicodedata.normalize("NFKC", text).replace("\x00", "")
    text = text.translate(_MISMAPPED_LIGATURES)
    lines = [line.rstrip() for line in text.replace("\r\n", "\n").replace("\r", "\n").split("\n")]
    return "\n".join(lines).strip()


def _visible_character_count(text: str) -> int:
    return sum(not character.isspace() for character in text)


def _has_useful_text(text: str) -> bool:
    """Compatibility shim; quality is no longer a character-count decision."""

    return _assess_text_quality(text).reliable


def _close_resource(resource: object | None) -> None:
    close = getattr(resource, "close", None)
    if callable(close):
        try:
            close()
        except Exception:
            pass


def _metadata_for_ocr(
    page_number: int, route_reason: str, native_text: str, outcome: _OcrOutcome
) -> PageExtractionMetadata:
    native_quality = _assess_text_quality(native_text)
    effective_reason = "ocr_timeout_no_text" if outcome.timed_out else route_reason
    return PageExtractionMetadata(
        page_number=page_number,
        source="ocr",
        route_reason=effective_reason,
        native_quality=native_quality.score,
        native_char_count=native_quality.char_count,
        ocr_confidence=outcome.confidence,
        low_confidence_word_ratio=outcome.low_confidence_word_ratio,
        ocr_languages=outcome.languages,
        ocr_engine=outcome.engine,
        orientation_rotation=outcome.rotation,
        deskew_angle=outcome.deskew_angle,
        word_count=outcome.word_count,
        blocks=outcome.blocks,
    )


def _native_fallback_metadata(
    page_number: int | None, text: str, route_reason: str
) -> PageExtractionMetadata:
    quality = _assess_text_quality(text)
    return PageExtractionMetadata(
        page_number=page_number,
        source="native_fallback",
        route_reason=route_reason,
        native_quality=quality.score,
        native_char_count=quality.char_count,
        word_count=quality.word_count,
    )


def _make_result(
    text: str,
    page_count: int,
    pages: tuple[PageExtractionMetadata, ...],
) -> ExtractionResult:
    return ExtractionResult(
        text=text,
        metadata=ExtractionMetadata(
            page_count=page_count,
            text_chars=len(text),
            used_ocr=any(page.source == "ocr" for page in pages),
            pages=pages,
        ),
    )
