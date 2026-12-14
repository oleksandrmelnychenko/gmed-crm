from __future__ import annotations

import re
import uuid
from dataclasses import dataclass, field, replace
from datetime import date
from typing import Any

from .models import ClinicalCandidate, SourceEvidence, Target


SUPPORTED_TARGETS = {
    "diagnosis",
    "anamnesis",
    "medication",
    "examination",
    "lab_result",
    "vital",
    "recommendation",
}


DATE_AT_START_RE = re.compile(
    r"^\s*(?P<date>\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))(?!\d)\s*(?P<text>.*)$"
)


WRAPPED_DATE_RE = re.compile(
    r"^\s*(?P<prefix>\d{1,2}\.\d{1,2}\.)(?P<year>\d)(?P<text>\s+.*)?$"
)


# Candidate confidence describes how strongly the parser evidence supports its
# semantic classification. It is deliberately not a claim about medical truth.
CONFIDENCE_BASE = 0.35


CONFIDENCE_SIGNALS: dict[str, float] = {
    "recognized_heading": 0.20,
    "diagnosis_section": 0.15,
    "section_body": 0.12,
    "specific_section_role": 0.08,
    "coherent_text": 0.08,
    "explicit_positive_context": 0.10,
    "explicit_suspicion": 0.14,
    "explicit_negation": 0.17,
    "explicit_rule_out": 0.16,
    "explicit_history": 0.17,
    "family_history_context": 0.18,
    "encounter_term": 0.16,
    "structured_date": 0.17,
    "radiology_impression": 0.15,
    "dose_pattern": 0.15,
    "structured_medication_row": 0.14,
    "explicit_active_ingredient": 0.12,
    "medication_lifecycle": 0.08,
    "redirected_from_diagnosis": -0.05,
    "requires_clinical_confirmation": -0.10,
    "possible_ocr_artifact": -0.12,
}


@dataclass
class Section:
    target: Target
    heading: str
    text: str
    page: int | None
    line_pages: list[int] = field(default_factory=list)


def _normalize_text(text: str) -> str:
    text = _normalize_layout_text(text)
    # Tabs carry column boundaries from native PDF table extraction. Collapsing
    # them into spaces made laboratory rows impossible to reconstruct reliably.
    text = re.sub(r" {2,}", " ", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip(" \t\n")


def _normalize_layout_text(text: str) -> str:
    # OCR engines can occasionally return an unpaired UTF-16 surrogate. It is
    # not valid Unicode and Pydantic/JSON cannot safely serialize it. Preserve
    # the rest of the document and mark only the damaged code point.
    text = re.sub(r"[\ud800-\udfff]", "\ufffd", text)
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = re.sub(r"\n{3,}", "\n\n", text)
    # Keep leading and trailing form-feeds. They encode empty PDF pages and
    # are required for stable one-based source page numbers.
    return text.strip(" \t\n")


def _parse_localized_number(value: str) -> float | None:
    compact = value.strip().replace(" ", "")
    if not compact:
        return None
    if "," in compact:
        compact = compact.replace(".", "").replace(",", ".")
    elif (
        compact.count(".") == 1
        and len(compact.rsplit(".", 1)[1]) == 3
        # A thousands group never follows a lone zero: '0.040' is 0.04.
        and compact.lstrip("+-").split(".", 1)[0] != "0"
    ):
        compact = compact.replace(".", "")
    try:
        return float(compact)
    except ValueError:
        return None


def _document_stay_dates(text: str) -> tuple[str | None, str | None]:
    match = re.search(
        r"(?:station[aä]re\s+Behandlung\s+vom|(?:der|die)\s+sich\s+vom)\s+"
        r"(?P<start>\d{1,2}\.(?:\d{1,2}\.)?(?:\d{4})?)\s*"
        r"(?:bis(?:\s+zum)?|[-–—])\s*"
        r"(?P<end>\d{1,2}\.\d{1,2}\.\d{4})",
        text,
        re.IGNORECASE,
    )
    if not match:
        return None, None
    end = _normalize_german_date(match.group("end"))
    if not end:
        return None, None
    end_year, end_month, _ = end.split("-")
    start_raw = match.group("start")
    if re.fullmatch(r"\d{1,2}\.", start_raw):
        start_raw = f"{start_raw}{int(end_month):02d}.{end_year}"
    elif re.fullmatch(r"\d{1,2}\.\d{1,2}\.", start_raw):
        start_raw = f"{start_raw}{end_year}"
    start = _normalize_german_date(start_raw)
    return start, end


def _document_authored_date(text: str) -> str | None:
    """Return only a date explicitly presented as document/letter metadata."""

    patterns = (
        r"(?:Berichtsdatum|Briefdatum|Dokumentdatum|Datum)\s*:?\s*"
        r"(?P<date>\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))(?!\d)",
        r"^[^\n\f,]{2,80},\s*(?P<date>\d{1,2}\.\d{1,2}\.\d{4})(?!\d)\s*$",
    )
    dates: list[str] = []
    for pattern in patterns:
        for match in re.finditer(pattern, text, re.IGNORECASE | re.MULTILINE):
            normalized = _normalize_german_date(match.group("date"))
            if normalized:
                dates.append(normalized)
    unique = list(dict.fromkeys(dates))
    return unique[0] if len(unique) == 1 else None


def _lab_cells(line: str) -> list[str]:
    if "\t" in line:
        cells = [cell.strip() for cell in line.split("\t")]
        while cells and not cells[0]:
            cells.pop(0)
        while cells and not cells[-1]:
            cells.pop()
        return cells
    return [cell.strip() for cell in re.split(r"\s{2,}", line.strip()) if cell.strip()]


def _heading_key(value: str) -> str:
    return re.sub(r"[^\wäöüßа-яіїєґ]+", "", value.casefold(), flags=re.UNICODE)


def _section_role(heading: str) -> str:
    key = _heading_key(heading)
    if key in {
        "klinischeangaben",
        "indikation",
        "rechtfertigendeindikation",
        "fragestellung",
        "vorstellungsgrund",
        "untersuchungsanlass",
        "clinicalhistory",
        "clinicalindication",
        "indication",
        "presentingcomplaint",
    }:
        return "indication"
    if key in {"familienanamnese", "familyhistory"}:
        return "family_history"
    if key in {"eigenanamnese", "vorgeschichte", "pastmedicalhistory", "medicalhistory"}:
        return "personal_history"
    if key in {"sozialanamnese", "socialhistory"}:
        return "social_history"
    if key in {"befund", "findings"}:
        return "finding"
    if key in {"beurteilung", "impression"}:
        return "impression"
    if key.startswith("zusammenfassendebeurteilun"):
        return "assessment"
    if key.startswith("chronologie"):
        return "chronology"
    if key.startswith("labor") or key == "labresults":
        return "laboratory"
    if key in {"körpermaße", "körpermasse", "koerpermasse", "karnofskyindex"}:
        return "measurement"
    if key == "aktuell":
        return "current"
    return "section"


def _candidate(
    target: Target,
    value: str,
    normalized: dict[str, Any],
    section: Section,
    confidence_signals: tuple[str, ...] = (),
) -> ClinicalCandidate:
    normalized = dict(normalized)
    confidence, basis = _confidence_from_evidence(value, confidence_signals)
    normalized["confidence_kind"] = "semantic_classification"
    normalized["confidence_basis"] = basis
    auto_select = normalized.get("auto_select", True)
    return ClinicalCandidate(
        id=str(uuid.uuid4()),
        target=target,
        value=value.strip(),
        normalized=normalized,
        confidence=confidence,
        selected=bool(auto_select),
        source=SourceEvidence(page=section.page, section=section.heading, text=value.strip()),
    )


def _confidence_from_evidence(
    value: str,
    signals: tuple[str, ...],
) -> tuple[float, dict[str, Any]]:
    unique_signals = list(dict.fromkeys(signals))
    if _looks_like_coherent_text(value):
        unique_signals.append("coherent_text")
    if _looks_like_ocr_artifact(value):
        unique_signals.append("possible_ocr_artifact")

    components = [
        {"signal": signal, "impact": CONFIDENCE_SIGNALS[signal]}
        for signal in unique_signals
        if signal in CONFIDENCE_SIGNALS
    ]
    score = CONFIDENCE_BASE + sum(component["impact"] for component in components)
    score = round(max(0.05, min(0.98, score)), 2)
    return score, {
        "method": "semantic_rules_v1",
        "base": CONFIDENCE_BASE,
        "signals": components,
    }


def _looks_like_coherent_text(value: str) -> bool:
    compact = value.strip()
    if not 3 <= len(compact) <= 2000:
        return False
    alpha = sum(character.isalpha() for character in compact)
    return alpha >= 3 and alpha / max(1, len(compact)) >= 0.35


def _looks_like_ocr_artifact(value: str) -> bool:
    if "\ufffd" in value:
        return True
    tokens = value.split()
    mixed_tokens = sum(
        bool(re.search(r"[A-Za-zÄÖÜäöüß]\d|\d[A-Za-zÄÖÜäöüß]", token))
        for token in tokens
    )
    return bool(tokens) and mixed_tokens >= 2


def _section_at_page(section: Section, page: int | None) -> Section:
    return replace(section, page=page, line_pages=[])


def _strip_row_prefix(line: str) -> str:
    value = re.sub(
        r"^\s*(?:[•*\-–—]+\s*|(?:\d+|[a-z])[.)]\s+|o\s{2,})",
        "",
        line,
    ).strip()
    dated = DATE_AT_START_RE.match(value)
    if dated and dated.group("text"):
        return dated.group("text").strip()
    return value


def _repair_wrapped_date_lines(lines: list[tuple[str, int]]) -> list[tuple[str, int]]:
    repaired: list[tuple[str, int]] = []
    index = 0
    while index < len(lines):
        line, page = lines[index]
        match = WRAPPED_DATE_RE.match(line)
        if match and index + 1 < len(lines):
            next_line, _ = lines[index + 1]
            continuation = re.match(r"^\s*(?P<digit>\d)(?:\s+(?P<remainder>.*))?$", next_line)
            if continuation:
                suffix = match.group("text") or ""
                remainder = continuation.group("remainder") or ""
                repaired.append(
                    (
                        f"{match.group('prefix')}{match.group('year')}"
                        f"{continuation.group('digit')}{suffix}"
                        f"{' ' + remainder if remainder else ''}",
                        page,
                    )
                )
                index += 2
                continue
        repaired.append((line, page))
        index += 1
    return repaired


def _normalize_german_date(value: str) -> str | None:
    match = re.fullmatch(r"(\d{1,2})\.(\d{1,2})\.(\d{2}|\d{4})", value.strip())
    if not match:
        return None
    day, month, year = (int(part) for part in match.groups())
    if year < 100:
        year += 2000 if year < 70 else 1900
    try:
        return date(year, month, day).isoformat()
    except ValueError:
        return None


def _find_section_line(lines: list[str], prefix: str) -> int | None:
    normalized_prefix = " ".join(prefix.casefold().split())
    for index, line in enumerate(lines):
        normalized = " ".join(line.casefold().split())
        if normalized.startswith(normalized_prefix):
            return index
    return None


def _section_slice(
    section: Section,
    start: int,
    end: int,
    *,
    target: Target,
    heading: str,
) -> Section | None:
    lines = section.text.splitlines()[start:end]
    if not any(line.strip() for line in lines):
        return None
    pages = section.line_pages[start:end]
    return Section(
        target=target,
        heading=heading,
        text="\n".join(lines).strip(),
        page=next((page for page in pages if page is not None), section.page),
        line_pages=list(pages),
    )


def _section_candidate(section: Section) -> ClinicalCandidate | None:
    # A Befund keeps the paragraphs of the source; staff read it as written.
    value = _normalize_section_body(
        section.text, keep_paragraphs=section.target == "examination"
    )
    if not value:
        return None
    role = _section_role(section.heading)
    normalized: dict[str, Any]
    if section.target == "anamnesis":
        assertion = {
            "family_history": "family_history",
            "personal_history": "historical",
        }.get(role, "documented")
        normalized = {
            "anamnese_aktuelle": value,
            "section_role": role,
            "assertion": assertion,
            "semantic_role": role if role != "section" else "anamnesis",
            "auto_select": True,
            "review_reasons": [],
        }
    elif section.target == "examination":
        normalized = {
            "title": section.heading,
            "result": value,
            "status": "final",
            "kind": "other",
            "section_role": role,
            "assertion": "documented",
            "semantic_role": role if role != "section" else "examination",
            "auto_select": True,
            "review_reasons": [],
        }
    else:
        normalized = {
            "description": value,
            "section_role": role,
            "assertion": "documented",
            "semantic_role": role if role != "section" else section.target,
            "auto_select": True,
            "review_reasons": [],
        }
    return _candidate(
        section.target,
        value,
        normalized,
        section,
        ("recognized_heading", "section_body", "specific_section_role"),
    )


def _normalize_section_body(text: str, *, keep_paragraphs: bool = False) -> str:
    """One cleaned line per source line, hyphenated line ends joined.

    With ``keep_paragraphs`` a blank source line (or a run of them) stays as
    one blank line between paragraphs, unless a hyphenated word continues
    after it (a page break inside a word).
    """
    value = ""
    paragraph_break = False
    for raw in text.splitlines():
        if not raw.strip():
            paragraph_break = keep_paragraphs and bool(value)
            continue
        line = _repair_native_pdf_spacing_artifacts(" ".join(raw.split()))
        if value.endswith("-") and line[:1].islower():
            value = f"{value[:-1]}{line}"
        elif paragraph_break:
            value = f"{value}\n\n{line}"
        else:
            value = f"{value}\n{line}".strip()
        paragraph_break = False
    return value


def _repair_native_pdf_spacing_artifacts(text: str) -> str:
    """Repair only allowlisted kerning splits seen in otherwise-good PDF text layers.

    A broad "join adjacent tokens" rule would corrupt genuine prose. These
    patterns therefore cover deterministic date formatting and a small set of
    common German radiology words whose glyph runs are often split by embedded
    font positioning.
    """

    text = re.sub(r"\b(\d{2})\s*/\s*(\d{2})\s+(\d{2})\b", r"\1/\2\3", text)
    text = re.sub(
        r"\b(Colon|Rektum)\s*-\s*(Ca)\b",
        r"\1-\2",
        text,
        flags=re.IGNORECASE,
    )
    repairs = (
        (r"\bm\s+it\b", "mit"),
        (r"\bD\s+arstellung\b", "Darstellung"),
        (r"\bparenchymatö\s+se\b", "parenchymatöse"),
        (r"\blympho\s+gene\b", "lymphogene"),
    )
    for pattern, replacement in repairs:
        text = re.sub(pattern, replacement, text)
    return text
