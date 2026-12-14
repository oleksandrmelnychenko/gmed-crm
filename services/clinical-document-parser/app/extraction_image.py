from __future__ import annotations

import os
import re
import time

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

_CYRILLIC_PATTERN = re.compile(r"[\u0400-\u052f]")
_UKRAINIAN_DISTINCTIVE_PATTERN = re.compile(r"[іїєґІЇЄҐ]")
_RUSSIAN_DISTINCTIVE_PATTERN = re.compile(r"[ыэёъЫЭЁЪ]")
_OSD_ROTATE_PATTERN = re.compile(r"^Rotate:\s*(\d+)", re.MULTILINE)
_OSD_ORIENTATION_CONF_PATTERN = re.compile(
    r"^Orientation confidence:\s*([\d.]+)", re.MULTILINE
)
_OSD_SCRIPT_PATTERN = re.compile(r"^Script:\s*([^\r\n]+)", re.MULTILINE)
_OSD_SCRIPT_CONF_PATTERN = re.compile(
    r"^Script confidence:\s*([\d.]+)", re.MULTILINE
)


def _binarize_image(image: object) -> object:
    from PIL import ImageOps

    grayscale = ImageOps.grayscale(image)  # type: ignore[arg-type]
    try:
        histogram = grayscale.histogram()
        total = sum(histogram)
        weighted_sum = sum(index * count for index, count in enumerate(histogram))
        background_weight = 0
        background_sum = 0.0
        best_variance = -1.0
        threshold = 180
        for value, count in enumerate(histogram):
            background_weight += count
            if background_weight == 0:
                continue
            foreground_weight = total - background_weight
            if foreground_weight == 0:
                break
            background_sum += value * count
            background_mean = background_sum / background_weight
            foreground_mean = (weighted_sum - background_sum) / foreground_weight
            variance = background_weight * foreground_weight * (
                background_mean - foreground_mean
            ) ** 2
            if variance > best_variance:
                best_variance = variance
                threshold = value
        return grayscale.point(lambda pixel: 255 if pixel > threshold else 0)
    finally:
        grayscale.close()


def _remove_table_rules(image: object) -> tuple[object, int]:
    """Remove long table borders while preserving text and short glyph strokes.

    Scanned laboratory forms often contain continuous horizontal and vertical
    rules. Tesseract otherwise treats the bordered cells as separate graphics
    and can omit the value column entirely. The thresholds deliberately target
    only lines spanning a substantial part of the page.
    """

    from PIL import ImageDraw, ImageOps

    grayscale = ImageOps.grayscale(image)  # type: ignore[arg-type]
    cleaned = grayscale.copy()
    try:
        width, height = grayscale.size
        pixels = grayscale.load()
        if width < 1 or height < 1 or pixels is None:
            return cleaned, 0

        dark_threshold = 180
        horizontal_min = max(1, round(width * 0.35))
        vertical_min = max(1, round(height * 0.35))
        horizontal_candidates = [
            y
            for y in range(height)
            if sum(1 for x in range(width) if pixels[x, y] < dark_threshold)
            >= horizontal_min
        ]
        vertical_candidates = [
            x
            for x in range(width)
            if sum(1 for y in range(height) if pixels[x, y] < dark_threshold)
            >= vertical_min
        ]

        draw = ImageDraw.Draw(cleaned)
        removed = 0
        for y in horizontal_candidates:
            # A dense line of small text (especially a laboratory legend) can
            # contain as much ink as a rule. Require an actual continuous or
            # narrowly dashed span, rather than deleting the whole baseline.
            for start, end in _rule_spans(
                [pixels[x, y] < dark_threshold for x in range(width)],
                horizontal_min, max(2, round(width * 0.0015)),
            ):
                draw.line((start, y, end, y), fill=255, width=1)
                removed += 1
        for x in vertical_candidates:
            spans = _rule_spans(
                [pixels[x, y] < dark_threshold for y in range(height)],
                max(8, round(height * 0.0083)), 0,
            )
            if sum(end - start + 1 for start, end in spans) >= height * 0.20:
                for start, end in spans:
                    draw.line((x, start, x, end), fill=255, width=1)
                removed += 1
        return cleaned, removed
    finally:
        grayscale.close()


def _rule_spans(ink: list[bool], minimum: int, gap: int) -> list[tuple[int, int]]:
    spans: list[tuple[int, int]] = []
    start: int | None = None
    last = -1
    for index, dark in enumerate([*ink, *([False] * (gap + 1))]):
        if dark:
            if start is None:
                start = index
            last = index
        elif start is not None and index - last > gap:
            if last - start + 1 >= minimum:
                spans.append((start, last))
            start = None
    return spans


def _detect_orientation(
    image: object,
    deadline: float,
) -> tuple[int, str | None, float | None]:
    import pytesseract

    image_to_osd = getattr(pytesseract, "image_to_osd", None)
    if not callable(image_to_osd):
        return 0, None, None
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        return 0, None, None
    timeout = min(OCR_OSD_TIMEOUT_SECONDS, remaining)
    try:
        output = image_to_osd(image, timeout=timeout)
    except (RuntimeError, TypeError, ValueError):
        return 0, None, None
    rotate_match = _OSD_ROTATE_PATTERN.search(str(output))
    confidence_match = _OSD_ORIENTATION_CONF_PATTERN.search(str(output))
    script_match = _OSD_SCRIPT_PATTERN.search(str(output))
    script_confidence_match = _OSD_SCRIPT_CONF_PATTERN.search(str(output))
    rotation = int(rotate_match.group(1)) % 360 if rotate_match else 0
    confidence = float(confidence_match.group(1)) if confidence_match else 0.0
    if (
        rotation not in {0, 90, 180, 270}
        or confidence < OCR_MIN_ORIENTATION_CONFIDENCE
    ):
        rotation = 0
    script = script_match.group(1).strip() if script_match else None
    script_confidence = (
        float(script_confidence_match.group(1))
        if script_confidence_match
        else None
    )
    return rotation, script, script_confidence


def _estimate_skew_angle(image: object) -> float:
    """Estimate a small skew using horizontal-projection sharpness.

    Work happens on a <=900 px thumbnail, so memory and CPU do not scale with
    the source scan. Only a material score improvement is applied.
    """

    from PIL import ImageOps

    sample = ImageOps.grayscale(image)  # type: ignore[arg-type]
    try:
        sample.thumbnail((900, 900))
        try:
            contrasted = ImageOps.autocontrast(sample, cutoff=1)
        finally:
            sample.close()
        sample = contrasted
        ink = sample.point(lambda pixel: 255 if pixel < 190 else 0)
        try:
            histogram = ink.histogram()
            ink_pixels = sum(histogram[1:])
            pixel_count = max(1, ink.width * ink.height)
            ink_ratio = ink_pixels / pixel_count
            if not 0.003 <= ink_ratio <= 0.45:
                return 0.0

            scores: dict[float, float] = {}
            for angle in (-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0):
                scores[angle] = _projection_score(ink, angle)
            best = max(scores, key=scores.get)
            baseline = max(1.0, scores[0.0])
            if best == 0.0 or scores[best] < baseline * 1.025:
                return 0.0
            return best
        finally:
            ink.close()
    finally:
        sample.close()


def _projection_score(image: object, angle: float) -> float:
    from PIL import Image

    rotated = image.rotate(angle, expand=False, fillcolor=0)  # type: ignore[attr-defined]
    try:
        # BOX downsampling to one pixel of width is a bounded row-sum proxy.
        # PIL's getprojection() only indicates whether a row is non-empty and
        # therefore cannot distinguish aligned text baselines from skew.
        profile = rotated.resize((1, rotated.height), Image.Resampling.BOX)
        try:
            vertical = list(profile.tobytes())
        finally:
            profile.close()
        if not vertical:
            return 0.0
        mean = sum(vertical) / len(vertical)
        return sum((value - mean) ** 2 for value in vertical)
    finally:
        rotated.close()


def _select_ocr_languages(
    text_hint: str,
    script: str | None,
    script_confidence: float | None = None,
) -> str:
    if _UKRAINIAN_DISTINCTIVE_PATTERN.search(text_hint):
        return OCR_UKRAINIAN_LANGUAGES
    if _RUSSIAN_DISTINCTIVE_PATTERN.search(text_hint):
        return OCR_RUSSIAN_LANGUAGES
    if _CYRILLIC_PATTERN.search(text_hint):
        return OCR_CYRILLIC_LANGUAGES
    if (
        script
        and "cyrillic" in script.casefold()
        and script_confidence is not None
        and script_confidence >= OCR_MIN_SCRIPT_CONFIDENCE
    ):
        return OCR_CYRILLIC_LANGUAGES
    return OCR_PRIMARY_LANGUAGES


def _languages_include_cyrillic(languages: str) -> bool:
    configured = set(languages.casefold().split("+"))
    return bool(configured & {"rus", "ukr", "bel", "bul", "srp", "mkd"})
