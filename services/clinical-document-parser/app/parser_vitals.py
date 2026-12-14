from __future__ import annotations

import re
from typing import Any

from .models import ClinicalCandidate
from .parser_common import (
    Section,
    _candidate,
    _document_authored_date,
    _heading_key,
    _normalize_german_date,
    _parse_localized_number,
    _repair_native_pdf_spacing_artifacts,
    _section_at_page,
)


VITAL_NUMBER_PATTERN = r"[+-]?\d+(?:[.,]\d+)?"


VITAL_PLAUSIBLE_RANGES: dict[str, tuple[float, float]] = {
    "bp_systolic": (40.0, 300.0),
    "bp_diastolic": (20.0, 200.0),
    "heart_rate": (20.0, 300.0),
    "temperature_c": (25.0, 45.0),
    "oxygen_saturation": (20.0, 100.0),
    "respiratory_rate": (3.0, 80.0),
    "weight_kg": (1.0, 500.0),
    "height_cm": (20.0, 250.0),
    "bmi": (5.0, 100.0),
}


VITAL_CANONICAL_UNITS = {
    "bp_systolic": "mmHg",
    "bp_diastolic": "mmHg",
    "heart_rate": "bpm",
    "temperature_c": "°C",
    "oxygen_saturation": "%",
    "respiratory_rate": "/min",
    "weight_kg": "kg",
    "height_cm": "cm",
    "bmi": "kg/m²",
}


VITAL_LABEL_RE = re.compile(
    r"\b(?:RR|Blutdruck|blood\s+pressure|Puls|pulse(?:\s+rate)?|Herzfrequenz|heart\s+rate|HF|Hf|"
    r"Temperatur|temperature|Temp\.?|SpO\s*2|Sauerstoffs[aä]ttigung|oxygen\s+saturation|"
    r"Atemfrequenz|respiratory\s+rate|AF|Gewicht|weight|Entlassgewicht|"
    r"Gr[oö](?:ß|ss)e|Groesse|K[oö]rpergr[oö](?:ß|ss)e|height|BMI)\b",
    re.IGNORECASE,
)


VITAL_DATE_RE = re.compile(
    r"(?<!\d)(?P<date>\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))(?!\d)"
    r"(?:\s*(?:um|,)?\s*(?P<hour>[01]?\d|2[0-3])[:.]"
    r"(?P<minute>[0-5]\d)(?:[:.](?P<second>[0-5]\d))?\s*(?:Uhr)?"
    r"\s*(?P<timezone>Z|[+-]\d{2}:?\d{2})?)?",
    re.IGNORECASE,
)


VITAL_DATE_BINDING_RE = re.compile(
    r"(?:\b(?:gemessen|erhoben)\s+(?:am|vom)\s*|"
    r"\b(?:Messung|Messdatum|Erhebungsdatum)\s*:?\s*|"
    r"\b(?:K[oö]rperliche\s+Untersuchung|K[oö]rperma(?:ß|ss)e|"
    r"Vitalwerte|Vitalparameter|RR|Blutdruck|Puls|Herzfrequenz|"
    r"Temperatur|SpO\s*2|Sauerstoffs[aä]ttigung|Atemfrequenz|"
    r"Gewicht|Gr[oö](?:ß|ss)e|BMI)\s+(?:am|vom)\s*)$",
    re.IGNORECASE,
)


def _vital_lines(section: Section) -> list[tuple[str, int | None]]:
    raw_lines = section.text.splitlines()
    pages = section.line_pages or [section.page] * len(raw_lines)
    rows: list[tuple[str, int | None]] = []
    index = 0
    while index < len(raw_lines):
        line = _repair_native_pdf_spacing_artifacts(" ".join(raw_lines[index].split()))
        page = pages[index] if index < len(pages) else section.page
        while (
            line.endswith("-")
            and index + 1 < len(raw_lines)
            and re.match(r"^[a-zäöüß]", raw_lines[index + 1].lstrip(), re.IGNORECASE)
        ):
            index += 1
            line = f"{line[:-1]}{_repair_native_pdf_spacing_artifacts(' '.join(raw_lines[index].split()))}"
        # Preserve paragraph breaks so a following unit cannot bind across one.
        rows.append((line, page))
        index += 1
    return rows


def _looks_like_vital_source(value: str) -> bool:
    if VITAL_LABEL_RE.search(value):
        return True
    # German reports frequently put an unlabeled height/weight pair in the
    # opening physical-examination sentence: ``(185 cm, 72,2 kg, BMI ...)``.
    return bool(
        re.search(
            rf"\b{VITAL_NUMBER_PATTERN}\s*(?:cm|m)\b.{0,50}\b{VITAL_NUMBER_PATTERN}\s*kg\b|"
            rf"\b{VITAL_NUMBER_PATTERN}\s*kg\b.{0,50}\b{VITAL_NUMBER_PATTERN}\s*(?:cm|m)\b",
            value,
            re.IGNORECASE,
        )
    )


def _vital_source_clusters(section: Section) -> list[tuple[str, int | None]]:
    lines = _vital_lines(section)
    clusters: list[tuple[str, int | None]] = []
    index = 0
    while index < len(lines):
        line, page = lines[index]
        if not _looks_like_vital_source(line):
            index += 1
            continue
        parts = [line]
        # OCR/native text may wrap exactly between a label and its numeric
        # value (``spO2:\n92%`` or ``AF\n19/min``). Join only that immediate
        # continuation; never merge distant measurements by page or date.
        if index + 1 < len(lines) and lines[index + 1][1] == page and (
            re.search(
                r"(?:SpO\s*2|Sauerstoffs[aä]ttigung|Puls|Herzfrequenz|HF|Hf|"
                r"Atemfrequenz|AF|Temperatur|Temp\.?|Gewicht|Gr[oö](?:ß|ss)e)\s*:?\s*$",
                line,
                re.IGNORECASE,
            )
            or re.match(rf"^\s*{VITAL_NUMBER_PATTERN}\s*(?:%|/\s*min|bpm|°?\s*C|kg|cm)\b", lines[index + 1][0], re.IGNORECASE)
            or (
                re.search(rf"{VITAL_NUMBER_PATTERN}$", line)
                and re.match(r"^(?:mm\s*Hg|kPa|kg|cm|bpm|/\s*min)(?=$|[\s,;.])", lines[index + 1][0], re.I)
            )
        ):
            index += 1
            parts.append(lines[index][0])
        clusters.append((" ".join(parts).strip(), page))
        index += 1
    return clusters


def _clean_vital_number(value: float) -> int | float:
    rounded = round(value, 2)
    return int(rounded) if rounded.is_integer() else rounded


def _vital_date(
    source_text: str,
    section: Section,
    *,
    admission_date: str | None,
    document_date: str | None,
) -> tuple[str | None, list[str], str | None]:
    def explicitly_bound_matches(value: str) -> list[re.Match[str]]:
        matches: list[re.Match[str]] = []
        for match in VITAL_DATE_RE.finditer(value):
            prefix = value[: match.start()]
            suffix = value[match.end() :].lstrip(" \t|,;:-")
            structured_suffix = bool(
                VITAL_LABEL_RE.match(suffix)
                or re.match(
                    rf"^{VITAL_NUMBER_PATTERN}\s*(?:cm|m|kg)\b.{0,50}"
                    rf"{VITAL_NUMBER_PATTERN}\s*(?:cm|m|kg)\b",
                    suffix,
                    re.IGNORECASE,
                )
            )
            # A leading date in a dedicated vital row is structured evidence.
            # Otherwise require an explicit measurement-date binding. This
            # excludes OCR-joined letter headers such as ``Berlin, 01.01.2022
            # RR ...`` from longitudinal history.
            if (not prefix.strip() and structured_suffix) or VITAL_DATE_BINDING_RE.search(prefix):
                matches.append(match)
        return matches

    matches = explicitly_bound_matches(source_text)
    if not matches:
        matches = explicitly_bound_matches(section.heading)
    resolved: list[tuple[str, str | None, bool]] = []
    for match in matches:
        normalized = _normalize_german_date(match.group("date"))
        if not normalized:
            continue
        if match.group("hour") is not None:
            clock = (
                f"{int(match.group('hour')):02d}:"
                f"{int(match.group('minute')):02d}:"
                f"{int(match.group('second') or 0):02d}"
            )
            timezone = match.group("timezone")
            if timezone and timezone != "Z" and ":" not in timezone:
                timezone = f"{timezone[:3]}:{timezone[3:]}"
            if timezone:
                resolved.append((f"{normalized}T{clock}{timezone}", f"{clock}{timezone}", True))
            else:
                # A wall-clock value without an offset must never be silently
                # interpreted as UTC. Preserve it as evidence, retain only the
                # safe date in measured_at, and force review.
                resolved.append((normalized, clock, False))
        else:
            resolved.append((normalized, None, True))
    unique = list(dict.fromkeys(resolved))
    if len(unique) > 1:
        return None, ["conflicting_measured_at"], None
    if unique:
        measured_at, source_time, timezone_safe = unique[0]
        return (
            measured_at,
            [] if timezone_safe else ["ambiguous_measured_at_timezone"],
            source_time,
        )

    heading_key = _heading_key(section.heading)
    if "aufnahme" in heading_key and admission_date:
        return admission_date, [], None
    if document_date and not admission_date and any(
        marker in heading_key
        for marker in (
            "korperlicheuntersuchung",
            "koerperlicheuntersuchung",
            "körperlicheuntersuchung",
            "korpermaße",
            "koerpermasse",
            "körpermaße",
            "vital",
        )
    ):
        # An authored/letter date is useful provenance, but it is not proof
        # that the observation happened that day. Keep it editable and force
        # an explicit reviewer decision before it can enter vital history.
        return document_date, ["inferred_measured_at_from_document_date"], None
    return None, ["missing_measured_at"], None


def _vital_candidates(
    sections: list[Section],
    *,
    document_text: str,
    admission_date: str | None,
) -> list[ClinicalCandidate]:
    rows: list[ClinicalCandidate] = []
    document_date = _document_authored_date(document_text)
    for section in sections:
        if section.target != "examination":
            continue
        for source_text, page in _vital_source_clusters(section):
            normalized, review_reasons = _normalized_vital_measurements(source_text)
            if not normalized:
                continue
            measured_at, date_reasons, source_measured_time = _vital_date(
                source_text,
                section,
                admission_date=admission_date,
                document_date=document_date,
            )
            review_reasons.extend(date_reasons)
            if measured_at:
                normalized["measured_at"] = measured_at
            if source_measured_time:
                normalized["source_measured_time"] = source_measured_time
            normalized.update(
                {
                    "assertion": "documented",
                    "semantic_role": "vital_measurement",
                    "auto_select": not review_reasons,
                    "review_reasons": list(dict.fromkeys(review_reasons)),
                }
            )
            candidate_section = _section_at_page(section, page)
            rows.append(
                _candidate(
                    "vital",
                    source_text,
                    normalized,
                    candidate_section,
                    (
                        "recognized_heading",
                        "specific_section_role",
                        *(('structured_date',) if measured_at else ()),
                        *(('requires_clinical_confirmation',) if review_reasons else ()),
                    ),
                )
            )
    return rows


def _normalized_vital_measurements(
    source_text: str,
) -> tuple[dict[str, Any], list[str]]:
    values: dict[str, list[tuple[float, str | None, str]]] = {}
    unsupported_values: dict[str, list[dict[str, str | None]]] = {}
    review_reasons: list[str] = []

    def add(field: str, raw_number: str, raw_unit: str | None, canonical_value: float) -> None:
        values.setdefault(field, []).append((canonical_value, raw_unit, raw_number))

    bp_pattern = re.compile(
        rf"\b(?:RR|Blutdruck|blood\s+pressure|BD)\s*:?\s*"
        rf"(?P<sys>{VITAL_NUMBER_PATTERN})\s*/\s*(?P<dia>{VITAL_NUMBER_PATTERN})"
        r"\s*(?P<unit>mm\s*Hg|kPa)?(?!\s*[A-Za-z])",
        re.IGNORECASE,
    )
    for match in bp_pattern.finditer(source_text):
        systolic = _parse_localized_number(match.group("sys"))
        diastolic = _parse_localized_number(match.group("dia"))
        if systolic is None or diastolic is None:
            continue
        unit = (match.group("unit") or "").replace(" ", "").casefold()
        if not unit:
            review_reasons.append("ambiguous_unit:blood_pressure")
        elif unit == "kpa":
            systolic *= 7.50062
            diastolic *= 7.50062
        add("bp_systolic", match.group("sys"), match.group("unit"), systolic)
        add("bp_diastolic", match.group("dia"), match.group("unit"), diastolic)

    composite_spans: dict[str, list[tuple[int, int]]] = {}
    composite_patterns: tuple[tuple[str, re.Pattern[str]], ...] = (
        (
            "height_cm",
            re.compile(
                rf"\b(?:Gr[oö](?:ß|ss)e|Groesse|K[oö]rpergr[oö](?:ß|ss)e|height)\b\s*:?\s*"
                rf"(?P<major>{VITAL_NUMBER_PATTERN})\s*(?:ft|feet|foot)\s*"
                rf"(?P<minor>{VITAL_NUMBER_PATTERN})\s*(?:in|inch(?:es)?|Zoll)\b",
                re.IGNORECASE,
            ),
        ),
        (
            "weight_kg",
            re.compile(
                rf"\b(?:Gewicht|weight|Entlassgewicht)\b\s*:?\s*"
                rf"(?P<major>{VITAL_NUMBER_PATTERN})\s*(?:st|stone)\s*"
                rf"(?P<minor>{VITAL_NUMBER_PATTERN})\s*(?:lb|lbs|pounds?)\b",
                re.IGNORECASE,
            ),
        ),
    )
    for field, pattern in composite_patterns:
        for match in pattern.finditer(source_text):
            major = _parse_localized_number(match.group("major"))
            minor = _parse_localized_number(match.group("minor"))
            if major is None or minor is None:
                continue
            if field == "height_cm":
                canonical = major * 30.48 + minor * 2.54
                raw_unit = "ft+in"
                if not 0 <= minor < 12:
                    review_reasons.append("invalid_composite_unit:height_cm")
            else:
                canonical = major * 6.35029318 + minor * 0.45359237
                raw_unit = "st+lb"
                if not 0 <= minor < 14:
                    review_reasons.append("invalid_composite_unit:weight_kg")
            add(
                field,
                f"{match.group('major')} {match.group('minor')}",
                raw_unit,
                canonical,
            )
            composite_spans.setdefault(field, []).append(match.span())

    scalar_patterns: tuple[tuple[str, re.Pattern[str]], ...] = (
        (
            "heart_rate",
            re.compile(
                rf"\b(?:Puls|pulse(?:\s+rate)?|Herzfrequenz|heart\s+rate|HF|Hf)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>bpm|/\s*min|min-?1|Hz)?(?!\s*[A-Za-z])",
                re.IGNORECASE,
            ),
        ),
        (
            "temperature_c",
            re.compile(
                rf"\b(?:Temperatur|temperature|Temp\.?)\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*°?\s*(?P<unit>[CF])?\b(?!\s*[A-Za-z])",
                re.IGNORECASE,
            ),
        ),
        (
            "oxygen_saturation",
            re.compile(
                rf"\b(?:SpO\s*2(?:\s*\([^)]*\))?|Sauerstoffs[aä]ttigung(?:\s*\([^)]*\))?|oxygen\s+saturation)"
                rf"\s*:?\s*(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>%)?(?!\s*[A-Za-z])",
                re.IGNORECASE,
            ),
        ),
        (
            "respiratory_rate",
            re.compile(
                rf"\b(?:Atemfrequenz|respiratory\s+rate|AF)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>/\s*min|min-?1|rpm)?(?!\s*[A-Za-z])",
                re.IGNORECASE,
            ),
        ),
        (
            "weight_kg",
            re.compile(
                rf"\b(?:Gewicht|weight|Entlassgewicht)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>kg|g|lb(?:s)?|st(?:one)?)\b",
                re.IGNORECASE,
            ),
        ),
        (
            "height_cm",
            re.compile(
                rf"\b(?:Gr[oö](?:ß|ss)e|Groesse|K[oö]rpergr[oö](?:ß|ss)e|height)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>cm|mm|m|in(?:ch)?|Zoll|ft)\b",
                re.IGNORECASE,
            ),
        ),
        (
            "bmi",
            re.compile(
                rf"\bBMI\b\s*:?\s*(?P<number>{VITAL_NUMBER_PATTERN})"
                r"\s*(?P<unit>kg\s*/\s*m(?:2|²))?(?!\s*[A-Za-z])",
                re.IGNORECASE,
            ),
        ),
    )

    for field, pattern in scalar_patterns:
        for match in pattern.finditer(source_text):
            if any(
                not (match.end() <= start or match.start() >= end)
                for start, end in composite_spans.get(field, [])
            ):
                continue
            number = _parse_localized_number(match.group("number"))
            if number is None:
                continue
            raw_unit = match.group("unit")
            unit = (raw_unit or "").replace(" ", "").casefold()
            canonical = number
            if field == "heart_rate":
                if unit == "hz":
                    canonical *= 60.0
                # A value explicitly labelled pulse/heart rate is intrinsically
                # a rate even when the source omits the conventional /min.
            elif field == "temperature_c":
                if not unit:
                    review_reasons.append("ambiguous_unit:temperature_c")
                elif unit == "f":
                    canonical = (canonical - 32.0) * 5.0 / 9.0
            elif field == "weight_kg":
                if unit == "g":
                    canonical /= 1000.0
                elif unit in {"lb", "lbs"}:
                    canonical *= 0.45359237
                elif unit in {"st", "stone"}:
                    canonical *= 6.35029318
            elif field == "height_cm":
                if unit == "m":
                    canonical *= 100.0
                elif unit == "mm":
                    canonical /= 10.0
                elif unit in {"in", "inch", "zoll"}:
                    canonical *= 2.54
                elif unit == "ft":
                    canonical *= 30.48
            add(field, match.group("number"), raw_unit, canonical)

    unsupported_patterns: tuple[tuple[str, re.Pattern[str]], ...] = (
        (
            "blood_pressure",
            re.compile(
                rf"\b(?:RR|Blutdruck|blood\s+pressure|BD)\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN}\s*/\s*{VITAL_NUMBER_PATTERN})\s*"
                r"(?P<unit>[A-Za-z][A-Za-z0-9/²-]*)",
                re.IGNORECASE,
            ),
        ),
        (
            "heart_rate",
            re.compile(
                rf"\b(?:Puls|pulse(?:\s+rate)?|Herzfrequenz|heart\s+rate|HF|Hf)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>[A-Za-z][A-Za-z0-9/²-]*)",
                re.IGNORECASE,
            ),
        ),
        (
            "temperature_c",
            re.compile(
                rf"\b(?:Temperatur|temperature|Temp\.?)\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*°?\s*(?P<unit>[A-Za-z]+)",
                re.IGNORECASE,
            ),
        ),
        (
            "oxygen_saturation",
            re.compile(
                rf"\b(?:SpO\s*2(?:\s*\([^)]*\))?|Sauerstoffs[aä]ttigung(?:\s*\([^)]*\))?|oxygen\s+saturation)"
                rf"\s*:?\s*(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>[A-Za-z]+)",
                re.IGNORECASE,
            ),
        ),
        (
            "respiratory_rate",
            re.compile(
                rf"\b(?:Atemfrequenz|respiratory\s+rate|AF)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>[A-Za-z][A-Za-z0-9/²-]*)",
                re.IGNORECASE,
            ),
        ),
        (
            "weight_kg",
            re.compile(
                rf"\b(?:Gewicht|weight|Entlassgewicht)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>[A-Za-z][A-Za-z0-9/²-]*)",
                re.IGNORECASE,
            ),
        ),
        (
            "height_cm",
            re.compile(
                rf"\b(?:Gr[oö](?:ß|ss)e|Groesse|K[oö]rpergr[oö](?:ß|ss)e|height)\b\s*:?\s*"
                rf"(?P<number>{VITAL_NUMBER_PATTERN})\s*(?P<unit>[A-Za-z][A-Za-z0-9/²-]*)",
                re.IGNORECASE,
            ),
        ),
        (
            "bmi",
            re.compile(
                rf"\bBMI\b\s*:?\s*(?P<number>{VITAL_NUMBER_PATTERN})\s*"
                r"(?P<unit>[A-Za-z][A-Za-z0-9/²-]*)",
                re.IGNORECASE,
            ),
        ),
    )
    allowed_units = {
        "blood_pressure": {"mmhg", "kpa"},
        "heart_rate": {"bpm", "min-1", "hz"},
        "temperature_c": {"c", "f"},
        "oxygen_saturation": set(),
        "respiratory_rate": {"min-1", "rpm"},
        "weight_kg": {"kg", "g", "lb", "lbs", "st", "stone"},
        "height_cm": {"cm", "mm", "m", "in", "inch", "zoll", "ft"},
        "bmi": {"kg/m2", "kg/m²"},
    }
    for field, pattern in unsupported_patterns:
        for match in pattern.finditer(source_text):
            raw_unit = match.group("unit")
            compact_unit = raw_unit.replace(" ", "").casefold()
            if compact_unit in allowed_units[field]:
                continue
            review_reasons.append(f"unsupported_unit:{field}")
            unsupported_values.setdefault(field, []).append(
                {"value": match.group("number"), "unit": raw_unit}
            )

    # Unlabeled height/weight pairs are accepted only when both conventional
    # units occur close together, as in physical-examination parentheses.
    dimension_patterns = (
        re.compile(
            rf"(?P<height>{VITAL_NUMBER_PATTERN})\s*(?P<height_unit>cm|m)\b"
            rf"(?:(?!\bBMI\b).){{0,50}}?(?P<weight>{VITAL_NUMBER_PATTERN})\s*(?P<weight_unit>kg)\b",
            re.IGNORECASE,
        ),
        re.compile(
            rf"(?P<weight>{VITAL_NUMBER_PATTERN})\s*(?P<weight_unit>kg)\b"
            rf"(?:(?!\bBMI\b).){{0,50}}?(?P<height>{VITAL_NUMBER_PATTERN})\s*(?P<height_unit>cm|m)\b",
            re.IGNORECASE,
        ),
    )
    if "height_cm" not in values and "weight_kg" not in values:
        for pattern in dimension_patterns:
            for match in pattern.finditer(source_text):
                height = _parse_localized_number(match.group("height"))
                weight = _parse_localized_number(match.group("weight"))
                if height is None or weight is None:
                    continue
                if match.group("height_unit").casefold() == "m":
                    height *= 100.0
                add("height_cm", match.group("height"), match.group("height_unit"), height)
                add("weight_kg", match.group("weight"), match.group("weight_unit"), weight)

    if not values and not unsupported_values:
        return {}, []

    normalized: dict[str, Any] = {"units": {}, "raw_measurements": {}}
    for field, occurrences in values.items():
        normalized["raw_measurements"][field] = [
            {"value": raw_number, "unit": raw_unit}
            for _, raw_unit, raw_number in occurrences
        ]
        distinct: list[float] = []
        for value, _, _ in occurrences:
            if not any(abs(value - existing) <= 0.05 for existing in distinct):
                distinct.append(value)
        if len(distinct) > 1:
            review_reasons.append(f"conflicting_measurements:{field}")
        value = occurrences[0][0]
        lower, upper = VITAL_PLAUSIBLE_RANGES[field]
        if not lower <= value <= upper:
            review_reasons.append(f"implausible_measurement:{field}")
        normalized[field] = _clean_vital_number(value)
        normalized["units"][field] = VITAL_CANONICAL_UNITS[field]
    for field, occurrences in unsupported_values.items():
        normalized["raw_measurements"].setdefault(field, []).extend(occurrences)

    systolic = normalized.get("bp_systolic")
    diastolic = normalized.get("bp_diastolic")
    if (systolic is None) != (diastolic is None):
        review_reasons.append("incomplete_blood_pressure")
    elif systolic is not None and diastolic is not None and systolic <= diastolic:
        review_reasons.append("invalid_blood_pressure_order")

    if all(field in normalized for field in ("bmi", "weight_kg", "height_cm")):
        height_m = float(normalized["height_cm"]) / 100.0
        calculated = float(normalized["weight_kg"]) / (height_m * height_m)
        if abs(float(normalized["bmi"]) - calculated) > 0.5:
            review_reasons.append("bmi_conflict")

    return normalized, list(dict.fromkeys(review_reasons))
