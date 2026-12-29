"""Printed laboratory history: Testbezeichnung | Normwert | one column per date.

Practices print a new sheet that repeats the earlier examinations beside the
latest one. A value belongs to the date it stands under; an empty cell stays
empty. Only text with real column positions is read this way.
"""

from __future__ import annotations

import re

from .models import ClinicalCandidate
from .parser_common import _normalize_german_date
from .parser_lab_tables import (
    _lab_candidate,
    _lab_result_number,
    _laboratory_footnotes,
    _laboratory_name,
    without_cell_border,
    without_margin_marks,
)
from .rules import load_rules

_DATE = r"\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2})"
_HEADER_RE = re.compile(rf"^\s*Testbezeichnung\s{{3,}}(?P<norm>Normwert)\s{{3,}}(?P<dates>{_DATE}(?:\s{{2,}}{_DATE})*)\s*$")
_END_RE = re.compile(r"^\s*(?:\*\s*\d+\s*$|\*\s*Es wird|Seite\s*\d)")
_RESULT_RE = re.compile(
    r"^(?P<comparator><=|>=|<|>)?\s*(?P<number>\d+(?:[.,]\d+)?)\s*(?P<mark>\(\s*[+-]\s*\))?\s*(?P<unit>[^\d\s(].*)?$"
)
_TEXT_RESULT_RE = re.compile(r"^(?:neg\.?|pos\.?|negativ|positiv|nicht nachweisbar|nachweisbar)$", re.IGNORECASE)
_NUMBER = r"\d+(?:[.,]\d+)?"
_RANGE_RE = re.compile(rf"^({_NUMBER})\s*-\s*({_NUMBER})$")
_LIMIT_RE = re.compile(rf"^(<=|>=|<|>)\s*({_NUMBER})$")
_UNIT_ONLY_RE = re.compile(r"^(?:%|[A-Za-zµμ]+\.?/[A-Za-z0-9.]+|[A-Za-zµμ]{1,5})$")
_NO_UNIT = {"keine einheit", "ka", "ohne einheit"}


def normwert_sheet_candidates(text: str) -> tuple[list[ClinicalCandidate], str]:
    """The results of all such pages, and the text without them."""

    pages = text.split("\f")
    if not any(_HEADER_RE.match(line) for page in pages for line in page.splitlines()):
        return [], text
    # The remarks for all pages stand below the last table.
    footnotes: dict[str, str] = {}
    for page in pages:
        for marker, note in _laboratory_footnotes(page).items():
            footnotes.setdefault(marker, note)
    laboratory = _laboratory_name(text)
    candidates: list[ClinicalCandidate] = []
    remaining: list[str] = []
    panel = "Labor"
    for number, page in enumerate(pages, 1):
        found, panel = _page_candidates(page, number, panel, footnotes)
        candidates.extend(found)
        remaining.append("" if found else page)
    if not candidates:
        return [], text
    for candidate in candidates:
        candidate.normalized["laboratory_name"] = laboratory
    return candidates, "\f".join(remaining)


def _page_candidates(
    page: str, page_number: int, panel: str, footnotes: dict[str, str]
) -> tuple[list[ClinicalCandidate], str]:
    lines = page.splitlines()
    header = next(((i, m) for i, line in enumerate(lines) if (m := _HEADER_RE.match(line))), None)
    if header is None:
        return [], panel
    start, columns = header
    norm_column = columns.start("norm")
    dates = [
        (columns.start("dates") + (match.start() + match.end()) / 2, _normalize_german_date(match.group()))
        for match in re.finditer(_DATE, columns.group("dates"))
    ]
    latest = max((date for _, date in dates if date), default=None)
    pitch = min((b[0] - a[0] for a, b in zip(dates, dates[1:])), default=14.0)
    results_from = dates[0][0] - pitch / 2
    ticked = any(mark in page for mark in "√✓✔")
    found: list[ClinicalCandidate] = []
    for line in lines[start + 1 :]:
        if _END_RE.match(line):
            break
        if not line.strip():
            continue
        cells = [(m.start(), m.end(), m.group()) for m in re.finditer(r"\S+(?: \S+)*", line)]
        across = [text for left, right, text in cells if left < norm_column - 1 and right > norm_column]
        if found and across and not re.search(r"\d", line):
            # A remark below the table, read too badly to be known by its words.
            break
        if across:
            # The columns do not stand where the header puts them.
            return [], panel
        name_cells = [cell for cell in cells if cell[0] < norm_column - 1]
        result_cells = [cell for cell in cells if (cell[0] + cell[1]) / 2 >= results_from]
        norm = " ".join(text for left, right, text in cells
                        if left >= norm_column - 1 and (left + right) / 2 < results_from)
        name = without_margin_marks(" ".join(text for _, _, text in name_cells), ticked=ticked)
        if not norm and not result_cells:
            if len(re.findall(r"[^\W\d_]", name)) >= 3 and len(name) <= 80:
                panel = name
            continue
        if not re.search(r"[A-Za-zÄÖÜäöüß]", name):
            continue
        for left, right, text in result_cells:
            middle = (left + right) / 2
            distance, measured_on = min((abs(middle - centre), date) for centre, date in dates)
            if distance > pitch / 2:
                continue
            found.append(_candidate_of(
                name, norm, without_cell_border(text), measured_on, panel, page_number, line.strip(), footnotes,
                current=measured_on == latest,
            ))
    return found, panel


def _candidate_of(
    name: str, norm: str, cell: str, measured_on: str | None, panel: str, page: int,
    source: str, footnotes: dict[str, str], *, current: bool,
) -> ClinicalCandidate:
    reference, unit, low, high = _norm_of(norm)
    reasons: list[str] = []
    printed = footnotes.get(cell.replace(" ", ""), cell)
    match = _RESULT_RE.fullmatch(printed)
    number: float | None = None
    mark = ""
    if match:
        number, uncertain = _lab_result_number(match.group("number"), reference)
        if uncertain:
            # '1.379' is a thousand or not, and the norm has no decimals to tell.
            reasons.append("laboratory_number_format_requires_confirmation")
        result = f"{match.group('comparator') or ''}{match.group('number')}"
        mark = re.sub(r"[()\s]", "", match.group("mark") or "")
        own_unit = (match.group("unit") or "").strip()
        if own_unit and own_unit != unit:
            if unit is None and printed is not cell:
                unit = own_unit
            else:
                # A cell too narrow for its unit cuts it off ('<10 U/m').
                reasons.append("laboratory_unit_requires_confirmation")
                unit = unit or own_unit
    else:
        result = printed
        if not _TEXT_RESULT_RE.fullmatch(printed):
            reasons.append("laboratory_result_requires_confirmation")

    computed = None
    if number is not None and not (match and match.group("comparator")):
        if low is not None and number < low:
            computed = "low"
        elif high is not None and number > high:
            computed = "high"
        elif low is not None or high is not None:
            computed = "normal"
    if mark:
        flag = "high" if mark == "+" else "low"
        if current and computed not in {None, flag}:
            reasons.append("laboratory_marker_reference_conflict")
    elif current or computed == "normal":
        flag = computed or "unknown"
    else:
        # The sheet prints today's norm; an older result had its own.
        flag = "unknown"

    source_name = name
    name = re.sub(r"\s*-$", "", name)
    name = load_rules()["laboratory_analyte_ocr_aliases"].get(name, name)
    candidate = _lab_candidate(
        analyte=name, result_text=result, unit=unit, reference_text=None,
        measured_on=measured_on, panel=panel, page_number=page,
        source_text=source, review_reasons=tuple(reasons),
    )
    kept = [
        reason for reason in candidate.normalized["review_reasons"]
        if reason in reasons or reason != "laboratory_number_format_requires_confirmation"
    ]
    candidate.normalized.update({
        "numeric_result": number,
        "reference_text": reference,
        "reference_low": low,
        "reference_high": high,
        "abnormal_flag": flag,
        "review_reasons": kept,
        "auto_select": measured_on is not None and not kept,
        "source_analyte_name": source_name,
        "source_result_text": printed,
        "source_row": source,
        "table_layout": "normwert_history",
        "source_abnormal_marker": mark or None,
    })
    candidate.selected = candidate.normalized["auto_select"]
    if reference:
        candidate.value += f" (Referenz: {reference})"
    return candidate


def _norm_of(norm: str) -> tuple[str | None, str | None, float | None, float | None]:
    # A scan shows the closing bracket and the litre in many shapes.
    text = re.sub(r"[)}\]]+$", ")", re.sub(r"^\*\s*", "", norm).strip())
    unit = None
    trailing = re.search(r"\s*\(([^()]+)\)$", text)
    if trailing:
        text = text[: trailing.start()].strip()
        if trailing.group(1).strip().casefold() not in _NO_UNIT:
            # Reading takes the litre for a capital I.
            unit = re.sub(r"/([µμ]?)[I1|]$", r"/\1l", trailing.group(1).strip())
            unit = re.sub(r"^([uµμ])U[l1|]/", r"\1UI/", unit)
    elif _UNIT_ONLY_RE.fullmatch(text):
        return None, text, None, None
    if not text:
        return None, unit, None, None
    if match := _RANGE_RE.fullmatch(text):
        return f"{match.group(1)} - {match.group(2)}", unit, _decimal(match.group(1)), _decimal(match.group(2))
    if match := _LIMIT_RE.fullmatch(text):
        limit = _decimal(match.group(2))
        text = f"{match.group(1)} {match.group(2)}"
        return (text, unit, None, limit) if match.group(1).startswith("<") else (text, unit, limit, None)
    # Norms by age or risk are named, not calculated with.
    inner = re.search(r"(?<=\d )(?:[A-Za-zµμ]+/[A-Za-z]+)", text)
    return text, unit or (inner.group() if inner else None), None, None


def _decimal(number: str) -> float:
    return float(number.replace(",", "."))
