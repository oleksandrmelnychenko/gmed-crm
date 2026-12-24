"""Rows of a cumulative laboratory sheet: Analyse | Referenzber. | Einheit | dates.

A scanned sheet is rarely flat, so the result column can sit half a row higher
or lower than the names. Taking the nearest name would give a value to the
neighbouring analyte. Names and results are therefore paired along the whole
column, and only when exactly one pairing is possible; otherwise the sheet is
left as it was read.
"""

from __future__ import annotations

import re
from statistics import median
from typing import Any

Row = dict[str, Any]

_REFERENCE = r"(?:[<>]=?\s*\d[\d.,]*|bis\s+\d[\d.,]*|\d[\d.,]*\s*-\s*\d[\d.,]*|neg\.?|negativ)"
_RESULT_RE = re.compile(r"[<>]?=?\s*\d+(?:[.,]\d+)?\s*[+-]?|neg\.?|pos\.?|negativ|positiv", re.IGNORECASE)
_DATE_RE = re.compile(r"\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2})")
# A column drifts against the names by less than a row, and slowly.
_MAX_OFFSET = 0.8
_MAX_STEP = 0.4


def cumulative_sheet_rows(rows: list[Row]) -> list[Row] | None:
    """Reading order with one line per analyte, or None when it is not certain."""

    from .extraction_paddle import _aligned_row_groups, _row_group_band

    header = _header(rows)
    if header is None:
        return None
    name_box, reference_box, unit_right = header
    reference_left = reference_box["bbox"][0]
    metadata = [row for row in rows if row["bbox"][0] < unit_right - 5]
    results = [row for row in rows if row["bbox"][0] >= unit_right - 5]

    lines = [
        (_row_group_band(group)[0], sorted(group, key=lambda row: row["bbox"][0]))
        for group in _aligned_row_groups(metadata)
    ]
    lines.sort(key=lambda line: line[0])
    header_index = next(i for i, (_, group) in enumerate(lines) if name_box in group)
    header_center = lines[header_index][0]

    body: list[tuple[float, list[Row] | None, list[Row]]] = []
    for center, group in lines[header_index + 1 :]:
        cells = _metadata_cells(group, reference_left)
        body.append((center, cells, group))
    while body and body[-1][1] is None:
        body.pop()
    analytes = [(center, cells) for center, cells, _ in body if cells is not None]
    if len(analytes) < 3:
        return None
    gaps = [b[0] - a[0] for a, b in zip(analytes, analytes[1:])]
    pitch = median(gaps)
    if pitch <= 0:
        return None

    # The order block above the names (number, dates, times) belongs to the same
    # columns and anchors the pairing.
    above = [
        (center, group)
        for center, group in lines[:header_index]
        if header_center - center < pitch * 7 and group[0]["bbox"][0] >= reference_left - pitch
        or re.search(r"(?:auftrag|forderung|entna?h?me)", _joined(group), re.IGNORECASE)
    ]
    top = min([center for center, _ in above] + [header_center]) - pitch
    bottom = analytes[-1][0] + pitch
    columns = _result_columns(
        [row for row in results if top <= _center(row) <= bottom], pitch
    )
    if not columns:
        return None

    targets = [center for center, _ in above] + [header_center] + [c for c, _ in analytes]
    first_analyte = len(above) + 1
    date_line = next(
        (i for i, (_, group) in enumerate(above) if re.search(r"ent\w{2,5}e.{0,2}datum", _joined(group), re.I)),
        None,
    )
    if date_line is None:
        return None
    dates: list[Row] = []
    values: list[dict[int, Row]] = []
    for column in columns:
        pairing = _only_pairing([_center(row) for row in column], targets, pitch)
        if pairing is None:
            return None
        placed = dict(zip(pairing, column, strict=True))
        date = placed.get(date_line)
        if date is None or not _DATE_RE.fullmatch(str(date["text"])):
            return None
        found = {index - first_analyte: row for index, row in placed.items() if index >= first_analyte}
        if any(not _RESULT_RE.fullmatch(str(row["text"])) for row in found.values()):
            return None
        dates.append(date)
        values.append(found)

    table: list[Row] = [
        {**name_box, "text": "Analyse", "separator": "\n"},
        {**reference_box, "text": "Referenzber.", "separator": "\t"},
        {**reference_box, "text": "Einheit", "separator": "\t"},
        *({**date, "separator": "\t"} for date in dates),
    ]
    line_end = "\n"
    analyte_index = 0
    for _, cells, group in body:
        if cells is None:
            table.append(_merged(group, line_end))
            line_end = "\n"
            continue
        row_cells = [*cells, *(found.get(analyte_index) for found in values)]
        analyte_index += 1
        separator = line_end
        for cell in row_cells:
            if cell is not None:
                table.append({**cell, "separator": separator})
                separator = ""
            separator += "\t"
        # Empty cells at the end of a line keep their place.
        line_end = separator[:-1] + (" |\n" if len(separator) > 1 else "\n")

    placed_ids = {id(row) for _, _, group in body for row in group}
    placed_ids |= {id(row) for _, row_group in [lines[header_index]] for row in row_group}
    placed_ids |= {id(row) for found in values for row in found.values()}
    remaining = [row for row in rows if id(row) not in placed_ids]
    before = [row for row in remaining if _center(row) < header_center + pitch]
    after = [row for row in remaining if _center(row) >= header_center + pitch]
    ordered_after = [row for group in _ordered(after) for row in group]
    if ordered_after:
        ordered_after[0] = {**ordered_after[0], "separator": line_end}
    return [row for group in _ordered(before) for row in group] + table + ordered_after


def _header(rows: list[Row]) -> tuple[Row, Row, int] | None:
    for name in rows:
        if not re.fullmatch(r"analysen?", str(name["text"]).strip(), re.IGNORECASE):
            continue
        height = max(1, name["bbox"][3])
        level = [
            row for row in rows
            if row is not name and abs(_center(row) - _center(name)) <= height * 0.6
        ]
        reference = next((r for r in level if re.match(r"referenzber", str(r["text"]), re.I)), None)
        unit = next((r for r in level if re.search(r"einheit$", str(r["text"]), re.I)), None)
        if reference is not None and unit is not None:
            return name, reference, unit["bbox"][0] + unit["bbox"][2]
    return None


def _metadata_cells(group: list[Row], reference_left: int) -> list[Row] | None:
    """[name, reference, unit] of one analyte; None for a heading or other text."""

    names: list[Row] = []
    reference: Row | None = None
    unit: Row | None = None
    for row in group:
        text = str(row["text"]).strip()
        left, top, width, height = row["bbox"]
        if left < reference_left - height * 0.6:
            merged = re.fullmatch(rf"(.*[^\d\s,.<>-].*?)\s+({_REFERENCE})", text, re.IGNORECASE)
            if merged and left + width > reference_left + height:
                names.append({**row, "text": merged.group(1), "bbox": (left, top, reference_left - left, height)})
                reference = {
                    **row, "text": merged.group(2),
                    "bbox": (reference_left, top, left + width - reference_left, height),
                }
            else:
                names.append(row)
        elif reference is None and re.fullmatch(_REFERENCE, text, re.IGNORECASE):
            reference = row
        elif unit is None:
            unit = row
        else:
            unit = _merged([unit, row], "\t")
    if not names or (reference is None and unit is None):
        return None
    return [_merged(names, "\n"), reference, unit]


def _result_columns(rows: list[Row], pitch: float) -> list[list[Row]]:
    columns: list[list[Row]] = []
    for row in sorted(rows, key=lambda item: item["bbox"][0] + item["bbox"][2] / 2):
        middle = row["bbox"][0] + row["bbox"][2] / 2
        last = columns[-1][-1]["bbox"] if columns else None
        if last is not None and middle - (last[0] + last[2] / 2) <= pitch * 2:
            columns[-1].append(row)
        else:
            columns.append([row])
    result = []
    for column in columns:
        cells: list[Row] = []
        for row in sorted(column, key=_center):
            # A flag printed beside its value can be a box of its own.
            if cells and abs(_center(row) - _center(cells[-1])) < pitch * 0.4:
                cells[-1] = _merged(sorted([cells[-1], row], key=lambda r: r["bbox"][0]), "\n")
            else:
                cells.append(row)
        result.append(cells)
    return result


def _only_pairing(values: list[float], targets: list[float], pitch: float) -> list[int] | None:
    """The one way to give every value its own row in order, or None."""

    # State: row of the last value -> (number of ways, one of them).
    states: dict[int, tuple[int, list[int]]] = {}
    for index, value in enumerate(values):
        following: dict[int, tuple[int, list[int]]] = {}
        for row, target in enumerate(targets):
            offset = (value - target) / pitch
            if abs(offset) > _MAX_OFFSET:
                continue
            if index == 0:
                following[row] = (1, [row])
                continue
            ways, path = 0, []
            for previous, (count, before) in states.items():
                step = abs(offset - (values[index - 1] - targets[previous]) / pitch)
                if previous < row and step <= _MAX_STEP:
                    ways += count
                    path = [*before, row]
            if ways:
                following[row] = (ways, path)
        states = following
    if sum(count for count, _ in states.values()) != 1:
        return None
    return next(path for count, path in states.values() if count)


def _merged(group: list[Row], separator: str) -> Row:
    left = min(row["bbox"][0] for row in group)
    top = min(row["bbox"][1] for row in group)
    right = max(row["bbox"][0] + row["bbox"][2] for row in group)
    lower = max(row["bbox"][1] + row["bbox"][3] for row in group)
    scores = [row.get("confidence") for row in group]
    return {
        **group[0],
        "text": _joined(group),
        "bbox": (left, top, right - left, lower - top),
        "confidence": None if any(score is None for score in scores) else min(scores),
        "separator": separator,
    }


def _joined(group: list[Row]) -> str:
    return " ".join(str(row["text"]).strip() for row in group)


def _center(row: Row) -> float:
    return row["bbox"][1] + max(1, row["bbox"][3]) / 2


def _ordered(rows: list[Row]) -> list[list[Row]]:
    from .extraction_paddle import _aligned_row_groups, _row_group_band

    groups = sorted(_aligned_row_groups(rows), key=lambda group: _row_group_band(group)[0])
    return [sorted(group, key=lambda row: row["bbox"][0]) for group in groups]
