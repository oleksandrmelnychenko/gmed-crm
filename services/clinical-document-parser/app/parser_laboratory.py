from __future__ import annotations

import re

from .models import ClinicalCandidate
from .parser_common import (
    Section,
    _heading_key,
    _lab_cells,
    _normalize_german_date,
)
from .parser_lab_tables import (
    LAB_COLUMN_DATE_RE,
    LAB_NARRATIVE_VALUE_RE,
    LAB_REFERENCE_LIMIT_RE,
    LAB_REFERENCE_RANGE_RE,
    LAB_RESULT_RE,
    LAB_TEXT_RESULT_RE,
    MAX_LAB_INTERPRETATION_NOTE_CHARS,
    _continuation_lab_column_positions,
    _dated_normwert_table_date,
    _dated_normwert_table_header,
    _fragmented_dated_normwert_row,
    _lab_candidate,
    _lab_reference_from_cells,
    _lab_result_cell,
    _lab_result_starts,
    _lab_row_metadata,
    _laboratory_date,
    _laboratory_footnotes,
    _laboratory_unit_context_heading,
    _looks_like_dated_normwert_body,
    _looks_like_lab_interpretation_row,
    _looks_like_lab_panel_heading,
    _looks_like_lab_sidebar_noise,
    _looks_like_lab_unit,
    _malformed_dated_normwert_row,
    _normwert_column_lab_row,
    _normwert_precedes_date,
    _repair_split_laboratory_result_rows,
    _repair_wrapped_single_result_laboratory_rows,
    _standalone_lab_analyte,
    _structured_single_date_lab_row,
    _trailing_lab_result_cells,
)
from .parser_medications import _medication_table_headers
from .rules import load_rules


def _bounded_laboratory_interpretation_note(value: str) -> tuple[str, bool]:
    normalized = "\n".join(line.strip() for line in value.splitlines() if line.strip())
    if len(normalized) <= MAX_LAB_INTERPRETATION_NOTE_CHARS:
        return normalized, False
    prefix = normalized[:MAX_LAB_INTERPRETATION_NOTE_CHARS]
    boundary = max(prefix.rfind("\n"), prefix.rfind("\t"), prefix.rfind(" "))
    if boundary >= int(MAX_LAB_INTERPRETATION_NOTE_CHARS * 0.8):
        prefix = prefix[:boundary]
    return prefix.rstrip(), True


def _append_laboratory_interpretation_note(
    candidate: ClinicalCandidate,
    note: str,
) -> None:
    clean_note = "\n".join(line.strip() for line in note.splitlines() if line.strip())
    if not clean_note:
        return
    note_cells = _lab_cells(clean_note)
    note_key = _heading_key(note_cells[0]) if note_cells else ""
    if note_key.startswith(("morgensvor", "abendsnach")):
        reference = _lab_reference_from_cells(
            note_cells[1:],
            analyte=note_cells[0],
            inherited_unit=None,
        )
        if reference:
            clean_note = f"{note_cells[0]}\t{reference}"
    clean_note = re.sub(
        r"(?P<low>[+-]?\d+(?:[.,]\d+)?)\s*\t\s*[.·]\s*\t\s*"
        r"(?P<high>[+-]?\d+(?:[.,]\d+)?)",
        r"\g<low> - \g<high>",
        clean_note,
    )
    existing = candidate.normalized.get("interpretation_note")
    if (
        isinstance(existing, str)
        and re.match(r"^bei\s+(?:niedrigem|moderatem|hohem)\s+risiko\b", clean_note, re.I)
        and not re.search(r"\d", clean_note)
    ):
        existing_lines = existing.splitlines()
        threshold_match = (
            re.match(r"^(?P<label>Zielwerte\b.*?)\s+(?P<number>\d+(?:[.,]\d+)?)$", existing_lines[-1], re.I)
            if existing_lines
            else None
        )
        if threshold_match:
            existing_lines[-1] = threshold_match.group("label").rstrip()
            existing = "\n".join(existing_lines)
            clean_note = f"{clean_note.rstrip(' )\t')}\t{threshold_match.group('number')}"
    combined = (
        f"{existing}\n{clean_note}"
        if isinstance(existing, str) and existing
        else clean_note
    )
    bounded, truncated = _bounded_laboratory_interpretation_note(combined)
    candidate.normalized["interpretation_note"] = bounded
    if truncated:
        reasons = candidate.normalized.setdefault("review_reasons", [])
        if "laboratory_interpretation_truncated" not in reasons:
            reasons.append("laboratory_interpretation_truncated")
        candidate.normalized["auto_select"] = False
        candidate.selected = False


def _laboratory_context_note_route(line: str) -> str | None:
    """Classify non-observation rows that explain a nearby lab result."""

    cells = _lab_cells(line)
    first = cells[0].strip() if cells else line.strip()
    key = _heading_key(first.rstrip(":"))
    if _looks_like_lab_interpretation_row(first):
        return "previous"
    if key.startswith(("batwert", "barwert", "zielwerte", "bewertungdes")):
        return "previous"
    if key.startswith(("morgensvor", "abendsnach")):
        return "previous"
    lowered = line.casefold().strip()
    if lowered.startswith(
        (
            "der altersentsprechende median",
            "der omega-3-index",
            "die bestimmung kann",
            "foregut- und hindgut-tumore",
            "(infektionen, malignome",
        )
    ):
        return "previous"
    if re.match(r"^bitt?e beachten sie den geänderten referenzbereich", lowered):
        return "previous" if "methodenumstellung" in lowered else "next"
    if lowered.startswith("liegen die testergebnisse"):
        return "previous"
    return None


def _looks_like_laboratory_note_continuation(line: str) -> bool:
    compact = line.strip()
    lowered = compact.casefold()
    footer_probe = re.sub(r"^[^a-zà-öø-ÿ]*(?:ba|\*)?\s*", "", lowered)
    if not compact or lowered.startswith(
        (
            "mit freundlichen",
            "diese untersuchung wurde",
            "diese untersuchung wird",
            "labor becker",
            "telefon:",
            "fax:",
        )
    ) or footer_probe.startswith(("diese untersuchung wurde", "diese untersuchung wird")):
        return False
    if re.match(r"^\d{1,2}\.\d{1,2}\.\d{2,4}\s+\d{1,2}:\d{2}", compact):
        return False
    if re.fullmatch(r"(?:werden|wird|sind|ist)\.?", lowered):
        return True
    cells = _lab_cells(compact)
    if len(cells) >= 2 and any(
        LAB_RESULT_RE.fullmatch(cell.strip(" |[]{}"))
        or LAB_REFERENCE_RANGE_RE.search(cell)
        or LAB_REFERENCE_LIMIT_RE.search(cell)
        for cell in cells[1:]
    ):
        return False
    words = re.findall(r"[A-Za-zÀ-ÖØ-öø-ÿ]{2,}", compact)
    if len(words) >= 3:
        return True
    if _standalone_lab_analyte(compact):
        return False
    return bool(words)


def _narrative_laboratory_candidates(
    text: str,
    *,
    admission_date: str | None,
    discharge_date: str | None,
) -> list[ClinicalCandidate]:
    candidates: list[ClinicalCandidate] = []
    boundary = re.compile(
        r"^(?:EKG|Mikrobiologische|Blutkultur|R[oö]ntgen|Histologie|Beurteilung|"
        r"Therapie|Medikation|Weiteres\s+Prozedere)\b",
        re.IGNORECASE,
    )
    for page_number, page in enumerate(text.split("\f"), start=1):
        lines = page.splitlines()
        index = 0
        while index < len(lines):
            line = lines[index].strip()
            context_match = re.match(
                r"^Laborwerte\s+bei\s+(?P<context>Aufnahme|Entlassung)\s*:\s*(?P<body>.*)$",
                line,
                re.IGNORECASE,
            )
            if not context_match:
                index += 1
                continue
            context = context_match.group("context").casefold()
            measured_on = admission_date if context == "aufnahme" else discharge_date
            block = [context_match.group("body")]
            cursor = index + 1
            while cursor < len(lines):
                following = lines[cursor].strip()
                if not following or boundary.match(following):
                    break
                block.append(following)
                cursor += 1
            source_text = " ".join(part for part in block if part).strip()
            for match in LAB_NARRATIVE_VALUE_RE.finditer(source_text):
                analyte = re.sub(r"\s*\(Hb\)\s*$", "", match.group("analyte"), flags=re.IGNORECASE)
                result_text = f"{match.group('comparator') or ''}{match.group('number')}"
                candidates.append(
                    _lab_candidate(
                        analyte=analyte,
                        result_text=result_text,
                        unit=match.group("unit"),
                        reference_text=None,
                        measured_on=measured_on,
                        panel=f"Laborwerte bei {context_match.group('context')}",
                        page_number=page_number,
                        source_text=source_text,
                    )
                )
            index = max(cursor, index + 1)
    return candidates


INDICATION_TUMOR_MARKER_RE = re.compile(
    r"(?<!freies )(?<!freie )\b(?P<analyte>PSA|CEA|AFP|CA\s?19-9|CA\s?125|CA\s?15-3)(?:-Wert)?\s*(?:von|:|=)?\s*"
    r"(?P<comparator><=|>=|<|>)?\s*(?P<number>\d+(?:[.,]\d+)?)\s*"
    r"(?P<unit>ng/ml|µg/l|ug/l|U/ml|kU/l)\b",
    re.IGNORECASE,
)


def _indication_tumor_marker_candidates(section: Section) -> list[ClinicalCandidate]:
    """Tumor markers quoted in a referral indication ("PSA-Wert 12 ng/ml").

    The measurement date is not part of the indication, so the value is only
    proposed for review and never auto-selected.
    """

    text = " ".join(section.text.split())
    return [
        _lab_candidate(
            analyte=re.sub(r"\s+", " ", match.group("analyte")).upper(),
            result_text=f"{match.group('comparator') or ''}{match.group('number')}",
            unit=match.group("unit"),
            reference_text=None,
            measured_on=None,
            panel=section.heading,
            page_number=section.page or 1,
            source_text=text,
        )
        for match in INDICATION_TUMOR_MARKER_RE.finditer(text)
    ]


def _history_laboratory_candidates(
    text: str,
) -> tuple[list[ClinicalCandidate], str, list[str]]:
    """Parse explicit, sparse Testbezeichnung/Toleranz/Einheit/date grids.

    Empty cells are positional. A compact OCR row with the wrong column count
    is never assigned dates by guessing. The printed marker legend, not the
    analyte name or the reference interval, determines prefix sign semantics.
    """
    candidates: list[ClinicalCandidate] = []
    remaining_pages: list[str] = []
    warnings: list[str] = []
    dates: list[str | None] = []
    panel = "Labor"
    recognized = False
    legend_match = re.search(
        r"Grenzwertindikatoren[\s\S]{0,900}vorangestellt", text, re.IGNORECASE
    )
    legend_text = " ".join(legend_match.group().split()) if legend_match else ""
    legend = bool(
        re.search(r"\+.*?erh[oö]ht", legend_text, re.I)
        and re.search(r"-.*?erniedrigt", legend_text, re.I)
    )
    for page_number, page in enumerate(text.split("\f"), 1):
        remaining: list[str] = []
        active = False
        cumulative = False
        # Only continue into a page that begins with a panel and cell-shaped
        # rows. An unrelated following letter must not inherit old lab dates.
        nonempty = [line for line in page.splitlines() if line.strip()]
        if dates and nonempty:
            active = bool(
                "\t" not in nonempty[0] and nonempty[0].strip().isupper()
                and any(len(line.split("\t")) == len(dates) + 3 for line in nonempty[1:5])
            )
        page_lines = page.splitlines()
        for line_index, raw_line in enumerate(page_lines):
            cells = [cell.strip(" |") for cell in raw_line.split("\t")]
            if not raw_line.strip():
                remaining.append(raw_line)
                continue
            header = bool(
                len(cells) >= 5
                and re.fullmatch(r"testbezeichnun[ga]|bezeichnung|parameter", _heading_key(cells[0]), re.I)
                and cells[1].casefold() == "toleranz"
                and cells[2].casefold() == "einheit"
            )
            cumulative_header = bool(
                len(cells) >= 4
                and cells[0].casefold() == "analyse"
                and cells[1].casefold().startswith("referenzber")
                and cells[2].casefold() == "einheit"
                and all(LAB_COLUMN_DATE_RE.fullmatch(cell) for cell in cells[3:])
            )
            if header or cumulative_header:
                recognized = True
                cumulative = cumulative_header
                dates = [
                    _normalize_german_date(cell) if LAB_COLUMN_DATE_RE.fullmatch(cell) else None
                    for cell in cells[3:]
                ]
                active = True
                if not all(dates) or len(set(dates)) != len(dates):
                    warnings.append(f"Laboratory date columns on page {page_number} require confirmation.")
                continue
            if not active:
                remaining.append(raw_line)
                continue
            first = cells[0]
            if re.match(r"(?:Den\s+Werten|Grenzwertindikatoren|oder\s+['\"]?!)", first, re.I):
                active = False
                dates = []
                continue
            if len(cells) == 1:
                following = next(
                    (line for line in page_lines[line_index + 1 :] if line.strip()), ""
                )
                if len(first) < 100 and (
                    len(following.split("\t")) == len(dates) + 3
                    if cumulative
                    else first.isupper()
                ):
                    panel = first
                    continue
                # Paragraphs or a new clinical section end the table.
                if first and not re.fullmatch(r"[-_= ]+", first):
                    active = False
                    dates = []
                    remaining.append(raw_line)
                continue
            if not first or not re.search(r"[A-Za-zÄÖÜäöüß]", first):
                continue
            if len(cells) != len(dates) + 3:
                warnings.append(f"Laboratory row on page {page_number} has ambiguous column positions; verify the source table.")
                continue
            analyte = first
            source_code: str | None = None
            coded = re.match(r"^(\S+(?:\s+(?:II|III|1c))?) {2,}(.+)$", first)
            if coded:
                source_code, analyte = coded.groups()
            analyte = " ".join(analyte.split())
            source_analyte = analyte
            # The Latin recogniser confuses the umlaut with its Romanian lookalike.
            analyte = analyte.replace("ă", "ä").replace("Ă", "Ä")
            analyte = load_rules()["laboratory_analyte_ocr_aliases"].get(analyte, analyte)
            if not re.search(r"[A-Za-zÄÖÜäöüß]", analyte):
                continue
            source_unit = cells[2] or None
            unit, unit_reasons = _history_laboratory_unit(source_unit)
            reference = cells[1] or None
            if cumulative and not any(cells[3:]):
                warnings.append(f"A laboratory row on page {page_number} has no readable result; verify the source table.")
            for raw_result, measured_on in zip(cells[3:], dates, strict=True):
                if not raw_result:
                    continue
                # Decimal punctuation split into several OCR words remains
                # decimal punctuation. Never join two independent numbers.
                result = re.sub(r"\s*([,.])\s*(?=\d)", r"\1", raw_result)
                result = re.sub(r"^(<=|>=|<|>|!\+|!-|\+{1,2}|-{1,2}|!)\s+", r"\1", result)
                reasons = list(unit_reasons)
                marker_match = re.match(r"^(!\+|!-|\+{1,2}|-{1,2}|!)(?=\d)", result)
                marker = marker_match.group(1) if marker_match and legend else None
                numeric_text = result[len(marker):] if marker else result
                # This sheet prints the flag behind the value ('63 -').
                trailing = re.fullmatch(r"(.*\d)\s*([+-])", result) if cumulative else None
                if trailing:
                    numeric_text, marker = trailing.groups()
                elif marker_match and not legend:
                    reasons.append("laboratory_signed_result_requires_confirmation")
                numeric_match = LAB_RESULT_RE.fullmatch(numeric_text)
                textual_match = LAB_TEXT_RESULT_RE.fullmatch(numeric_text)
                if not numeric_match and not textual_match:
                    # Isolated punctuation in an otherwise empty cell is a
                    # scan artifact, not a clinical observation.
                    if not re.search(r"[\w]", result):
                        continue
                    reasons.append("laboratory_result_requires_confirmation")
                    warnings.append(f"An unreadable laboratory result on page {page_number} requires confirmation.")
                if not all(dates) or len(set(dates)) != len(dates):
                    reasons.append("laboratory_date_requires_confirmation")
                candidate = _lab_candidate(
                    analyte=analyte, result_text=numeric_text, unit=unit,
                    reference_text=reference, measured_on=measured_on,
                    panel=panel, page_number=page_number, source_text=raw_line,
                    review_reasons=tuple(dict.fromkeys(reasons)),
                )
                candidate.normalized.update({
                    # The clinical API validates numeric_result against this
                    # value. Keep the printed flag separately so '-1,2' used
                    # as a low marker cannot become a negative measurement.
                    "result_text": numeric_text,
                    "source_result_text": raw_result,
                    "source_unit": source_unit,
                    "source_analyte_code": source_code,
                    "source_analyte_name": source_analyte,
                    "source_row": raw_line,
                    "table_layout": "ruled_laboratory_history",
                    "source_abnormal_marker": marker,
                })
                if marker:
                    flag = (
                        "high" if "+" in marker else "low" if "-" in marker else "abnormal"
                    )
                    inferred = candidate.normalized["abnormal_flag"]
                    if inferred not in {"unknown", flag}:
                        candidate.normalized["review_reasons"].append("laboratory_marker_reference_conflict")
                        candidate.normalized["auto_select"] = False
                        candidate.selected = False
                    candidate.normalized["abnormal_flag"] = flag
                # Display the exact result, including its printed marker.
                candidate.value = f"{analyte}: {raw_result}" + (f" {unit}" if unit else "")
                if reference:
                    candidate.value += f" (Referenz: {reference})"
                candidate.source.text = raw_line.strip()
                candidates.append(candidate)
        remaining_pages.append("\n".join(remaining))
        if not active:
            dates = []
    if warnings:
        for candidate in candidates:
            candidate.selected = False
            candidate.normalized["auto_select"] = False
            candidate.normalized["review_reasons"].append("incomplete_laboratory_table")
    return candidates, "\f".join(remaining_pages) if recognized else text, list(dict.fromkeys(warnings))


def _history_laboratory_unit(raw: str | None) -> tuple[str | None, list[str]]:
    if not raw:
        return None, []
    # Narrow glyph repairs inside a known unit grammar; the original token is
    # retained. A missing micro-prefix or an unknown numerator is never guessed.
    if re.fullmatch(r"8\.?", raw):
        # A lone digit is no unit: a small printed '%' reads like this.
        return "%", ["laboratory_unit_requires_confirmation"]
    unit = re.sub(r"mo[1I]", "mol", raw)
    unit = re.sub(r"^f\s?[1Il]$", "fl", unit)
    unit = re.sub(r"^10\s*[\^°*]\s*(?=\d/)", "10^", unit)
    unit = re.sub(r"/di$", "/dl", unit)
    unit = re.sub(r"(?<=/)([dmnµμu]?)?[1I\]\)]$", lambda m: (m.group(1) or "") + "l", unit)
    unit = re.sub(r"^([kmunpµμ]?)[uU]/", r"\1U/", unit)
    unit = re.sub(r"^[iI][uU]/", "IU/", unit)
    unit = re.sub(r"^ku/", "kU/", unit)
    unit = re.sub(r"(?<=l)[\]\)]$", "", unit)
    unit = re.sub(r"^u(?=(?:g|mol)/)", "µ", unit)
    unit = re.sub(r"(?<=/mmol )Cho[1I\]]$", "Chol", unit)
    supported = _looks_like_lab_unit(unit) or bool(re.fullmatch(
        r"(?:10\^\d+/[µμ]l|[mµμ]U/l|kU/l|nmol/l|mmol/mol|Zellen/nl|[µμu]mol/mmol Chol)", unit, re.I
    ))
    if supported:
        return unit, []
    return raw, ["laboratory_unit_requires_confirmation"]


# The cost sheet of the laboratory order (EBM points and fee codes) follows the
# results and uses the same columns; none of it is a measured value.
LAB_COST_SHEET_RE = re.compile(r"^(?:veranlasste\s+laborkosten|ebm[\s-]*(?:kapitel\s*)?\d)", re.IGNORECASE)


def _single_result_laboratory_candidates(text: str) -> list[ClinicalCandidate]:
    """Parse vertical one-result-per-row laboratory tables.

    This is deliberately separate from the date-column parser: a table headed
    ``Parameter / Ergebnis / Einheit / Referenzbereich`` has different column
    semantics from longitudinal tables whose result columns are dates.
    """

    measured_on = _laboratory_date(text)
    candidates: list[ClinicalCandidate] = []
    current_panel = "Labor"
    laboratory_mode = False
    laboratory_table = False

    for page_number, page in enumerate(text.split("\f"), start=1):
        for raw_line in page.splitlines():
            line = raw_line.strip()
            cells = _lab_cells(raw_line)
            if not line:
                continue
            if LAB_COST_SHEET_RE.match(line):
                laboratory_mode = False
                laboratory_table = False
                continue
            heading_key = _heading_key(line.rstrip(":"))
            if heading_key.startswith(
                (
                    "medikation",
                    "aktuellemedikation",
                    "dauermedikation",
                    "entlassungsmedikation",
                    "medikationbeientlassung",
                    "empfohlenemedikation",
                    "häuslichemedikation",
                    "medikamente",
                    "medikationsplan",
                    "bundeseinheitlichermedikationsplan",
                )
            ):
                laboratory_mode = False
                laboratory_table = False
                continue
            if heading_key.startswith("labor"):
                laboratory_mode = True
                current_panel = line.rstrip(":")
                continue
            lowered = " ".join(cells).casefold()
            if LAB_COLUMN_DATE_RE.search(raw_line) and "ergebnis" not in lowered:
                laboratory_table = False
                continue
            if _medication_table_headers(raw_line):
                laboratory_mode = False
                laboratory_table = False
                continue
            if (
                (
                    "referenzbereich" in lowered
                    or "normbereich" in lowered
                    or "normwert" in lowered
                    or "toleranz" in lowered
                )
                and ("ergebnis" in lowered or re.search(r"\bwert\b", lowered))
            ) or (
                cells
                and _heading_key(cells[0])
                in {"parameter", "messwert", "messgrösse", "messgroesse", "analyt", "untersuchung", "bezeichnung"}
            ):
                laboratory_mode = True
                laboratory_table = True
                continue
            if len(cells) == 1:
                if laboratory_mode and _looks_like_lab_panel_heading(line):
                    current_panel = line.rstrip(":")
                continue
            if not laboratory_table:
                continue

            result_index = next(
                (
                    index
                    for index, cell in enumerate(cells[1:], start=1)
                    if LAB_RESULT_RE.fullmatch(_lab_result_cell(cell))
                    or LAB_TEXT_RESULT_RE.fullmatch(cell.strip())
                ),
                None,
            )
            if result_index is None:
                if laboratory_mode and cells and _looks_like_lab_panel_heading(cells[0]):
                    current_panel = cells[0].rstrip(":")
                continue
            analyte = " ".join(cells[:result_index]).strip(" -*•")
            if not analyte or len(analyte) > 160 or not any(char.isalpha() for char in analyte):
                continue
            if _looks_like_lab_sidebar_noise(analyte):
                continue
            result_text = _lab_result_cell(cells[result_index])
            trailing = cells[result_index + 1 :]
            reference_index = next(
                (
                    index
                    for index, cell in enumerate(trailing)
                    if LAB_REFERENCE_RANGE_RE.search(cell)
                    or LAB_REFERENCE_LIMIT_RE.search(cell)
                    or LAB_TEXT_RESULT_RE.fullmatch(cell)
                ),
                None,
            )
            unit_cells = trailing[:reference_index] if reference_index is not None else trailing
            unit = next((cell.strip() for cell in unit_cells if _looks_like_lab_unit(cell)), "")
            unit_requires_review = bool(
                not unit
                and any(
                    cell.strip() and not _looks_like_lab_sidebar_noise(cell)
                    for cell in unit_cells
                )
            )
            # OCR often places unrelated sidebar/footer text in later table
            # cells. Keep only the cell that actually contains the reference.
            reference_text = trailing[reference_index].strip() if reference_index is not None else ""
            candidates.append(
                _lab_candidate(
                    analyte=analyte,
                    result_text=result_text,
                    unit=unit or None,
                    reference_text=reference_text or None,
                    measured_on=measured_on,
                    panel=current_panel,
                    page_number=page_number,
                    source_text=line,
                    review_reasons=("laboratory_unit_requires_confirmation",)
                    if unit_requires_review
                    else (),
                )
            )
    return candidates


def _is_undated_table(page: str, page_number: int, candidates: list[ClinicalCandidate]) -> bool:
    """A one-result table nothing has read yet and no date is known for."""
    if any(candidate.source.page == page_number for candidate in candidates):
        return False
    if not _looks_like_dated_normwert_body(page):
        return False
    lines = page.splitlines()
    return not any(LAB_COLUMN_DATE_RE.search(line) and "wert" in line.casefold() for line in lines) and all(
        len(_trailing_lab_result_cells(line)[1]) <= 1 for line in lines
    )


def _laboratory_candidates(
    text: str,
    *,
    admission_date: str | None = None,
    discharge_date: str | None = None,
    laboratory_name: str | None = None,
    sheet_date: str | None = None,
) -> list[ClinicalCandidate]:
    """Extract one candidate per analyte/date from layout-aware laboratory tables."""

    candidates = _narrative_laboratory_candidates(
        text,
        admission_date=admission_date,
        discharge_date=discharge_date,
    )
    candidates.extend(_single_result_laboratory_candidates(text))
    current_panel = "Labor"
    laboratory_mode = False
    # Column order of a 'Testbezeichnung | Normwert | <date>' sheet. It is
    # carried to continuation pages that repeat no header.
    normwert_first = False
    column_dates: list[str | None] = []
    column_positions: list[int] = []
    metadata_headers: list[str] = []
    medication_heading_prefixes = (
        "medikation",
        "aktuellemedikation",
        "dauermedikation",
        "entlassungsmedikation",
        "medikationbeientlassung",
        "empfohlenemedikation",
        "häuslichemedikation",
        "medikamente",
        "medikationsplan",
        "bundeseinheitlichermedikationsplan",
    )

    pages = text.split("\f")
    document_table_date = next(
        (
            date
            for page in pages
            if (date := _dated_normwert_table_date(page)) is not None
        ),
        sheet_date,
    )

    for page_number, original_page in enumerate(pages, start=1):
        page = _repair_wrapped_single_result_laboratory_rows(
            _repair_split_laboratory_result_rows(original_page)
        )
        last_page_candidate: ClinicalCandidate | None = None
        pending_interpretation_notes: list[str] = []
        capturing_interpretation = False
        contextual_unit: str | None = None
        footnotes = _laboratory_footnotes(page)
        split_header_date, split_header_end_line = _dated_normwert_table_header(page)
        page_normwert_first = _normwert_precedes_date(page)
        if page_normwert_first is not None:
            normwert_first = page_normwert_first
        inherited_header_date = (
            document_table_date
            if split_header_date is None and _looks_like_dated_normwert_body(page)
            else None
        )
        table_date = split_header_date or inherited_header_date
        if column_dates == [None]:
            column_dates, column_positions = [], []
            laboratory_mode = False
        if table_date is None and not column_dates and _is_undated_table(page, page_number, candidates):
            # Better a row without a date than a page nobody misses.
            laboratory_mode = True
            column_dates = [None]
            column_positions = [0]
            metadata_headers = ["Testbezeichnung", "Normwert"]
        if table_date:
            laboratory_mode = True
            column_dates = [table_date]
            # The single-result parser below consumes OCR cells rather than
            # absolute positions; a sentinel keeps the shared table state on.
            column_positions = [0]
            metadata_headers = ["Testbezeichnung", "Normwert"]
        continued_table = laboratory_mode and bool(column_dates)
        continuation_positions = (
            _continuation_lab_column_positions(
                page,
                len(column_dates),
                max(2, len(metadata_headers)),
            )
            if continued_table
            else []
        )
        for line_index, raw_line in enumerate(page.splitlines()):
            line = raw_line.strip()
            if not line:
                continue
            if split_header_date and line_index <= split_header_end_line:
                continue
            heading_key = _heading_key(line.rstrip(":"))
            if heading_key.startswith(medication_heading_prefixes):
                laboratory_mode = False
                column_dates = []
                column_positions = []
                metadata_headers = []
                continue
            if heading_key in {"wichtigerhinweis", "hinweis"}:
                laboratory_mode = False
                column_dates = []
                column_positions = []
                metadata_headers = []
                continue
            if heading_key.startswith("labor"):
                laboratory_mode = True
                current_panel = line.rstrip(":")
                continue

            date_matches = list(LAB_COLUMN_DATE_RE.finditer(raw_line))
            header_cells = _lab_cells(raw_line)
            header_keys = [_heading_key(cell) for cell in header_cells]
            if heading_key.startswith(("ausdru", "seite")):
                continue
            is_dated_normwert_header = bool(
                date_matches
                and header_keys
                and header_keys[0]
                in {
                    "testbezeichnung",
                    "bezeichnung",
                    "parameter",
                    "messwert",
                    "messgrösse",
                    "messgroesse",
                    "analyt",
                    "untersuchung",
                }
                and any(
                    key
                    in {
                        "norm",
                        "normwert",
                        "normbereich",
                        "referenz",
                        "referenzbereich",
                        "reference",
                        "toleranz",
                    }
                    for key in header_keys[1:]
                )
            )
            if is_dated_normwert_header:
                laboratory_mode = True
            if laboratory_mode and _looks_like_lab_panel_heading(line):
                current_panel = line.rstrip(":")
                continue
            if (
                laboratory_mode
                and date_matches
                and not heading_key.startswith(("geburtsdatum", "geboren", "gebam"))
            ):
                normalized_dates = [
                    _normalize_german_date(match.group("date")) for match in date_matches
                ]
                if all(normalized_dates):
                    column_dates = [date for date in normalized_dates if date is not None]
                    column_positions = [match.start() for match in date_matches]
                    metadata_headers = _lab_cells(raw_line[: column_positions[0]])
                    continue
            if not laboratory_mode or not column_dates or not column_positions:
                continue

            if len(column_dates) == 1:
                cells = _lab_cells(raw_line)
                note_route = _laboratory_context_note_route(line)
                if note_route == "next":
                    pending_interpretation_notes.append(line)
                    capturing_interpretation = False
                    continue
                if note_route == "previous":
                    if last_page_candidate is not None:
                        _append_laboratory_interpretation_note(last_page_candidate, line)
                        capturing_interpretation = True
                    continue

                context_heading = _laboratory_unit_context_heading(cells)
                if context_heading is not None:
                    current_panel, contextual_unit = context_heading
                    capturing_interpretation = False
                    continue

                normwert_row = (
                    _normwert_column_lab_row(cells, metadata_headers, footnotes)
                    if normwert_first
                    else None
                )
                if normwert_row is not None:
                    analyte, result_text, unit, reference_text, row_reasons = normwert_row
                    candidate = _lab_candidate(
                        analyte=analyte,
                        result_text=result_text,
                        unit=unit,
                        reference_text=reference_text,
                        measured_on=column_dates[0],
                        panel=current_panel,
                        page_number=page_number,
                        source_text=line,
                        review_reasons=row_reasons,
                    )
                    for note in pending_interpretation_notes:
                        _append_laboratory_interpretation_note(candidate, note)
                    pending_interpretation_notes.clear()
                    candidates.append(candidate)
                    last_page_candidate = candidate
                    capturing_interpretation = False
                    continue

                structured = _structured_single_date_lab_row(
                    cells,
                    inherited_unit=contextual_unit,
                )
                if structured is not None:
                    analyte, result_text, unit, reference_text = structured
                    candidate = _lab_candidate(
                        analyte=analyte,
                        result_text=result_text,
                        unit=unit,
                        reference_text=reference_text,
                        measured_on=column_dates[0],
                        panel=current_panel,
                        page_number=page_number,
                        source_text=line,
                    )
                    for note in pending_interpretation_notes:
                        _append_laboratory_interpretation_note(candidate, note)
                    pending_interpretation_notes.clear()
                    candidates.append(candidate)
                    last_page_candidate = candidate
                    capturing_interpretation = False
                    continue

                if (
                    capturing_interpretation
                    and last_page_candidate is not None
                    and _looks_like_laboratory_note_continuation(line)
                ):
                    _append_laboratory_interpretation_note(last_page_candidate, line)
                    continue
                capturing_interpretation = False

                fragmented = _fragmented_dated_normwert_row(cells)
                if fragmented is not None:
                    analyte, result_text, unit, reference_text = fragmented
                    candidate = _lab_candidate(
                        analyte=analyte,
                        result_text=result_text,
                        unit=unit,
                        reference_text=reference_text,
                        measured_on=column_dates[0],
                        panel=current_panel,
                        page_number=page_number,
                        source_text=line,
                    )
                    candidates.append(candidate)
                    last_page_candidate = candidate
                    continue
                malformed = _malformed_dated_normwert_row(cells)
                if malformed is not None:
                    analyte, result_text, unit, reference_text = malformed
                    candidate = _lab_candidate(
                        analyte=analyte,
                        result_text=result_text,
                        unit=unit,
                        reference_text=reference_text,
                        measured_on=column_dates[0],
                        panel=current_panel,
                        page_number=page_number,
                        source_text=line,
                        review_reasons=("laboratory_result_requires_confirmation",),
                    )
                    candidates.append(candidate)
                    last_page_candidate = candidate
                    continue
                for result_index, result_cell in enumerate(cells[1:], start=1):
                    result_text = result_cell.strip(" |[]{}")
                    if not (
                        LAB_RESULT_RE.fullmatch(result_text)
                        or LAB_TEXT_RESULT_RE.fullmatch(result_text)
                    ):
                        continue
                    metadata = _lab_row_metadata(
                        "\t".join(cells[:result_index]), metadata_headers
                    )
                    if metadata is None:
                        continue
                    analyte, unit, reference_text = metadata
                    candidate = _lab_candidate(
                        analyte=analyte,
                        result_text=result_text,
                        unit=unit,
                        reference_text=reference_text,
                        measured_on=column_dates[0],
                        panel=current_panel,
                        page_number=page_number,
                        source_text=line,
                    )
                    candidates.append(candidate)
                    last_page_candidate = candidate
                    break
                else:
                    result_index = None
                if result_index is not None:
                    continue

            if continued_table:
                metadata_cells, result_cells = _trailing_lab_result_cells(
                    raw_line,
                    max(2, len(metadata_headers)),
                )
                metadata = _lab_row_metadata("\t".join(metadata_cells), metadata_headers)
                result_starts = _lab_result_starts(raw_line, result_cells)
                if metadata is not None and result_cells and result_starts:
                    analyte, unit, reference_text = metadata
                    if continuation_positions:
                        date_indexes = [
                            min(
                                range(len(continuation_positions)),
                                key=lambda index: abs(continuation_positions[index] - start),
                            )
                            for start in result_starts
                        ]
                    else:
                        date_indexes = list(range(len(result_cells)))
                    if len(set(date_indexes)) == len(date_indexes) and all(
                        index < len(column_dates) for index in date_indexes
                    ):
                        for result_text, date_index in zip(
                            result_cells, date_indexes, strict=True
                        ):
                            candidates.append(
                                _lab_candidate(
                                    analyte=analyte,
                                    result_text=result_text,
                                    unit=unit,
                                    reference_text=reference_text,
                                    measured_on=column_dates[date_index],
                                    panel=current_panel,
                                    page_number=page_number,
                                    source_text=line,
                                )
                            )
                        continue

            metadata = _lab_row_metadata(raw_line[: column_positions[0]], metadata_headers)
            if metadata is None:
                continue
            analyte, unit, reference_text = metadata
            for column_index, (measured_on, start) in enumerate(
                zip(column_dates, column_positions, strict=True)
            ):
                end = (
                    column_positions[column_index + 1]
                    if column_index + 1 < len(column_positions)
                    else len(raw_line)
                )
                result_text = raw_line[start:end].strip()
                if not result_text or not (
                    LAB_RESULT_RE.fullmatch(result_text)
                    or LAB_TEXT_RESULT_RE.fullmatch(result_text)
                ):
                    continue
                candidates.append(
                    _lab_candidate(
                        analyte=analyte,
                        result_text=result_text,
                        unit=unit,
                        reference_text=reference_text,
                        measured_on=measured_on,
                        panel=current_panel,
                        page_number=page_number,
                        source_text=line,
                    )
                )
    retained: list[ClinicalCandidate] = []
    preceding_by_group: dict[tuple[int | None, str], ClinicalCandidate] = {}
    for candidate in candidates:
        analyte_name = str(candidate.normalized.get("analyte_name") or "")
        panel = str(candidate.normalized.get("panel") or "")
        group = (candidate.source.page, panel)
        if _looks_like_lab_interpretation_row(analyte_name):
            preceding = preceding_by_group.get(group)
            if preceding is not None:
                raw_note = candidate.normalized.get("interpretation_note")
                note = (
                    raw_note.strip()
                    if isinstance(raw_note, str) and raw_note.strip()
                    else candidate.source.text.strip()
                )
                _append_laboratory_interpretation_note(preceding, note)
            continue
        retained.append(candidate)
        preceding_by_group[group] = candidate
    candidates = retained
    deduplicated: dict[tuple[int | None, str, str, str, str], ClinicalCandidate] = {}
    for candidate in candidates:
        key = (
            candidate.source.page,
            str(candidate.normalized.get("analyte_name") or "").casefold(),
            str(candidate.normalized.get("result_text") or ""),
            str(candidate.normalized.get("measured_on") or ""),
            str(candidate.normalized.get("unit") or ""),
        )
        previous = deduplicated.get(key)
        if previous is not None:
            previous_note = previous.normalized.get("interpretation_note")
            current_note = candidate.normalized.get("interpretation_note")
            if isinstance(previous_note, str) and previous_note and not current_note:
                _append_laboratory_interpretation_note(candidate, previous_note)
        deduplicated[key] = candidate
    candidates = list(deduplicated.values())
    for candidate in candidates:
        candidate.normalized["laboratory_name"] = laboratory_name
    return candidates
