from __future__ import annotations

from collections import OrderedDict
from typing import Any

from .page_words import PageWord
from .extraction_text import (
    OCR_LOW_CONFIDENCE_THRESHOLD,
    OcrBlockMetadata,
    _OcrOutcome,
    _assess_text_quality,
    _weighted_confidence,
)


def _outcome_from_grid_data(
    data: dict[str, Any], languages: str, columns: list[int]
) -> _OcrOutcome:
    from .lab_grid import analyte_name_column, grid_word_rows

    parts: list[str] = []
    blocks: list[OcrBlockMetadata] = []
    weights: list[tuple[float, int]] = []
    cursor = total = low = 0
    rows = grid_word_rows(data, columns)
    name_column = analyte_name_column(rows, columns)
    for row in rows:
        if parts:
            parts.append("\n")
            cursor += 1
        last = max(index for index, words in enumerate(row) if words)
        if last >= 3:
            last = len(row) - 1
        for index, words in enumerate(row[: last + 1]):
            if index:
                parts.append("\t")
                cursor += 1
            if not words:
                continue
            text = ""
            previous_word = None
            for word in words:
                if previous_word is not None:
                    gap = word["left"] - previous_word["left"] - previous_word["width"]
                    char_width = max(1, previous_word["width"] / len(previous_word["text"]))
                    code_boundary = (
                        name_column is not None and last >= 3
                        and previous_word["left"] < name_column <= word["left"]
                    )
                    text += "  " if index == 0 and (code_boundary or (name_column is None and gap > char_width * 1.8)) else " "
                text += str(word["text"])
                previous_word = word
            confidence = [
                (float(word["confidence"]), max(1, len(word["text"])))
                for word in words if word["confidence"] is not None
            ]
            weights.extend(confidence)
            total += len(words)
            low += sum(word["confidence"] is None or word["confidence"] < OCR_LOW_CONFIDENCE_THRESHOLD for word in words)
            blocks.append(OcrBlockMetadata(
                block_number=len(blocks) + 1, bbox=_words_bbox(words),
                start_char=cursor, end_char=cursor + len(text),
                confidence=_weighted_confidence(confidence), word_count=len(words),
            ))
            parts.append(text)
            cursor += len(text)
        if last >= 3:
            # A closing rule keeps trailing empty cells through whitespace
            # normalization. It is structure, not a recognized result token.
            parts.append(" |")
            cursor += 2
    text = "".join(parts)
    return _OcrOutcome(
        text=text, confidence=_weighted_confidence(weights),
        low_confidence_word_ratio=low / total if total else None,
        languages=languages, engine="tesseract", word_count=total,
        blocks=tuple(blocks), text_quality=_assess_text_quality(text),
        words=tuple(
            PageWord(word["text"], word["left"], word["top"], word["left"] + word["width"], word["top"] + word["height"], word["confidence"])
            for row in rows for cell in row for word in cell
        ),
    )


def _outcome_from_tesseract_data(data: dict[str, Any], languages: str) -> _OcrOutcome:
    texts = list(data.get("text", []))
    word_groups: OrderedDict[tuple[int, int, int], list[dict[str, Any]]] = OrderedDict()
    for index, raw_text in enumerate(texts):
        text = str(raw_text or "").strip()
        if not text:
            continue
        block_number = _data_int(data, "block_num", index, 0)
        paragraph_number = _data_int(data, "par_num", index, 0)
        line_number = _data_int(data, "line_num", index, index)
        key = (block_number, paragraph_number, line_number)
        word_groups.setdefault(key, []).append(
            {
                "text": text,
                "confidence": _data_confidence(data, index),
                "left": _data_int(data, "left", index, 0),
                "top": _data_int(data, "top", index, 0),
                "width": _data_int(data, "width", index, 0),
                "height": _data_int(data, "height", index, 0),
            }
        )

    blocks: OrderedDict[int, list[tuple[int, str, list[dict[str, Any]]]]] = OrderedDict()
    for (block_number, paragraph_number, line_number), words in word_groups.items():
        words.sort(key=lambda word: (word["left"], word["top"]))
        blocks.setdefault(block_number, []).append(
            (paragraph_number * 100_000 + line_number, _join_ocr_words(words), words)
        )

    output_parts: list[str] = []
    block_metadata: list[OcrBlockMetadata] = []
    all_confidences: list[tuple[float, int]] = []
    low_confidence_words = 0
    total_words = 0
    cursor = 0
    for block_number, lines in blocks.items():
        if output_parts:
            output_parts.append("\n\n")
            cursor += 2
        start_char = cursor
        block_words: list[dict[str, Any]] = []
        previous_paragraph: int | None = None
        for line_index, (line_key, line_text, words) in enumerate(lines):
            paragraph = line_key // 100_000
            if line_index:
                separator = "\n\n" if paragraph != previous_paragraph else "\n"
                output_parts.append(separator)
                cursor += len(separator)
            output_parts.append(line_text)
            cursor += len(line_text)
            previous_paragraph = paragraph
            block_words.extend(words)
        bbox = _words_bbox(block_words)
        confidences = [
            (float(word["confidence"]), max(1, len(str(word["text"]))))
            for word in block_words
            if word["confidence"] is not None
        ]
        all_confidences.extend(confidences)
        low_confidence_words += sum(
            1
            for word in block_words
            if word["confidence"] is None
            or float(word["confidence"]) < OCR_LOW_CONFIDENCE_THRESHOLD
        )
        total_words += len(block_words)
        block_metadata.append(
            OcrBlockMetadata(
                block_number=block_number,
                bbox=bbox,
                start_char=start_char,
                end_char=cursor,
                confidence=_weighted_confidence(confidences),
                word_count=len(block_words),
            )
        )

    text = "".join(output_parts).strip()
    quality = _assess_text_quality(text)
    return _OcrOutcome(
        text=text,
        confidence=_weighted_confidence(all_confidences),
        low_confidence_word_ratio=(
            low_confidence_words / total_words if total_words else None
        ),
        languages=languages,
        engine="tesseract",
        word_count=total_words,
        blocks=tuple(block_metadata),
        text_quality=quality,
        words=tuple(
            PageWord(word["text"], word["left"], word["top"], word["left"] + word["width"], word["top"] + word["height"], word["confidence"])
            for group in word_groups.values() for word in group
        ),
    )


def _join_ocr_words(words: list[dict[str, Any]]) -> str:
    result = ""
    previous: dict[str, Any] | None = None
    for word in words:
        token = str(word["text"])
        if not result or token[:1] in ".,;:!?%)]}" or result[-1:] in "([{":
            result += token
        else:
            gap = int(word["left"]) - (
                int(previous["left"]) + int(previous["width"])
                if previous is not None
                else int(word["left"])
            )
            typical_height = max(
                1,
                int(word["height"]),
                int(previous["height"]) if previous is not None else 1,
            )
            # A wide horizontal gap on one OCR baseline is a table-cell
            # boundary. Preserve it as a tab for the clinical parser.
            separator = "\t" if gap > max(24, typical_height * 1.8) else " "
            result += separator + token
        previous = word
    return result


def _data_int(data: dict[str, Any], key: str, index: int, default: int) -> int:
    values = data.get(key, [])
    try:
        return int(values[index])
    except (IndexError, TypeError, ValueError):
        return default


def _data_confidence(data: dict[str, Any], index: int) -> float | None:
    values = data.get("conf", [])
    try:
        confidence = float(values[index])
    except (IndexError, TypeError, ValueError):
        return None
    return confidence if confidence >= 0 else None


def _words_bbox(words: list[dict[str, Any]]) -> tuple[int, int, int, int]:
    if not words:
        return (0, 0, 0, 0)
    left = min(int(word["left"]) for word in words)
    top = min(int(word["top"]) for word in words)
    right = max(int(word["left"]) + int(word["width"]) for word in words)
    bottom = max(int(word["top"]) + int(word["height"]) for word in words)
    return (left, top, max(0, right - left), max(0, bottom - top))
