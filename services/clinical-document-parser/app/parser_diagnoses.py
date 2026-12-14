from __future__ import annotations

import re
from dataclasses import dataclass

from .english_sections import prose_diagnosis_rows
from .models import ClinicalCandidate, Target
from .parser_common import (
    DATE_AT_START_RE,
    Section,
    _candidate,
    _section_at_page,
    _strip_row_prefix,
)


SUSPICION_RE = re.compile(
    r"(?:^|[\s:;(])(?:V\s*\.?\s*a\s*\.?|Verdacht(?:\s+auf)?|suspekt(?:e[rsnm]?)?|"
    r"suspected|possible|probable|suspicious\s+for|cannot\s+(?:be\s+)?excluded?|cannot\s+rule\s+out|"
    r"can(?:not|'t)\s+be\s+ruled\s+out|not\s+(?:yet\s+)?(?:excluded|ruled\s+out))(?=\s|$|[,:;.])",
    re.IGNORECASE,
)


RULE_OUT_RE = re.compile(
    r"(?:^|[\s:;(])(?:(?:zum\s+)?Ausschluss(?:\s+(?:von|einer?|des))?|"
    r"(?<!cannot\s)(?<!not\s)rule\s+out|exclusion\s+of|r/o)(?=\s|$|[,:;.])",
    re.IGNORECASE,
)


NEGATION_RE = re.compile(
    r"(?:"
    r"\bkein(?:e|en|em|er|es)?\b|"
    r"\bohne\b|"
    r"\bverneint(?:e[rsnm]?)?\b|"
    r"\bnicht\s+(?:nachweisbar|vorhanden|erkennbar)\b|"
    r"\bnegativ(?:e[rsnm]?)?\s+(?:auf|f[uü]r)\b|"
    r"\bausgeschlossen\b|"
    r"\bnichts\s+beweisend(?:e[rsnm]?)?\b|"
    r"\bunauff[aä]llig(?:e[rsnm]?)?\b|"
    r"\bregelrecht(?:e[rsnm]?)?\b|\bno\b|\bwithout\b|\bnegative\s+for\b|"
    r"\bdenies\b|\bnot\s+(?:seen|detected|identified|present)\b|\bruled\s+out\b"
    r")",
    re.IGNORECASE,
)


LEADING_NEGATION_RE = re.compile(
    r"^\s*(?:kein(?:e|en|em|er|es)?|ohne|unauff[aä]llig(?:e[rsnm]?)?|"
    r"regelrecht(?:e[rsnm]?)?|negativ(?:e[rsnm]?)?|no|without|negative\s+for|denies)\b",
    re.IGNORECASE,
)


NEGATED_PREDICATE_RE = re.compile(
    r"\b(?:ausgeschlossen|nicht\s+(?:nachweisbar|vorhanden|erkennbar)|"
    r"verneint(?:e[rsnm]?)?|not\s+(?:seen|detected|detectable|identified|present)|"
    r"(?<!be\s)ruled\s+out|(?<!be\s)excluded)\b",
    re.IGNORECASE,
)


HISTORY_RE = re.compile(
    r"(?:^|[\s:;(])(?:Z\s*\.?\s*n\s*\.?|Zustand\s+nach|anamnestisch|in\s+der\s+Vorgeschichte|"
    r"history\s+of|past\s+history\s+of|status\s+post|s/p)(?=\s|$|[,:;.])",
    re.IGNORECASE,
)


FAMILY_HISTORY_RE = re.compile(
    r"(?:"
    r"\bFamilienanamnese\b|"
    r"\bfamili[aä]re\s+(?:Anamnese|Belastung)\b|"
    r"\bin\s+der\s+Familie\b|"
    r"\bbei\s+(?:Mutter|Vater|Eltern|Bruder|Schwester|Gro[ßs]eltern)\b|\bfamily\s+history\b"
    r")",
    re.IGNORECASE,
)


ENCOUNTER_RE = re.compile(
    r"(?:"
    r"\b(?:Kontroll|Vorsorge|Nachsorge|Aufnahme|Verlaufs)untersuchung\b|"
    r"\b(?:Erst|Wieder)vorstellung\b|"
    r"\b(?:Verlaufs|Nach|Routine)kontrolle\b|"
    r"\b(?:internistisch(?:e[rsnm]?)?\s+)?(?:kardiologisch(?:e[rsnm]?)?|onkologisch(?:e[rsnm]?)?|neurologisch(?:e[rsnm]?)?)\s+Untersuchung\b"
    r")",
    re.IGNORECASE,
)


DEVICE_HISTORY_RE = re.compile(
    r"^\s*(?:implantierter\s+)?(?:Defibrillator|Herzschrittmacher|Port(?:implantation)?)\b",
    re.IGNORECASE,
)


DIAGNOSIS_DETAIL_RE = re.compile(
    r"^(?:Klinik\s*:|(?:prim[aä]r\s+)?erfolgreiche\s+(?:Elektro)?kardioversion\b|"
    r"CHA[\w-]*Score\b)",
    re.IGNORECASE,
)


DIAGNOSIS_CODE_BLOCK_RE = re.compile(r"^(?:ICD(?:-10)?|OPS)\s*:", re.IGNORECASE)


ONCOLOGY_DIAGNOSIS_CONTINUATION_RE = re.compile(
    r"^(?:Kolon\s+ascendens|Rektumkarzinom|UICC\s+Stadium|"
    r"[cpyr]?T\d|[cpyr]?N[+\d]|G\d|R\d|L\d|V\d|Pn\d|"
    r"Immunhistochemisch|Mikrosatelliten|KRAS\b|BRAF\b)",
    re.IGNORECASE,
)


LOWERCASE_CLINICAL_LABEL_RE = re.compile(
    r"^(?:akut|chronisch|subakut|rezidivierend|persistierend|arteriell|"
    r"essentiell|sekundär)[a-zäöüß]*\s+[A-ZÄÖÜ]",
    re.IGNORECASE,
)


@dataclass(frozen=True)
class DiagnosisSemantics:
    target: Target
    assertion: str
    semantic_role: str
    certainty: str | None
    auto_select: bool
    review_reasons: tuple[str, ...]
    confidence_signals: tuple[str, ...]


def _is_negative_assessment(value: str, include_rule_out: bool = True) -> bool:
    return bool(NEGATION_RE.search(value) or (include_rule_out and RULE_OUT_RE.search(value)))


def _diagnosis_has_negation(value: str) -> bool:
    """Detect an assertion about the diagnosis, not an incidental modifier.

    A broad ``\bohne\b`` search made a confirmed event such as a stroke become
    negated merely because its narrative said ``bislang ohne Antikoagulation``.
    Leading negation and explicit negated predicates remain safety-sensitive.
    """

    if SUSPICION_RE.search(value) and re.search(r"\b(?:cannot|can't|not\s+(?:yet\s+)?(?:excluded|ruled\s+out))\b", value, re.IGNORECASE):
        return False
    return bool(LEADING_NEGATION_RE.search(value) or NEGATED_PREDICATE_RE.search(value))


def _diagnosis_semantics(value: str) -> DiagnosisSemantics:
    if re.match(r"^(?:Normal\s+.+\b(?:supply|markers|values|levels|function)\b|Therapeutically\s+improved\b|Normalized\b)", value, re.IGNORECASE):
        return DiagnosisSemantics(
            target="examination", assertion="documented", semantic_role="finding",
            certainty=None, auto_select=False,
            review_reasons=("finding_is_not_an_active_diagnosis",),
            confidence_signals=("recognized_heading", "redirected_from_diagnosis", "requires_clinical_confirmation"),
        )
    if FAMILY_HISTORY_RE.search(value):
        return DiagnosisSemantics(
            target="anamnesis",
            assertion="family_history",
            semantic_role="family_history",
            certainty=None,
            auto_select=True,
            review_reasons=(),
            confidence_signals=(
                "recognized_heading",
                "family_history_context",
                "redirected_from_diagnosis",
            ),
        )
    if HISTORY_RE.match(value) or DEVICE_HISTORY_RE.match(value):
        return DiagnosisSemantics(
            target="anamnesis",
            assertion="historical",
            semantic_role="personal_history",
            certainty=None,
            auto_select=True,
            review_reasons=(),
            confidence_signals=(
                "recognized_heading",
                "explicit_history",
                "redirected_from_diagnosis",
            ),
        )
    if RULE_OUT_RE.search(value):
        return DiagnosisSemantics(
            target="examination",
            assertion="rule_out",
            semantic_role="diagnostic_intent",
            certainty=None,
            auto_select=False,
            review_reasons=("rule_out_is_not_an_active_diagnosis",),
            confidence_signals=(
                "recognized_heading",
                "explicit_rule_out",
                "redirected_from_diagnosis",
                "requires_clinical_confirmation",
            ),
        )
    if DIAGNOSIS_DETAIL_RE.search(value):
        return DiagnosisSemantics(
            target="examination",
            assertion="documented",
            semantic_role="diagnosis_detail",
            certainty=None,
            auto_select=True,
            review_reasons=(),
            confidence_signals=(
                "recognized_heading",
                "redirected_from_diagnosis",
                "specific_section_role",
            ),
        )
    if _diagnosis_has_negation(value):
        return DiagnosisSemantics(
            target="examination",
            assertion="negated",
            semantic_role="negative_finding",
            certainty=None,
            auto_select=False,
            review_reasons=("negative_statement_is_not_an_active_diagnosis",),
            confidence_signals=(
                "recognized_heading",
                "explicit_negation",
                "redirected_from_diagnosis",
                "requires_clinical_confirmation",
            ),
        )
    if ENCOUNTER_RE.search(value):
        return DiagnosisSemantics(
            target="examination",
            assertion="documented",
            semantic_role="encounter",
            certainty=None,
            auto_select=True,
            review_reasons=(),
            confidence_signals=(
                "recognized_heading",
                "encounter_term",
                "redirected_from_diagnosis",
            ),
        )
    if SUSPICION_RE.search(value):
        return DiagnosisSemantics(
            target="diagnosis",
            assertion="suspected",
            semantic_role="diagnosis",
            certainty="verdacht",
            auto_select=False,
            review_reasons=("suspected_diagnosis_requires_confirmation",),
            confidence_signals=(
                "recognized_heading",
                "diagnosis_section",
                "explicit_suspicion",
                "requires_clinical_confirmation",
            ),
        )
    return DiagnosisSemantics(
        target="diagnosis",
        assertion="confirmed",
        semantic_role="diagnosis",
        certainty="bestaetigt",
        auto_select=True,
        review_reasons=(),
        confidence_signals=(
            "recognized_heading",
            "diagnosis_section",
            "explicit_positive_context",
        ),
    )


def _split_diagnosis_assertion_clauses(value: str) -> list[str]:
    # Diagnosis blocks are already processed line by line. Splitting on full
    # stops would corrupt German assertion abbreviations such as ``Z.n.`` and
    # ``V.a.``; semicolons and an assertion introduced after a comma are safe
    # boundaries for the structured lists handled here.
    clauses = re.split(r"\s*;\s*", value)
    split_clauses: list[str] = []
    assertion_after_comma = re.compile(
        r",\s+(?=(?:kein(?:e|en|em|er|es)?|ohne|verneint|Ausschluss|"
        r"Z\s*\.?\s*n\s*\.?|Zustand\s+nach|V\s*\.?\s*a\s*\.?|Verdacht|"
        r"no|negative\s+for|denies|rule\s+out|history\s+of|suspected|possible|probable)\b)",
        re.IGNORECASE,
    )
    for clause in clauses:
        split_clauses.extend(assertion_after_comma.split(clause))
    return [clause.strip(" ,") for clause in split_clauses if clause.strip(" ,")]


def _looks_like_standalone_oncology_diagnosis(value: str) -> bool:
    compact = value.strip()
    if not compact or ONCOLOGY_DIAGNOSIS_CONTINUATION_RE.match(compact):
        return False
    if HISTORY_RE.match(compact) or DEVICE_HISTORY_RE.match(compact):
        return True
    if LOWERCASE_CLINICAL_LABEL_RE.match(compact):
        return True
    if len(compact) > 60 or compact[0].islower():
        return False
    return not bool(re.search(r"[.;]", compact))


def _diagnosis_rows(
    section: Section,
    *,
    fold_wrapped: bool,
) -> list[tuple[str, int | None]]:
    if not fold_wrapped:
        return [
            (
                _strip_row_prefix(line),
                section.line_pages[index] if index < len(section.line_pages) else section.page,
            )
            for index, line in enumerate(section.text.splitlines())
            if _strip_row_prefix(line)
        ]

    rows: list[tuple[str, int | None]] = []
    current_lines: list[str] = []
    current_page: int | None = section.page

    def flush() -> None:
        nonlocal current_lines, current_page
        value = ""
        for part in (part.strip() for part in current_lines if part.strip()):
            if value.endswith("-") and part[:1].islower():
                value = f"{value[:-1]}{part}"
            else:
                value = f"{value} {part}".strip()
        value = re.sub(r"\bmm/(?:20yy|yyyy)\b", "", value, flags=re.IGNORECASE)
        value = " ".join(value.split()).strip(" ,;")
        if value:
            rows.append((value, current_page))
        current_lines = []
        current_page = section.page

    skipping_code_block = False
    for index, line in enumerate(section.text.splitlines()):
        page = section.line_pages[index] if index < len(section.line_pages) else section.page
        compact = line.strip()
        if DIAGNOSIS_CODE_BLOCK_RE.match(compact):
            flush()
            skipping_code_block = True
            continue
        dated = DATE_AT_START_RE.match(compact)
        list_item = re.match(
            r"^(?:[•*\-–—]+\s*|(?:\d+|[a-z])[.)]\s+|o\s{2,})",
            compact,
        )
        if skipping_code_block and not (dated or list_item):
            continue
        if dated or list_item:
            skipping_code_block = False
        value = _strip_row_prefix(line)
        if not value:
            continue
        if dated or list_item or (current_lines and _looks_like_standalone_oncology_diagnosis(value)):
            flush()
            current_page = page
        elif not current_lines:
            current_page = page
        current_lines.append(value)
    flush()
    return rows


def _diagnosis_candidates(
    section: Section,
    *,
    fold_wrapped: bool = False,
    english_prose: bool = False,
) -> list[ClinicalCandidate]:
    rows: list[ClinicalCandidate] = []
    source_rows = prose_diagnosis_rows(section.text, section.line_pages, section.page) if english_prose else _diagnosis_rows(section, fold_wrapped=fold_wrapped)
    for row_value, page in source_rows:
        if not row_value or len(row_value) < 3:
            continue
        candidate_section = _section_at_page(section, page)
        for value in _split_diagnosis_assertion_clauses(row_value):
            semantics = _diagnosis_semantics(value)
            common = {
                "assertion": semantics.assertion,
                "semantic_role": semantics.semantic_role,
                "auto_select": semantics.auto_select,
                "review_reasons": list(semantics.review_reasons),
            }
            if semantics.target == "diagnosis":
                normalized = {
                    **common,
                    "label": value,
                    "kind": "secondary",
                    "certainty": semantics.certainty,
                    "source_mode": "extern",
                }
            elif semantics.target == "anamnesis":
                normalized = {
                    **common,
                    "anamnese_aktuelle": value,
                    "history_text": value,
                    "section_role": semantics.semantic_role,
                }
            else:
                normalized = {
                    **common,
                    "title": value if semantics.semantic_role == "encounter" else "Diagnostische Aussage",
                    "result": value,
                    "status": "final",
                    "kind": "other",
                    "section_role": semantics.semantic_role,
                }
            rows.append(
                _candidate(
                    semantics.target,
                    value,
                    normalized,
                    candidate_section,
                    semantics.confidence_signals,
                )
            )
    return rows
