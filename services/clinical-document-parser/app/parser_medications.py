from __future__ import annotations

import re
from typing import Any

from .models import ClinicalCandidate
from .parser_common import (
    DATE_AT_START_RE,
    Section,
    _candidate,
    _heading_key,
    _lab_cells,
    _normalize_german_date,
    _repair_wrapped_date_lines,
    _section_at_page,
)


MEDICATION_NEGATION_RE = re.compile(
    r"(?:\b(?:keine|ohne)\s+(?:(?:aktuelle|dauer|entlassungs|h[aä]usliche)\s*)?"
    r"(?:medikation|medikamente|arzneimittel)\b|"
    r"\b(?:medikation|medikamente)\s*[:\-]\s*(?:keine|nein|ohne)\b)",
    re.IGNORECASE,
)


MEDICATION_EMPTY_ROW_RE = re.compile(
    r"^\s*(?:(?:keine|ohne)\s+(?:(?:aktuelle|dauer|entlassungs|h[aä]usliche)\s*)?"
    r"(?:medikation|medikamente|arzneimittel)|keine|nein|ohne|none|nil|"
    r"no\s+(?:(?:current|regular|home)\s+)?medications?)\s*[.!]?\s*$",
    re.IGNORECASE,
)


MEDICATION_STOPPED_RE = re.compile(
    r"\b(?:abgesetzt|beendet|gestoppt|nicht\s+mehr\s+einnehmen|ausgeschlichen|"
    r"discontinued|stopped|stop\s+taking|no\s+longer\s+taking)\b",
    re.IGNORECASE,
)


MEDICATION_PAUSED_RE = re.compile(
    r"\b(?:pausiert|pause|vor[uü]bergehend\s+ausgesetzt|Einnahme\s+ausgesetzt|ruhend|on\s+hold|withheld)\b",
    re.IGNORECASE,
)


MEDICATION_PLANNED_RE = re.compile(r"\b(?:geplant|vorgesehen|soll\s+beginnen|planned|to\s+be\s+started)\b", re.IGNORECASE)


MEDICATION_ACTIVE_RE = re.compile(
    r"\b(?:Status\s*[:=-]?\s*(?:aktiv|active)|aktive\s+Einnahme|"
    r"wird\s+aktuell\s+eingenommen|weiter(?:hin)?\s+einnehmen|"
    r"fort(?:zu)?f[uü]hren)\b",
    re.IGNORECASE,
)


MEDICATION_PRN_RE = re.compile(
    r"\b(?:bei\s+Bedarf|bedarfsweise|falls\s+erforderlich|p\.?\s*r\.?\s*n\.?|s\.?\s*o\.?\s*s\.?)\b",
    re.IGNORECASE,
)


MEDICATION_PZN_RE = re.compile(r"\bPZN\s*[:#-]?\s*(?P<value>\d[\d\s-]{5,10}\d)\b", re.IGNORECASE)


MEDICATION_ATC_RE = re.compile(r"\bATC\s*[:#-]?\s*(?P<value>[A-Z]\d{2}[A-Z]{2}\d{2})\b", re.IGNORECASE)


MEDICATION_STRENGTH_RE = re.compile(
    r"(?<![\w.,])(?P<value>"
    r"(?:\d+(?:[.,]\d+)?\s*(?:-|/|\N{EN DASH})\s*)*\d+(?:[.,]\d+)?\s*"
    r"(?:mg|g|µg|mcg|ng|ml|l|IE|I\.E\.|E|mmol|%)"
    r"(?:\s*/\s*(?:\d+(?:[.,]\d+)?\s*)?(?:mg|g|µg|mcg|ml|l|IE|I\.E\.|Hub|Dosis|Tabl?\.?))?"
    r")",
    re.IGNORECASE,
)


MEDICATION_DOSE_TOKEN = r"(?:\d+(?:[.,]\d+)?|\d+\s*/\s*\d+|[½¼¾])"


MEDICATION_SCHEDULE_RE = re.compile(
    rf"(?<![\w/])(?P<m>{MEDICATION_DOSE_TOKEN})\s*[-–]\s*"
    rf"(?P<d>{MEDICATION_DOSE_TOKEN})\s*[-–]\s*"
    rf"(?P<e>{MEDICATION_DOSE_TOKEN})"
    rf"(?:\s*[-–]\s*(?P<n>{MEDICATION_DOSE_TOKEN}))?(?![\w/])"
)


MEDICATION_FORM_PATTERNS: tuple[tuple[re.Pattern[str], str, str | None], ...] = (
    (re.compile(r"\b(?:Retardtabletten?|Retardkapseln?)\b", re.IGNORECASE), "Retardpräparat", "oral"),
    (re.compile(r"\b(?:Tabl?\.?|Tbl\.?|Filmtbl?\.?|(?:Film)?tabletten?)\b", re.IGNORECASE), "Tablette", "oral"),
    (re.compile(r"\b(?:Kaps?\.?|Kapseln?)\b", re.IGNORECASE), "Kapsel", "oral"),
    (re.compile(r"\b(?:Tropfen|Trpf\.?)\b", re.IGNORECASE), "Tropfen", "oral"),
    (re.compile(r"\b(?:Saft|L[oö]sung)\b", re.IGNORECASE), "Lösung", "oral"),
    (re.compile(r"\b(?:Inhalat(?:or|ion)?|Dosieraerosol)\b", re.IGNORECASE), "Inhalation", "inhalativ"),
    (re.compile(r"\b(?:Creme|Salbe|Gel)\b", re.IGNORECASE), "Creme/Salbe", "kutan"),
    (re.compile(r"\b(?:Suppositorien?|Z[aä]pfchen)\b", re.IGNORECASE), "Suppositorium", "rektal"),
    (re.compile(r"\b(?:Inj(?:ektion)?|Fertigspritze|Ampulle)\b", re.IGNORECASE), "Injektion", "parenteral"),
    (re.compile(r"\b(?:Pflaster|transdermal)\b", re.IGNORECASE), "Pflaster", "transdermal"),
)


MEDICATION_HEADER_FIELDS = {
    "activeingredient": "wirkstoff",
    "genericname": "wirkstoff",
    "brandname": "handelsname",
    "drug": "handelsname",
    "strength": "staerke",
    "dosageform": "form",
    "route": "einnahmeform",
    "morning": "dose_morgens",
    "noon": "dose_mittags",
    "evening": "dose_abends",
    "night": "dose_nachts",
    "unit": "einheit",
    "instructions": "hinweis",
    "frequency": "hinweis",
    "indication": "grund",
    "wirkstoff": "wirkstoff",
    "arzneimittelwirkstoff": "wirkstoff",
    "handelsname": "handelsname",
    "präparat": "handelsname",
    "praeparat": "handelsname",
    "arzneimittel": "handelsname",
    "medikament": "handelsname",
    "stärke": "staerke",
    "staerke": "staerke",
    "wirkstärke": "staerke",
    "wirkstaerke": "staerke",
    "form": "form",
    "darreichungsform": "form",
    "einnahmeform": "einnahmeform",
    "morgens": "dose_morgens",
    "mittags": "dose_mittags",
    "abends": "dose_abends",
    "nachts": "dose_nachts",
    "zurnacht": "dose_nachts",
    "einheit": "einheit",
    "hinweis": "hinweis",
    "hinweise": "hinweis",
    "grund": "grund",
    "indikation": "grund",
    "status": "status_text",
    "atc": "atc",
    "pzn": "pzn",
    "dosierung": "schedule",
    "dosierschema": "schedule",
    "einnahme": "schedule",
    "bemerkung": "hinweis",
    "verordnetam": "verordnet_am",
    "einnahmevon": "einnahme_von",
    "einnahmebis": "einnahme_bis",
}


def _source_country(text: str) -> str | None:
    country_markers = (
        ("DE", r"\b(?:Deutschland|Germany|Bundesrepublik\s+Deutschland)\b"),
        ("AT", r"\b(?:[OÖ]sterreich|Austria)\b"),
        ("CH", r"\b(?:Schweiz|Switzerland|Suisse)\b"),
        ("UA", r"\b(?:Ukraine|Україна)\b"),
        ("PL", r"\b(?:Polen|Poland|Polska)\b"),
        ("FR", r"\b(?:Frankreich|France)\b"),
        ("IT", r"\b(?:Italien|Italy|Italia)\b"),
        ("ES", r"\b(?:Spanien|Spain|España)\b"),
        ("GB", r"\b(?:Vereinigtes\s+K[oö]nigreich|United\s+Kingdom|Great\s+Britain)\b"),
        ("US", r"\b(?:USA|United\s+States|Vereinigte\s+Staaten)\b"),
    )
    # Country changes drug-catalog matching, so only accept a marker from the
    # document header (or an explicitly labeled country line). A nationality
    # mentioned later in the clinical narrative is not document provenance.
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    for line_index, line in enumerate(lines):
        if line_index >= 12 and not re.match(r"^(?:Land|Country|Pays|Paese)\s*:", line, re.IGNORECASE):
            continue
        if len(line) > 120:
            continue
        for code, pattern in country_markers:
            if re.search(pattern, line, re.IGNORECASE):
                return code
    return None


def _medication_candidates(
    section: Section,
    *,
    source_country: str | None = None,
    document_date: str | None = None,
) -> tuple[list[ClinicalCandidate], list[str]]:
    text = section.text.strip()
    contains_explicit_negation = bool(MEDICATION_NEGATION_RE.search(text)) or any(
        MEDICATION_EMPTY_ROW_RE.fullmatch(line.strip()) for line in text.splitlines()
    )

    rows: list[ClinicalCandidate] = []
    repaired = _repair_wrapped_date_lines(
        list(zip(text.splitlines(), section.line_pages, strict=False))
    )
    heading_date_match = re.search(
        r"\b(?:vom|am)\s+(\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))\b",
        section.heading,
        re.IGNORECASE,
    )
    inherited_date = heading_date_match.group(1) if heading_date_match else document_date
    entries: list[tuple[str, str | None, int | None, dict[str, str] | None]] = []
    current_lines: list[str] = []
    current_date: str | None = inherited_date
    current_page: int | None = section.page
    table_headers: list[str | None] | None = None

    def flush(*, clear_date: bool = False) -> None:
        nonlocal current_lines, current_date, current_page
        if current_lines:
            repaired_value = _repair_wrapped_example_brand("\n".join(current_lines).strip())
            entries.append((repaired_value, current_date, current_page, None))
        current_lines = []
        if clear_date:
            current_date = inherited_date
        current_page = section.page

    for line, page in repaired:
        stripped = line.strip()
        if not stripped:
            continue
        detected_headers = _medication_table_headers(stripped)
        if detected_headers:
            flush()
            table_headers = detected_headers
            continue
        if table_headers:
            if re.match(
                r"^(?:\(?Die\s+aufgef[uü]hrten|Laborwerte|Wichtiger\s+Hinweis)\b",
                stripped,
                re.IGNORECASE,
            ):
                break
            mapped = _medication_table_values(table_headers, stripped)
            if _is_structured_medication_row(mapped, stripped):
                flush()
                entries.append((stripped, current_date, page, mapped))
                continue
            if (
                entries
                and entries[-1][3] is not None
                and not stripped.startswith("(")
                and not re.match(r"^(?:Die\s+aufgef[uü]hrten|Laborwerte)\b", stripped, re.IGNORECASE)
            ):
                entry, entry_date, entry_page, structured_values = entries[-1]
                assert structured_values is not None
                structured_values["hinweis"] = _join_wrapped_text(
                    structured_values.get("hinweis", ""),
                    stripped,
                )
                entries[-1] = (
                    _join_wrapped_text(entry, stripped),
                    entry_date,
                    entry_page,
                    structured_values,
                )
                continue
        dated = DATE_AT_START_RE.match(stripped)
        if dated:
            flush(clear_date=True)
            current_date = dated.group("date")
            current_page = page
            remainder = dated.group("text").strip()
            if remainder:
                current_lines.append(remainder)
            continue
        if current_lines and _starts_new_medication_line(" ".join(current_lines), stripped):
            retained_date = current_date
            flush()
            current_date = retained_date
        if not current_lines:
            current_page = page
        current_lines.append(stripped)
    flush()

    warnings: list[str] = (
        ["Medication section contains an explicit negation; negated rows were not proposed."]
        if contains_explicit_negation
        else []
    )
    for entry, raw_date, page, structured in entries:
        values = [entry] if structured else _split_medication_items(entry)
        for value in values:
            if MEDICATION_EMPTY_ROW_RE.fullmatch(value.strip()):
                continue
            normalized = _normalize_medication(
                value,
                raw_date=raw_date,
                source_country=source_country,
                structured=structured,
                active_context=_medication_active_context(section, structured),
            )
            if not structured and _looks_like_prose_without_dose(value):
                # A trailing note of the section ("Weitere Hinweise folgen.")
                # is kept for review but never proposed as a drug by default.
                normalized["auto_select"] = False
                reasons = normalized.setdefault("review_reasons", [])
                if "medication_row_without_dose_or_schedule" not in reasons:
                    reasons.append("medication_row_without_dose_or_schedule")
            signals = ["recognized_heading"]
            if structured:
                signals.append("structured_medication_row")
            elif _has_medication_dose_pattern(value):
                signals.append("dose_pattern")
            else:
                signals.append("section_body")
            if normalized.get("wirkstoff"):
                signals.append("explicit_active_ingredient")
            if normalized.get("status") in {"pausiert", "abgesetzt"}:
                signals.append("medication_lifecycle")
            rows.append(
                _candidate(
                    "medication",
                    " ".join(value.split()),
                    normalized,
                    _section_at_page(section, page),
                    tuple(signals),
                )
            )
            if not normalized["auto_select"]:
                warnings.append("One or more medication candidates require structured review.")
    return rows, list(dict.fromkeys(warnings))


def _medication_active_context(
    section: Section,
    structured: dict[str, str] | None,
) -> str | None:
    if structured is not None:
        return "structured_current_medication_table"
    heading_key = _heading_key(section.heading)
    if heading_key.startswith(
        (
            "aktuellemedikation",
            "dauermedikation",
            "entlassungsmedikation",
            "medikationbeientlassung",
            "empfohlenemedikation",
            "häuslichemedikation",
            "medikationsplan",
            "bundeseinheitlichermedikationsplan",
        )
    ):
        return "explicit_current_medication_section"
    return None


def _medication_table_headers(line: str) -> list[str | None] | None:
    cells = _lab_cells(line)
    if len(cells) < 2:
        return None
    mapped: list[str | None] = []
    recognized = 0
    for cell in cells:
        key = _heading_key(cell)
        field_name = MEDICATION_HEADER_FIELDS.get(key)
        mapped.append(field_name)
        recognized += field_name is not None
    if recognized < 2 or not any(field in {"wirkstoff", "handelsname"} for field in mapped):
        return None
    return mapped


def _medication_table_values(headers: list[str | None], line: str) -> dict[str, str]:
    cells = _lab_cells(line)
    values: dict[str, str] = {}
    if (
        len(cells) == len(headers) + 1
        and headers[-1] == "hinweis"
        and re.fullmatch(r"(?:p\.?o\.?|i\.?v\.?|s\.?c\.?)", cells[-2], re.IGNORECASE)
    ):
        values["einnahmeform"] = cells[-2]
        cells = [*cells[:-2], cells[-1]]
    for index, field_name in enumerate(headers):
        if field_name is None or index >= len(cells):
            continue
        value = cells[index].strip()
        if value:
            values[field_name] = value
    return values


def _is_structured_medication_row(values: dict[str, str], line: str) -> bool:
    if not (values.get("wirkstoff") or values.get("handelsname")):
        return False
    if _has_medication_dose_pattern(line):
        return True
    if any(
        values.get(field_name)
        for field_name in (
            "dose_morgens",
            "dose_mittags",
            "dose_abends",
            "dose_nachts",
            "schedule",
            "status_text",
        )
    ):
        return True
    return bool(
        MEDICATION_STOPPED_RE.search(line)
        or MEDICATION_PAUSED_RE.search(line)
        or MEDICATION_PLANNED_RE.search(line)
    )


def _join_wrapped_text(existing: str, continuation: str) -> str:
    left = existing.rstrip()
    right = continuation.lstrip()
    if not left:
        return right
    if left.endswith("-") and right and right[0].islower():
        return f"{left[:-1]}{right}"
    return f"{left} {right}"


def _repair_wrapped_example_brand(value: str) -> str:
    lines = [line.strip() for line in value.splitlines() if line.strip()]
    if len(lines) != 2:
        return value
    first, second = lines
    if not re.fullmatch(r"[A-Za-zÄÖÜäöüß][\wÄÖÜäöüß®.-]*\)", second):
        return value
    match = re.match(
        r"^(?P<prefix>.*\(\s*z\.?\s*B\.?\s+[^()\s]+-)\s{2,}(?P<tail>.+)$",
        first,
        re.IGNORECASE,
    )
    if not match:
        return value
    return f"{match.group('prefix')}{second} {match.group('tail').strip()}"


MEDICATION_DOSE_FIRST_RE = re.compile(
    r"^\d[\d.,]*\s*(?i:I\.\s?E\.|IE|mg|µg|mcg|g|ml|Hub)\s+"
    r"(?P<name>[A-ZÄÖÜ][a-zäöüß][\wÄÖÜäöüß®+./-]+)"
)


def _starts_new_medication_line(current: str, following: str) -> bool:
    if following.startswith((",", ";", ")")):
        return False
    # "20000 IE Dekristol" after a complete row is the next drug written dose
    # first; a bare wrapped dose ("40 mg") or form ("40 mg Tabletten") is not.
    dose_first = MEDICATION_DOSE_FIRST_RE.match(following)
    if (
        dose_first
        and _has_medication_dose_pattern(current)
        and not any(pattern.match(dose_first.group("name")) for pattern, _, _ in MEDICATION_FORM_PATTERNS)
    ):
        return True
    if re.match(r"^(?:\d|[½¼¾]|mg\b|g\b|µg\b|mcg\b|ml\b)", following, re.IGNORECASE):
        return False
    if re.match(
        r"^(?:bei\s+Bedarf|morgens|mittags|abends|nachts|zur\s+Nacht|"
        r"nach|vor|zu\s+den|und\b|sowie\b)",
        following,
        re.IGNORECASE,
    ):
        return False
    if any(pattern.match(following) for pattern, _, _ in MEDICATION_FORM_PATTERNS):
        return False
    if current.rstrip().endswith((",", "/", "-", "(")):
        return False
    if current.count("(") > current.count(")"):
        return False
    if following.endswith(")") and not _has_medication_dose_pattern(following):
        return False
    return bool(re.match(r"^[A-ZÄÖÜ][\wÄÖÜäöüß®+./-]{2,}", following))


def _normalize_medication(
    raw_value: str,
    *,
    raw_date: str | None,
    source_country: str | None,
    structured: dict[str, str] | None,
    active_context: str | None,
) -> dict[str, Any]:
    raw_text = raw_value.strip()
    field_confidence: dict[str, float] = {"raw_text": 1.0}
    field_evidence: dict[str, str] = {"raw_text": "candidate_source_row"}
    review_reasons: list[str] = []
    structured = structured or {}

    identifiers: dict[str, str | None] = {"atc": None, "pzn": None}
    atc_match = MEDICATION_ATC_RE.search(raw_text)
    pzn_match = MEDICATION_PZN_RE.search(raw_text)
    atc = structured.get("atc") or (atc_match.group("value").upper() if atc_match else None)
    pzn_raw = structured.get("pzn") or (pzn_match.group("value") if pzn_match else None)
    pzn = re.sub(r"\D", "", pzn_raw) if pzn_raw else None
    if atc:
        identifiers["atc"] = atc.strip().upper()
        field_confidence["identifiers.atc"] = 0.98 if structured.get("atc") else 0.94
        field_evidence["identifiers.atc"] = "labeled_table_cell" if structured.get("atc") else "explicit_atc_label"
        if not re.fullmatch(r"[A-Z]\d{2}[A-Z]{2}\d{2}", identifiers["atc"] or ""):
            review_reasons.append("atc_requires_confirmation")
    if pzn:
        identifiers["pzn"] = pzn
        field_confidence["identifiers.pzn"] = 0.98 if structured.get("pzn") else 0.94
        field_evidence["identifiers.pzn"] = "labeled_table_cell" if structured.get("pzn") else "explicit_pzn_label"
        if len(pzn) != 8:
            review_reasons.append("pzn_requires_confirmation")

    status_text = structured.get("status_text") or raw_text
    structured_status = _clean_optional(structured.get("status_text"))
    explicit_status_label = bool(
        structured.get("status_text")
        or re.search(r"\bStatus\s*[:=-]\s*\S+", raw_text, re.IGNORECASE)
    )
    stopped = bool(MEDICATION_STOPPED_RE.search(status_text))
    pause_match = MEDICATION_PAUSED_RE.search(status_text)
    paused = bool(pause_match)
    planned = bool(MEDICATION_PLANNED_RE.search(status_text))
    explicit_active = (
        (structured_status or "").casefold() in {"aktiv", "active", "laufend"}
        or bool(MEDICATION_ACTIVE_RE.search(status_text))
    ) and not bool(re.search(r"\bnicht\s+aktiv\b", status_text, re.IGNORECASE))
    if stopped:
        status, assertion, on_hold = "abgesetzt", "stopped", False
    elif paused:
        status, assertion, on_hold = "pausiert", "on_hold", True
    elif planned:
        status, assertion, on_hold = "geplant", "planned", False
    else:
        status, assertion, on_hold = "aktiv", "active", False
    recognized_explicit_status = stopped or paused or planned or explicit_active
    if recognized_explicit_status:
        field_confidence["status"] = 0.97
        field_evidence["status"] = (
            "explicit_active_status" if explicit_active else "explicit_lifecycle_term"
        )
    elif explicit_status_label:
        field_confidence["status"] = 0.4
        field_evidence["status"] = "unrecognized_explicit_status"
    elif active_context:
        field_confidence["status"] = 0.65
        field_evidence["status"] = f"{active_context}_without_explicit_status"
    else:
        field_confidence["status"] = 0.45
        field_evidence["status"] = "active_status_inferred_only_by_absence"
    field_confidence["on_hold"] = field_confidence["status"]
    field_evidence["on_hold"] = field_evidence["status"]

    schedule_source = structured.get("schedule") or raw_text
    schedule = MEDICATION_SCHEDULE_RE.search(schedule_source)
    doses: dict[str, str | None] = {
        "dose_morgens": _clean_optional(structured.get("dose_morgens")),
        "dose_mittags": _clean_optional(structured.get("dose_mittags")),
        "dose_abends": _clean_optional(structured.get("dose_abends")),
        "dose_nachts": _clean_optional(structured.get("dose_nachts")),
    }
    if schedule:
        for field_name, group_name in (
            ("dose_morgens", "m"),
            ("dose_mittags", "d"),
            ("dose_abends", "e"),
            ("dose_nachts", "n"),
        ):
            if doses[field_name] is None and schedule.group(group_name):
                doses[field_name] = schedule.group(group_name).replace(" ", "")
    for field_name, aliases in (
        ("dose_morgens", r"morgens|fr[uü]h"),
        ("dose_mittags", r"mittags"),
        ("dose_abends", r"abends"),
        ("dose_nachts", r"nachts|zur\s+Nacht"),
    ):
        if doses[field_name] is None:
            named = re.search(rf"\b(?:{aliases})\s*[:=]?\s*({MEDICATION_DOSE_TOKEN})\b", raw_text, re.IGNORECASE)
            if named:
                doses[field_name] = named.group(1).replace(" ", "")
        if doses[field_name] is None:
            reverse_named = re.search(
                rf"\b({MEDICATION_DOSE_TOKEN})\s*"
                rf"(?:Tabletten?|Kapseln?|Tropfen|H[uü]be?|Hub|Spr[uü]hst[oö][sß]e?)?\s*"
                rf"(?:{aliases})\b",
                raw_text,
                re.IGNORECASE,
            )
            if reverse_named:
                doses[field_name] = reverse_named.group(1).replace(" ", "")
        if doses[field_name] is not None:
            field_confidence[field_name] = 0.98 if structured.get(field_name) else 0.94
            field_evidence[field_name] = "labeled_table_cell" if structured.get(field_name) else "bmp_or_named_dose_pattern"
    if (
        not schedule
        and not MEDICATION_STRENGTH_RE.search(raw_text)
        and re.search(r"\b\d+(?:[.,]\d+)?\s*[-–]\s*\d+(?:[.,]\d+)?\b", raw_text)
    ):
        review_reasons.append("dose_schedule_requires_confirmation")

    strength = _clean_optional(structured.get("staerke"))
    strength_match = MEDICATION_STRENGTH_RE.search(raw_text)
    if strength is None and strength_match:
        strength = re.sub(r"\s+", " ", strength_match.group("value")).strip()
    if strength:
        field_confidence["staerke"] = 0.98 if structured.get("staerke") else 0.93
        field_evidence["staerke"] = "labeled_table_cell" if structured.get("staerke") else "strength_unit_pattern"

    form = _clean_optional(structured.get("form"))
    route = _canonical_medication_route(structured.get("einnahmeform"))
    inferred_form: tuple[str, str | None] | None = None
    for pattern, canonical_form, canonical_route in MEDICATION_FORM_PATTERNS:
        if pattern.search(raw_text):
            inferred_form = (canonical_form, canonical_route)
            break
    if form is None and inferred_form:
        form = inferred_form[0]
    if route is None and inferred_form:
        route = inferred_form[1]
    if route is None:
        explicit_route = re.search(
            r"\b(?P<route>p\.?\s*o\.?|i\.?\s*v\.?|s\.?\s*c\.?|i\.?\s*m\.?)\b",
            raw_text,
            re.IGNORECASE,
        )
        if explicit_route:
            route = _canonical_medication_route(explicit_route.group("route"))
    if form:
        field_confidence["form"] = 0.98 if structured.get("form") else 0.88
        field_evidence["form"] = "labeled_table_cell" if structured.get("form") else "dosage_form_term"
    if route:
        field_confidence["einnahmeform"] = 0.98 if structured.get("einnahmeform") else 0.8
        field_evidence["einnahmeform"] = "labeled_table_cell" if structured.get("einnahmeform") else "route_inferred_from_form"

    einheit = _clean_optional(structured.get("einheit"))
    if einheit is None and form and any(value is not None for value in doses.values()):
        einheit = form
    if einheit is None and any(value is not None for value in doses.values()):
        unit_match = re.search(
            rf"\b{MEDICATION_DOSE_TOKEN}\s*(?P<unit>Hub|H[uü]be|Tropfen|"
            r"Spr[uü]hst[oö][sß]e?|Tabletten?|Kapseln?)\b",
            raw_text,
            re.IGNORECASE,
        )
        if unit_match:
            einheit = unit_match.group("unit")
    if einheit:
        field_confidence["einheit"] = 0.98 if structured.get("einheit") else 0.78
        field_evidence["einheit"] = "labeled_table_cell" if structured.get("einheit") else "dose_unit_inferred_from_form"

    wirkstoff, handelsname, name_confidence, name_evidence = _medication_names(raw_text, structured)
    if wirkstoff is not None:
        field_confidence["wirkstoff"] = name_confidence.get("wirkstoff", 0.9)
        field_evidence["wirkstoff"] = name_evidence.get("wirkstoff", "explicit_active_ingredient")
    if handelsname is not None:
        field_confidence["handelsname"] = name_confidence.get("handelsname", 0.85)
        field_evidence["handelsname"] = name_evidence.get("handelsname", "extracted_product_name")

    as_needed = bool(MEDICATION_PRN_RE.search(raw_text))
    if as_needed:
        field_confidence["as_needed"] = 0.97
        field_evidence["as_needed"] = "explicit_prn_term"
        field_confidence["category"] = 0.97
        field_evidence["category"] = "explicit_prn_term"
    hinweis = _clean_optional(structured.get("hinweis")) or _labeled_medication_text(raw_text, "Hinweis|Anweisung")
    structured_schedule = _clean_optional(structured.get("schedule"))
    if structured_schedule and schedule is None:
        hinweis = _join_wrapped_text(structured_schedule, hinweis or "")
        review_reasons.append("dose_time_requires_confirmation")
    if hinweis is None:
        instructions = [
            match.group(0).strip(" ,.;")
            for pattern in (
                MEDICATION_PRN_RE,
                re.compile(r"\b(?:n[uü]chtern|vor|nach|zu\s+den)\s+(?:dem\s+)?(?:Essen|Mahlzeiten?|Fr[uü]hst[uü]ck)\b", re.IGNORECASE),
                re.compile(r"\bmax\.?\s+\d+(?:[.,]\d+)?\s*(?:x|mal)?\s*(?:t[aä]glich|pro\s+Tag)?", re.IGNORECASE),
                re.compile(r"\b\d+\s*[x×]\s*(?:t[aä]glich|pro\s+Tag|w[oö]chentlich)\b", re.IGNORECASE),
            )
            for match in [pattern.search(raw_text)]
            if match
        ]
        hinweis = "; ".join(dict.fromkeys(instructions)) or None
    grund = _clean_optional(structured.get("grund")) or _labeled_medication_text(raw_text, "Grund|Indikation")
    for field_name, value in (("hinweis", hinweis), ("grund", grund)):
        if value:
            field_confidence[field_name] = 0.98 if structured.get(field_name) else 0.9
            field_evidence[field_name] = "labeled_table_cell" if structured.get(field_name) else "explicit_instruction_label_or_phrase"

    normalized_source_date = _normalize_medication_date(raw_date)
    if raw_date and normalized_source_date is None:
        review_reasons.append("source_date_requires_confirmation")
    verordnet_am = _normalize_medication_date(structured.get("verordnet_am")) or _medication_date_after(
        raw_text, r"verordnet(?:\s+(?:am|vom))?"
    )
    einnahme_von = _normalize_medication_date(structured.get("einnahme_von")) or _medication_date_after(
        raw_text, r"(?:Einnahmebeginn|Beginn|Start|seit|ab)(?!gesetzt)"
    )
    stop_date = _medication_date_after(raw_text, r"(?:abgesetzt|beendet|gestoppt)(?:\s+(?:am|zum))?")
    einnahme_bis = _normalize_medication_date(structured.get("einnahme_bis")) or stop_date
    if einnahme_bis is None:
        einnahme_bis = _medication_date_after(
            raw_text,
            r"(?:Einnahme\s+)?bis(?:\s+(?:zum|einschlie[ßs]lich|einschl\.?|inkl\.?))?",
        )
    hold_from = _medication_date_after(raw_text, r"(?:pausiert|Pause|ausgesetzt)\s+(?:seit|ab|vom)") if paused else None
    hold_until = _medication_date_after(raw_text, r"(?:pausiert|Pause|ausgesetzt).*?bis(?:\s+zum)?") if paused else None
    for field_name, value in (
        ("source_date", normalized_source_date or raw_date),
        ("verordnet_am", verordnet_am),
        ("einnahme_von", einnahme_von),
        ("einnahme_bis", einnahme_bis),
        ("hold_from", hold_from),
        ("hold_until", hold_until),
    ):
        if value:
            if field_name == "source_date" and raw_date and normalized_source_date is None:
                field_confidence[field_name] = 0.45
                field_evidence[field_name] = "unvalidated_source_date_text"
            else:
                field_confidence[field_name] = 0.98 if structured.get(field_name) else 0.92
                field_evidence[field_name] = "labeled_table_cell" if structured.get(field_name) else "explicit_date_context"

    hold_note = pause_match.group(0) if pause_match else None
    if hold_note:
        field_confidence["hold_note"] = 0.94
        field_evidence["hold_note"] = "explicit_pause_term"

    if source_country:
        field_confidence["source_country"] = 0.95
        field_evidence["source_country"] = "explicit_document_country_marker"
    if not wirkstoff:
        review_reasons.append("active_ingredient_requires_confirmation")
    if not wirkstoff and not handelsname:
        review_reasons.append("medication_name_requires_confirmation")
    if paused or stopped:
        review_reasons.append("medication_lifecycle_change_requires_confirmation")
    if planned:
        review_reasons.append("planned_medication_requires_confirmation")
    if explicit_status_label and not recognized_explicit_status:
        review_reasons.append("medication_status_requires_confirmation")
    if status == "aktiv" and not explicit_active:
        review_reasons.append("medication_active_status_requires_confirmation")
    if paused and hold_until is None:
        review_reasons.append("hold_end_requires_confirmation")
    if paused and stopped:
        review_reasons.append("conflicting_medication_status")
    review_reasons = list(dict.fromkeys(review_reasons))
    auto_select = bool(wirkstoff and not review_reasons and status == "aktiv")

    return {
        "raw_text": raw_text,
        "wirkstoff": wirkstoff,
        "handelsname": handelsname or "",
        "staerke": strength,
        "form": form,
        "einnahmeform": route,
        **doses,
        "einheit": einheit,
        "hinweis": hinweis,
        "grund": grund,
        "verordnet_am": verordnet_am,
        "einnahme_von": einnahme_von,
        "einnahme_bis": einnahme_bis,
        "source_date": normalized_source_date or raw_date,
        "status": status,
        "on_hold": on_hold,
        "hold_from": hold_from,
        "hold_until": hold_until,
        "hold_note": hold_note,
        "category": "besondere" if as_needed else "dauer",
        "as_needed": as_needed,
        "source_country": source_country,
        "identifiers": identifiers,
        "assertion": assertion,
        "semantic_role": "medication",
        "field_confidence": field_confidence,
        "field_evidence": field_evidence,
        "auto_select": auto_select,
        "review_reasons": review_reasons,
    }


def _clean_optional(value: str | None) -> str | None:
    compact = " ".join((value or "").split()).strip(" ,;")
    return compact or None


def _canonical_medication_route(value: str | None) -> str | None:
    compact = _clean_optional(value)
    if compact is None:
        return None
    key = re.sub(r"[^a-z]", "", compact.casefold())
    return {
        "po": "oral",
        "oral": "oral",
        "iv": "intravenös",
        "intravenos": "intravenös",
        "intravenoes": "intravenös",
        "sc": "subkutan",
        "subkutan": "subkutan",
        "im": "intramuskulär",
        "intramuskular": "intramuskulär",
        "intramuskulaer": "intramuskulär",
    }.get(key, compact)


def _medication_names(
    raw_text: str,
    structured: dict[str, str],
) -> tuple[str | None, str | None, dict[str, float], dict[str, str]]:
    confidence: dict[str, float] = {}
    evidence: dict[str, str] = {}
    wirkstoff = _trim_medication_name(structured.get("wirkstoff"))
    structured_trade = re.sub(
        r"^\s*z\.?\s*B\.?\s*",
        "",
        structured.get("handelsname", ""),
        flags=re.IGNORECASE,
    )
    handelsname = _trim_medication_name(structured_trade)
    if wirkstoff:
        confidence["wirkstoff"] = 0.98
        evidence["wirkstoff"] = "labeled_table_cell"
    if handelsname:
        confidence["handelsname"] = 0.98
        evidence["handelsname"] = "labeled_table_cell"

    explicit_ingredient = _trim_medication_name(
        _labeled_medication_text(raw_text, "Wirkstoff")
    )
    explicit_trade = _trim_medication_name(
        _labeled_medication_text(raw_text, "Handelsname|Pr[aä]parat")
    )
    if wirkstoff is None and explicit_ingredient:
        wirkstoff = explicit_ingredient
        confidence["wirkstoff"] = 0.97
        evidence["wirkstoff"] = "explicit_wirkstoff_label"
    if handelsname is None and explicit_trade:
        handelsname = explicit_trade
        confidence["handelsname"] = 0.97
        evidence["handelsname"] = "explicit_trade_name_label"

    if wirkstoff is None:
        example_brand = re.match(
            r"^\s*(?:neu\s+)?(?P<ingredient>[A-ZÄÖÜ][^(),;]{1,120}?)\s*"
            r"\(\s*z\.?\s*B\.?\s*(?P<trade>[^)]{2,100})\)",
            raw_text,
            re.IGNORECASE,
        )
        if example_brand:
            wirkstoff = _trim_medication_name(example_brand.group("ingredient"))
            handelsname = _trim_medication_name(example_brand.group("trade"))
            confidence.update({"wirkstoff": 0.96, "handelsname": 0.95})
            evidence.update(
                {
                    "wirkstoff": "active_ingredient_before_example_brand",
                    "handelsname": "example_brand_in_parentheses",
                }
            )

    if wirkstoff is None:
        parenthetical = re.match(
            r"^\s*(?:neu\s+)?(?P<trade>[A-ZÄÖÜ][^(),;]{1,100}?)\s*"
            r"\((?P<ingredient>[^)]{2,80})\)",
            raw_text,
            re.IGNORECASE,
        )
        if parenthetical and not re.search(
            r"\b(?:retard|bei\s+Bedarf|morgens|abends|Tablette|Kapsel|forte)\b",
            parenthetical.group("ingredient"),
            re.IGNORECASE,
        ):
            handelsname = _clean_optional(parenthetical.group("trade"))
            wirkstoff = _clean_optional(parenthetical.group("ingredient"))
            confidence.update({"wirkstoff": 0.93, "handelsname": 0.92})
            evidence.update(
                {
                    "wirkstoff": "parenthetical_active_ingredient",
                    "handelsname": "product_name_before_parenthetical_ingredient",
                }
            )

    if handelsname is None and wirkstoff is None:
        cleaned = re.sub(r"^\s*(?:neu\s+|MED\s+Medikamente\s*:\s*)", "", raw_text, flags=re.IGNORECASE)
        cleaned = re.sub(r"^(?:abgesetzt|pausiert|beendet|gestoppt)\s*[:\-]?\s*", "", cleaned, flags=re.IGNORECASE)
        marker_positions = [
            match.start()
            for pattern in (
                MEDICATION_STRENGTH_RE,
                MEDICATION_SCHEDULE_RE,
                MEDICATION_PRN_RE,
                MEDICATION_PZN_RE,
                MEDICATION_ATC_RE,
                MEDICATION_STOPPED_RE,
                MEDICATION_PAUSED_RE,
            )
            for match in [pattern.search(cleaned)]
            if match
        ]
        for form_pattern, _, _ in MEDICATION_FORM_PATTERNS:
            match = form_pattern.search(cleaned)
            if match:
                marker_positions.append(match.start())
        head = cleaned[: min(marker_positions)] if marker_positions else cleaned
        head = re.sub(r"\b(?:verordnet|seit|ab|bis)\s+\d{1,2}\.\d{1,2}\.\d{2,4}.*$", "", head, flags=re.IGNORECASE)
        handelsname = _clean_optional(head.strip(" :-"))
        if handelsname:
            confidence["handelsname"] = 0.82
            evidence["handelsname"] = "unlabeled_leading_product_text"
    return wirkstoff, handelsname, confidence, evidence


def _trim_medication_name(value: str | None) -> str | None:
    if not value:
        return None
    marker_positions = [
        match.start()
        for pattern in (
            MEDICATION_STRENGTH_RE,
            MEDICATION_SCHEDULE_RE,
            MEDICATION_PZN_RE,
            MEDICATION_ATC_RE,
            re.compile(
                r"\b(?:verordnet|Einnahmebeginn|Beginn|Start|seit|abgesetzt|pausiert)\b",
                re.IGNORECASE,
            ),
        )
        for match in [pattern.search(value)]
        if match
    ]
    for form_pattern, _, _ in MEDICATION_FORM_PATTERNS:
        form_match = form_pattern.search(value)
        if form_match:
            marker_positions.append(form_match.start())
    trimmed = value[: min(marker_positions)] if marker_positions else value
    return _clean_optional(trimmed.strip(" ,-"))


def _labeled_medication_text(raw_text: str, label_pattern: str) -> str | None:
    match = re.search(
        rf"\b(?:{label_pattern})\s*[:=]\s*(?P<value>.+?)"
        r"(?=\s*[,;]\s*(?:Wirkstoff|Handelsname|Pr[aä]parat|Hinweis|Anweisung|Grund|Indikation)\s*[:=]|$)",
        raw_text,
        re.IGNORECASE,
    )
    return _clean_optional(match.group("value")) if match else None


def _normalize_medication_date(raw_date: str | None) -> str | None:
    if not raw_date:
        return None
    iso_match = re.fullmatch(r"\d{4}-\d{2}-\d{2}", raw_date.strip())
    if iso_match:
        return raw_date.strip()
    return _normalize_german_date(raw_date.strip())


def _medication_date_after(raw_text: str, prefix_pattern: str) -> str | None:
    match = re.search(
        rf"{prefix_pattern}\s*[:\-]?\s*(?P<date>\d{{1,2}}\.\d{{1,2}}\.(?:\d{{4}}|\d{{2}}))\b",
        raw_text,
        re.IGNORECASE,
    )
    return _normalize_german_date(match.group("date")) if match else None


def _split_medication_items(value: str) -> list[str]:
    cleaned = re.sub(r"^\s*(?:neu\s+|MED\s+Medikamente\s*:\s*)", "", value, flags=re.IGNORECASE)
    boundary = re.compile(
        r"[,;]\s+(?!(?:Einnahmebeginn|Beginn|Start|Verordnet|ATC|PZN|Wirkstoff|"
        r"Handelsname|Präparat|Hinweis|Anweisung|Grund|Indikation|Kontrolle)\b)"
        r"(?=[A-ZÄÖÜ][A-Za-zÄÖÜäöüß0-9®+./-]*"
        r"(?:\s+\([^)]{1,80}\))?(?:\s+(?:\d|[A-ZÄÖÜ])|\s*$))"
    )
    return [item.strip(" ,") for item in boundary.split(cleaned) if item.strip(" ,")]


def _looks_like_prose_without_dose(value: str) -> bool:
    compact = " ".join(value.split())
    return (
        compact.endswith(".")
        and len(compact.split()) >= 3
        and not re.search(r"\d", compact)
        and not _has_medication_dose_pattern(compact)
    )


def _has_medication_dose_pattern(value: str) -> bool:
    return bool(MEDICATION_STRENGTH_RE.search(value) or MEDICATION_SCHEDULE_RE.search(value))
