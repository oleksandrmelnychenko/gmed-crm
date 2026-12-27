"""Column positions of a sheet: Testbezeichnung | Normwert | one column per date.

The dates in the header nearly touch each other, so running text shows neither
where a column begins nor which cell of a row is empty. Every word is therefore
put under its heading by its place on the page, and the page is written out with
clear columns. A page on which a result has no certain place is left alone.
"""

from __future__ import annotations

from collections.abc import Iterable
import re
from typing import Any

Row = dict[str, Any]

_DATE = r"\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2})"
_END_RE = re.compile(r"\*\s*\d+\s*$|\*\s*Es wird|Seite\s*\d", re.IGNORECASE)


def normwert_page_text(page: object) -> str | None:
    """The page of a PDF with clear columns; None when it holds no such sheet."""

    rows = normwert_layout_rows(_words(page), printed=True)
    if rows is None:
        return None
    return "".join(f"{row['separator']}{row['text']}" for row in rows).strip("\n")


def normwert_layout_rows(rows: list[Row], *, printed: bool = False) -> list[Row] | None:
    """Words in reading order, each with the separator that keeps its column.

    ``printed`` marks single words with exact places; a scan has whole cells
    whose left edges wander by about a line height down a slanted page.
    """

    from .extraction_paddle import _aligned_row_groups, _row_group_band

    header = _header(rows)
    if header is None:
        return None
    name_box, norm_box, dates, header_rows = header
    height = max(1, name_box["bbox"][3])
    norm_left = norm_box["bbox"][0] - height * (0.3 if printed else 1.2)
    results_left = dates[0]["bbox"][0] - height * 0.5
    centres = [_middle(date) for date in dates]
    reach = min((b - a for a, b in zip(centres, centres[1:])), default=dates[0]["bbox"][2] * 1.4) / 2
    boundaries = [float(norm_box["bbox"][0]), results_left, *((a + b) / 2 for a, b in zip(centres, centres[1:]))]

    groups = sorted(
        _aligned_row_groups([row for row in rows if not any(row is item for item in header_rows)]),
        key=lambda group: _row_group_band(group)[0],
    )
    header_level = _level(name_box)
    before: list[list[Row]] = []
    table: list[list[Row | None]] = []
    after: list[list[Row]] = []
    for group in groups:
        group = sorted(group, key=lambda row: row["bbox"][0])
        if _row_group_band(group)[0] < header_level:
            before.append(group)
            continue
        first = group[0]["bbox"]
        remark = (
            first[0] < norm_left and first[0] + first[2] > results_left
            and not re.search(r"\d", str(group[0]["text"]))
        )
        if after or remark or _END_RE.match(_joined(group)):
            after.append(group)
            continue
        cells: list[list[Row]] = [[] for _ in range(2 + len(dates))]
        column = end = 0
        for piece in (part for row in group for part in _split(row, boundaries)):
            left, middle = piece["bbox"][0], _middle(piece)
            continued = printed and column == 1 and left < results_left and left - end < height * 0.4
            end = left + piece["bbox"][2]
            if left < norm_left:
                column = 0
            elif continued:
                # A long norm runs on into the first result column.
                column = 1
            elif middle < results_left:
                column = 1
            else:
                distance, nearest = min((abs(middle - centre), index) for index, centre in enumerate(centres))
                if distance > reach:
                    return None
                column = 2 + nearest
            cells[column].append(piece)
        if not cells[0]:
            # A norm or a result without its test belongs to a row not known.
            return None
        table.append([_merged(cell) if cell else None for cell in cells])
    if not any(cell for line in table for cell in line[2:]):
        return None

    lines: list[list[Row | None]] = [
        [
            {**name_box, "text": "Testbezeichnung"},
            {**norm_box, "text": "Normwert"},
            *dates,
        ],
        *table,
    ]
    widths = [
        max(len(line[column]["text"]) if line[column] else 0 for line in lines) + 4
        for column in range(2 + len(dates))
    ]
    placed: list[Row] = []
    for group in before:
        placed.extend(_plain(group))
    for line in lines:
        written = 0
        start = 0
        separator = "\n"
        for column, cell in enumerate(line):
            if cell is not None:
                # Results stand in the middle of their column, as they are printed.
                inset = (widths[column] - len(cell["text"])) // 2 if column > 1 else 0
                separator += " " * (start + inset - written)
                placed.append({**cell, "separator": separator})
                written = start + inset + len(cell["text"])
                separator = ""
            start += widths[column]
    for group in after:
        if re.fullmatch(r"\*\s*\d+", _joined(group)):
            # The remark is found by its sign, '*3'.
            group = [{**_merged(group), "text": "".join(_joined(group).split())}]
        placed.extend(_plain(group))
    return placed


def unread_history_pages(text: str) -> set[int]:
    """Pages with such a heading over several dates, whose columns are lost."""

    pages = set()
    for number, page in enumerate(text.split("\f"), 1):
        heading = re.search(r"Testbezeichnung\s+Normwert((?:\s+" + _DATE + r")+)", page)
        if heading and len(re.findall(_DATE, heading.group(1))) > 1:
            pages.add(number)
    return pages


def _header(rows: list[Row]) -> tuple[Row, Row, list[Row], list[Row]] | None:
    for name in rows:
        text = str(name["text"]).strip()
        if not text.startswith("Testbezeichnung"):
            continue
        height = max(1, name["bbox"][3])
        level = [row for row in rows if abs(_level(row) - _level(name)) <= height * 0.8]
        pieces = [piece for row in level for piece in _pieces(row, rf"Testbezeichnung|Normwert|{_DATE}")]
        first = next((piece for piece in pieces if piece["text"] == "Testbezeichnung"), None)
        norm = next((piece for piece in pieces if piece["text"] == "Normwert"), None)
        if first is None or norm is None or norm["bbox"][0] <= first["bbox"][0]:
            continue
        dates = sorted(
            (piece for piece in pieces if re.fullmatch(_DATE, piece["text"]) and piece["bbox"][0] > norm["bbox"][0]),
            key=_middle,
        )
        if dates:
            used = [row for row in level if re.search(rf"Testbezeichnung|Normwert|{_DATE}", str(row["text"]))]
            return first, norm, dates, used
    return None


def _pieces(row: Row, pattern: str) -> Iterable[Row]:
    text = str(row["text"])
    return (_part(row, match.start(), match.end()) for match in re.finditer(pattern, text))


def _split(row: Row, boundaries: list[float]) -> list[Row]:
    """The words of a box that reaches over the border between two columns."""

    left, right = row["bbox"][0], row["bbox"][0] + row["bbox"][2]
    slack = row["bbox"][3] * 0.6
    if " " not in str(row["text"]) or not any(left + slack < edge < right - slack for edge in boundaries):
        return [row]
    return list(_pieces(row, r"\S+"))


def _part(row: Row, start: int, end: int) -> Row:
    left, top, width, height = row["bbox"]
    text = str(row["text"])
    each = width / max(1, len(text))
    return {
        **row, "text": text[start:end],
        "bbox": (round(left + each * start), top, round(each * (end - start)), height),
    }


def _plain(group: list[Row]) -> list[Row]:
    placed = []
    previous: Row | None = None
    for row in group:
        separator = "\n"
        if previous is not None:
            gap = row["bbox"][0] - previous["bbox"][0] - previous["bbox"][2]
            separator = "   " if gap > row["bbox"][3] else " "
        placed.append({**row, "separator": separator})
        previous = row
    return placed


def _merged(cell: list[Row]) -> Row:
    cell = sorted(cell, key=lambda row: row["bbox"][0])
    left = cell[0]["bbox"][0]
    top = min(row["bbox"][1] for row in cell)
    right = max(row["bbox"][0] + row["bbox"][2] for row in cell)
    lower = max(row["bbox"][1] + row["bbox"][3] for row in cell)
    scores = [row.get("confidence") for row in cell]
    return {
        **cell[0], "text": _joined(cell), "bbox": (left, top, right - left, lower - top),
        "confidence": None if any(score is None for score in scores) else min(scores),
    }


def _joined(group: list[Row]) -> str:
    return " ".join(str(row["text"]).strip() for row in group)


def _middle(row: Row) -> float:
    return row["bbox"][0] + row["bbox"][2] / 2


def _level(row: Row) -> float:
    return row["bbox"][1] + max(1, row["bbox"][3]) / 2


def _words(page: Any) -> list[Row]:
    """The words of a PDF page with their places, in units of 1/10 point."""

    from .extraction_text import _close_resource, _normalize_extracted_text

    page_height = page.get_height()
    text_page = page.get_textpage()
    glyphs: list[tuple[float, float, float, float, str]] = []
    try:
        for index in range(text_page.count_chars()):
            character = text_page.get_text_range(index, 1)
            if not character.strip() or not character.isprintable():
                continue
            left, bottom, right, top = text_page.get_charbox(index, loose=True)
            glyphs.append((left, page_height - top, right, page_height - bottom, character))
    finally:
        _close_resource(text_page)

    lines: list[list[tuple[float, float, float, float, str]]] = []
    for glyph in sorted(glyphs, key=lambda item: item[1] + item[3]):
        level = (glyph[1] + glyph[3]) / 2
        if lines:
            last = lines[-1][-1]
            if level - (last[1] + last[3]) / 2 <= (glyph[3] - glyph[1]) * 0.2:
                lines[-1].append(glyph)
                continue
        lines.append([glyph])

    words: list[Row] = []
    for line in lines:
        line.sort(key=lambda item: item[0])
        word: list[tuple[float, float, float, float, str]] = []
        for glyph in [*line, None]:
            if word and (glyph is None or glyph[0] - word[-1][2] > (glyph[3] - glyph[1]) * 0.12):
                left, right = word[0][0], max(item[2] for item in word)
                top, bottom = min(item[1] for item in word), max(item[3] for item in word)
                words.append({
                    "text": _normalize_extracted_text("".join(item[4] for item in word)),
                    "confidence": None,
                    "bbox": tuple(round(value * 10) for value in (left, top, right - left, bottom - top)),
                })
                word = []
            if glyph is not None:
                word.append(glyph)
    return words
