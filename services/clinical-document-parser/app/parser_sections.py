from __future__ import annotations

import re

from .english_dates import normalize_english_date
from .english_sections import prose_paragraphs, therapy_recommendation_rows
from .models import (
    ClinicalCandidate,
    DocumentSubject,
    MAX_SOURCE_EVIDENCE_CHARS,
    SubjectSourceEvidence,
    Target,
)
from .parser_common import (
    SUPPORTED_TARGETS,
    Section,
    _heading_key,
    _normalize_german_date,
    _section_candidate,
    _section_role,
)
from .parser_lab_tables import (
    _dated_normwert_table_date,
    _is_lab_result_row,
    _is_lab_table_preamble,
)
from .rules import load_rules


SUBJECT_NAME_TOKEN_PATTERN = r"[A-ZÄÖÜ][A-Za-zÄÖÜäöüßÀ-ÖØ-öø-ÿ'’-]{1,}"


SUBJECT_DOB_RAW_RE = re.compile(
    r"\b(?:Geburtsdatum|geb(?:oren)?\.?)"
    r"(?:\s*/\s*[^:\n]{1,40})?\s*:?\s*"
    r"(?P<date>\d{1,2}\.\d{1,2}\.[0-9Xx-]{2,4})(?!\d)",
    re.IGNORECASE,
)


def _subject_name(value: str) -> tuple[str, str] | None:
    compact = " ".join(value.strip().strip(",;:").split())
    compact = re.sub(
        r"^(?:Herr|Frau|Patient(?:in)?|Dr\.?|Prof\.?|Mr\.?|Mrs\.?|Ms\.?|Miss)\s+",
        "",
        compact,
        flags=re.IGNORECASE,
    )
    if "," in compact:
        last, first = (part.strip() for part in compact.split(",", 1))
        first_tokens = first.split()
        last_tokens = last.split()
    else:
        tokens = compact.split()
        if len(tokens) < 2:
            return None
        first_tokens = tokens[:-1]
        last_tokens = tokens[-1:]
    token_re = re.compile(rf"^{SUBJECT_NAME_TOKEN_PATTERN}$")
    if not first_tokens or not last_tokens:
        return None
    if not all(token_re.fullmatch(token) for token in (*first_tokens, *last_tokens)):
        return None
    # Initials, redaction placeholders, and generic identity markers must not
    # become patient-match evidence.
    lowered = {token.casefold().strip(".'’-") for token in (*first_tokens, *last_tokens)}
    if lowered & {"nn", "redacted", "anonym", "unbekannt", "patient"}:
        return None
    return " ".join(first_tokens), " ".join(last_tokens)


def _extract_document_subject(text: str) -> DocumentSubject | None:
    occurrences: dict[str, list[tuple[str, float, int, str]]] = {}
    evidence: list[tuple[int, str]] = []
    invalid_birth_date = False

    def add(field: str, value: str, confidence: float, page: int, line: str) -> None:
        occurrences.setdefault(field, []).append((value, confidence, page, line))
        evidence.append((page, line))

    inspected_lines = 0
    for page_number, page_text in enumerate(text.split("\f"), start=1):
        if page_number > 4 or inspected_lines > 120:
            break
        for raw_line in page_text.splitlines():
            line = " ".join(raw_line.split()).strip()
            if not line:
                continue
            inspected_lines += 1
            if inspected_lines > 120:
                break

            first_match = re.match(
                rf"^(?:Vorname|first\s+name)\s*:\s*(?P<value>{SUBJECT_NAME_TOKEN_PATTERN}(?:\s+{SUBJECT_NAME_TOKEN_PATTERN})*)\s*$",
                line,
                re.IGNORECASE,
            )
            if first_match:
                add("first_name", first_match.group("value"), 0.99, page_number, line)

            last_match = re.match(
                rf"^(?:Nachname|Familienname|surname|last\s+name)\s*:\s*(?P<value>{SUBJECT_NAME_TOKEN_PATTERN}(?:\s+{SUBJECT_NAME_TOKEN_PATTERN})*)\s*$",
                line,
                re.IGNORECASE,
            )
            if last_match:
                add("last_name", last_match.group("value"), 0.99, page_number, line)

            full_match = re.match(
                r"^(?:Patient(?:in)?|Patient\s+name|Patientenname|Name)\s*:\s*(?P<value>.+?)"
                r"(?=\s*,?\s*(?:geb(?:oren)?\.?|Geburtsdatum|DOB|Date\s+of\s+birth)\s*:|$)",
                line,
                re.IGNORECASE,
            )
            if full_match:
                name = _subject_name(full_match.group("value"))
                if name:
                    add("first_name", name[0], 0.96, page_number, line)
                    add("last_name", name[1], 0.96, page_number, line)

            salutation = re.match(
                r"^(?!Sehr\b)(?:Herrn?|Frau)\s+(?P<name>.+?)\s*,?\s+"
                r"(?:geb(?:oren)?\.?)\s*:?\s*(?P<date>[^,;\s]{6,14})(?:[\s,]|$)",
                line,
                re.IGNORECASE,
            )
            salutation_identity_rejected = False
            if salutation:
                name = _subject_name(salutation.group("name"))
                birth_date = _normalize_german_date(salutation.group("date"))
                if name and birth_date:
                    add("first_name", name[0], 0.92, page_number, line)
                    add("last_name", name[1], 0.92, page_number, line)
                    add("birth_date", birth_date, 0.98, page_number, line)
                elif name:
                    evidence.append((page_number, line))
                    invalid_birth_date = True
                else:
                    salutation_identity_rejected = True

            dob_match = SUBJECT_DOB_RAW_RE.search(line)
            if dob_match and not salutation_identity_rejected:
                birth_date = _normalize_german_date(dob_match.group("date"))
                if birth_date:
                    add("birth_date", birth_date, 0.99, page_number, line)
                elif re.match(r"^(?:Geburtsdatum|DOB)\b", line, re.IGNORECASE) or full_match:
                    evidence.append((page_number, line))
                    invalid_birth_date = True

            english_dob = re.search(
                r"\b(?:DOB|Date\s+of\s+birth)\s*:\s*(?P<date>[^;\n]+)$", line, re.IGNORECASE
            ) if (full_match or re.match(r"^(?:DOB|Date\s+of\s+birth)\b", line, re.IGNORECASE)) else None
            if english_dob:
                birth_date = normalize_english_date(english_dob.group("date"))
                if birth_date:
                    add("birth_date", birth_date, 0.99, page_number, line)
                else:
                    evidence.append((page_number, line))
                    invalid_birth_date = True

            # Radiology information systems print a machine field dump on the
            # letter ("PAT_N<name>PAT_ID<id>...PB_DATE<birth date>"). The name
            # run is often split by the text layer, so only the identifier and
            # the birth date are taken from it.
            if re.search(r"PAT\s*_\s*N", line) and "PB_DATE" in line.replace(" ", ""):
                ris_id = re.search(r"PAT\s*_\s*I\s*D\s*(?P<value>\d{2,20})(?!\d)", line)
                if ris_id:
                    add("patient_identifier", ris_id.group("value"), 0.97, page_number, line)
                ris_birth = re.search(r"PB\s*_\s*DATE\s*(?P<date>\d{1,2}\.\d{1,2}\.\d{4})(?!\d)", line)
                if ris_birth and (birth_date := _normalize_german_date(ris_birth.group("date"))):
                    add("birth_date", birth_date, 0.97, page_number, line)

            identifier = re.match(
                r"^(?:Patienten(?:nummer|-?ID)|Patient(?:en)?-?Nr\.?|Pat\.?-?Nr\.?|Patient\s+ID|MRN)\s*:\s*"
                r"(?P<value>[A-Za-z0-9][A-Za-z0-9./_-]{2,63})\s*$",
                line,
                re.IGNORECASE,
            )
            if identifier:
                add("patient_identifier", identifier.group("value"), 0.99, page_number, line)

    if not occurrences and not invalid_birth_date:
        return None

    result: dict[str, str] = {}
    confidence: dict[str, float] = {}
    conflicting_fields: list[str] = []
    for field, field_occurrences in occurrences.items():
        distinct = list(dict.fromkeys(item[0] for item in field_occurrences))
        if len(distinct) != 1:
            conflicting_fields.append(field)
            continue
        result[field] = distinct[0]
        confidence[field] = max(item[1] for item in field_occurrences)

    unique_evidence = list(dict.fromkeys(evidence))
    pages = list(dict.fromkeys(page for page, _ in unique_evidence))
    source_text = "\n".join(line for _, line in unique_evidence)[:MAX_SOURCE_EVIDENCE_CHARS]
    review_reasons: list[str] = []
    if conflicting_fields:
        review_reasons.append("conflicting_subject_identity")
        review_reasons.extend(f"conflicting_subject_field:{field}" for field in conflicting_fields)
    if invalid_birth_date:
        review_reasons.append("invalid_subject_birth_date")
    conflict = bool(review_reasons)
    return DocumentSubject(
        status="conflict" if conflict else "extracted",
        conflict=conflict,
        **result,
        patient_identifier_namespace=(
            "source_document" if "patient_identifier" in result else None
        ),
        field_confidence=confidence,
        source=SubjectSourceEvidence(
            page=pages[0] if len(pages) == 1 else None,
            text=source_text,
        ),
        review_reasons=review_reasons,
    )


def _detect_language(text: str) -> str | None:
    lowered = f" {' '.join(text.lower().split())} "
    scores = {
        "de": sum(lowered.count(token) for token in (" der ", " die ", " und ", " keine ", " befund ")),
        "ru": sum(lowered.count(token) for token in (" и ", " диагноз", " анамнез", " пациент")),
        "uk": sum(lowered.count(token) for token in (" та ", " діагноз", " анамнез", " пацієнт")),
        "en": sum(lowered.count(token) for token in (" the ", " and ", " diagnosis", " diagnoses ",
            " findings ", " impression ", " discharge ", " history ", " medication", " patient ",
            " recommendations ", " examination ", " laboratory ", " clinical ", " follow-up ")),
    }
    language, score = max(scores.items(), key=lambda item: item[1])
    return language if score else None


def _detect_document_type(text: str) -> str:
    lowered = text.casefold()
    # These section combinations are substantially more specific than individual
    # modality words such as CT, which often also appear in oncology letters.
    if any(
        marker in lowered
        for marker in (
            "unverbindliche voraussichtliche kostenschätzung",
            "orientierungsangebot für medizinische leistungen",
            "ориентировочный расчёт стоимости медицинских услуг",
            "estimated cost of medical services",
            "medical cost estimate",
        )
    ):
        return "administrative_cost_estimate"
    if re.search(r"^\s*Report Summary\s*:?\s*$", text, re.I | re.M) and re.search(
        r"^\s*Medical Summary\s*:?\s*$", text, re.I | re.M
    ):
        return "medical_report"
    if re.search(
        r"(?:Bezeichnung|Parameter|Messwert|Untersuchung)[^\n\f]*(?:Wert|Ergebnis)"
        r"[^\n\f]*Einheit[^\n\f]*(?:Normbereich|Referenzbereich|Ref\.\s*-?Bereich)",
        text,
        re.IGNORECASE,
    ):
        return "laboratory_report"
    if re.search(
        r"(?:Testbezeichnung|Bezeichnung|Parameter|Messwert|Messgr(?:ö|oe|o)(?:ß|ss)e|Analyt|Untersuchung)[^\n\f]*"
        r"(?:Normwert|Normbereich|Referenzbereich|Toleranz)[^\n\f]*"
        r"\d{1,2}\.\d{1,2}\.(?:\d{2}|\d{4})",
        text,
        re.IGNORECASE,
    ):
        return "laboratory_report"
    if any(_dated_normwert_table_date(page) for page in text.split("\f")):
        return "laboratory_report"
    if "onkologische diagnosen" in lowered or "nichtonkologische diagnosen" in lowered:
        return "oncology_report"
    if "kardiologie" in lowered and any(
        marker in lowered for marker in ("vorhofflimmern", "echokardiographie", "kardioversion")
    ):
        return "cardiology_report"
    if (
        "entlassungsbrief" in lowered
        or "entlassbrief" in lowered
        or re.search(r"\bstation[aä]r\w*\s+behandlung\b", lowered)
    ) and "diagnos" in lowered:
        return "discharge_summary"
    radiology_headings = sum(
        bool(re.search(pattern, lowered, re.MULTILINE))
        for pattern in (
            r"^\s*(?:klinische angaben|clinical history)\s*:?\s*$",
            r"^\s*(?:befund|findings)\s*:?\s*$",
            r"^\s*(?:beurteilung|impression)\s*:?\s*$",
        )
    )
    if radiology_headings >= 2:
        return "radiology_report"

    hints: dict[str, list[str]] = load_rules().get("document_type_hints", {})
    scored = {
        document_type: sum(1 for hint in document_hints if hint.casefold() in lowered)
        for document_type, document_hints in hints.items()
    }
    if not scored:
        return "medical_report"
    best, score = max(scored.items(), key=lambda item: item[1])
    return best if score else "medical_report"


def _alias_map() -> dict[str, Target]:
    mapping: dict[str, Target] = {}
    for target, aliases in load_rules().get("section_aliases", {}).items():
        if target not in SUPPORTED_TARGETS:
            continue
        for alias in aliases:
            mapping[_heading_key(alias)] = target  # type: ignore[assignment]
    return mapping


def _bounded_edit_distance(left: str, right: str, limit: int) -> int:
    if abs(len(left) - len(right)) > limit:
        return limit + 1
    previous = list(range(len(right) + 1))
    for left_index, left_character in enumerate(left, start=1):
        current = [left_index]
        row_minimum = left_index
        for right_index, right_character in enumerate(right, start=1):
            current.append(
                min(
                    current[-1] + 1,
                    previous[right_index] + 1,
                    previous[right_index - 1] + (left_character != right_character),
                )
            )
            row_minimum = min(row_minimum, current[-1])
        if row_minimum > limit:
            return limit + 1
        previous = current
    return previous[-1]


def _match_fuzzy_heading(
    stripped: str,
    aliases: dict[str, Target],
) -> tuple[Target, str, str] | None:
    prefix, separator, remainder = stripped.partition(":")
    candidate = prefix.strip() if separator else stripped.rstrip(":").strip()
    candidate_key = _heading_key(candidate)
    if not 6 <= len(candidate_key) <= 80:
        return None
    limit = 1 if len(candidate_key) <= 12 else 2 if len(candidate_key) <= 30 else 3
    best: tuple[int, str, Target] | None = None
    for alias_key, target in aliases.items():
        if not alias_key or alias_key[0] != candidate_key[0]:
            continue
        distance = _bounded_edit_distance(candidate_key, alias_key, limit)
        if distance <= limit and (best is None or distance < best[0]):
            best = (distance, alias_key, target)
    if best is None:
        return None
    return best[2], candidate, remainder.strip() if separator else ""


def _match_heading(line: str, aliases: dict[str, Target]) -> tuple[Target, str, str] | None:
    stripped = line.strip()
    if not stripped or len(stripped) > 240:
        return None

    without_colon = stripped.rstrip(":").strip()
    target = aliases.get(_heading_key(without_colon))
    if target:
        return target, without_colon, ""

    annotated_heading = re.fullmatch(r"(?P<heading>[^():]+)\s*\([^\n]+\)\s*:?", stripped)
    if annotated_heading:
        target = aliases.get(_heading_key(annotated_heading.group("heading")))
        if target:
            return target, without_colon, ""

    if ":" in stripped:
        prefix, remainder = stripped.split(":", 1)
        target = aliases.get(_heading_key(prefix))
        if target:
            return target, prefix.strip(), remainder.strip()

    dated_heading = re.match(
        r"^(?P<heading>.+?)\s+(?:vom|am)\s+"
        r"(?P<date>\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))(?!\d)\s*:?[ \t]*"
        r"(?P<remainder>.*)$",
        stripped,
        re.IGNORECASE,
    )
    if dated_heading:
        target = aliases.get(_heading_key(dated_heading.group("heading")))
        if target:
            return (
                target,
                f"{dated_heading.group('heading').strip()} vom {dated_heading.group('date')}",
                dated_heading.group("remainder").strip(),
            )

    medication_dated = re.match(
        r"^(?P<heading>(?:(?:Aktuelle|Dauer|Entlassungs|H[aä]usliche)\s+)?"
        r"(?:Medikation|Medikationsplan|Medikamente)|Bundeseinheitlicher\s+Medikationsplan)"
        r"\s+(?P<date_label>(?:vom|am)\s+\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2}))"
        r"\s*:?[ \t]*(?P<remainder>.*)$",
        stripped,
        re.IGNORECASE,
    )
    if medication_dated:
        heading_text = f"{medication_dated.group('heading')} {medication_dated.group('date_label')}"
        return "medication", heading_text, medication_dated.group("remainder").strip()

    fuzzy = _match_fuzzy_heading(stripped, aliases)
    if fuzzy:
        return fuzzy

    laboratory = re.match(
        r"^(?P<heading>Labor(?:befund)?\s+vom)(?:\s+[^A-Za-zÄÖÜäöüß]{0,100}(?:\d{2,4})?)?\s*:?[ \t]*(?P<remainder>.*)$",
        stripped,
        re.IGNORECASE,
    )
    if laboratory:
        return "examination", laboratory.group("heading"), laboratory.group("remainder").strip()
    return None


def _match_contextual_ocr_heading(
    line: str,
    current: Section | None,
    lines: list[str],
    line_index: int,
) -> tuple[Target, str, str] | None:
    """Recover a short heading only when the surrounding text makes it unambiguous.

    Scanned letters with a redaction immediately below ``Anamnese`` can make
    Tesseract return only ``Ana``. ``ANA`` is also a legitimate laboratory
    abbreviation, so the short token must never be a global section alias.
    """

    if _heading_key(line) not in {"ana", "anamn", "anamnes"}:
        return None
    if current is None or current.target != "diagnosis":
        return None

    next_line = next(
        (candidate.strip() for candidate in lines[line_index + 1 :] if candidate.strip()),
        "",
    )
    lowered = next_line.casefold()
    narrative_markers = (
        "herr ",
        "frau ",
        "patient",
        "patientin",
        "stellt sich",
        "beschwerden",
        "anamnestisch",
        "vorgeschichte",
    )
    if len(next_line) < 30 or not any(marker in lowered for marker in narrative_markers):
        return None
    return "anamnesis", "Anamnese", ""


IMAGING_TECHNIQUE_HEADING_RE = re.compile(
    r"^(?:Schichtführung(?:\s+und\s+Sequenzen)?|Sequenzen|Untersuchungstechnik|"
    r"Untersuchungsprotokoll)\s*:",
    re.IGNORECASE,
)


def _split_sections(text: str, *, preserve_paragraphs: bool = False) -> list[Section]:
    aliases = _alias_map()
    pages = text.split("\f")
    sections: list[Section] = []
    current: Section | None = None

    for page_number, page in enumerate(pages, start=1):
        lines = page.splitlines()
        skip_rest_of_page = False
        for line_index, raw_line in enumerate(lines):
            line = raw_line.strip()
            if not line:
                # Befunde keep their paragraphs in every language.
                keep_blank = preserve_paragraphs or (current is not None and current.target == "examination")
                if keep_blank and current and current.text and not current.text.endswith("\n"):
                    current.text += "\n"
                    current.line_pages.append(page_number)
                continue
            if skip_rest_of_page:
                continue
            if _is_signoff_line(line):
                if current and current.text.strip():
                    sections.append(current)
                current = None
                skip_rest_of_page = True
                continue
            if _is_repeated_page_noise(line, line_index, len(lines)):
                continue
            if IMAGING_TECHNIQUE_HEADING_RE.match(line):
                # Acquisition protocol: it ends the preceding section (usually
                # the indication) and is not a clinical fact of the patient.
                if current and current.text.strip():
                    sections.append(current)
                current = None
                continue

            heading = _match_heading(line, aliases)
            if heading is None:
                heading = _match_contextual_ocr_heading(line, current, lines, line_index)
            if heading:
                if current and _section_role(current.heading) == "chronology" and heading[2]:
                    # Reports often embed labels such as ``Diagnosen: ...`` or
                    # ``Beurteilung: ...`` inside a dated chronology event. An
                    # inline label is content, not a new top-level section.
                    _append_section_line(current, line, page_number)
                    continue
                if current and current.text.strip():
                    sections.append(current)
                target, heading_text, remainder = heading
                current = Section(target=target, heading=heading_text, text="", page=page_number)
                if remainder:
                    _append_section_line(current, remainder, page_number)
                continue

            if current and current.target == "diagnosis" and _is_lab_result_row(line):
                # Laboratory forms print a "Diagnose:" field above the result
                # table, usually empty. The table ends the field; its rows are
                # read as results, never as diagnoses.
                _drop_lab_table_preamble(current)
                if current.text.strip():
                    sections.append(current)
                current = None
                continue

            if current:
                _append_section_line(current, line, page_number)

    if current and current.text.strip():
        sections.append(current)
    return sections


def _drop_lab_table_preamble(section: Section) -> None:
    lines = section.text.splitlines()
    while lines and (not lines[-1].strip() or _is_lab_table_preamble(lines[-1])):
        lines.pop()
        if section.line_pages:
            section.line_pages.pop()
    section.text = "\n".join(lines)


def _append_section_line(section: Section, line: str, page: int) -> None:
    section.text = f"{section.text}\n{line}".strip()
    section.line_pages.append(page)


def _is_repeated_page_noise(line: str, line_index: int, line_count: int) -> bool:
    normalized = " ".join(line.casefold().split()).strip("<>")
    if re.match(r"^(?:(?:signature|stamp)$|end of translation\b)", normalized):
        return True
    if re.match(r"^doctor['’]s letter dated\s+", normalized):
        return True
    if line_index <= 2 and re.fullmatch(r"(?:seite\s*)?\d+(?:\s*(?:/|von)\s*\d+)?", normalized):
        return True
    if re.fullmatch(r"(?:seite|page)\s+\d+(?:\s*(?:/|von|of)\s*\d+)?", normalized):
        return True
    # Continuation-page header of a letter: "2. Seite zum Arztbrief ... vom <date>".
    if re.match(r"^\d{1,2}\.\s*seite\s+(?:zum|des)\s+(?:arztbrief|befund)", normalized):
        return True
    # Patient-portal and download hints are practice boilerplate, never findings.
    if re.search(r"patienten-?portal|befundabfrage", normalized):
        return True
    if _is_practice_footer_line(line, normalized):
        return True
    # The wrapped tail of a footer column: postal code and town alone on one
    # of the last lines of a page. A town name starts with a capital followed
    # by lower case, so dose lines such as "20000 IE Dekristol" never match.
    if line_index >= line_count - 4 and FOOTER_WRAPPED_TOWN_RE.fullmatch(line):
        return True
    if any(
        token in normalized
        for token in (
            "registergericht",
            "iban ",
            "bic ",
        )
    ):
        return True
    if line_index <= 4 and (
        normalized == "privatpraxis"
        or normalized.startswith("facharzt für ")
        or normalized.startswith("sportmedizin - notfallmedizin")
        or re.fullmatch(r"dr\.\s*med\.\s+[\wäöüß .'-]+", normalized)
    ):
        return True
    if (line_index <= 4 or line_index >= max(0, line_count - 4)) and any(
        token in normalized
        for token in (
            "münchner onkologie",
            "onkologische schwerpunktpraxis",
        )
    ):
        return True
    return False


# The wrapped tail of a footer column: postal code and town alone on a line.
FOOTER_WRAPPED_TOWN_RE = re.compile(r"\d{5}\s+[A-ZÄÖÜ][a-zäöüß]{2,}(?:[ -][A-Za-zÄÖÜäöüß]+){0,3}")


PRACTICE_CONTACT_RE = re.compile(r"@|\b(?:tel|fax|telefon|telefax)\b\.?", re.IGNORECASE)


# A complete address: street with house number, then postal code and town.
PRACTICE_ADDRESS_RE = re.compile(
    r"(?:stra(?:ß|ss)e|str\.|platz|ring|weg|allee)\s+\d+[a-z]?\s*,?\s+\d{5}\s+[A-ZÄÖÜ][a-zäöüß]",
    re.IGNORECASE,
)


def _is_practice_footer_line(line: str, normalized: str) -> bool:
    """Multi-column practice letterhead/footer rows (sites, addresses, contacts).

    Native PDF text keeps the column gaps of such rows. A row needs those gaps
    plus an e-mail/phone/fax contact or a complete street address, so prose
    that mentions a fax number and multi-column table rows survive.
    """

    if len(re.findall(r"\S {3,}(?=\S)", line)) < 2:
        return False
    return bool(PRACTICE_CONTACT_RE.search(normalized) or PRACTICE_ADDRESS_RE.search(line))


def _without_trailing_practice_footers(text: str) -> str:
    """Drop the practice footer that closes a page from the text shown for review.

    Sites, addresses and contact channels of the practice are page furniture,
    not document content. Only the block that ends a page is removed, so an
    address row inside the letter stays readable.
    """

    pages: list[str] = []
    for page in text.split("\f"):
        lines = page.split("\n")
        cut = len(lines)
        for index in range(len(lines) - 1, -1, -1):
            line = lines[index].strip()
            if not line or FOOTER_WRAPPED_TOWN_RE.fullmatch(line):
                continue
            if not _is_practice_footer_line(line, " ".join(line.casefold().split())):
                break
            cut = index
        if cut < len(lines):
            # The line break before the form feed belongs to the page envelope.
            page = "\n".join(lines[:cut]).rstrip(" \t\n") + ("\n" if page.endswith("\n") else "")
        pages.append(page)
    return "\f".join(pages)


def _is_signoff_line(line: str) -> bool:
    if re.match(r"^Should (?:questions|uncertainties)\b", line.strip(), re.I):
        return True
    if re.match(r"^I\s+am\s+available\s+.*(?:questions|appointments)", line.strip(), re.IGNORECASE):
        return True
    if re.fullmatch(r"with\s+(?:warm|kind|best)\s+regards[,.]?", line.strip(), re.IGNORECASE):
        return True
    if re.fullmatch(r"(?:yours\s+(?:sincerely|faithfully)|sincerely|kind\s+regards|best\s+regards)[,.]?", line.strip(), re.IGNORECASE):
        return True
    if _heading_key(line.rstrip(":")) == "wichtigerhinweis":
        return True
    return bool(
        re.match(
            r"^(?:mit\s+)?(?:freundliche[nr]?\s+)?(?:kollegiale[nr]?\s+)?(?:grüße|grüsse|grüßen|grüssen)|^hochachtungsvoll",
            line.strip(),
            re.IGNORECASE,
        )
    )


def _english_section_candidates(section: Section) -> list[ClinicalCandidate]:
    # Prose recommendations may contain alternative products, titration and
    # historical values. Preserve their complete context without synthesizing
    # a current medication schedule or a measured laboratory observation.
    paragraphs = (
        therapy_recommendation_rows
        if _heading_key(section.heading).startswith("therapyrecommendations")
        else prose_paragraphs
    )(section.text, section.line_pages, section.page)
    candidates: list[ClinicalCandidate] = []
    for value, evidence, page in paragraphs:
        paragraph = Section(target=section.target, heading=section.heading, text=value, page=page)
        candidate = _section_candidate(paragraph)
        if candidate:
            candidate.source.text = evidence
            candidates.append(candidate)
    return candidates
