"""English laboratory reports: Biomarker | Result | Units | Reference range.

One file may hold several examinations, so every page is read with the
collection date printed on it, never with a date from a remark. The reference
cell is several lines high and centred on its row; its lines are handed out so
that no remark is torn apart and every row stays in the middle of its cell.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import re

from .models import ClinicalCandidate
from .parser_lab_tables import _lab_candidate
from .rules import load_rules

_HEADER_RE = re.compile(
    r"^\s*(?:Bio)?marker\s{3,}(?P<result>Result)\s{3,}(?P<unit>Units?|Measure)\s{3,}(?P<reference>Reference\b.*)$",
    re.IGNORECASE,
)
_ROW_RE = re.compile(
    r"^ {0,3}(?P<name>\S.*?)\s{2,}(?:(?P<mark>!)\s+)?"
    r"(?P<result>(?:[<>]=?|=>|=<|[≤≥])?\s?\d+(?:\.\d+)?)(?P<rest>\s{2,}\S.*)?$"
)
_COLLECTED_RE = re.compile(r"Sample collection time:\s*(?P<a>\d{1,2})/(?P<b>\d{1,2})/(?P<year>\d{4})", re.IGNORECASE)
_SLASH_DATE_RE = re.compile(r"(?<![\d/])(\d{1,2})/(\d{1,2})/\d{4}(?![\d/])")
_END_RE = re.compile(r"^\s*(?:This report is automated|REPORT SYMBOLS|Results date and time|!\s+- this symbol)", re.IGNORECASE)
_NOTE_RE = re.compile(r"^(?:please note|results? (?:from|should)|intra-|continuous|[A-Za-z]+ results should)", re.IGNORECASE)
_NOTE_END_RE = re.compile(r"\d{1,2}[/.]\d{1,2}[/.]\d{4}\s*$")
_NUMBER = r"\d+(?:\.\d+)?"
_RANGE_RE = re.compile(rf"(?<![\d.])({_NUMBER})\s*[-–]\s*({_NUMBER})(?![\d.]|\s*[ap]m\b)", re.IGNORECASE)
_LIMIT_RE = re.compile(rf"(?:[<>]=?|=[<>]|[≤≥])\s*{_NUMBER}")
_BARE_RANGE_RE = re.compile(rf"^{_NUMBER}\s*[-–]\s*{_NUMBER}$")
_AGE_RE = re.compile(r"(?:[<>]\s*)?\d+(?:\s*[-–]\s*\d+)?\s*years?(?:\s+old)?\s*:?", re.IGNORECASE)
_LABORATORY_RE = re.compile(
    r"\b([A-Z][\w&'’-]*(?: [A-Z][\w&'’-]*)* (?:Pathology|Laborator(?:y|ies)|Diagnostics) (?:Limited|Ltd\.?|LLP))\b"
)


@dataclass
class _Row:
    name: str
    mark: bool
    result: str
    unit: str | None
    panel: str
    source: str
    before: list[str] = field(default_factory=list)
    beside: str = ""
    after: list[str] = field(default_factory=list)


def biomarker_sheet_candidates(text: str) -> tuple[list[ClinicalCandidate], str]:
    """The results of all such pages, and the text without them."""

    pages = text.split("\f")
    if not any(_HEADER_RE.match(line) for page in pages for line in page.splitlines()):
        return [], text
    day_first = _day_first(text)
    laboratory = _LABORATORY_RE.search(text)
    candidates: list[ClinicalCandidate] = []
    remaining: list[str] = []
    panel = "Labor"
    for number, page in enumerate(pages, 1):
        rows, panel = _page_rows(page, panel)
        if not rows:
            # Between such pages stand leaflets with a link and nothing clinical.
            remaining.append(page if len("".join(page.split())) > 300 else "")
            continue
        remaining.append("")
        measured_on, certain = _collection_date(page, day_first)
        for row in rows:
            candidate = _candidate_of(row, number, measured_on, certain)
            candidate.normalized["laboratory_name"] = laboratory.group(1) if laboratory else None
            candidates.append(candidate)
    if not candidates:
        return [], text
    return candidates, "\f".join(remaining)


def _day_first(text: str) -> bool | None:
    dates = [(int(a), int(b)) for a, b in _SLASH_DATE_RE.findall(text)]
    if any(a > 12 for a, _ in dates) and not any(b > 12 for _, b in dates):
        return True
    if any(b > 12 for _, b in dates) and not any(a > 12 for a, _ in dates):
        return False
    return None


def _collection_date(page: str, day_first: bool | None) -> tuple[str | None, bool]:
    match = _COLLECTED_RE.search(page)
    if match is None:
        return None, False
    first, second = int(match.group("a")), int(match.group("b"))
    day, month = (second, first) if day_first is False else (first, second)
    if not (1 <= month <= 12 and 1 <= day <= 31):
        return None, False
    return f"{match.group('year')}-{month:02d}-{day:02d}", day_first is not None or first == second


def _page_rows(page: str, panel: str) -> tuple[list[_Row], str]:
    lines = page.splitlines()
    header = next(((i, m) for i, line in enumerate(lines) if (m := _HEADER_RE.match(line))), None)
    if header is None:
        return [], panel
    start, columns = header
    unit_column = columns.start("unit")
    # The heading of the last column is centred too: its cells begin further left.
    reference_column = unit_column + len(columns.group("unit")) + 6
    rows: list[_Row] = []
    gaps: list[list[str]] = [[]]
    for line in lines[start + 1 :]:
        if _END_RE.match(line):
            break
        content = line.strip()
        indent = len(line) - len(line.lstrip())
        row = _ROW_RE.match(line)
        if row and row.start("result") < unit_column:
            unit, beside = None, ""
            for cell in re.finditer(r"\S+(?: \S+)*", row.group("rest") or ""):
                if row.start("rest") + cell.start() < reference_column and unit is None and not beside:
                    unit = cell.group()
                else:
                    beside = f"{beside} {cell.group()}".strip()
            rows.append(_Row(row.group("name"), bool(row.group("mark")), row.group("result").strip(),
                             unit, panel, content, beside=beside))
            gaps.append([])
        elif content and indent <= 3:
            if rows and content.startswith("("):
                rows[-1].name += f" {content}"
        elif content and indent < unit_column:
            half = len(content) // 2
            panel = content[:half] if len(content) % 2 == 0 and content[:half] == content[half:] else content
        else:
            gaps[-1].append(re.sub(r"\s+", " ", content))
    _hand_out(rows, gaps)
    return rows, panel


def _hand_out(rows: list[_Row], gaps: list[list[str]]) -> None:
    """Split the lines between two rows so that rows stand amid their cells."""

    if not rows:
        return
    # State: lines above the current row -> (cost, how the gaps were split).
    while gaps[0] and not gaps[0][0]:
        gaps[0].pop(0)
    states: dict[int, tuple[float, list[int]]] = {len(gaps[0]): (0.0, [])}
    for index in range(len(rows)):
        gap = gaps[index + 1]
        last = index == len(rows) - 1
        # A remark belongs to the cell it began in, up to its date.
        least, inside = 0, bool(_NOTE_RE.match(rows[index].beside))
        most = len(gap)
        begun = settled = 0
        for position, line in enumerate(gap):
            if _NOTE_RE.match(line):
                inside, begun, settled = True, position, least
            if inside:
                least = position + 1
                if _NOTE_END_RE.search(line):
                    inside = False
        if inside and not last and _NOTE_END_RE.search(rows[index + 1].beside):
            # The remark ends beside the next row, so it began in that cell.
            least, most = settled, begun
        following: dict[int, tuple[float, list[int]]] = {}
        for above, (cost, splits) in states.items():
            has_range = any(_RANGE_RE.search(line) for line in (
                rows[index].beside, *gaps[index][len(gaps[index]) - above:]))
            for split in [len(gap)] if last else range(least, most + 1):
                if 0 < split < len(gap) and _continues(gap[split - 1], gap[split]):
                    continue
                uneven = split - above
                # A row stands a little above the middle; blank lines get lost.
                penalty = {-1: 0.8, 0: 0.0, 1: 0.3, 2: 0.8}.get(uneven, float(abs(uneven)))
                # A cell opens with its range: a second one opens the next cell.
                if has_range:
                    penalty += 3 * sum(bool(_BARE_RANGE_RE.match(line)) for line in gap[:split])
                penalty += 3 * sum(bool(_BARE_RANGE_RE.match(line)) for line in gap[split + 1 :])
                rest = len(gap) - split
                option = (cost + penalty, [*splits, split])
                if rest not in following or option[0] < following[rest][0]:
                    following[rest] = option
        states = following
    _, splits = min(states.values(), key=lambda state: state[0])
    rows[0].before = [line for line in gaps[0] if line]
    for index, split in enumerate(splits):
        gap = gaps[index + 1]
        rows[index].after = [line for line in gap[:split] if line]
        if index + 1 < len(rows):
            rows[index + 1].before = [line for line in gap[split:] if line]


def _continues(line: str, following: str) -> bool:
    return bool(re.search(r"(?:[-–:]|[ap]m)$", line) or re.fullmatch(_NUMBER, following))


def _candidate_of(row: _Row, page: int, measured_on: str | None, certain: bool) -> ClinicalCandidate:
    lines = [*row.before, *([row.beside] if row.beside else []), *row.after]
    note_at = next(
        (i for i, line in enumerate(lines) if _NOTE_RE.match(line)
         or (len(line) > 24 and not line.endswith(":") and not re.search(r"\d", line))),
        len(lines),
    )
    reference = " ".join(lines[:note_at]) or None
    note = " ".join(lines[note_at:]) or None
    source_name = row.name
    name = re.sub(r"\s*[*ᴿ]+$", "", source_name)
    name = re.sub(r"\s*\((?:Venous|Capillary)\)$", "", name)
    name = load_rules()["laboratory_analyte_ocr_aliases"].get(name, name)
    result = row.result.replace("=>", ">=").replace("=<", "<=").replace("≥", ">=").replace("≤", "<=")
    result = re.sub(r"\s+", "", result)

    low, high = _single_range(reference)
    number = float(re.sub(r"^[<>=]+", "", result))
    exact = result[0].isdigit()
    computed = None
    if exact and low is not None and high is not None:
        computed = "low" if number < low else "high" if number > high else "normal"
    reasons: list[str] = [] if certain or measured_on is None else ["laboratory_date_requires_confirmation"]
    if computed is None:
        flag = "abnormal" if row.mark else "unknown"
    elif row.mark == (computed != "normal"):
        flag = computed
    else:
        # The laboratory's own mark and the range read here disagree.
        flag = "abnormal" if row.mark else "unknown"
        reasons.append("laboratory_marker_reference_conflict")

    candidate = _lab_candidate(
        analyte=name, result_text=result, unit=row.unit, reference_text=None,
        measured_on=measured_on, panel=row.panel, page_number=page,
        source_text=row.source, review_reasons=tuple(reasons),
    )
    kept = [r for r in candidate.normalized["review_reasons"] if r != "laboratory_number_format_requires_confirmation"]
    candidate.normalized.update({
        # This report writes decimals with a point: '1.379' is no thousand.
        "numeric_result": number,
        "reference_text": reference,
        "reference_low": low,
        "reference_high": high,
        "abnormal_flag": flag,
        "review_reasons": kept,
        "auto_select": measured_on is not None and not kept,
        "source_analyte_name": source_name,
        "source_row": row.source,
        "table_layout": "biomarker_sheet",
        "source_abnormal_marker": "!" if row.mark else None,
    })
    if note:
        candidate.normalized["interpretation_note"] = note
    if reference:
        candidate.value += f" (Referenz: {reference})"
    return candidate


def _single_range(reference: str | None) -> tuple[float | None, float | None]:
    """The norm, when the cell names exactly one; groups by age or risk are not it."""

    text = _AGE_RE.sub(" ", reference or "")
    ranges = _RANGE_RE.findall(text)
    if len(ranges) != 1 or _LIMIT_RE.search(text):
        return None, None
    low, high = float(ranges[0][0]), float(ranges[0][1])
    return (low, high) if low <= high else (None, None)
