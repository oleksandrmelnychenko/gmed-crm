from __future__ import annotations

import math
import re
from statistics import median
from typing import Any

from .extraction_text import (
    OCR_LOW_CONFIDENCE_THRESHOLD,
    OcrBlockMetadata,
    _OcrOutcome,
    _WORD_PATTERN,
    _assess_text_quality,
    _close_resource,
    _weighted_confidence,
)

PADDLE_DETECTION_SIDE_LENGTH = 1280


def _scale_paddle_outcome(
    outcome: _OcrOutcome, source_image: object, paddle_input: object
) -> _OcrOutcome:
    source_size = getattr(source_image, "size", None)
    input_shape = getattr(paddle_input, "shape", None)
    if (
        not isinstance(source_size, tuple)
        or len(source_size) != 2
        or not isinstance(input_shape, tuple)
        or len(input_shape) < 2
        or not input_shape[0]
        or not input_shape[1]
    ):
        return outcome
    scale_x = float(source_size[0]) / float(input_shape[1])
    scale_y = float(source_size[1]) / float(input_shape[0])
    return _rescale_ocr_blocks(outcome, scale_x, scale_y)


def _rescale_ocr_blocks(outcome: _OcrOutcome, scale_x: float, scale_y: float) -> _OcrOutcome:
    if abs(scale_x - 1.0) < 0.001 and abs(scale_y - 1.0) < 0.001:
        return outcome
    blocks = tuple(
        OcrBlockMetadata(
            block_number=block.block_number,
            bbox=(
                round(block.bbox[0] * scale_x),
                round(block.bbox[1] * scale_y),
                round(block.bbox[2] * scale_x),
                round(block.bbox[3] * scale_y),
            ),
            start_char=block.start_char,
            end_char=block.end_char,
            confidence=block.confidence,
            word_count=block.word_count,
        )
        for block in outcome.blocks
    )
    return _OcrOutcome(
        text=outcome.text,
        confidence=outcome.confidence,
        low_confidence_word_ratio=outcome.low_confidence_word_ratio,
        languages=outcome.languages,
        engine=outcome.engine,
        word_count=outcome.word_count,
        blocks=blocks,
        text_quality=outcome.text_quality,
        rotation=outcome.rotation,
        deskew_angle=outcome.deskew_angle,
        timed_out=outcome.timed_out,
    )


def _paddle_image_array(image: object) -> object:
    import numpy as np
    from PIL import Image

    convert = getattr(image, "convert", None)
    converted = convert("RGB") if callable(convert) else image
    try:
        size = getattr(converted, "size", None)
        if (
            isinstance(size, tuple)
            and len(size) == 2
            and max(size) > PADDLE_DETECTION_SIDE_LENGTH
        ):
            scale = PADDLE_DETECTION_SIDE_LENGTH / max(size)
            target = (max(1, round(size[0] * scale)), max(1, round(size[1] * scale)))
            resized = converted.resize(  # type: ignore[attr-defined]
                target, Image.Resampling.LANCZOS
            )
            if converted is not image:
                _close_resource(converted)
            converted = resized
        return np.asarray(converted).copy()
    finally:
        if converted is not image:
            _close_resource(converted)


def _outcome_from_paddle_results(results: object) -> _OcrOutcome:
    rows: list[dict[str, Any]] = []
    iterable = _as_sequence(results)
    for result in iterable:
        payload = _paddle_result_payload(result)
        texts = _as_sequence(payload.get("rec_texts"))
        scores = _as_sequence(payload.get("rec_scores"))
        boxes = _as_sequence(payload.get("rec_boxes"))
        if not boxes:
            boxes = _as_sequence(payload.get("rec_polys"))
        for index, raw_text in enumerate(texts):
            text = str(raw_text or "").strip()
            if not text:
                continue
            confidence = (
                _normalize_ocr_confidence(scores[index]) if index < len(scores) else None
            )
            bbox = _paddle_bbox(boxes[index]) if index < len(boxes) else (0, 0, 0, 0)
            rows.append({"text": text, "confidence": confidence, "bbox": bbox})

    rows = _sort_paddle_rows(_without_vertical_margin_artifacts(rows))

    output_parts: list[str] = []
    blocks: list[OcrBlockMetadata] = []
    confidence_weights: list[tuple[float, int]] = []
    low_confidence_words = 0
    total_words = 0
    cursor = 0
    previous_bbox: tuple[int, int, int, int] | None = None
    for block_number, row in enumerate(rows, start=1):
        bbox = row["bbox"]
        if output_parts:
            separator = row.get("separator") or _paddle_block_separator(previous_bbox, bbox)
            output_parts.append(separator)
            cursor += len(separator)
        start_char = cursor
        text = str(row["text"])
        output_parts.append(text)
        cursor += len(text)
        confidence = row["confidence"]
        word_count = max(1, len(_WORD_PATTERN.findall(text)))
        total_words += word_count
        if confidence is None:
            low_confidence_words += word_count
        else:
            confidence_weights.append((float(confidence), max(1, len(text))))
            if confidence < OCR_LOW_CONFIDENCE_THRESHOLD:
                low_confidence_words += word_count
        blocks.append(
            OcrBlockMetadata(
                block_number=block_number,
                bbox=bbox,
                start_char=start_char,
                end_char=cursor,
                confidence=confidence,
                word_count=word_count,
            )
        )
        previous_bbox = bbox

    text = "".join(output_parts).strip()
    quality = _assess_text_quality(text)
    return _OcrOutcome(
        text=text,
        confidence=_weighted_confidence(confidence_weights),
        low_confidence_word_ratio=(
            low_confidence_words / total_words
            if total_words else None
        ),
        languages="latin",
        engine="paddle",
        word_count=total_words,
        blocks=tuple(blocks),
        text_quality=quality,
    )


def _sort_paddle_rows(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Return stable reading order for tables and common two-column letters."""

    if len(rows) < 2 or any(row["bbox"] == (0, 0, 0, 0) for row in rows):
        return rows
    from .cumulative_sheet import cumulative_sheet_rows

    sheet = cumulative_sheet_rows(rows)
    if sheet is not None:
        return sheet
    from .normwert_layout import normwert_layout_rows

    sheet = normwert_layout_rows(rows)
    if sheet is not None:
        return sheet
    top_sorted = _row_major_order(rows)
    if len(rows) < 4:
        return top_sorted
    if _looks_like_table(top_sorted):
        return top_sorted

    left_edge = min(row["bbox"][0] for row in rows)
    right_edge = max(row["bbox"][0] + row["bbox"][2] for row in rows)
    page_span = max(1, right_edge - left_edge)
    narrow = [row for row in rows if row["bbox"][2] < page_span * 0.58]
    if len(narrow) < 4:
        return top_sorted

    centers = sorted(
        (row["bbox"][0] + row["bbox"][2] / 2, index)
        for index, row in enumerate(narrow)
    )
    gaps = [
        centers[index + 1][0] - centers[index][0]
        for index in range(len(centers) - 1)
    ]
    split_index = max(range(len(gaps)), key=gaps.__getitem__)
    if gaps[split_index] < page_span * 0.18:
        return top_sorted
    split = (centers[split_index][0] + centers[split_index + 1][0]) / 2
    left_column = [
        row for row in narrow if row["bbox"][0] + row["bbox"][2] / 2 <= split
    ]
    right_column = [
        row for row in narrow if row["bbox"][0] + row["bbox"][2] / 2 > split
    ]
    if len(left_column) < 2 or len(right_column) < 2:
        return top_sorted

    left_range = (
        min(row["bbox"][1] for row in left_column),
        max(row["bbox"][1] + row["bbox"][3] for row in left_column),
    )
    right_range = (
        min(row["bbox"][1] for row in right_column),
        max(row["bbox"][1] + row["bbox"][3] for row in right_column),
    )
    overlap = min(left_range[1], right_range[1]) - max(left_range[0], right_range[0])
    shorter_height = max(
        1,
        min(left_range[1] - left_range[0], right_range[1] - right_range[0]),
    )
    if overlap / shorter_height < 0.35:
        return top_sorted

    column_top = min(left_range[0], right_range[0])
    column_bottom = max(left_range[1], right_range[1])
    spanning = [row for row in rows if row not in narrow]
    if any(column_top < row["bbox"][1] < column_bottom for row in spanning):
        return top_sorted
    prefix = [row for row in spanning if row["bbox"][1] <= column_top]
    suffix = [row for row in spanning if row not in prefix]

    def sort_key(row: dict[str, Any]) -> tuple[int, int]:
        return (row["bbox"][1], row["bbox"][0])

    return (
        sorted(prefix, key=sort_key)
        + sorted(left_column, key=sort_key)
        + sorted(right_column, key=sort_key)
        + sorted(suffix, key=sort_key)
    )


def _without_vertical_margin_artifacts(
    rows: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Drop OCR fragments produced by vertically printed page-margin text.

    German laboratory forms often contain copy-protection text rotated along
    the extreme left edge. Paddle occasionally recognizes two or three glyphs
    from that text as horizontal table cells. They must not participate in row
    grouping because a tall fragment can attach the result from one laboratory
    row to the analyte on the next row.

    The filter is deliberately geometric. It only removes very narrow boxes on
    the first 25 pixels of the rendered page, plus extremely low-confidence
    short text spread over an implausibly wide box. Normal clinical labels and
    result cells are retained regardless of confidence.
    """

    retained: list[dict[str, Any]] = []
    for row in rows:
        left, _top, width, height = row["bbox"]
        text = str(row.get("text") or "").strip()
        confidence = row.get("confidence")
        vertical_margin_fragment = bool(
            left <= 25
            and width <= 25
            and height >= max(12, round(width * 1.45))
        )
        implausibly_wide_short_fragment = bool(
            confidence is not None
            and float(confidence) < 50
            and len(re.sub(r"\s+", "", text)) <= 4
            and width >= max(180, height * 4)
        )
        if vertical_margin_fragment or implausibly_wide_short_fragment:
            continue
        retained.append(row)
    return retained


def _looks_like_table(rows: list[dict[str, Any]]) -> bool:
    """Detect repeated numeric cells aligned on shared row baselines."""

    groups = _aligned_row_groups(rows)
    numeric_rows = 0
    for group in groups:
        if len(group) < 2:
            continue
        ordered = sorted(group, key=lambda row: row["bbox"][0])
        if any(re.search(r"(?<!\w)[<>]?\d+(?:[.,]\d+)?", str(row["text"])) for row in ordered[1:]):
            numeric_rows += 1
    return numeric_rows >= 3


def _row_major_order(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    groups = _aligned_row_groups(rows)
    groups.sort(key=lambda group: _row_group_band(group)[0])
    return [
        row
        for group in groups
        for row in sorted(group, key=lambda item: item["bbox"][0])
    ]


def _aligned_row_groups(rows: list[dict[str, Any]]) -> list[list[dict[str, Any]]]:
    groups: list[list[dict[str, Any]]] = []
    for row in sorted(rows, key=lambda item: _row_box_center(item["bbox"])):
        matched: list[dict[str, Any]] | None = None
        matched_distance = math.inf
        row_center = _row_box_center(row["bbox"])
        row_height = max(1, row["bbox"][3])
        for group in groups:
            group_center, group_height = _row_group_band(group)
            distance = abs(row_center - group_center)
            tolerance = max(
                4.0,
                min(row_height, group_height) * 0.45,
            )
            overlap_ratio = _row_group_overlap_ratio(row["bbox"], group)
            comparable_heights = (
                max(row_height, group_height) / max(1.0, min(row_height, group_height))
                <= 1.75
            )
            same_column = any(
                _horizontal_box_overlap_ratio(row["bbox"], item["bbox"]) >= 0.50
                for item in group
            )
            aligned = not same_column and (
                distance <= tolerance
                or (comparable_heights and overlap_ratio >= 0.55)
            )
            if aligned and distance < matched_distance:
                matched = group
                matched_distance = distance
        if matched is None:
            groups.append([row])
        else:
            matched.append(row)
    return groups


def _row_box_center(bbox: tuple[int, int, int, int]) -> float:
    return bbox[1] + max(1, bbox[3]) / 2


def _row_group_band(group: list[dict[str, Any]]) -> tuple[float, float]:
    """Return a stable center and height for one OCR row.

    Each new box is compared with the row consensus, never with an arbitrary
    member. This prevents tall unit and parenthesis boxes from transitively
    chaining adjacent laboratory rows into one group.
    """

    centers = [_row_box_center(item["bbox"]) for item in group]
    heights = [max(1, item["bbox"][3]) for item in group]
    return float(median(centers)), float(median(heights))


def _row_group_overlap_ratio(
    bbox: tuple[int, int, int, int],
    group: list[dict[str, Any]],
) -> float:
    """Return vertical overlap against the group's robust row band."""

    center, height = _row_group_band(group)
    row_top = float(bbox[1])
    row_height = float(max(1, bbox[3]))
    row_bottom = row_top + row_height
    group_top = center - height / 2
    group_bottom = center + height / 2
    overlap = max(0.0, min(row_bottom, group_bottom) - max(row_top, group_top))
    return overlap / max(1.0, min(row_height, height))


def _horizontal_box_overlap_ratio(
    first: tuple[int, int, int, int],
    second: tuple[int, int, int, int],
) -> float:
    first_left = float(first[0])
    first_width = float(max(1, first[2]))
    second_left = float(second[0])
    second_width = float(max(1, second[2]))
    overlap = max(
        0.0,
        min(first_left + first_width, second_left + second_width)
        - max(first_left, second_left),
    )
    return overlap / max(1.0, min(first_width, second_width))


def _paddle_result_payload(result: object) -> dict[str, Any]:
    if isinstance(result, dict):
        value: object = result
    else:
        value = getattr(result, "json", {})
        if callable(value):
            value = value()
    if not isinstance(value, dict):
        return {}
    nested = value.get("res", value)
    return nested if isinstance(nested, dict) else {}


def _as_sequence(value: object) -> list[Any]:
    if value is None:
        return []
    to_list = getattr(value, "tolist", None)
    if callable(to_list):
        value = to_list()
    if isinstance(value, list):
        return value
    if isinstance(value, tuple):
        return list(value)
    if isinstance(value, (str, bytes, dict)):
        return [value]
    try:
        return list(value)  # type: ignore[arg-type]
    except TypeError:
        return [value]


def _normalize_ocr_confidence(value: object) -> float | None:
    try:
        confidence = float(value)
    except (TypeError, ValueError):
        return None
    if not math.isfinite(confidence):
        return None
    if 0.0 <= confidence <= 1.0:
        confidence *= 100.0
    return round(max(0.0, min(100.0, confidence)), 2)


def _paddle_bbox(value: object) -> tuple[int, int, int, int]:
    points = _as_sequence(value)
    if len(points) >= 4 and all(not isinstance(item, (list, tuple)) for item in points[:4]):
        try:
            left, top, right, bottom = (int(round(float(item))) for item in points[:4])
            return (left, top, max(0, right - left), max(0, bottom - top))
        except (TypeError, ValueError):
            return (0, 0, 0, 0)

    coordinates: list[tuple[float, float]] = []
    for point in points:
        pair = _as_sequence(point)
        if len(pair) < 2:
            continue
        try:
            coordinates.append((float(pair[0]), float(pair[1])))
        except (TypeError, ValueError):
            continue
    if not coordinates:
        return (0, 0, 0, 0)
    left = round(min(point[0] for point in coordinates))
    top = round(min(point[1] for point in coordinates))
    right = round(max(point[0] for point in coordinates))
    bottom = round(max(point[1] for point in coordinates))
    return (left, top, max(0, right - left), max(0, bottom - top))


def _paddle_block_separator(
    previous: tuple[int, int, int, int] | None,
    current: tuple[int, int, int, int],
) -> str:
    if previous is None or previous == (0, 0, 0, 0) or current == (0, 0, 0, 0):
        return "\n"
    previous_top, previous_height = previous[1], max(1, previous[3])
    current_top, current_height = current[1], max(1, current[3])
    vertical_overlap = min(
        previous_top + previous_height, current_top + current_height
    ) - max(previous_top, current_top)
    if (
        vertical_overlap / min(previous_height, current_height) >= 0.50
        and current[0] >= previous[0] + previous[2]
    ):
        return "\t"
    previous_bottom = previous[1] + previous[3]
    gap = current[1] - previous_bottom
    typical_height = max(1, previous[3], current[3])
    return "\n\n" if gap > typical_height * 1.5 else "\n"
