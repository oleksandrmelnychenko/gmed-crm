from __future__ import annotations

import re
from dataclasses import replace

from .models import ClinicalCandidate
from .parser_common import (
    DATE_AT_START_RE,
    Section,
    _candidate,
    _find_section_line,
    _normalize_german_date,
    _repair_wrapped_date_lines,
    _section_candidate,
    _section_slice,
    _strip_row_prefix,
)
from .parser_diagnoses import (
    _diagnosis_semantics,
    _is_negative_assessment,
    _split_diagnosis_assertion_clauses,
)


def _chronology_candidates(section: Section) -> list[ClinicalCandidate]:
    repaired = _repair_wrapped_date_lines(
        list(zip(section.text.splitlines(), section.line_pages, strict=False))
    )
    events: list[tuple[str, list[str], int | None]] = []
    current_date: str | None = None
    current_lines: list[str] = []
    current_page: int | None = section.page
    preamble: list[str] = []

    def flush() -> None:
        nonlocal current_date, current_lines, current_page
        if current_date and any(line.strip() for line in current_lines):
            events.append((current_date, list(current_lines), current_page))
        current_date = None
        current_lines = []

    for line, page in repaired:
        match = DATE_AT_START_RE.match(line)
        if match:
            if current_date and current_lines and re.search(
                r"\b(?:seit\s+dem|vom|am|ab|bis\s+zum)\s*$",
                current_lines[-1],
                re.IGNORECASE,
            ):
                current_lines.append(line.strip())
                continue
            flush()
            current_date = match.group("date")
            current_page = page
            if match.group("text").strip():
                current_lines.append(match.group("text").strip())
        elif current_date:
            current_lines.append(line.strip())
        elif line.strip():
            preamble.append(line.strip())
    flush()

    candidates: list[ClinicalCandidate] = []
    if preamble:
        preamble_section = replace(section, text="\n".join(preamble))
        candidate = _section_candidate(preamble_section)
        if candidate:
            candidates.append(candidate)
    for raw_date, lines, page in events:
        result = "\n".join(lines).strip()
        normalized_date = _normalize_german_date(raw_date)
        event_section = replace(
            section,
            heading=f"{section.heading} {raw_date}",
            text=result,
            page=page,
            line_pages=[],
        )
        candidates.append(
            _candidate(
                "examination",
                result,
                {
                    "title": section.heading,
                    "result": result,
                    "status": "final",
                    "kind": "other",
                    "section_role": "chronology",
                    "date": normalized_date or raw_date,
                    "assertion": "documented",
                    "semantic_role": "chronology_event",
                    "auto_select": True,
                    "review_reasons": [],
                },
                event_section,
                ("recognized_heading", "specific_section_role", "structured_date"),
            )
        )
    if candidates:
        return candidates
    fallback = _section_candidate(section)
    return [fallback] if fallback else []


def _oncology_assessment_candidates(
    section: Section,
) -> tuple[list[ClinicalCandidate], list[str]]:
    """Split a long oncology assessment into patient facts and education.

    Multi-page oncology letters often place literature background and a generic
    checkpoint-inhibitor adverse-effect catalogue between the actual assessment
    and the current plan. That catalogue remains available in ``raw_text`` but
    must not become patient diagnoses or one enormous recommendation candidate.
    """

    lines = section.text.splitlines()
    treatment = _find_section_line(lines, "Für die weitere Behandlung")
    education = _find_section_line(lines, "Die Europäische Kommission")
    safety = _find_section_line(lines, "Wichtig ist eine rasche medizinische Behandlung")
    current = _find_section_line(lines, "Aktuell haben wir")
    plan = _find_section_line(lines, "Prinzipiell ist eine Rektumresektion")

    boundaries = [index for index in (treatment, education, safety, current, plan) if index is not None]
    if not boundaries:
        fallback = _section_candidate(section)
        return ([fallback] if fallback else []), []

    candidates: list[ClinicalCandidate] = []

    assessment_end = treatment if treatment is not None else min(boundaries)
    assessment = _section_slice(
        section,
        0,
        assessment_end,
        target="examination",
        heading="Zusammenfassende Beurteilung",
    )
    if assessment:
        candidates.append(
            _candidate(
                "examination",
                assessment.text,
                {
                    "title": assessment.heading,
                    "result": assessment.text,
                    "status": "final",
                    "kind": "other",
                    "section_role": "assessment",
                    "assertion": "documented",
                    "semantic_role": "assessment",
                    "auto_select": True,
                    "review_reasons": [],
                },
                assessment,
                ("recognized_heading", "section_body", "specific_section_role"),
            )
        )

    if treatment is not None:
        treatment_end = education if education is not None else (safety or current or plan or len(lines))
        treatment_section = _section_slice(
            section,
            treatment,
            treatment_end,
            target="recommendation",
            heading="Therapiebegründung",
        )
        if treatment_section:
            candidates.append(
                _candidate(
                    "recommendation",
                    treatment_section.text,
                    {
                        "description": treatment_section.text,
                        "section_role": "treatment_recommendation",
                        "assertion": "recommended",
                        "semantic_role": "treatment_recommendation",
                        "auto_select": True,
                        "review_reasons": [],
                    },
                    treatment_section,
                    ("recognized_heading", "section_body", "specific_section_role"),
                )
            )

    if safety is not None:
        safety_end = current if current is not None else (plan or len(lines))
        safety_section = _section_slice(
            section,
            safety,
            safety_end,
            target="recommendation",
            heading="Sicherheitshinweis",
        )
        if safety_section:
            candidates.append(
                _candidate(
                    "recommendation",
                    safety_section.text,
                    {
                        "description": safety_section.text,
                        "section_role": "patient_safety_instruction",
                        "assertion": "recommended",
                        "semantic_role": "patient_safety_instruction",
                        "auto_select": True,
                        "review_reasons": [],
                    },
                    safety_section,
                    ("recognized_heading", "section_body", "specific_section_role"),
                )
            )

    if current is not None:
        current_end = plan if plan is not None else len(lines)
        current_section = _section_slice(
            section,
            current,
            current_end,
            target="examination",
            heading="Aktuelles Restaging",
        )
        if current_section:
            candidates.append(
                _candidate(
                    "examination",
                    current_section.text,
                    {
                        "title": current_section.heading,
                        "result": current_section.text,
                        "status": "final",
                        "kind": "other",
                        "section_role": "current_finding",
                        "assertion": "documented",
                        "semantic_role": "current_finding",
                        "auto_select": True,
                        "review_reasons": [],
                    },
                    current_section,
                    ("recognized_heading", "section_body", "specific_section_role"),
                )
            )

    if plan is not None:
        plan_section = _section_slice(
            section,
            plan,
            len(lines),
            target="recommendation",
            heading="Weiteres Procedere",
        )
        if plan_section:
            candidates.append(
                _candidate(
                    "recommendation",
                    plan_section.text,
                    {
                        "description": plan_section.text,
                        "section_role": "treatment_plan",
                        "assertion": "recommended",
                        "semantic_role": "treatment_plan",
                        "auto_select": True,
                        "review_reasons": [],
                    },
                    plan_section,
                    ("recognized_heading", "section_body", "specific_section_role"),
                )
            )

    warnings = []
    if education is not None and (safety is not None or current is not None):
        warnings.append(
            "Generic treatment education and adverse-effect catalogue were kept in raw text "
            "but not proposed as patient clinical facts."
        )
    return candidates, warnings


RADS_CATEGORY_STATEMENT_RE = re.compile(
    r"^(?:(?:Insgesamt|Zusammenfassend|Gesamt(?:beurteilung|einstufung|kategorie)?|Kategorie|Overall)"
    r"\b[\s:,]*)?(?:ACR[\s-]*)?(?:PI|BI|LI|TI|O|C|CAD|NI|Lung)[\s-]?RADS\b",
    re.IGNORECASE,
)


def _radiology_diagnosis_candidates(section: Section) -> list[ClinicalCandidate]:
    rows: list[ClinicalCandidate] = []
    for value in _radiology_impression_statements(section.text):
        if len(value) < 3 or _is_non_diagnostic_assessment(value):
            continue
        # A RADS category grades the study ("sehr hohe Wahrscheinlichkeit
        # für ..."). It stays in the impression block; it is not a diagnosis.
        if RADS_CATEGORY_STATEMENT_RE.match(value):
            continue
        # A reference threshold such as "(suspekt > 0,15)" qualifies a measured
        # value; it does not make the statement a suspected diagnosis.
        semantics = _diagnosis_semantics(SUSPICIOUS_THRESHOLD_RE.sub("", value))
        if semantics.target != "diagnosis":
            continue
        rows.append(
            _candidate(
                "diagnosis",
                value,
                {
                    "label": value,
                    "kind": "secondary",
                    "certainty": semantics.certainty,
                    "source_mode": "extern",
                    "assertion": semantics.assertion,
                    "semantic_role": "diagnosis",
                    "auto_select": semantics.auto_select,
                    "review_reasons": list(semantics.review_reasons),
                },
                section,
                (
                    "recognized_heading",
                    "radiology_impression",
                    "explicit_suspicion"
                    if semantics.assertion == "suspected"
                    else "explicit_positive_context",
                    *(semantics.confidence_signals[-1:] if semantics.review_reasons else ()),
                ),
            )
        )
    return rows


RADIOLOGY_STUDY_INTRO_RE = re.compile(
    r"\b(?:nachfolgende|folgende)\s+Untersuchung(?:en)?\s+(?:durchf[üu]hrten|durchgef[üu]hrt|vorgenommen)",
    re.IGNORECASE,
)


def _radiology_study_title(text: str) -> str | None:
    """Name of the study a radiology letter reports on ("... MRT der Prostata")."""

    lines = text.splitlines()
    for index, line in enumerate(lines):
        if not RADIOLOGY_STUDY_INTRO_RE.search(line):
            continue
        for following in lines[index + 1 : index + 4]:
            study = " ".join(following.split())
            if not study:
                continue
            study = re.split(r"\s*[(:;]|,\s", study, maxsplit=1)[0].strip(" .")
            return study if 6 <= len(study) <= 120 else None
    return None


RADIOLOGY_STUDY_DATE_RES = (
    re.compile(r"\bS\s*_\s*DATE\s*(?P<date>\d{1,2}\.\d{1,2}\.\d{4})(?!\d)"),
    re.compile(
        r"\bam\s+(?P<date>\d{1,2}\.\d{1,2}\.\d{4})(?!\d)\s+(?:\w+\s+){0,3}?"
        r"(?:nachfolgende|folgende)\s+Untersuchung",
        re.IGNORECASE,
    ),
)


def _radiology_study_date(text: str) -> str | None:
    """Date of the study ("bei dem wir am 02.03.2026 nachfolgende Untersuchungen ...")."""

    compact = " ".join(text.split())
    dates = {
        normalized
        for pattern in RADIOLOGY_STUDY_DATE_RES
        for match in pattern.finditer(compact)
        if (normalized := _normalize_german_date(match.group("date")))
    }
    return dates.pop() if len(dates) == 1 else None


REFERRER_COURTESY_RE = re.compile(
    r"\bbitte\s+per\s+(?:Fax|E-?Mail|Mail|Post)\b|^\W*Vielen\s+Dank\W*$|^\W*Mit\s+Dank\W*$",
    re.IGNORECASE,
)


def _drop_referrer_courtesy(candidate: ClinicalCandidate) -> None:
    """Remove requests to the referring doctor (fax/mail contact, thanks).

    They address the colleague, not the patient's care, and carry the
    practice's contact details into the patient record.
    """

    sentences = re.split(r"(?<=[.!?])\s+", " ".join(candidate.value.split()))
    kept = [sentence for sentence in sentences if not REFERRER_COURTESY_RE.search(sentence)]
    if len(kept) == len(sentences):
        return
    value = " ".join(kept).strip()
    candidate.value = value
    if "description" in candidate.normalized:
        candidate.normalized["description"] = value


SUSPICIOUS_THRESHOLD_RE = re.compile(
    r"\(\s*(?:suspekt|auffällig|pathologisch)\s*(?:[<>]=?|ab|über|unter)\s*[\d.,]+[^)]*\)",
    re.IGNORECASE,
)


NUMBERED_ITEM_START_RE = re.compile(r"^\s*\d{1,2}[.)]\s+(?=\S)")


def _radiology_impression_statements(text: str) -> list[str]:
    """Statements of an impression, one numbered item at a time.

    Joining a numbered list before sentence splitting left the next item's
    number ("2.") glued to the previous statement. A statement that is
    negative only in a trailing clause (``...; keine akute Frakturgefahr``)
    keeps its positive leading clauses instead of being dropped entirely.
    """

    items: list[list[str]] = []
    for line in text.splitlines():
        if not line.strip():
            continue
        if NUMBERED_ITEM_START_RE.match(line) or not items:
            items.append([line])
        else:
            items[-1].append(line)
    statements: list[str] = []
    for item in items:
        for statement in _split_clinical_statements("\n".join(item)):
            value = re.sub(r"\s+\d{1,2}[.)]$", "", _strip_row_prefix(statement)).strip()
            if not value:
                continue
            if not _is_negative_assessment(value):
                statements.append(value)
                continue
            for clause in _split_diagnosis_assertion_clauses(value):
                # Lower-case fragments are qualifiers of the preceding clause
                # ("soweit in der MRT fassbar"), not standalone statements.
                if clause[:1].isupper() and not _is_negative_assessment(clause):
                    statements.append(clause)
    return statements


def _split_clinical_statements(text: str) -> list[str]:
    statements: list[str] = []
    joined = " ".join(line.strip() for line in text.splitlines() if line.strip())
    for sentence in re.split(r"(?<=[.!?])\s+(?=[A-ZÄÖÜ])", joined):
        for clause in re.split(r"\s+(?:jedoch|aber)\s+", sentence, flags=re.IGNORECASE):
            if clause.strip():
                statements.append(clause.strip())
    return statements


def _is_non_diagnostic_assessment(value: str) -> bool:
    return bool(
        re.search(
            r"\b(?:zufriedenstellend(?:e[rsnm]?)?\s+verlauf|digital\s+erstellt|"
            r"ohne\s+unterschrift\s+gültig|bilddaten\s+werden|langfristig\s+elektronisch)\b",
            value,
            re.IGNORECASE,
        )
    )
