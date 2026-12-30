from __future__ import annotations

from collections.abc import Iterable
from dataclasses import replace
from io import BytesIO
import logging
import math
import os
import threading
import time
import warnings
from typing import Any

# Prevent Tesseract's OpenMP pool from spawning one thread per host CPU core,
# which causes CPU thrashing and risks exhausting container pids_limit.
os.environ.setdefault("OMP_THREAD_LIMIT", "1")

MIN_USEFUL_TEXT_CHARS = 100
MAX_FILE_BYTES = int(os.environ.get("PARSER_MAX_FILE_BYTES", str(25 * 1024 * 1024)))
MAX_PDF_PAGES = int(os.environ.get("PARSER_MAX_PDF_PAGES", "80"))
MAX_PDF_STREAM_BYTES = int(
    os.environ.get("PARSER_MAX_PDF_STREAM_BYTES", str(32 * 1024 * 1024))
)
MAX_IMAGE_PIXELS = int(os.environ.get("PARSER_MAX_IMAGE_PIXELS", "50000000"))
_DEFAULT_MAX_IMAGE_PIXELS = MAX_IMAGE_PIXELS
MAX_EXTRACTED_TEXT_CHARS = int(os.environ.get("PARSER_MAX_EXTRACTED_TEXT_CHARS", "500000"))
PDF_RENDER_SCALE = float(os.environ.get("PARSER_PDF_RENDER_SCALE", "2.5"))
# A photo saved as a PDF can have a page several times larger than A4 (2105 pixels
# high at the normal scale); enlarging it further only uses up the page deadline.
MAX_RENDER_EDGE_PIXELS = 3000

# Keep OCR bounded. The document deadline prevents a pathological multi-page
# scan from multiplying the per-Tesseract timeout by MAX_PDF_PAGES.
OCR_PAGE_TIMEOUT_SECONDS = float(os.environ.get("PARSER_OCR_PAGE_TIMEOUT_SECONDS", "30"))
OCR_DOCUMENT_TIMEOUT_SECONDS = float(os.environ.get("PARSER_OCR_DOCUMENT_TIMEOUT_SECONDS", "180"))
OCR_OSD_TIMEOUT_SECONDS = float(os.environ.get("PARSER_OCR_OSD_TIMEOUT_SECONDS", "8"))
OCR_MIN_ORIENTATION_CONFIDENCE = float(
    os.environ.get("PARSER_OCR_MIN_ORIENTATION_CONFIDENCE", "5")
)
OCR_MIN_SCRIPT_CONFIDENCE = float(
    os.environ.get("PARSER_OCR_MIN_SCRIPT_CONFIDENCE", "10")
)
OCR_PRIMARY_LANGUAGES = os.environ.get("PARSER_OCR_PRIMARY_LANGUAGES", "deu+eng")
OCR_CYRILLIC_LANGUAGES = os.environ.get(
    "PARSER_OCR_CYRILLIC_LANGUAGES", "deu+eng+rus+ukr"
)
OCR_UKRAINIAN_LANGUAGES = os.environ.get(
    "PARSER_OCR_UKRAINIAN_LANGUAGES", "deu+eng+ukr"
)
OCR_RUSSIAN_LANGUAGES = os.environ.get(
    "PARSER_OCR_RUSSIAN_LANGUAGES", "deu+eng+rus"
)
# Backwards-compatible name for deployments which introspect this module.
OCR_LANGUAGES = OCR_CYRILLIC_LANGUAGES
OCR_LOW_CONFIDENCE_THRESHOLD = float(
    os.environ.get("PARSER_OCR_LOW_CONFIDENCE_THRESHOLD", "63")
)
OCR_MIN_IMAGE_DIMENSION = int(os.environ.get("PARSER_OCR_MIN_IMAGE_DIMENSION", "1000"))
SCAN_SPARSE_TEXT_CHARS = int(os.environ.get("PARSER_SCAN_SPARSE_TEXT_CHARS", "240"))
OCR_DESKEW_ENABLED = os.environ.get("PARSER_OCR_DESKEW", "true").lower() not in {
    "0",
    "false",
    "no",
}
# The reader of laboratory tables by the places of their words. Off until measured.
TABLE_READER_ENABLED = os.environ.get("PARSER_TABLE_READER", "off").lower() in {"on", "shadow"}
OCR_MULTIPASS_ENABLED = os.environ.get("PARSER_OCR_MULTIPASS", "true").lower() not in {
    "0",
    "false",
    "no",
}
_configured_ocr_engine = os.environ.get("PARSER_OCR_ENGINE", "paddle").strip().lower()
OCR_ENGINE = (
    _configured_ocr_engine
    if _configured_ocr_engine in {"paddle", "tesseract"}
    else "paddle"
)
PADDLE_DETECTION_MODEL = "PP-OCRv5_mobile_det"
PADDLE_RECOGNITION_MODEL = "latin_PP-OCRv5_mobile_rec"
PADDLE_DETECTION_SIDE_LENGTH = 1280
PADDLE_CPU_THREADS = int(os.environ.get("PARSER_PADDLE_CPU_THREADS", "4"))
PADDLE_FAILURE_THRESHOLD = int(
    os.environ.get("PARSER_PADDLE_FAILURE_THRESHOLD", "2")
)
PADDLE_COOLDOWN_SECONDS = float(
    os.environ.get("PARSER_PADDLE_COOLDOWN_SECONDS", "60")
)
PADDLE_ISOLATE_PROCESS = os.environ.get(
    "PARSER_PADDLE_ISOLATE_PROCESS", "true"
).lower() not in {"0", "false", "no"}

_PADDLE_OCR: Any | None = None
_PADDLE_OCR_INIT_FAILED = False
_PADDLE_OCR_LOCK = threading.Lock()
_PADDLE_INFERENCE_LOCK = threading.Lock()
_PADDLE_RUNTIME: Any | None = None
_PADDLE_RUNTIME_LOCK = threading.Lock()

LOGGER = logging.getLogger("gmed.clinical_document_parser.extraction")

# Allow Dockerfile's Paddle preload layer (which copies only app/extraction.py
# before copying the rest of app/) to import and run _get_paddle_ocr().
try:
    from .extraction_image import (
        _CYRILLIC_PATTERN,
        _OSD_ORIENTATION_CONF_PATTERN,
        _OSD_ROTATE_PATTERN,
        _OSD_SCRIPT_CONF_PATTERN,
        _OSD_SCRIPT_PATTERN,
        _RUSSIAN_DISTINCTIVE_PATTERN,
        _UKRAINIAN_DISTINCTIVE_PATTERN,
        _binarize_image,
        _detect_orientation,
        _estimate_skew_angle,
        _languages_include_cyrillic,
        _projection_score,
        _remove_table_rules,
        _rule_spans,
        _select_ocr_languages,
    )
    from .extraction_paddle import (
        _aligned_row_groups,
        _as_sequence,
        _horizontal_box_overlap_ratio,
        _looks_like_table,
        _normalize_ocr_confidence,
        _outcome_from_paddle_results,
        _paddle_bbox,
        _paddle_block_separator,
        _paddle_image_array,
        _paddle_result_payload,
        _rescale_ocr_blocks,
        _row_box_center,
        _row_group_band,
        _row_group_overlap_ratio,
        _row_major_order,
        _scale_paddle_outcome,
        _sort_paddle_rows,
        _without_vertical_margin_artifacts,
    )
    from .extraction_tesseract import (
        _data_confidence,
        _data_int,
        _join_ocr_words,
        _outcome_from_grid_data,
        _outcome_from_tesseract_data,
        _words_bbox,
    )
    from .page_words import PageWord, PageWords
    from .extraction_text import (
        ExtractionMetadata,
        ExtractionResult,
        OcrBlockMetadata,
        PageExtractionMetadata,
        _ExtractedTextLimitExceeded,
        _ImagePixelLimitExceeded,
        _MISMAPPED_LIGATURES,
        _NUMERIC_TOKEN_RE,
        _OcrOutcome,
        _PdfPageLimitExceeded,
        _TextQuality,
        _WORD_PATTERN,
        _assess_text_quality,
        _close_resource,
        _empty_ocr_outcome,
        _extract_native_page_text,
        _has_useful_text,
        _is_concatenation_of,
        _layout_text_with_stream_numbers,
        _make_result,
        _metadata_for_ocr,
        _native_fallback_metadata,
        _normalize_extracted_text,
        _numeric_token_counts,
        _page_has_scan_like_image,
        _prefer_ocr,
        _replace_ocr_geometry,
        _should_retry_preprocessing,
        _should_try_cyrillic_fallback,
        _visible_character_count,
        _weighted_confidence,
    )
except ModuleNotFoundError as _exc:
    if _exc.name not in {
        "app.extraction_image",
        "app.extraction_paddle",
        "app.extraction_tesseract",
        "app.extraction_text",
        "extraction_image",
        "extraction_paddle",
        "extraction_tesseract",
        "extraction_text",
        "app.page_words",
        "page_words",
    }:
        raise


def extract_text(data: bytes, mime_type: str | None, existing_text: str | None = None) -> str:
    """Return text using the historical string-only API."""

    return extract_document(data, mime_type, existing_text).text


def extract_document(
    data: bytes,
    mime_type: str | None,
    existing_text: str | None = None,
    *,
    prefer_ocr_for_scan_pdf: bool = False,
    prefer_source_file: bool = False,
) -> ExtractionResult:
    """Extract text plus routing and confidence metadata.

    Existing callers can continue using :func:`extract_text`. The richer API
    intentionally contains only aggregate OCR evidence and character offsets,
    not another copy of the medical text.

    ``existing_text`` is text another workflow already extracted from the same
    file. It has no page boundaries, column layout or OCR confidence. With
    ``prefer_source_file`` a PDF or image is therefore read from the file
    itself, and the existing text only stands in when that reading fails or
    finds no usable text.
    """

    if len(data) > MAX_FILE_BYTES:
        raise ValueError("Document exceeds the parser size limit")
    mime = (mime_type or "").lower()
    is_pdf = "pdf" in mime or data.startswith(b"%PDF")

    existing: tuple[str, _TextQuality] | None = None
    if existing_text:
        # Form-feed characters carry PDF page boundaries. ``str.strip()``
        # treats them as whitespace and used to collapse empty leading/trailing
        # pages (for example pages 1-2 before the first OCR text on page 3).
        candidate = existing_text.strip(" \t\r\n")
        quality = _assess_text_quality(candidate)
        if quality.reliable:
            existing = (candidate, quality)

    if existing is None:
        return _extract_from_file(data, mime, is_pdf, prefer_ocr_for_scan_pdf)
    if not (prefer_source_file and (is_pdf or mime.startswith("image/"))):
        return _existing_text_result(
            data, is_pdf, *existing, "existing_text_passed_quality_checks"
        )

    try:
        result = _extract_from_file(data, mime, is_pdf, prefer_ocr_for_scan_pdf)
    except _PdfPageLimitExceeded:
        raise
    except Exception as exc:
        # Only the exception type is logged: its message may quote the document.
        LOGGER.warning(
            "source file extraction failed (%s); using existing document text",
            type(exc).__name__,
        )
        return _existing_text_result(
            data, is_pdf, *existing, "source_extraction_failed_existing_text_used"
        )
    if not _assess_text_quality(result.text).reliable:
        return _existing_text_result(
            data, is_pdf, *existing, "source_text_unusable_existing_text_used"
        )
    return result


def _existing_text_result(
    data: bytes,
    is_pdf: bool,
    text: str,
    quality: _TextQuality,
    route_reason: str,
) -> ExtractionResult:
    page_count = _validate_pdf_page_count(data) if is_pdf else 1
    return _make_result(
        _checked_extracted_text(text),
        page_count,
        (
            PageExtractionMetadata(
                page_number=None if is_pdf and page_count != 1 else 1,
                source="existing",
                route_reason=route_reason,
                native_quality=quality.score,
                native_char_count=quality.char_count,
                word_count=quality.word_count,
            ),
        ),
    )


def _extract_from_file(
    data: bytes,
    mime: str,
    is_pdf: bool,
    prefer_ocr_for_scan_pdf: bool,
) -> ExtractionResult:
    if is_pdf:
        return _extract_pdf(data, prefer_ocr_for_scan_pdf=prefer_ocr_for_scan_pdf)
    if mime.startswith("image/"):
        outcome = _ocr_image(data, time.monotonic() + OCR_DOCUMENT_TIMEOUT_SECONDS)
        text = _checked_extracted_text(outcome.text)
        return _make_result(
            text, 1, (_metadata_for_ocr(1, "image_document", "", outcome),), _page_words(1, outcome)
        )
    try:
        text = _checked_extracted_text(data.decode("utf-8").strip())
    except UnicodeDecodeError as exc:
        raise ValueError("Unsupported document format") from exc
    quality = _assess_text_quality(text)
    return _make_result(
        text,
        1,
        (
            PageExtractionMetadata(
                page_number=1,
                source="text",
                route_reason="decoded_utf8_text",
                native_quality=quality.score,
                native_char_count=quality.char_count,
                word_count=quality.word_count,
            ),
        ),
    )


_PYPDF_LIMITS = (
    "maximum_declared_stream_length",
    "array_based_stream_maximum_output_length",
    "lzw_maximum_output_length",
    "run_length_maximum_output_length",
    "zlib_maximum_output_length",
    "brotli_maximum_output_length",
)


def _configure_pypdf_stream_limits() -> None:
    """Bound pypdf stream decompression to mitigate FlateDecode/LZW zip-bombs."""

    from pypdf import get_configuration, overwrite_configuration

    limit = max(1024 * 1024, MAX_PDF_STREAM_BYTES)
    current = get_configuration()
    # A renamed setting must fail loudly here, not leave the reader unbounded.
    lowered = {
        name: limit
        for name in _PYPDF_LIMITS
        if not 0 < getattr(current, name) <= limit
    }
    if lowered:
        overwrite_configuration(**lowered)


def _configure_pillow_limits() -> None:
    """Ensure Pillow rejects image decompression bombs before pixel allocation."""

    from PIL import Image

    ceiling = max(1, _DEFAULT_MAX_IMAGE_PIXELS)
    current = Image.MAX_IMAGE_PIXELS
    if current is None or (isinstance(current, int) and current > ceiling):
        Image.MAX_IMAGE_PIXELS = ceiling


def _extract_pdf(data: bytes, *, prefer_ocr_for_scan_pdf: bool = False) -> ExtractionResult:
    from pypdf import PdfReader

    _configure_pypdf_stream_limits()
    deadline = time.monotonic() + OCR_DOCUMENT_TIMEOUT_SECONDS
    native_pages: list[str] | None = None
    native_qualities: list[_TextQuality] | None = None
    scan_image_hints: list[bool] | None = None
    native_deadline_hit = False
    try:
        # pypdf is deliberately lenient here. Some scanner-produced PDFs emit
        # recoverable warnings or contain one malformed text layer even though
        # their raster page can still be rendered and OCRed locally.
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            reader = PdfReader(BytesIO(data), strict=False)
            page_count = len(reader.pages)
        _check_pdf_page_limit(page_count)
        native_pages = []
        native_qualities = []
        scan_image_hints = []
        native_chars = 0
        for page_number in range(page_count):
            if time.monotonic() >= deadline:
                native_deadline_hit = True
                remaining_pages = page_count - page_number
                empty_quality = _assess_text_quality("")
                native_pages.extend([""] * remaining_pages)
                native_qualities.extend([empty_quality] * remaining_pages)
                scan_image_hints.extend([False] * remaining_pages)
                break
            page = reader.pages[page_number]
            try:
                with warnings.catch_warnings():
                    warnings.simplefilter("ignore")
                    text = _extract_native_page_text(page)
            except Exception:
                text = ""
            native_chars += len(text)
            _check_extracted_text_limit(native_chars)
            native_pages.append(text)
            native_qualities.append(_assess_text_quality(text))
            scan_image_hints.append(_page_has_scan_like_image(page))
    except (_PdfPageLimitExceeded, _ExtractedTextLimitExceeded):
        raise
    except Exception:
        # If the PDF cross-reference or text layer is malformed, PDFium may
        # still be able to render the pages. No document bytes leave the host.
        native_pages = None
        native_qualities = None
        scan_image_hints = None

    if native_pages is not None and native_qualities is not None:
        _place_normwert_columns(data, native_pages, native_qualities, deadline)

    if not native_deadline_hit and native_pages is not None and native_qualities is not None:
        reliable = [
            quality.reliable
            and not (
                scan_hint
                and (prefer_ocr_for_scan_pdf or quality.char_count < SCAN_SPARSE_TEXT_CHARS)
            )
            for quality, scan_hint in zip(native_qualities, scan_image_hints or [], strict=True)
        ]
        if all(reliable):
            text = _join_pdf_pages(native_pages)
            pages = tuple(
                PageExtractionMetadata(
                    page_number=index + 1,
                    source="native",
                    route_reason="native_text_passed_quality_checks",
                    native_quality=quality.score,
                    native_char_count=quality.char_count,
                    word_count=quality.word_count,
                )
                for index, quality in enumerate(native_qualities)
            )
            return _make_result(text, len(native_pages), pages, _native_page_words(data, range(len(native_pages))))

    return _ocr_weak_pdf_pages(
        data,
        native_pages,
        native_qualities,
        scan_image_hints,
        prefer_ocr_for_scan_pdf=prefer_ocr_for_scan_pdf,
        deadline=deadline,
    )


def _native_page_words(data: bytes, numbers: Iterable[int]) -> tuple[PageWords, ...]:
    """The printed words of pages that carry their text."""

    if not TABLE_READER_ENABLED:
        return ()
    import pypdfium2 as pdfium

    from .normwert_layout import _words

    found: list[PageWords] = []
    try:
        pdf = pdfium.PdfDocument(data)
    except Exception:
        return ()
    try:
        for number in numbers:
            page = pdf[number]
            try:
                words = tuple(
                    PageWord(row["text"], left, top, left + width, top + height)
                    for row in _words(page) for left, top, width, height in (row["bbox"],)
                )
            finally:
                _close_resource(page)
            if words:
                found.append(PageWords(number + 1, words))
    except Exception:
        # Places are an addition; the text of the document stands without them.
        LOGGER.warning("Word places of a native page are unavailable", exc_info=False)
    finally:
        _close_resource(pdf)
    return tuple(found)


def _place_normwert_columns(
    data: bytes, pages: list[str], qualities: list[_TextQuality], deadline: float
) -> None:
    """Rewrite laboratory histories with the columns they have on the page."""

    from .normwert_layout import normwert_page_text

    numbers = [
        index for index, text in enumerate(pages)
        if qualities[index].reliable
        and all(word in "".join(text.split()) for word in ("Testbezeichnung", "Normwert"))
    ]
    if not numbers:
        return
    import pypdfium2 as pdfium

    pdf = None
    try:
        pdf = pdfium.PdfDocument(data)
        for index in numbers:
            if time.monotonic() >= deadline:
                return
            page = pdf[index]
            try:
                placed = normwert_page_text(page)
            finally:
                _close_resource(page)
            if placed is not None:
                pages[index] = placed
                qualities[index] = _assess_text_quality(placed)
    except Exception:
        # The text as it was read stays; its dates are then left to a person.
        LOGGER.warning("Laboratory columns could not be placed", exc_info=False)
    finally:
        _close_resource(pdf)


def _validate_pdf_page_count(data: bytes) -> int:
    from pypdf import PdfReader

    _configure_pypdf_stream_limits()
    try:
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            reader = PdfReader(BytesIO(data), strict=False)
            page_count = len(reader.pages)
        _check_pdf_page_limit(page_count)
        return page_count
    except _PdfPageLimitExceeded:
        raise
    except Exception:
        pass

    import pypdfium2 as pdfium

    pdf = None
    try:
        pdf = pdfium.PdfDocument(data)
        page_count = len(pdf)
        _check_pdf_page_limit(page_count)
        return page_count
    except _PdfPageLimitExceeded:
        raise
    except Exception as exc:
        raise ValueError("Unable to validate PDF page count") from exc
    finally:
        _close_resource(pdf)


def _ocr_weak_pdf_pages(
    data: bytes,
    native_pages: list[str] | None,
    native_qualities: list[_TextQuality] | None,
    scan_image_hints: list[bool] | None,
    *,
    prefer_ocr_for_scan_pdf: bool = False,
    deadline: float | None = None,
) -> ExtractionResult:
    import pypdfium2 as pdfium

    try:
        pdf = pdfium.PdfDocument(data)
        page_count = len(pdf)
    except Exception:
        # Preserve whatever pypdf could recover instead of failing the entire
        # mixed document because one weak page could not be rendered.
        recovered = native_pages or []
        text = _join_pdf_pages(recovered)
        pages = tuple(
            _native_fallback_metadata(index + 1, page_text, "pdf_render_failed")
            for index, page_text in enumerate(recovered)
        )
        if not pages:
            pages = (_native_fallback_metadata(None, "", "pdf_render_failed"),)
        return _make_result(text, len(recovered), pages)

    extracted_pages: list[str] = []
    page_words: list[PageWords] = []
    page_metadata: list[PageExtractionMetadata] = []
    extracted_chars = 0
    if deadline is None:
        deadline = time.monotonic() + OCR_DOCUMENT_TIMEOUT_SECONDS
    try:
        _check_pdf_page_limit(page_count)
        for page_number in range(page_count):
            native_text = (
                native_pages[page_number]
                if native_pages and page_number < len(native_pages)
                else ""
            )
            native_quality = (
                native_qualities[page_number]
                if native_qualities and page_number < len(native_qualities)
                else _assess_text_quality(native_text)
            )
            scan_hint = bool(
                scan_image_hints
                and page_number < len(scan_image_hints)
                and scan_image_hints[page_number]
            )
            if native_quality.reliable and not (
                scan_hint
                and (prefer_ocr_for_scan_pdf or native_quality.char_count < SCAN_SPARSE_TEXT_CHARS)
            ):
                extracted_chars += len(native_text)
                _check_extracted_text_limit(extracted_chars)
                extracted_pages.append(native_text)
                page_words.extend(_native_page_words(data, [page_number]))
                page_metadata.append(
                    PageExtractionMetadata(
                        page_number=page_number + 1,
                        source="native",
                        route_reason="native_text_passed_quality_checks",
                        native_quality=native_quality.score,
                        native_char_count=native_quality.char_count,
                        word_count=native_quality.word_count,
                    )
                )
                continue

            outcome: _OcrOutcome | None = None
            page = None
            bitmap = None
            image = None
            route_reason = (
                "scan_like_page_prefer_visual_ocr"
                if scan_hint and prefer_ocr_for_scan_pdf
                else "scan_like_page_with_sparse_text_layer"
                if scan_hint and native_quality.char_count < SCAN_SPARSE_TEXT_CHARS
                else native_quality.reason
            )
            try:
                if time.monotonic() >= deadline:
                    route_reason = "document_ocr_deadline_exhausted"
                else:
                    page = pdf[page_number]
                    _check_rendered_page_size(page)
                    bitmap = page.render(scale=_render_scale(page))
                    image = bitmap.to_pil()
                    _check_image_size(image.width, image.height)
                    outcome = _ocr_pil_image(image, deadline, native_text)
            except _ImagePixelLimitExceeded:
                raise
            except Exception:
                # A short native fragment is still more useful than dropping
                # the page when only its OCR path is malformed.
                outcome = None
                route_reason = "ocr_failed_native_fragment_preserved"
            finally:
                _close_resource(image)
                _close_resource(bitmap)
                _close_resource(page)

            prefer_visual_result = bool(
                prefer_ocr_for_scan_pdf
                and scan_hint
                and outcome is not None
                and outcome.text_quality.reliable
            )
            if outcome is not None and (prefer_visual_result or _prefer_ocr(native_quality, outcome)):
                page_text = outcome.text
                page_words.extend(_page_words(page_number + 1, outcome))
                page_metadata.append(
                    _metadata_for_ocr(page_number + 1, route_reason, native_text, outcome)
                )
            else:
                page_text = native_text
                if route_reason == "document_ocr_deadline_exhausted":
                    fallback_reason = route_reason
                elif outcome is not None and outcome.timed_out:
                    fallback_reason = "ocr_timeout_native_fragment_preserved"
                elif route_reason == "ocr_failed_native_fragment_preserved":
                    fallback_reason = route_reason
                else:
                    fallback_reason = "ocr_not_better_native_fragment_preserved"
                page_metadata.append(
                    PageExtractionMetadata(
                        page_number=page_number + 1,
                        source="native_fallback",
                        route_reason=fallback_reason,
                        native_quality=native_quality.score,
                        native_char_count=native_quality.char_count,
                        ocr_confidence=outcome.confidence if outcome else None,
                        low_confidence_word_ratio=(
                            outcome.low_confidence_word_ratio if outcome else None
                        ),
                        ocr_languages=outcome.languages if outcome else None,
                        ocr_engine=outcome.engine if outcome else None,
                        orientation_rotation=outcome.rotation if outcome else 0,
                        deskew_angle=outcome.deskew_angle if outcome else 0.0,
                        word_count=native_quality.word_count,
                    )
                )
            extracted_chars += len(page_text)
            _check_extracted_text_limit(extracted_chars)
            extracted_pages.append(page_text)
    finally:
        _close_resource(pdf)

    # A malformed parser may disagree with PDFium about the page count. Keep
    # any additional native pages that were still recovered by pypdf.
    if native_pages and len(native_pages) > page_count:
        for index, page_text in enumerate(native_pages[page_count:], start=page_count + 1):
            extracted_chars += len(page_text)
            _check_extracted_text_limit(extracted_chars)
            extracted_pages.append(page_text)
            page_metadata.append(
                _native_fallback_metadata(index, page_text, "pdf_page_count_disagreement")
            )
    text = _join_pdf_pages(extracted_pages)
    return _make_result(text, max(page_count, len(extracted_pages)), tuple(page_metadata), tuple(page_words))


def _page_words(page_number: int, outcome: _OcrOutcome) -> tuple[PageWords, ...]:
    if not TABLE_READER_ENABLED or not outcome.words:
        return ()
    return (PageWords(page_number, outcome.words, outcome.second_words),)


def _ocr_image(data: bytes, deadline: float) -> _OcrOutcome:
    from PIL import Image

    _configure_pillow_limits()
    try:
        image = Image.open(BytesIO(data))
    except Image.DecompressionBombError as exc:
        raise _ImagePixelLimitExceeded("Image exceeds the parser pixel limit") from exc
    try:
        _check_image_size(image.width, image.height)
        return _ocr_pil_image(image, deadline, "")
    except Image.DecompressionBombError as exc:
        raise _ImagePixelLimitExceeded("Image exceeds the parser pixel limit") from exc
    finally:
        image.close()


def _ocr_pil_image(image: object, deadline: float, text_hint: str) -> _OcrOutcome:
    prepared = None
    oriented = None
    deskewed = None
    thresholded = None
    table_cleaned = None
    table_layout_selected = False
    try:
        page_deadline = min(deadline, time.monotonic() + OCR_PAGE_TIMEOUT_SECONDS)
        try:
            prepared = _prepare_image(image)
        except Exception:
            # Test doubles and unusual Pillow modes can still be processed by
            # Tesseract directly; preprocessing is an accuracy enhancement.
            prepared = image

        rotation, script, script_confidence = _detect_orientation(prepared, page_deadline)
        oriented = prepared
        if rotation:
            try:
                candidate = prepared.rotate(  # type: ignore[attr-defined]
                    -rotation, expand=True, fillcolor=255
                )
                _check_image_size(candidate.width, candidate.height)
                oriented = candidate
            except Exception:
                oriented = prepared
                rotation = 0

        deskew_angle = 0.0
        deskewed = oriented
        if OCR_DESKEW_ENABLED:
            try:
                deskew_angle = _estimate_skew_angle(oriented)
                if deskew_angle:
                    candidate = oriented.rotate(  # type: ignore[attr-defined]
                        deskew_angle, expand=True, fillcolor=255
                    )
                    _check_image_size(candidate.width, candidate.height)
                    deskewed = candidate
            except Exception:
                deskewed = oriented
                deskew_angle = 0.0

        primary_languages = _select_ocr_languages(
            text_hint,
            script,
            script_confidence,
        )
        # Sparse ruled histories need physical cell positions. A generic OCR
        # reading order discards empty columns and shifts values to other dates.
        from .lab_grid import ruled_history_columns

        grid_columns = ruled_history_columns(deskewed)
        if grid_columns and time.monotonic() < page_deadline:
            grid_outcome = _ocr_ruled_history(deskewed, grid_columns, primary_languages, page_deadline)
            if grid_outcome.text or grid_outcome.timed_out:
                return _replace_ocr_geometry(grid_outcome, rotation, deskew_angle)
        primary = _run_ocr_engine(deskewed, primary_languages, page_deadline)
        primary = _replace_ocr_geometry(primary, rotation, deskew_angle)

        if TABLE_READER_ENABLED and rotation and _should_retry_preprocessing(primary) and time.monotonic() < page_deadline:
            # The page was turned on a guess and reads badly: it may have been upright.
            upright = _run_ocr_engine(prepared, primary_languages, page_deadline)
            if upright.combined_quality > primary.combined_quality:
                return _replace_ocr_geometry(upright, 0, 0.0)

        if (
            OCR_MULTIPASS_ENABLED
            and primary.engine == "tesseract"
            and time.monotonic() < page_deadline
        ):
            try:
                table_cleaned, removed_rule_count = _remove_table_rules(deskewed)
                if removed_rule_count >= 4:
                    table_outcome = _run_tesseract(
                        table_cleaned,
                        primary_languages,
                        page_deadline,
                    )
                    table_outcome = _replace_ocr_geometry(
                        table_outcome, rotation, deskew_angle
                    )
                    primary_table_score = (
                        primary.word_count + primary.text.count("\t") * 2
                    )
                    alternate_table_score = (
                        table_outcome.word_count + table_outcome.text.count("\t") * 2
                    )
                    if (
                        alternate_table_score > primary_table_score * 1.15
                        and table_outcome.combined_quality
                        >= primary.combined_quality - 0.12
                    ):
                        primary = table_outcome
                        table_layout_selected = True
            except Exception:
                LOGGER.warning("Ruled-table OCR preprocessing failed", exc_info=False)

        if (
            OCR_MULTIPASS_ENABLED
            and not table_layout_selected
            and _should_retry_preprocessing(primary)
            and time.monotonic() < page_deadline
        ):
            try:
                thresholded = _binarize_image(deskewed)
                alternate = _run_ocr_engine(
                    thresholded, primary_languages, page_deadline
                )
                alternate = _replace_ocr_geometry(alternate, rotation, deskew_angle)
                if alternate.combined_quality > primary.combined_quality + 0.01:
                    primary = alternate
            except Exception:
                LOGGER.warning("Alternate OCR preprocessing failed", exc_info=False)

        if (
            not _languages_include_cyrillic(primary_languages)
            and _should_try_cyrillic_fallback(primary)
            and time.monotonic() < page_deadline
        ):
            fallback = _run_ocr_engine(
                deskewed, OCR_CYRILLIC_LANGUAGES, page_deadline
            )
            fallback = _replace_ocr_geometry(fallback, rotation, deskew_angle)
            if fallback.combined_quality > primary.combined_quality + 0.02:
                return fallback
        return primary
    finally:
        closed_resources: set[int] = set()
        for resource in (table_cleaned, thresholded, deskewed, oriented, prepared):
            if resource is None or resource is image or id(resource) in closed_resources:
                continue
            closed_resources.add(id(resource))
            _close_resource(resource)


def _even_background(image: Any) -> Any:
    """Shaded rows and grey paper become white: the engines pass over print on a tint."""

    from PIL import Image, ImageChops, ImageFilter

    step = max(4, round(min(image.size) / 200))
    small = image.resize((max(1, image.width // step), max(1, image.height // step)), Image.Resampling.BOX)
    # The lightest tone around a place is its paper; letters are thinner than that.
    tones = small.filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.MinFilter(3))
    counts = tones.histogram()
    usual = max(range(256), key=lambda tone: counts[tone])
    # Only bands of another tone need it; an evenly lit page is left as it is.
    if sum(counts[120 : max(120, usual - 8)]) < 0.04 * tones.width * tones.height:
        small.close()
        tones.close()
        return image.copy()
    paper = tones.resize(image.size, Image.Resampling.BILINEAR)
    darker = ImageChops.subtract(paper, image)
    even = ImageChops.invert(darker)
    for used in (small, tones, paper, darker):
        used.close()
    return even


def _prepare_image(image: object) -> object:
    from PIL import Image, ImageOps

    transposed = ImageOps.exif_transpose(image)  # type: ignore[arg-type]
    try:
        prepared = ImageOps.grayscale(transposed)
    finally:
        if transposed is not image:
            transposed.close()
    if TABLE_READER_ENABLED:
        even = _even_background(prepared)
        prepared.close()
        prepared = even
    try:
        contrasted = ImageOps.autocontrast(prepared, cutoff=1)
    finally:
        prepared.close()
    prepared = contrasted

    width, height = prepared.size
    short_edge = min(width, height)
    if 0 < short_edge < OCR_MIN_IMAGE_DIMENSION:
        scale = min(2.0, OCR_MIN_IMAGE_DIMENSION / short_edge)
        target = (max(1, round(width * scale)), max(1, round(height * scale)))
        if target[0] * target[1] <= MAX_IMAGE_PIXELS:
            resized = prepared.resize(target, Image.Resampling.LANCZOS)
            prepared.close()
            prepared = resized
    _check_image_size(prepared.width, prepared.height)
    return prepared


def _run_ocr_engine(image: object, languages: str, deadline: float) -> _OcrOutcome:
    # The configured Paddle recognition model is Latin-only. Cyrillic pages
    # retain the existing local Tesseract language route.
    if OCR_ENGINE == "paddle" and (TABLE_READER_ENABLED or not _languages_include_cyrillic(languages)):
        try:
            paddle_outcome = _run_paddle(image, deadline)
            if paddle_outcome.text.strip():
                return _with_second_reading(image, paddle_outcome, languages, deadline)
        except Exception as exc:
            # Model import, initialization, download, and inference failures
            # are page-local. Tesseract remains the deterministic fallback.
            LOGGER.warning("Paddle OCR failed; using Tesseract (%s)", type(exc).__name__)
    return _run_tesseract(image, languages, deadline)


def _with_second_reading(
    image: object, outcome: _OcrOutcome, languages: str, deadline: float
) -> _OcrOutcome:
    """A laboratory page is read by a second engine too, which confirms every number.

    Print the first engine sees but cannot spell is mostly Cyrillic, and the second
    engine reads that as well.
    """

    if not TABLE_READER_ENABLED:
        return outcome
    from .table_reader import may_hold_table

    unknown = sum(not word.text for word in outcome.words) > 0.08 * len(outcome.words)
    if not (unknown or may_hold_table(outcome.words)):
        return outcome
    if unknown or _CYRILLIC_PATTERN.search(outcome.text):
        # The first language leads: «АЛТ» is read as «ANT» where German does.
        languages = "+".join(sorted(OCR_RUSSIAN_LANGUAGES.split("+"), key=lambda language: language != "rus"))
    second = _run_tesseract(image, languages, deadline)
    from .table_reader import unseen_numbers

    try:
        numbers = _reread_cells(image, unseen_numbers(outcome.words, second.words), deadline)
    except (RuntimeError, ValueError, TypeError, KeyError):
        # The page is read; only the confirmation of some numbers is missing.
        numbers = ()
    return replace(outcome, second_words=(*second.words, *numbers))


def _reread_cells(
    image: Any, places: list[tuple[float, float, float, float]], deadline: float
) -> tuple[PageWord, ...]:
    """Reads single cells cut from the scan, one below the other on a sheet of their own."""

    remaining = deadline - time.monotonic()
    if not places or remaining <= 0.5:
        return ()
    import pytesseract
    from PIL import Image

    tall, gap = 48, 26
    places = places[:300]
    cells = []
    for left, top, right, bottom in places:
        with image.crop((max(0, round(left)), max(0, round(top)), min(image.width, round(right)), min(image.height, round(bottom)))) as cell:
            if cell.width < 3 or cell.height < 3:
                cells.append(None)
                continue
            cells.append(cell.convert("L").resize((min(600, max(8, round(cell.width * tall / cell.height))), tall), Image.Resampling.LANCZOS))
    sheet = Image.new("L", (700, (tall + gap) * len(cells) + gap), 255)
    try:
        for index, cell in enumerate(cells):
            if cell is not None:
                sheet.paste(cell, (40, gap + index * (tall + gap)))
                cell.close()
        data = pytesseract.image_to_data(
            sheet, lang="eng", config="--oem 1 --psm 6 -c tessedit_char_whitelist=0123456789.,<>",
            output_type=pytesseract.Output.DICT, timeout=min(OCR_PAGE_TIMEOUT_SECONDS, remaining),
        )
    finally:
        sheet.close()
    found: dict[int, list[str]] = {}
    for index, raw in enumerate(data["text"]):
        text = str(raw or "").strip()
        if text:
            row = int((data["top"][index] + data["height"][index] / 2 - gap / 2) // (tall + gap))
            found.setdefault(row, []).append(text)
    return tuple(
        PageWord("".join(found[index]).strip(".,"), left, top, right, bottom)
        for index, (left, top, right, bottom) in enumerate(places) if index in found
    )


def _get_paddle_ocr() -> object:
    global _PADDLE_OCR, _PADDLE_OCR_INIT_FAILED

    if _PADDLE_OCR is not None:
        return _PADDLE_OCR
    if _PADDLE_OCR_INIT_FAILED:
        raise RuntimeError("PaddleOCR initialization previously failed")
    with _PADDLE_OCR_LOCK:
        if _PADDLE_OCR is not None:
            return _PADDLE_OCR
        if _PADDLE_OCR_INIT_FAILED:
            raise RuntimeError("PaddleOCR initialization previously failed")
        try:
            from paddleocr import PaddleOCR

            _PADDLE_OCR = PaddleOCR(
                text_detection_model_name=PADDLE_DETECTION_MODEL,
                text_recognition_model_name=PADDLE_RECOGNITION_MODEL,
                use_doc_orientation_classify=True,
                use_doc_unwarping=True,
                # The line classifier turns runs of table rows upside down
                # ('31.8 (-)' read as "(-) 8'ε"). Page rotation is handled by
                # the document classifier and Tesseract OSD before this.
                use_textline_orientation=False,
                text_det_limit_side_len=PADDLE_DETECTION_SIDE_LENGTH,
                text_det_limit_type="max",
                device="cpu",
                enable_mkldnn=False,
                cpu_threads=max(1, PADDLE_CPU_THREADS),
            )
        except Exception:
            _PADDLE_OCR_INIT_FAILED = True
            raise
        return _PADDLE_OCR


def _get_paddle_runtime() -> object:
    global _PADDLE_RUNTIME

    if _PADDLE_RUNTIME is not None:
        return _PADDLE_RUNTIME
    with _PADDLE_RUNTIME_LOCK:
        if _PADDLE_RUNTIME is None:
            from .paddle_runtime import PaddleProcessRuntime, PaddleRuntimeOptions

            _PADDLE_RUNTIME = PaddleProcessRuntime(
                PaddleRuntimeOptions(
                    detection_model=PADDLE_DETECTION_MODEL,
                    recognition_model=PADDLE_RECOGNITION_MODEL,
                    detection_side_length=PADDLE_DETECTION_SIDE_LENGTH,
                    cpu_threads=PADDLE_CPU_THREADS,
                    tables=TABLE_READER_ENABLED,
                ),
                failure_threshold=PADDLE_FAILURE_THRESHOLD,
                cooldown_seconds=PADDLE_COOLDOWN_SECONDS,
            )
        return _PADDLE_RUNTIME


def close_paddle_runtime() -> None:
    """Terminate and release the isolated PaddleOCR worker process, if running."""

    global _PADDLE_RUNTIME
    with _PADDLE_RUNTIME_LOCK:
        runtime = _PADDLE_RUNTIME
        _PADDLE_RUNTIME = None
    if runtime is not None:
        close = getattr(runtime, "close", None)
        if callable(close):
            try:
                close()
            except Exception:
                pass


def _run_paddle(image: object, deadline: float) -> _OcrOutcome:
    remaining = min(OCR_PAGE_TIMEOUT_SECONDS, deadline - time.monotonic())
    if remaining <= 0:
        return _empty_ocr_outcome("latin", engine="paddle", timed_out=True)
    acquired = _PADDLE_INFERENCE_LOCK.acquire(timeout=remaining)
    if not acquired:
        return _empty_ocr_outcome("latin", engine="paddle", timed_out=True)

    try:
        paddle_input = _paddle_image_array(image)
        call_deadline = min(deadline, time.monotonic() + OCR_PAGE_TIMEOUT_SECONDS)
        if PADDLE_ISOLATE_PROCESS:
            runtime = _get_paddle_runtime()
            results = runtime.predict(  # type: ignore[attr-defined]
                paddle_input, max(0.0, call_deadline - time.monotonic())
            )
        else:
            pipeline = _get_paddle_ocr()
            results = pipeline.predict(  # type: ignore[attr-defined]
                paddle_input,
                text_det_limit_side_len=PADDLE_DETECTION_SIDE_LENGTH,
                text_det_limit_type="max",
            )
        outcome = _outcome_from_paddle_results(results)
        if time.monotonic() > call_deadline:
            return _empty_ocr_outcome("latin", engine="paddle", timed_out=True)
        return _scale_paddle_outcome(outcome, image, paddle_input)
    except TimeoutError:
        LOGGER.warning("Paddle OCR exceeded its page deadline")
        return _empty_ocr_outcome("latin", engine="paddle", timed_out=True)
    finally:
        _PADDLE_INFERENCE_LOCK.release()


def _run_tesseract(
    image: object,
    languages: str,
    deadline: float,
    *,
    page_segmentation_mode: int = 3,
    grid_columns: list[int] | None = None,
) -> _OcrOutcome:
    import pytesseract

    remaining = deadline - time.monotonic()
    if remaining <= 0:
        return _empty_ocr_outcome(languages, timed_out=True)
    timeout = min(OCR_PAGE_TIMEOUT_SECONDS, remaining)
    image_to_data = getattr(pytesseract, "image_to_data", None)
    output = getattr(getattr(pytesseract, "Output", None), "DICT", None)
    if callable(image_to_data) and output is not None:
        try:
            data = image_to_data(
                image,
                lang=languages,
                config=(
                    f"--oem 1 --psm {page_segmentation_mode} "
                    "-c preserve_interword_spaces=1"
                ),
                output_type=output,
                timeout=timeout,
            )
            if grid_columns:
                if OCR_MULTIPASS_ENABLED:
                    from .lab_grid import refine_unit_cells
                    refine_unit_cells(image, data, grid_columns, languages, deadline)
                return _outcome_from_grid_data(data, languages, grid_columns)
            return _outcome_from_tesseract_data(data, languages)
        except RuntimeError as exc:
            return _empty_ocr_outcome(languages, timed_out="timeout" in str(exc).casefold())
        except (TypeError, ValueError, KeyError):
            # Fall through for old pytesseract releases and constrained test
            # doubles. Production uses image_to_data for real confidence.
            pass

    image_to_string = getattr(pytesseract, "image_to_string")
    try:
        text = image_to_string(image, lang=languages, timeout=timeout).strip()
    except TypeError:
        # Never retry without a timeout. An older or incompatible pytesseract
        # cannot provide the hard page-deadline guarantee required here.
        return _empty_ocr_outcome(languages, timed_out=True)
    except RuntimeError as exc:
        return _empty_ocr_outcome(languages, timed_out="timeout" in str(exc).casefold())
    quality = _assess_text_quality(text)
    return _OcrOutcome(
        text=text,
        confidence=None,
        low_confidence_word_ratio=None,
        languages=languages,
        engine="tesseract",
        word_count=quality.word_count,
        blocks=(),
        text_quality=quality,
    )


def _ocr_ruled_history(
    image: object, columns: list[int], languages: str, deadline: float
) -> _OcrOutcome:
    from PIL import Image, ImageDraw

    scaled = image
    cleaned = None
    scale = max(1.0, min(2.0, 3300 / image.width))
    try:
        if scale > 1:
            size = (round(image.width * scale), round(image.height * scale))
            _check_image_size(*size)
            scaled = image.resize(size, Image.Resampling.LANCZOS)
        cleaned, _ = _remove_table_rules(scaled)
        # Remove the antialiased edges of the proven vertical rules as well.
        # Work only along long strokes, leaving the free-text legend intact.
        draw = ImageDraw.Draw(cleaned)
        pixels = scaled.load()
        for column in columns:
            x = round(column * scale)
            spans = _rule_spans(
                [pixels[x, y] < 180 for y in range(scaled.height)],
                max(8, round(scaled.height * 0.0083)), 1,
            )
            for start, end in spans:
                draw.line((x, start, x, end), fill=255, width=max(3, round(scale * 3)))
        outcome = _run_tesseract(
            cleaned, languages, deadline, page_segmentation_mode=6,
            grid_columns=[round(column * scale) for column in columns],
        )
        # Return block coordinates in the same post-deskew space as other OCR.
        return _rescale_ocr_blocks(outcome, 1 / scale, 1 / scale)
    finally:
        _close_resource(cleaned)
        if scaled is not image:
            _close_resource(scaled)


def _join_pdf_pages(pages: list[str]) -> str:
    # Trim content inside each page, but never trim the joined envelope:
    # form-feed is structural provenance, including for empty first/last pages.
    return _checked_extracted_text(
        "\n\f\n".join(page.strip(" \t\r\n") for page in pages)
    )


def _checked_extracted_text(text: str) -> str:
    _check_extracted_text_limit(len(text))
    return text


def _check_extracted_text_limit(char_count: int) -> None:
    if char_count > MAX_EXTRACTED_TEXT_CHARS:
        raise _ExtractedTextLimitExceeded("Extracted text exceeds the parser character limit")


def _check_pdf_page_limit(page_count: int) -> None:
    if page_count > MAX_PDF_PAGES:
        raise _PdfPageLimitExceeded("PDF exceeds the parser page limit")


def _render_scale(page: object) -> float:
    try:
        longest = max(float(side) for side in page.get_size())  # type: ignore[attr-defined]
    except (AttributeError, TypeError, ValueError):
        return PDF_RENDER_SCALE
    # Never below the page's own size: that could blur small print.
    return min(PDF_RENDER_SCALE, max(1.0, MAX_RENDER_EDGE_PIXELS / max(1.0, longest)))


def _check_rendered_page_size(page: object) -> None:
    try:
        width, height = page.get_size()  # type: ignore[attr-defined]
    except (AttributeError, TypeError, ValueError):
        return
    scale = _render_scale(page)
    render_width = math.ceil(float(width) * scale)
    render_height = math.ceil(float(height) * scale)
    _check_image_size(render_width, render_height)


def _check_image_size(width: int, height: int) -> None:
    if width <= 0 or height <= 0 or width * height > MAX_IMAGE_PIXELS:
        raise _ImagePixelLimitExceeded("Image exceeds the parser pixel limit")
