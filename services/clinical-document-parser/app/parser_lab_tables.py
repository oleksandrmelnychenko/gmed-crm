from __future__ import annotations

import re
from typing import Any

from .models import ClinicalCandidate
from .naming import labelled_dates
from .parser_common import (
    Section,
    _candidate,
    _heading_key,
    _lab_cells,
    _normalize_german_date,
    _parse_localized_number,
)


LAB_RESULT_RE = re.compile(
    r"^(?P<comparator><=|>=|<|>|=)?\s*(?P<number>[+-]?(?:\d{1,3}(?:[. ]\d{3})+|\d+)(?:,\d+)?|[+-]?\d+\.\d+)\s*(?P<marker>[*↑↓]|\(\s*[+-]\s*\))?$"
)


LAB_TEXT_RESULT_RE = re.compile(
    r"^(?:neg\.?|pos\.?|negativ|positiv|reaktiv|nicht\s+nachweisbar|nachweisbar|normal|unauff[aä]llig)$",
    re.IGNORECASE,
)


LAB_REFERENCE_RANGE_RE = re.compile(
    r"(?P<low>[+-]?[\d.,]+)\s*(?:-|–|—|bis)\s*(?P<high>[+-]?[\d.,]+)",
    re.IGNORECASE,
)


LAB_REFERENCE_LIMIT_RE = re.compile(r"(?P<comparator><=|>=|<|>)\s*(?P<number>[+-]?[\d.,]+)")


LAB_REFERENCE_WORD_LIMIT_RE = re.compile(
    r"^(?P<direction>ab|bis)\s+(?P<number>\d+(?:[.,]\d+)?)$", re.IGNORECASE
)


LAB_DATE_RE = re.compile(
    r"(?:Untersuchung|Labor(?:befund)?|Befund|Entnahme)\s+(?:vom|am)\s+(?P<date>\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))(?!\d)",
    re.IGNORECASE,
)


# Matched against lower-case text without diacritics.
LAB_SAMPLE_DATE_LABEL_RE = re.compile(
    r"(?:proben?|blut|material)?-?(?:entnahme|abnahme)(?:datum|zeitpunkt)?|sample date|collected(?: on)?|date collected"
)


LAB_RECEIPT_DATE_LABEL_RE = re.compile(
    r"(?:proben?|material|labor)?-?eingang(?:s?datum)?|received(?: on)?|date received"
)


# The day of the sample first, the day of its receipt second, as above.
_RUSSIAN_DATE_LABELS = tuple(
    re.compile(rf"(?:{label})[^\d\n]{{0,30}}(\d{{1,2}}\.\d{{1,2}}\.(?:\d{{4}}|\d{{2}}))(?!\d)", re.IGNORECASE)
    for label in (
        r"дата\s+(?:взятия|забора|сбора)|(?:взятие|забор)\s+(?:материала|биоматериала|крови|образца)",
        r"дата\s+(?:поступления|регистрации)|(?:материал|образец)\s+(?:получен|поступил)",
    )
)


LAB_COLUMN_DATE_RE = re.compile(
    r"(?<!\d)(?P<date>\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))(?!\d)"
)


LAB_NARRATIVE_VALUE_RE = re.compile(
    r"(?P<analyte>H[aä]moglobin(?:\s*\(Hb\))?|H[aä]matokrit|Thrombozyten|"
    r"Leukozyten|CRP|INR|PTT|TPZ)\s*:?[ \t]*"
    r"(?P<comparator><=|>=|<|>|=)?\s*(?P<number>[+-]?\d+\.\d+|[+-]?(?:\d{1,3}(?:[. ]\d{3})+|\d+)(?:,\d+)?)"
    r"[ \t]*(?P<unit>g/L|g/dl|mg/L|mg/dl|/nL|/nl|/μL|/µL|%|s)?",
    re.IGNORECASE,
)


_DATED_NORMWERT_ANALYTE_HEADER_RE = re.compile(
    r"^(?:Testbezeichnung|Bezeichnung|Parameter|Messwert|Messgr(?:ö|oe|o)(?:ß|ss)e|Analyt|Untersuchung)\b",
    re.IGNORECASE,
)


_DATED_NORMWERT_REFERENCE_HEADER_RE = re.compile(
    r"\b(?:Normwert|Normbereich|Referenzbereich|Toleranz)\b",
    re.IGNORECASE,
)


_VERTICAL_LAB_VALUE_HEADER_RE = re.compile(r"\b(?:Wert|Ergebnis)\b", re.IGNORECASE)


def _dated_normwert_table_header(page: str) -> tuple[str | None, int]:
    """Return ``(date, end_line_index)`` for a compact single-date German lab header.

    Native and scanned lab forms often carry a clinic letterhead and patient
    block above the table header, and scans frequently OCR the header columns
    across separate lines (for example ``Testbezeichnung``, then the date, then
    ``Normwert``). Scan up to the first 24 non-empty lines to locate the table
    header, then inspect only the compact header block starting at the analyte
    column label so birth/letterhead dates above or print dates in the footer
    cannot be mistaken for the specimen/result date.
    """

    nonempty_lines: list[tuple[int, str]] = []
    for raw_index, raw_line in enumerate(page.splitlines()):
        line = raw_line.strip()
        if not line:
            continue
        if _heading_key(line).startswith(("ausdru", "seite")):
            break
        nonempty_lines.append((raw_index, line))
        if len(nonempty_lines) == 24:
            break

    for position, (_, line) in enumerate(nonempty_lines):
        analyte_match = _DATED_NORMWERT_ANALYTE_HEADER_RE.search(line)
        if analyte_match is None:
            continue
        window_entries: list[tuple[int, str]] = [nonempty_lines[position]]
        for offset in range(1, 4):
            current_window = "\n".join(text for _, text in window_entries)
            current_dates = list(
                LAB_COLUMN_DATE_RE.finditer(current_window, analyte_match.start())
            )
            if len(current_dates) > 1:
                break
            if (
                len(current_dates) == 1
                and _DATED_NORMWERT_REFERENCE_HEADER_RE.search(current_window)
            ):
                break
            next_pos = position + offset
            if next_pos >= len(nonempty_lines):
                break
            _, candidate_line = nonempty_lines[next_pos]
            if (
                LAB_REFERENCE_RANGE_RE.search(candidate_line)
                or LAB_REFERENCE_LIMIT_RE.search(candidate_line)
                or _looks_like_lab_panel_heading(candidate_line)
            ):
                break
            window_entries.append(nonempty_lines[next_pos])

        window_text = "\n".join(text for _, text in window_entries)
        if _VERTICAL_LAB_VALUE_HEADER_RE.search(window_text):
            continue
        if not _DATED_NORMWERT_REFERENCE_HEADER_RE.search(window_text):
            continue
        date_matches = list(
            LAB_COLUMN_DATE_RE.finditer(window_text, analyte_match.start())
        )
        if len(date_matches) != 1:
            continue
        normalized = _normalize_german_date(date_matches[0].group("date"))
        if normalized is not None:
            return normalized, window_entries[-1][0]
    return None, -1


def _dated_normwert_table_date(page: str) -> str | None:
    """Return the result-column date from a compact German lab-table header."""

    date_value, _ = _dated_normwert_table_header(page)
    return date_value


def _laboratory_date(text: str) -> str | None:
    """The day of the sample; the day it reached the laboratory where none is given.

    A report prints «Probenentnahme: keine Angabe» when the practice did not note
    the time. Several different days in one file belong to several reports, so
    none of them is assumed.
    """

    match = LAB_DATE_RE.search(text)
    if match:
        return _normalize_german_date(match.group("date"))
    for labels in (LAB_SAMPLE_DATE_LABEL_RE, LAB_RECEIPT_DATE_LABEL_RE):
        dates = labelled_dates(text, labels)
        if dates:
            return next(iter(dates)).isoformat() if len(dates) == 1 else None
    for pattern in _RUSSIAN_DATE_LABELS:
        days = {_normalize_german_date(day) for day in pattern.findall(text)}
        if days:
            return days.pop() if len(days) == 1 else None
    return None


def _laboratory_name(text: str) -> str | None:
    """Extract an explicit laboratory organisation without using section titles."""

    generic_heading = re.compile(
        r"^(?:labor(?:befund|bericht|werte|ergebnisse?)?|laboratorium|"
        r"labormedizin|klinische\s+chemie)(?:\s+(?:vom|am)\b.*)?\s*:?$",
        re.IGNORECASE,
    )
    organisation_marker = re.compile(
        r"(?:\b(?:labor(?:atorium)?|labormedizin|mvz|synlab|ladr|amedes)\b|"
        r"institut\s+f[uü]r\s+(?:laboratoriumsmedizin|klinische\s+chemie))",
        re.IGNORECASE,
    )
    legal_form = re.compile(r"\b(?:GmbH|AG|e\.\s*V\.|MVZ)\b", re.IGNORECASE)
    candidates: list[tuple[int, int, str]] = []
    first_page = text.split("\f", 1)[0]
    for index, raw_line in enumerate(first_page.splitlines()[:80]):
        line = re.sub(r"\s+", " ", raw_line).strip(" \t|•·")
        if not 3 <= len(line) <= 160 or generic_heading.fullmatch(line):
            continue
        if not organisation_marker.search(line):
            continue
        if re.search(r"\b(?:Parameter|Ergebnis|Referenzbereich|Messwert)\b", line, re.IGNORECASE):
            continue
        if re.search(r"\bLabor\s+Becker\b", line, re.IGNORECASE):
            # Becker footers often append the legal form, contact channels,
            # address and accreditation text to the same OCR line. Keep the
            # stable organisation name used by the provider catalogue.
            line = "Labor Becker"
        score = 20 - min(index, 20)
        if re.search(r"\b(?:SYNLAB|LADR|amedes)\b", line, re.IGNORECASE):
            score += 40
        if legal_form.search(line):
            score += 20
        if re.search(r"\b(?:Institut|Zentrum|Klinik|Praxis)\b", line, re.IGNORECASE):
            score += 10
        candidates.append((score, -index, line))
    name = max(candidates, default=(0, 0, ""))[2]
    return name or None


def _lab_reference(value: str) -> tuple[float | None, float | None]:
    compact = value.strip().strip("()[] ")
    range_match = LAB_REFERENCE_RANGE_RE.search(compact)
    if range_match:
        return (
            _parse_localized_number(range_match.group("low")),
            _parse_localized_number(range_match.group("high")),
        )
    limit_match = LAB_REFERENCE_LIMIT_RE.search(compact)
    if not limit_match:
        word_limit = LAB_REFERENCE_WORD_LIMIT_RE.fullmatch(compact)
        if word_limit:
            number = _parse_localized_number(word_limit.group("number"))
            return (None, number) if word_limit.group("direction").casefold() == "bis" else (number, None)
        return None, None
    number = _parse_localized_number(limit_match.group("number"))
    if limit_match.group("comparator").startswith("<"):
        return None, number
    return number, None


def _lab_abnormal_flag(
    result: float | None,
    comparator: str | None,
    reference_low: float | None,
    reference_high: float | None,
    explicit_marker: str | None,
) -> str:
    compact_marker = (explicit_marker or "").replace(" ", "")
    if compact_marker == "(+)" or compact_marker == "↑":
        return "high"
    if compact_marker == "(-)" or compact_marker == "↓":
        return "low"
    if compact_marker:
        return "abnormal"
    if result is None or comparator in {"<", ">", "<=", ">="}:
        return "unknown"
    if reference_low is not None and result < reference_low:
        return "low"
    if reference_high is not None and result > reference_high:
        return "high"
    if reference_low is not None or reference_high is not None:
        return "normal"
    return "unknown"


def _looks_like_lab_unit(value: str) -> bool:
    compact = value.strip().strip("()[] ")
    return bool(
        re.fullmatch(
            r"(?:%|s|sec|fl|fL|pg|pg/Ery|g|mg|ng|µg|μg|ug|"
            r"pmol|µmol|μmol|mmol|mol|U|IU|I\.E\.|G|T|mmol/mol(?:\s*Hb)?|"
            r"(?:Mio\.?|Tsd\.?)?/(?:nl|nL|pl|pL|ul|µl|μl)|"
            r"ml/min(?:/1[.,]73m2)?|"
            r"(?:AU|m?IU|m?IE|g|mg|ng|pg|µg|μg|ug|pmol|µmol|μmol|mmol|mol|"
            r"U|IU|[uµμ]UI|µIU|μIU|G|T)/(?:l|L|I|dl|ml))",
            compact,
            re.IGNORECASE,
        )
    )


def _looks_like_lab_sidebar_noise(value: str) -> bool:
    lowered = value.casefold().strip()
    return bool(
        "@" in lowered
        or re.search(r"\b(?:dr\.|facharzt|fachärzt|klinik|telefon|sekretariat)\b", lowered)
        or re.search(r"\b(?:t|f)\s*\d{3,}[/-]", lowered)
    )


LAB_PANEL_HEADING_RE = re.compile(
    r"^(?:kleines\s+|gro(?:ß|ss)es\s+)?blutbild$|"
    r"^(?:differen[tz]ial\s*-?\s*blutbild\s+(?:absolut|relativ)|diabetologie|"
    r"eiwei(?:ß|ss)[-\s]+elektrophorese|vitamine|"
    r"hämatologie|klinische\s+chemie|enzyme|leberwerte|nierenfunktion|"
    r"gerinnung|immunsystem|immunologie|impftiter|serologie|infektionsserologie|"
    r"sonstiges|stoffwechsel|wasser\s*[-/](?:\s*[-/])?\s*elektrolythaushalt|elektrolyte|"
    r"lipid(?:e|status)|schilddrüse|entzündung|pankreas|hormone|(?:auto)?antikörper|"
    r"spurenelemente|"
    r"(?:herz|nieren|leber|entzündungs|gerinnungs|tumor|eisen|knochen|fett)"
    r"(?:parameter|werte|marker|stoffwechsel))$",
    re.IGNORECASE,
)


LAB_ROW_LEADING_ARTIFACT_RE = re.compile(
    r"^(?:[/\\|!√✓☑•.,:'`]|[NV]){1,3}$",
    re.IGNORECASE,
)


LAB_INTERPRETATION_ROW_RE = re.compile(
    r"^(?:"
    r"grenzwertig|abkl[aä]rungsbed[uü]rftig|"
    r"(?:e?erh[oö]t)|niedrig|mittel|hoch|graubereich|mangel|toxischer\s+bereich|"
    r"bei\s+(?:(?:sehr|besonders)\s+)?(?:niedrigem|moderatem|hohem)\s+risiko"
    r")$",
    re.IGNORECASE,
)


MAX_LAB_INTERPRETATION_NOTE_CHARS = 4000


LAB_STATUS_CELL_RE = re.compile(r"^(?:S{1,6}|E|M|MS|WSSWSSS)$")


def _looks_like_lab_panel_heading(value: str) -> bool:
    return bool(LAB_PANEL_HEADING_RE.fullmatch(value.strip().rstrip(":")))


LAB_LEADING_FLAG_RE = re.compile(r"^(?P<marker>[↑↓])\s*(?P<result>(?:<=|>=|<|>|=)?\s*[+-]?\d[\d., ]*)$")


_MARGIN_MARK_RE = re.compile(r"^(?:[√✓✔☑☒→➔►]|[-–—=.\s]*[-–—=]\.?\s?>|[-–—=]\s?\.\s?>)+\s*")
_MARGIN_DIGIT_RE = re.compile(r"^\d\s+(?=[^\W\d_]{4,})")
_MARGIN_TICK_RE = re.compile(r"^[Vv]\s+(?=[^\W_]{2,})")
_CELL_BORDER_RE = re.compile(r"^[Il|!]\s+(?=(?:<=|>=|<|>)?\s*\d)|(?<=\d)\s+\|$")


def without_margin_marks(name: str, *, ticked: bool = False) -> str:
    """An analyte name without the ticks and arrows a reader wrote beside it.

    A tick is often read as «V». Only on a sheet that shows real ticks is a
    single leading «V» taken for one.
    """
    cleaned = _MARGIN_DIGIT_RE.sub("", _MARGIN_MARK_RE.sub("", name.strip()))
    if ticked:
        cleaned = _MARGIN_TICK_RE.sub("", cleaned)
    return cleaned if any(character.isalpha() for character in cleaned) else name


def without_cell_border(result: str) -> str:
    """A result without the table line that was read as a letter («I 36.8»)."""
    return _CELL_BORDER_RE.sub("", result.strip())


def _lab_result_cell(value: str) -> str:
    """Return a result cell with its printed flag behind the number.

    Laboratories print the arrow on either side (``↑ 85`` or ``85 ↑``). Only
    out-of-range results carry one, so an unread arrow loses exactly those.
    """

    compact = without_cell_border(value)
    flagged = LAB_LEADING_FLAG_RE.fullmatch(compact)
    return f"{flagged.group('result').strip()} {flagged.group('marker')}" if flagged else compact


LAB_MATERIAL_LINE_RE = re.compile(
    r"^(?:(?:vorhandene[sn]?|eingesandte[sn]?)\s+)?(?:untersuchungs|proben)?material(?:ien)?\b", re.IGNORECASE
)


def _is_lab_result_row(line: str) -> bool:
    """One analyte with its result and reference in separate table cells."""

    cells = _lab_cells(line)
    if len(cells) < 3 or not any(character.isalpha() for character in cells[0]):
        return False
    result_index = next(
        (
            index
            for index, cell in enumerate(cells[1:], start=1)
            if LAB_RESULT_RE.fullmatch(_lab_result_cell(cell)) or LAB_TEXT_RESULT_RE.fullmatch(cell)
        ),
        None,
    )
    return result_index is not None and any(
        LAB_REFERENCE_RANGE_RE.search(cell) or LAB_REFERENCE_LIMIT_RE.search(cell)
        for cell in cells[result_index + 1 :]
    )


def _is_lab_table_preamble(line: str) -> bool:
    """Material list or panel heading printed between a form field and its table."""

    return bool(LAB_MATERIAL_LINE_RE.match(line.strip())) or _looks_like_lab_panel_heading(line)


def _looks_like_lab_interpretation_row(value: str) -> bool:
    """Return true for reference legends that are not measured analytes."""

    normalized = " ".join(value.strip().strip(":").split())
    return bool(LAB_INTERPRETATION_ROW_RE.fullmatch(normalized))


def _normalized_lab_unit(value: str) -> str | None:
    """Return a canonical unit from one OCR cell or embedded cell token."""

    for token in (value, *re.split(r"\s+", value.strip())):
        raw = token.strip().strip("()[]~ ")
        if not raw or LAB_STATUS_CELL_RE.fullmatch(raw):
            continue
        aliases = {
            "mmoll": "mmol/l",
            "u/i": "U/l",
            "u/": "U/l",
            "tsnd/μl": "Tsd./μl",
            "tsnd/µl": "Tsd./µl",
            "mu/l": "mU/l",
            "mu/i": "mU/l",
            "iu/": "IU/l",
        }
        alias = aliases.get(raw.casefold())
        if alias:
            return alias
        if _looks_like_lab_unit(raw):
            if raw.endswith("/I"):
                return f"{raw[:-1]}l"
            return raw
    return None


def _lab_unit_from_cells(cells: list[str]) -> str | None:
    return next(
        (unit for cell in cells if (unit := _normalized_lab_unit(cell)) is not None),
        None,
    )


def _lab_reference_from_cells(
    cells: list[str],
    *,
    analyte: str,
    inherited_unit: str | None,
) -> str | None:
    compact = " ".join(cell.strip() for cell in cells if cell.strip())
    if not compact:
        return None
    range_match = LAB_REFERENCE_RANGE_RE.search(compact)
    if range_match:
        return f"{range_match.group('low')} - {range_match.group('high')}"
    limit_match = LAB_REFERENCE_LIMIT_RE.search(compact)
    if limit_match:
        return f"{limit_match.group('comparator')} {limit_match.group('number')}"
    bis_match = re.search(r"\bbis\s*(?P<number>[+-]?[\d.,]+)", compact, re.IGNORECASE)
    if bis_match:
        return f"<= {bis_match.group('number')}"

    numbers = re.findall(r"(?<![\w])([+-]?\d+(?:[.,]\d+)?)", compact)
    # In the source table a narrow ``>`` glyph in the percent-index row is
    # recognized as ``1``. This correction is intentionally constrained to
    # the exact index/reference shape; otherwise two numbers remain a range.
    if (
        inherited_unit == "%"
        and "index" in analyte.casefold()
        and len(numbers) == 2
        and numbers[0] == "1"
        and compact.strip().endswith(")")
    ):
        return f"> {numbers[1]}"
    if len(numbers) >= 2:
        return f"{numbers[0]} - {numbers[1]}"
    return None


LAB_FOOTNOTE_MARKER_RE = re.compile(r"^\*\d{1,2}$")


LAB_FOOTNOTE_RESULT_RE = re.compile(
    r"^(?P<result>(?:<=|>=|<|>)?\s*[+-]?\d+(?:[.,]\d+)?)\s*(?P<unit>[^\d\s].*)?$"
)


def _laboratory_footnotes(page: str) -> dict[str, str]:
    """Map a lone footnote marker line ('*1') to the text line below it."""

    lines = [line.strip() for line in page.splitlines() if line.strip()]
    footnotes: dict[str, str] = {}
    for index, line in enumerate(lines[:-1]):
        following = lines[index + 1]
        if (
            LAB_FOOTNOTE_MARKER_RE.fullmatch(line)
            and not LAB_FOOTNOTE_MARKER_RE.fullmatch(following)
            and len(_lab_cells(following)) == 1
        ):
            footnotes.setdefault(line, following)
    return footnotes


def _is_lab_reference_cell(value: str) -> bool:
    return bool(
        LAB_REFERENCE_RANGE_RE.search(value) or LAB_REFERENCE_LIMIT_RE.search(value)
    )


def _normwert_precedes_date(page: str) -> bool | None:
    """Return whether the reference column header comes before the date.

    'Testbezeichnung  Normwert  03.02.26' is name, reference, result;
    'Testbezeichnung / 07.01.26 / Normwert' is name, result, reference.
    """

    lines = [line.strip() for line in page.splitlines() if line.strip()]
    start = next(
        (
            index
            for index, line in enumerate(lines[:40])
            if _DATED_NORMWERT_ANALYTE_HEADER_RE.match(line)
        ),
        None,
    )
    if start is None:
        return None
    window = "\n".join(lines[start : start + 4])
    reference = re.search(
        r"\b(?:normwert|normbereich|referenzbereich|referenz|norm)\b", window, re.IGNORECASE
    )
    date = LAB_COLUMN_DATE_RE.search(window)
    if reference is None or date is None:
        return None
    return reference.start() < date.start()


def _normwert_column_lab_row(
    cells: list[str],
    metadata_headers: list[str],
    footnotes: dict[str, str],
) -> tuple[str, str, str | None, str | None, tuple[str, ...]] | None:
    """Parse 'Testbezeichnung | Normwert | <date>' rows by their header order.

    Without a unit a reference such as '<= 0.5' also reads as a result, so the
    column order decides. A footnote marker in the result cell ('*1') takes
    the footnote text below the table ('<0.4 Index').
    """

    header_keys = [_heading_key(header) for header in metadata_headers]
    if (
        len(cells) != 3
        or len(header_keys) != 2
        or header_keys[1] not in {"norm", "normwert", "normbereich", "referenz", "referenzbereich"}
    ):
        return None
    analyte = cells[0].strip(" -*•")
    # OCR reads a table rule as '|' and drops the comparator space ('<=200').
    reference_cell = re.sub(r"^(<=|>=|<|>)\s*", r"\1 ", cells[1].strip(" |[]{}"))
    result_text = cells[2].strip(" |[]{}")
    if (
        not any(character.isalpha() for character in analyte)
        or not _is_lab_reference_cell(reference_cell)
    ):
        return None
    reasons: tuple[str, ...] = ()
    unit: str | None = None
    is_marker = bool(LAB_FOOTNOTE_MARKER_RE.fullmatch(result_text))
    footnote = footnotes.get(result_text) if is_marker else None
    if is_marker and footnote is None:
        reasons = ("laboratory_result_requires_confirmation",)
    elif footnote is not None:
        match = LAB_FOOTNOTE_RESULT_RE.fullmatch(footnote)
        footnote_unit = (match.group("unit") or "").strip() if match else ""
        if match and (
            not footnote_unit
            or footnote_unit.casefold() == "index"
            or _looks_like_lab_unit(footnote_unit)
        ):
            result_text = re.sub(r"\s+", "", match.group("result"))
            unit = footnote_unit or None
        else:
            result_text = footnote
            reasons = ("laboratory_result_requires_confirmation",)
    elif not (
        LAB_RESULT_RE.fullmatch(result_text) or LAB_TEXT_RESULT_RE.fullmatch(result_text)
    ):
        return None
    return analyte, result_text, unit, reference_cell, reasons


def _structured_single_date_lab_row(
    cells: list[str],
    *,
    inherited_unit: str | None = None,
) -> tuple[str, str, str | None, str | None] | None:
    """Parse an unambiguous one-result row independently of column order.

    The grammar requires the result immediately after the analyte. Reference
    bounds and the unit may be split across multiple OCR cells, but no result
    is inferred from a later numeric cell.
    """

    while (
        len(cells) >= 3
        and len(cells[0].strip()) <= 2
        and not any(character.isdigit() for character in cells[0])
        and any(character.isalpha() for character in cells[1])
    ):
        cells = cells[1:]
    if len(cells) < 2:
        return None
    analyte = cells[0].strip(" -*•")
    if (
        not analyte
        or len(analyte) > 160
        or not any(character.isalpha() for character in analyte)
        or _looks_like_lab_interpretation_row(analyte)
    ):
        return None
    result_text = cells[1].strip(" |[]{}")
    if not (
        LAB_RESULT_RE.fullmatch(result_text)
        or LAB_TEXT_RESULT_RE.fullmatch(result_text)
    ):
        return None

    explicit_unit = _lab_unit_from_cells(cells[2:])
    may_inherit_unit = bool(
        inherited_unit
        and (re.match(r"^\d{1,2}:\d", analyte) or "index" in analyte.casefold())
    )
    unit = explicit_unit or (inherited_unit if may_inherit_unit else None)
    reference_text = _lab_reference_from_cells(
        cells[2:],
        analyte=analyte,
        inherited_unit=unit,
    )
    has_trailing_number = bool(
        re.search(r"(?<![\w])[+-]?\d+(?:[.,]\d+)?", " ".join(cells[2:]))
    )
    if reference_text is None and has_trailing_number:
        # Preserve ambiguous OCR as a malformed reference so the candidate is
        # not auto-selected by `_lab_candidate`.
        reference_text = " ".join(cells[2:]).strip() or None
    if unit is None and reference_text is None:
        return None
    return analyte, result_text, unit, reference_text


def _laboratory_unit_context_heading(cells: list[str]) -> tuple[str, str] | None:
    if not cells or any(
        LAB_RESULT_RE.fullmatch(cell.strip(" |[]{}")) for cell in cells
    ):
        return None
    unit = _lab_unit_from_cells(cells)
    if unit is None:
        return None
    labels = [
        cell.strip(" -*•")
        for cell in cells
        if any(character.isalpha() for character in cell)
        and _normalized_lab_unit(cell) is None
        and not LAB_STATUS_CELL_RE.fullmatch(cell.strip())
    ]
    if not labels:
        return None
    label = max(labels, key=len)
    return (label, unit) if len(label) >= 4 else None


def _standalone_lab_analyte(line: str) -> bool:
    cells = _lab_cells(line)
    compact = cells[0].strip() if len(cells) == 1 else ""
    return bool(
        compact
        and len(compact) <= 160
        and any(character.isalpha() for character in compact)
        and not compact.endswith((".", ":", "!", "?"))
        and not _looks_like_lab_interpretation_row(compact)
        and not _looks_like_lab_panel_heading(compact)
    )


def _starts_structured_lab_result(line: str) -> bool:
    cells = _lab_cells(line)
    return bool(
        cells
        and LAB_RESULT_RE.fullmatch(cells[0].strip(" |[]{}"))
        and (
            _lab_unit_from_cells(cells[1:]) is not None
            or _lab_reference_from_cells(cells[1:], analyte="", inherited_unit=None)
            is not None
        )
    )


def _repair_wrapped_single_result_laboratory_rows(page: str) -> str:
    """Join wrapped cells and paired analyte/result row runs conservatively."""

    source_lines = page.splitlines()
    paired: list[str] = []
    index = 0
    while index < len(source_lines):
        if _standalone_lab_analyte(source_lines[index]):
            labels: list[str] = []
            cursor = index
            while cursor < len(source_lines) and _standalone_lab_analyte(
                source_lines[cursor]
            ):
                labels.append(source_lines[cursor].strip())
                cursor += 1
            results: list[str] = []
            result_cursor = cursor
            while (
                result_cursor < len(source_lines)
                and len(results) < len(labels)
                and _starts_structured_lab_result(source_lines[result_cursor])
            ):
                results.append(source_lines[result_cursor].strip())
                result_cursor += 1
            if labels and len(results) == len(labels):
                paired.extend(
                    f"{label}\t{result}"
                    for label, result in zip(labels, results, strict=True)
                )
                index = result_cursor
                continue
        paired.append(source_lines[index])
        index += 1

    repaired: list[str] = []
    index = 0
    while index < len(paired):
        current = paired[index]
        cells = _lab_cells(current)
        has_result = bool(
            len(cells) >= 2
            and any(character.isalpha() for character in cells[0])
            and LAB_RESULT_RE.fullmatch(cells[1].strip(" |[]{}"))
        )
        if has_result and _lab_unit_from_cells(cells[2:]) is None:
            # A ruled reference interval can wrap over two OCR lines, e.g.
            # ``Thrombozyten  256  (  146`` / ``.`` /
            # ``328  )Tsd./μl``. Accumulate at most two metadata-only lines
            # and commit the repair only after a real laboratory unit appears.
            continuations: list[str] = []
            continuation_cursor = index + 1
            joined = False
            while continuation_cursor < len(paired) and len(continuations) < 2:
                continuation = paired[continuation_cursor]
                continuation_cells = _lab_cells(continuation)
                begins_with_metadata = bool(
                    continuation_cells
                    and not any(
                        character.isalpha() for character in continuation_cells[0]
                    )
                )
                if not begins_with_metadata:
                    break
                continuations.append(continuation.strip())
                if _lab_unit_from_cells(continuation_cells) is not None:
                    repaired.append("\t".join([current, *continuations]))
                    index = continuation_cursor + 1
                    joined = True
                    break
                continuation_cursor += 1
            if joined:
                continue
        repaired.append(current)
        index += 1
    return "\n".join(repaired)


def _lab_row_metadata(
    prefix: str,
    metadata_headers: list[str],
) -> tuple[str, str | None, str | None] | None:
    cells = _lab_cells(prefix)
    # Handwritten ticks in the margin are sometimes detected as their own
    # table cell (for example ``/\tAP...``, ``√\tFT3...`` or
    # ``N\tKreatinin...``). They are evidence attached to the row, not the
    # analyte name. Drop only a short, known marker when a real textual cell
    # and an explicit reference value follow it.
    while (
        len(cells) >= 3
        and LAB_ROW_LEADING_ARTIFACT_RE.fullmatch(cells[0])
        and len(re.sub(r"[^A-Za-zÀ-ÖØ-öø-ÿ]", "", cells[1])) >= 2
        and (
            LAB_REFERENCE_RANGE_RE.search(" ".join(cells[2:]))
            or LAB_REFERENCE_LIMIT_RE.search(" ".join(cells[2:]))
        )
    ):
        cells.pop(0)
    if len(cells) == 1:
        inline_matches = list(LAB_REFERENCE_RANGE_RE.finditer(cells[0]))
        inline_matches.extend(LAB_REFERENCE_LIMIT_RE.finditer(cells[0]))
        if not inline_matches:
            return None
        reference_match = max(inline_matches, key=lambda match: match.start())
        analyte = cells[0][: reference_match.start()].strip(" -*•|\\/‘’\"“”?,")
        reference_text = cells[0][reference_match.start() :].strip()
        if not analyte or not any(character.isalpha() for character in analyte):
            return None
        cells = [analyte, reference_text]
    if len(cells) < 2:
        return None
    analyte = cells[0].strip(" -*•")
    unit: str | None = None
    reference_text: str | None = None
    for index, cell in enumerate(cells[1:], start=1):
        header = _heading_key(metadata_headers[index]) if index < len(metadata_headers) else ""
        if header in {"einheit", "unit"}:
            unit = cell
        elif header in {
            "norm",
            "normwert",
            "normbereich",
            "referenz",
            "referenzbereich",
            "reference",
            "toleranz",
        }:
            reference_text = cell
    if unit is None:
        unit = next(
            (
                cell.strip().strip("()[] ")
                for cell in cells[1:]
                if _looks_like_lab_unit(cell)
            ),
            None,
        )
    if reference_text is None:
        reference_text = next(
            (
                cell
                for cell in cells[1:]
                if LAB_REFERENCE_RANGE_RE.search(cell)
                or LAB_REFERENCE_LIMIT_RE.search(cell)
            ),
            None,
        )
    if reference_text is None:
        reference_text = next(
            (
                cell
                for cell in reversed(cells[1:])
                if not _looks_like_lab_unit(cell)
                and cell.strip("()[] -–—|/")
            ),
            None,
        )
    if reference_text is None:
        # Keep an OCR-damaged reference token such as ``(`` instead of
        # silently treating the row as if no reference had been printed.
        # ``_lab_candidate`` will then fail closed and request confirmation.
        reference_text = next(
            (
                cell
                for cell in reversed(cells[1:])
                if cell.strip() and not _looks_like_lab_unit(cell)
            ),
            None,
        )

    parenthetical_unit = re.search(r"\s*\((?P<unit>[^()]{1,24})\)\s*$", analyte)
    if parenthetical_unit and _looks_like_lab_unit(parenthetical_unit.group("unit")):
        unit = unit or parenthetical_unit.group("unit")
        analyte = analyte[: parenthetical_unit.start()].strip()

    if reference_text and _looks_like_lab_unit(reference_text):
        unit = unit or reference_text
        reference_text = None

    reference_match = (
        LAB_REFERENCE_RANGE_RE.search(reference_text)
        or LAB_REFERENCE_LIMIT_RE.search(reference_text)
        if reference_text
        else None
    )
    if reference_match:
        trailing = reference_text[reference_match.end() :].strip()
        trailing_unit = trailing.strip("()[] ")
        if trailing_unit and _looks_like_lab_unit(trailing_unit):
            unit = unit or trailing_unit
            reference_text = reference_text[: reference_match.end()].strip()
    if not analyte or len(analyte) > 160 or not any(character.isalpha() for character in analyte):
        return None
    return analyte, unit, reference_text or None


def _fragmented_dated_normwert_row(
    cells: list[str],
) -> tuple[str, str, str, str] | None:
    """Recover ``analyte / result / low / high / unit`` OCR rows.

    In ruled German lab forms Paddle may recognize the two reference bounds as
    separate boxes and omit the printed dash and opening parenthesis. The
    dated ``Normwert`` table still gives the cells an unambiguous meaning when
    the row has exactly one result followed by exactly two numeric bounds and
    a laboratory unit. Do not guess when any extra textual cell is present.
    """

    if len(cells) < 5:
        return None
    analyte = cells[0].strip(" -*•")
    if not analyte or not any(character.isalpha() for character in analyte):
        return None

    unit_index = next(
        (
            index
            for index in range(len(cells) - 1, 0, -1)
            if _looks_like_lab_unit(cells[index])
        ),
        None,
    )
    if unit_index is None:
        return None
    unit = cells[unit_index].strip().strip("()[] ")
    value_cells = cells[1:unit_index]
    numeric: list[re.Match[str]] = []
    for cell in value_cells:
        compact = cell.strip(" |[]{}")
        if not compact or not compact.strip("()[]{}.,;: -–—"):
            continue
        match = LAB_RESULT_RE.fullmatch(compact)
        if match is None:
            return None
        numeric.append(match)
    if len(numeric) != 3:
        return None

    result_match, low_match, high_match = numeric
    if low_match.group("comparator") or high_match.group("comparator"):
        return None
    low = _parse_localized_number(low_match.group("number"))
    high = _parse_localized_number(high_match.group("number"))
    if low is None or high is None or low > high:
        return None
    result_text = result_match.group(0).strip()
    reference_text = f"{low_match.group('number')} - {high_match.group('number')}"
    return analyte, result_text, unit, reference_text


def _malformed_dated_normwert_row(
    cells: list[str],
) -> tuple[str, str, str, str] | None:
    """Preserve one OCR-damaged result row for explicit human review.

    A result such as ``L'8`` must never make the parser reinterpret the first
    reference bound as the measured value. When the remaining row shape is
    still unambiguous (analyte, damaged result, two bounds, unit), emit one
    fail-closed candidate containing the raw OCR tokens.
    """

    if len(cells) < 5:
        return None
    analyte = cells[0].strip(" -*•")
    if not analyte or not any(character.isalpha() for character in analyte):
        return None

    raw_result = cells[1].strip(" |[]{}")
    if (
        not raw_result
        or LAB_RESULT_RE.fullmatch(raw_result)
        or LAB_TEXT_RESULT_RE.fullmatch(raw_result)
        or not any(character.isdigit() for character in raw_result)
    ):
        return None

    unit_index = next(
        (
            index
            for index in range(len(cells) - 1, 1, -1)
            if _looks_like_lab_unit(cells[index])
        ),
        None,
    )
    if unit_index is None:
        return None
    unit = cells[unit_index].strip().strip("()[] ")

    bounds: list[re.Match[str]] = []
    for cell in cells[2:unit_index]:
        compact = cell.strip(" |[]{}")
        if not compact or not compact.strip("()[]{}.,;: -–—"):
            continue
        match = LAB_RESULT_RE.fullmatch(compact)
        if match is None or match.group("comparator"):
            return None
        bounds.append(match)
    if len(bounds) != 2:
        return None

    low = _parse_localized_number(bounds[0].group("number"))
    high = _parse_localized_number(bounds[1].group("number"))
    if low is None or high is None or low > high:
        return None
    reference_text = f"{bounds[0].group('number')} - {bounds[1].group('number')}"
    return analyte, raw_result, unit, reference_text


def _repair_split_laboratory_result_rows(page: str) -> str:
    """Join a result detected one line before its ruled-table metadata.

    Dense scans can put the value box a few pixels above the analyte baseline.
    Paddle then emits ``170.32`` followed by ``Ferritin\t68 - 434 (ng/ml)``.
    The relationship is unambiguous only when the second line contains a
    structured reference value, so narrative numbers remain untouched.
    """

    lines = page.splitlines()
    repaired: list[str] = []
    index = 0
    while index < len(lines):
        current = lines[index].strip()
        if LAB_RESULT_RE.fullmatch(current) and index + 1 < len(lines):
            following = lines[index + 1].strip()
            following_cells = _lab_cells(following)
            has_trailing_result = any(
                LAB_RESULT_RE.fullmatch(cell) or LAB_TEXT_RESULT_RE.fullmatch(cell)
                for cell in following_cells[1:]
            )
            if (
                len(following_cells) >= 2
                and not has_trailing_result
                and _lab_row_metadata(
                    following,
                    ["Testbezeichnung", "Normwert"],
                )
                is not None
            ):
                repaired.append(f"{following}\t{current}")
                index += 2
                continue
        repaired.append(lines[index])
        index += 1
    return "\n".join(repaired)


def _looks_like_dated_normwert_body(page: str) -> bool:
    """Recognize a dense Normwert table even when OCR misses its header."""

    structured_rows = 0
    for raw_line in page.splitlines():
        cells = _lab_cells(raw_line)
        if len(cells) < 3:
            continue
        result_index = next(
            (
                index
                for index, cell in enumerate(cells[1:], start=1)
                if LAB_RESULT_RE.fullmatch(cell) or LAB_TEXT_RESULT_RE.fullmatch(cell)
            ),
            None,
        )
        if result_index is None:
            continue
        if _lab_row_metadata(
            "\t".join(cells[:result_index]),
            ["Testbezeichnung", "Normwert"],
        ) is None:
            continue
        structured_rows += 1
        if structured_rows >= 3:
            return True
    return False


def _trailing_lab_result_cells(
    raw_line: str,
    minimum_metadata_cells: int = 2,
) -> tuple[list[str], list[str]]:
    """Separate metadata from the trailing result cells of a table row."""

    cells = _lab_cells(raw_line)
    results: list[str] = []
    while len(cells) > minimum_metadata_cells and (
        LAB_RESULT_RE.fullmatch(cells[-1]) or LAB_TEXT_RESULT_RE.fullmatch(cells[-1])
    ):
        results.append(cells.pop())
    results.reverse()
    return cells, results


def _lab_result_starts(raw_line: str, results: list[str]) -> list[int]:
    """Return result-cell starts without matching identical reference values."""

    starts: list[int] = []
    cursor = len(raw_line)
    for result in reversed(results):
        start = raw_line.rfind(result, 0, cursor)
        if start < 0:
            return []
        starts.append(start)
        cursor = start
    starts.reverse()
    return starts


def _continuation_lab_column_positions(
    page: str,
    column_count: int,
    metadata_column_count: int,
) -> list[int]:
    """Infer shifted date columns when a longitudinal table continues on a new page."""

    best: list[int] = []
    for raw_line in page.splitlines():
        heading_key = _heading_key(raw_line.strip().rstrip(":"))
        if heading_key in {"wichtigerhinweis", "hinweis"}:
            break
        _, results = _trailing_lab_result_cells(raw_line, metadata_column_count)
        if len(results) <= len(best) or len(results) > column_count:
            continue
        starts = _lab_result_starts(raw_line, results)
        if starts:
            best = starts
        if len(best) == column_count:
            break
    return best if len(best) == column_count else []


LAB_DOT_GROUPED_RESULT_RE = re.compile(r"^[+-]?[1-9]\d{0,2}\.\d{3}$")


def _lab_reference_decimal_separator(reference_text: str | None) -> str | None:
    """Return the decimal separator the reference cell proves, if any."""

    separators: set[str] = set()
    for integer, separator, fraction in re.findall(
        r"(?<![\d.,])(\d+)([.,])(\d+)(?![\d.,])", reference_text or ""
    ):
        if len(fraction) != 3 or integer == "0":
            separators.add(separator)
    return separators.pop() if len(separators) == 1 else None


def _lab_result_number(number: str, reference_text: str | None) -> tuple[float | None, bool]:
    """Parse a result; '3.360' is 3.36 or 3360 only by the row's reference.

    Returns the value and whether its decimal separator stayed ambiguous.
    """

    compact = number.strip().replace(" ", "")
    if not LAB_DOT_GROUPED_RESULT_RE.fullmatch(compact):
        return _parse_localized_number(number), False
    separator = _lab_reference_decimal_separator(reference_text)
    if separator == ".":
        return float(compact), False
    return _parse_localized_number(compact), separator is None


def _lab_candidate(
    *,
    analyte: str,
    result_text: str,
    unit: str | None,
    reference_text: str | None,
    measured_on: str | None,
    panel: str,
    page_number: int,
    source_text: str,
    review_reasons: tuple[str, ...] = (),
) -> ClinicalCandidate:
    analyte = without_margin_marks(analyte)
    if reference_text and not unit:
        reference_match = (
            LAB_REFERENCE_RANGE_RE.search(reference_text)
            or LAB_REFERENCE_LIMIT_RE.search(reference_text)
        )
        if reference_match:
            trailing_unit = reference_text[reference_match.end() :].strip("()[] ")
            if trailing_unit and _looks_like_lab_unit(trailing_unit):
                # OCR reads the litre 'l' as 'I' ('U/I'); keep the canonical unit.
                unit = _normalized_lab_unit(trailing_unit) or trailing_unit
                reference_text = reference_text[: reference_match.end()].strip()
            elif trailing_unit.casefold() in {"keine einheit", "ohne einheit"}:
                reference_text = reference_text[: reference_match.end()].strip()

    result_match = LAB_RESULT_RE.fullmatch(result_text)
    numeric_result, ambiguous_number = (
        _lab_result_number(result_match.group("number"), reference_text)
        if result_match
        else (None, False)
    )
    if ambiguous_number:
        review_reasons = (*review_reasons, "laboratory_number_format_requires_confirmation")
    comparator = result_match.group("comparator") if result_match else None
    explicit_marker = result_match.group("marker") if result_match else ""
    reference_low, reference_high = _lab_reference(reference_text or "")
    abnormal_flag = _lab_abnormal_flag(
        numeric_result,
        comparator,
        reference_low,
        reference_high,
        explicit_marker,
    )
    if numeric_result is None and reference_text:
        textual_result = result_text.casefold().strip(" .()")
        textual_reference = reference_text.casefold().strip(" .()")
        negative_terms = {"neg", "negativ", "nicht nachweisbar"}
        positive_terms = {"pos", "positiv", "reaktiv", "nachweisbar"}
        normal_terms = {"normal", "unauffällig"}
        if (
            (textual_result in negative_terms and textual_reference in negative_terms)
            or (textual_result in positive_terms and textual_reference in positive_terms)
            or (textual_result in normal_terms and textual_reference in normal_terms)
        ):
            abnormal_flag = "normal"
        elif textual_reference in negative_terms and textual_result in positive_terms:
            abnormal_flag = "abnormal"
    value = f"{analyte}: {result_text}"
    if unit:
        value += f" {unit}"
    if reference_text:
        value += f" (Referenz: {reference_text})"
    section = Section(
        target="lab_result",
        heading=panel,
        text=source_text.strip(),
        page=page_number,
    )
    reasons = list(review_reasons)
    if measured_on is None:
        reasons.append("laboratory_date_requires_confirmation")
    if reference_text and reference_low is None and reference_high is None:
        normalized_reference = reference_text.casefold().strip(" .()[]")
        recognized_text_reference = normalized_reference in {
            "neg",
            "negativ",
            "nicht nachweisbar",
            "pos",
            "positiv",
            "reaktiv",
            "nachweisbar",
            "normal",
            "unauffällig",
        }
        if not recognized_text_reference:
            reasons.append("laboratory_reference_requires_confirmation")
    normalized: dict[str, Any] = {
        "panel": panel,
        "analyte_name": analyte,
        "result_text": result_text,
        "numeric_result": numeric_result,
        "comparator": comparator,
        "unit": unit,
        "reference_text": reference_text,
        "reference_low": reference_low,
        "reference_high": reference_high,
        "abnormal_flag": abnormal_flag,
        "measured_on": measured_on,
        "auto_select": measured_on is not None and not reasons,
        "review_reasons": reasons,
        "semantic_role": "laboratory_observation",
    }
    if _looks_like_lab_interpretation_row(analyte):
        # `_candidate` deliberately exposes the normalized candidate value as
        # source evidence. Preserve the exact OCR row separately so legends
        # can be attached losslessly to the preceding observation.
        normalized["interpretation_note"] = source_text.strip()
    return _candidate(
        "lab_result",
        value,
        normalized,
        section,
        ("specific_section_role", "structured_date") if measured_on else ("specific_section_role",),
    )
