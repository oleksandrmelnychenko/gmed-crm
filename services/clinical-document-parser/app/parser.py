from __future__ import annotations

from collections.abc import Sequence
import re

from . import PARSER_VERSION
from .models import (
    ClinicalCandidate,
    DocumentSubject,
    MAX_SOURCE_EVIDENCE_CHARS,
    ParseDraft,
    SourceEvidence,
    SubjectSourceEvidence,
    Target,
)
from .rules import load_rules
from .english_dates import normalize_english_date
from .english_sections import (
    prose_diagnosis_rows,
    prose_paragraphs,
    therapy_recommendation_rows,
)
from .biomarker_sheet import biomarker_sheet_candidates
from .normwert_layout import unread_history_pages
from .lab_coverage import coverage_warnings
from .page_words import PageWords
from .table_reader import better_reading, read_tables
from .normwert_sheet import normwert_sheet_candidates
from .parser_common import (
    CONFIDENCE_BASE,
    CONFIDENCE_SIGNALS,
    DATE_AT_START_RE,
    SUPPORTED_TARGETS,
    Section,
    WRAPPED_DATE_RE,
    _candidate,
    _confidence_from_evidence,
    _document_authored_date,
    _document_stay_dates,
    _find_section_line,
    _heading_key,
    _lab_cells,
    _looks_like_coherent_text,
    _looks_like_ocr_artifact,
    _normalize_german_date,
    _normalize_layout_text,
    _normalize_section_body,
    _normalize_text,
    _parse_localized_number,
    _repair_native_pdf_spacing_artifacts,
    _repair_wrapped_date_lines,
    _section_at_page,
    _section_candidate,
    _section_role,
    _section_slice,
    _strip_row_prefix,
)
from .parser_diagnoses import (
    DEVICE_HISTORY_RE,
    DIAGNOSIS_CODE_BLOCK_RE,
    DIAGNOSIS_DETAIL_RE,
    DiagnosisSemantics,
    ENCOUNTER_RE,
    FAMILY_HISTORY_RE,
    HISTORY_RE,
    LEADING_NEGATION_RE,
    LOWERCASE_CLINICAL_LABEL_RE,
    NEGATED_PREDICATE_RE,
    NEGATION_RE,
    ONCOLOGY_DIAGNOSIS_CONTINUATION_RE,
    RULE_OUT_RE,
    SUSPICION_RE,
    _diagnosis_candidates,
    _diagnosis_has_negation,
    _diagnosis_rows,
    _diagnosis_semantics,
    _is_negative_assessment,
    _looks_like_standalone_oncology_diagnosis,
    _split_diagnosis_assertion_clauses,
)
from .parser_lab_tables import (
    LAB_COLUMN_DATE_RE,
    LAB_DATE_RE,
    LAB_DOT_GROUPED_RESULT_RE,
    LAB_FOOTNOTE_MARKER_RE,
    LAB_FOOTNOTE_RESULT_RE,
    LAB_INTERPRETATION_ROW_RE,
    LAB_NARRATIVE_VALUE_RE,
    LAB_PANEL_HEADING_RE,
    LAB_REFERENCE_LIMIT_RE,
    LAB_REFERENCE_RANGE_RE,
    LAB_REFERENCE_WORD_LIMIT_RE,
    LAB_RESULT_RE,
    LAB_ROW_LEADING_ARTIFACT_RE,
    LAB_STATUS_CELL_RE,
    LAB_TEXT_RESULT_RE,
    MAX_LAB_INTERPRETATION_NOTE_CHARS,
    _DATED_NORMWERT_ANALYTE_HEADER_RE,
    _DATED_NORMWERT_REFERENCE_HEADER_RE,
    _VERTICAL_LAB_VALUE_HEADER_RE,
    _continuation_lab_column_positions,
    _dated_normwert_table_date,
    _dated_normwert_table_header,
    _fragmented_dated_normwert_row,
    _is_lab_reference_cell,
    _lab_abnormal_flag,
    _lab_candidate,
    _lab_reference,
    _lab_reference_decimal_separator,
    _lab_reference_from_cells,
    _lab_result_number,
    _lab_result_starts,
    _lab_row_metadata,
    _lab_unit_from_cells,
    _laboratory_date,
    _laboratory_footnotes,
    _laboratory_name,
    _laboratory_unit_context_heading,
    _looks_like_dated_normwert_body,
    _looks_like_lab_interpretation_row,
    _looks_like_lab_panel_heading,
    _looks_like_lab_sidebar_noise,
    _looks_like_lab_unit,
    _malformed_dated_normwert_row,
    _normalized_lab_unit,
    _normwert_column_lab_row,
    _normwert_precedes_date,
    _repair_split_laboratory_result_rows,
    _repair_wrapped_single_result_laboratory_rows,
    _standalone_lab_analyte,
    _starts_structured_lab_result,
    _structured_single_date_lab_row,
    _trailing_lab_result_cells,
)
from .parser_laboratory import (
    INDICATION_TUMOR_MARKER_RE,
    _append_laboratory_interpretation_note,
    _bounded_laboratory_interpretation_note,
    _history_laboratory_candidates,
    _history_laboratory_unit,
    _indication_tumor_marker_candidates,
    _laboratory_candidates,
    _laboratory_context_note_route,
    _looks_like_laboratory_note_continuation,
    _narrative_laboratory_candidates,
    _single_result_laboratory_candidates,
)
from .parser_medications import (
    MEDICATION_ACTIVE_RE,
    MEDICATION_ATC_RE,
    MEDICATION_DOSE_FIRST_RE,
    MEDICATION_DOSE_TOKEN,
    MEDICATION_EMPTY_ROW_RE,
    MEDICATION_FORM_PATTERNS,
    MEDICATION_HEADER_FIELDS,
    MEDICATION_NEGATION_RE,
    MEDICATION_PAUSED_RE,
    MEDICATION_PLANNED_RE,
    MEDICATION_PRN_RE,
    MEDICATION_PZN_RE,
    MEDICATION_SCHEDULE_RE,
    MEDICATION_STOPPED_RE,
    MEDICATION_STRENGTH_RE,
    _canonical_medication_route,
    _clean_optional,
    _has_medication_dose_pattern,
    _is_structured_medication_row,
    _join_wrapped_text,
    _labeled_medication_text,
    _looks_like_prose_without_dose,
    _medication_active_context,
    _medication_candidates,
    _medication_date_after,
    _medication_names,
    _medication_table_headers,
    _medication_table_values,
    _normalize_medication,
    _normalize_medication_date,
    _repair_wrapped_example_brand,
    _source_country,
    _split_medication_items,
    _starts_new_medication_line,
    _trim_medication_name,
)
from .parser_reports import (
    NUMBERED_ITEM_START_RE,
    RADIOLOGY_STUDY_DATE_RES,
    RADIOLOGY_STUDY_INTRO_RE,
    RADS_CATEGORY_STATEMENT_RE,
    REFERRER_COURTESY_RE,
    SUSPICIOUS_THRESHOLD_RE,
    _chronology_candidates,
    _drop_referrer_courtesy,
    _is_non_diagnostic_assessment,
    _oncology_assessment_candidates,
    _radiology_diagnosis_candidates,
    _radiology_impression_statements,
    _radiology_study_date,
    _radiology_study_title,
    _split_clinical_statements,
)
from .parser_sections import (
    FOOTER_WRAPPED_TOWN_RE,
    IMAGING_TECHNIQUE_HEADING_RE,
    PRACTICE_ADDRESS_RE,
    PRACTICE_CONTACT_RE,
    SUBJECT_DOB_RAW_RE,
    SUBJECT_NAME_TOKEN_PATTERN,
    _alias_map,
    _append_section_line,
    _bounded_edit_distance,
    _detect_document_type,
    _detect_language,
    _english_section_candidates,
    _extract_document_subject,
    _is_practice_footer_line,
    _is_repeated_page_noise,
    _is_signoff_line,
    _match_contextual_ocr_heading,
    _match_fuzzy_heading,
    _match_heading,
    _split_sections,
    _subject_name,
    _without_trailing_practice_footers,
)
from .parser_vitals import (
    VITAL_CANONICAL_UNITS,
    VITAL_DATE_BINDING_RE,
    VITAL_DATE_RE,
    VITAL_LABEL_RE,
    VITAL_NUMBER_PATTERN,
    VITAL_PLAUSIBLE_RANGES,
    _clean_vital_number,
    _looks_like_vital_source,
    _normalized_vital_measurements,
    _vital_candidates,
    _vital_date,
    _vital_lines,
    _vital_source_clusters,
)


def _laboratory_rows_in_page_order(candidates: list[ClinicalCandidate]) -> list[ClinicalCandidate]:
    """Pages of one sheet may be read by different rules; the reviewer follows the paper."""
    rows = iter(sorted(
        (candidate for candidate in candidates if candidate.target == "lab_result"),
        key=lambda candidate: candidate.source.page or 0,
    ))
    return [next(rows) if candidate.target == "lab_result" else candidate for candidate in candidates]


def parse_clinical_text(text: str, page_words: Sequence[PageWords] = ()) -> ParseDraft:
    """``page_words``: the places of the words, where the table reader is switched on."""

    layout = _normalize_layout_text(text)
    clean = _normalize_text(layout)
    language = _detect_language(clean)
    document_type = _detect_document_type(clean)
    sections = _split_sections(layout, preserve_paragraphs=language == "en")
    admission_date, discharge_date = _document_stay_dates(clean)
    biomarker_candidates, layout_without_sheets = biomarker_sheet_candidates(layout)
    normwert_candidates, layout_without_sheets = normwert_sheet_candidates(layout_without_sheets)
    if biomarker_candidates or normwert_candidates:
        document_type = "laboratory_report"
        sections = _split_sections(layout_without_sheets, preserve_paragraphs=language == "en")
    history_candidates, remaining_layout, history_warnings = _history_laboratory_candidates(layout_without_sheets)
    if remaining_layout != layout_without_sheets:
        document_type = "laboratory_report"
    candidates: list[ClinicalCandidate] = _vital_candidates(
        sections,
        document_text=clean,
        admission_date=admission_date,
    )
    candidates.extend(biomarker_candidates)
    candidates.extend(normwert_candidates)
    candidates.extend(history_candidates)
    # A page of the same sheet whose header line was not recognized belongs to the
    # date of the other pages, provided the sheet has only one.
    sheet_dates = {candidate.normalized.get("measured_on") for candidate in normwert_candidates}
    laboratory_candidates = _laboratory_candidates(
        remaining_layout,
        sheet_date=next(iter(sheet_dates)) if len(sheet_dates) == 1 else None,
        admission_date=admission_date,
        discharge_date=discharge_date,
        laboratory_name=_laboratory_name(layout),
    )
    unread_pages = unread_history_pages(layout_without_sheets)
    for candidate in laboratory_candidates:
        if candidate.source.page in unread_pages:
            # Several dates, and no telling which of them the value stands under.
            candidate.selected = False
            candidate.normalized["measured_on"] = None
            candidate.normalized["auto_select"] = False
            reasons = candidate.normalized.setdefault("review_reasons", [])
            if "laboratory_date_requires_confirmation" not in reasons:
                reasons.append("laboratory_date_requires_confirmation")
    candidates.extend(laboratory_candidates)
    warnings: list[str] = list(history_warnings)

    for section in sections:
        role = _section_role(section.heading)
        if role == "indication":
            candidates.extend(_indication_tumor_marker_candidates(section))
        if section.target == "diagnosis":
            candidates.extend(
                _diagnosis_candidates(
                    section,
                    english_prose=language == "en",
                    fold_wrapped=(
                        document_type in {"oncology_report", "discharge_summary"}
                        or (
                            document_type == "cardiology_report"
                            and bool(
                                re.search(
                                    r"^\s*(?:\d+|[a-z])[.)]\s+",
                                    section.text,
                                    re.MULTILINE,
                                )
                            )
                        )
                    ),
                )
            )
        elif section.target == "medication":
            medication_rows, section_warnings = _medication_candidates(
                section,
                source_country=_source_country(clean),
                document_date=discharge_date,
            )
            candidates.extend(medication_rows)
            warnings.extend(section_warnings)
        elif role == "chronology":
            candidates.extend(_chronology_candidates(section))
        elif document_type == "oncology_report" and role == "assessment":
            assessment_candidates, assessment_warnings = _oncology_assessment_candidates(section)
            candidates.extend(assessment_candidates)
            warnings.extend(assessment_warnings)
        elif role == "laboratory" and (
            any(
                item.target == "lab_result" and item.source.page == section.page
                for item in candidates
            )
            or re.fullmatch(r"(?:s(?:iehe|\.)\s*)?Anhang\.?", section.text.strip(), re.IGNORECASE)
        ):
            # Structured rows already preserve this section at analyte level.
            # Do not also create one large, duplicate examination paragraph.
            continue
        elif language == "en":
            candidates.extend(_english_section_candidates(section))
            if document_type == "radiology_report" and role == "impression":
                candidates.extend(_radiology_diagnosis_candidates(section))
        else:
            candidate = _section_candidate(section)
            if candidate:
                if (
                    candidate.target == "examination"
                    and document_type == "radiology_report"
                    and role in {"finding", "impression"}
                    and (study := _radiology_study_title(layout))
                ):
                    candidate.normalized["title"] = f"{study} — {section.heading}"
                if (
                    candidate.target == "examination"
                    and document_type == "radiology_report"
                    and role in {"finding", "impression"}
                    and (study_date := _radiology_study_date(layout))
                ):
                    candidate.normalized["performed_on"] = study_date
                if candidate.target == "recommendation":
                    _drop_referrer_courtesy(candidate)
                if candidate.value:
                    candidates.append(candidate)
            if document_type == "radiology_report" and role == "impression":
                candidates.extend(_radiology_diagnosis_candidates(section))

    if not candidates:
        if document_type == "administrative_cost_estimate":
            warnings.append(
                "Administrative cost estimate recognized; no clinical facts were proposed."
            )
        else:
            warnings.append("No supported clinical sections were recognized; manual review is required.")
    if page_words:
        laboratory = better_reading(
            [candidate for candidate in candidates if candidate.target == "lab_result"], read_tables(page_words, layout)
        )
        if laboratory:
            document_type = "laboratory_report" if document_type in {"medical_report"} else document_type
            warnings = [warning for warning in warnings if not warning.startswith("No supported clinical sections")]
        candidates = [candidate for candidate in candidates if candidate.target != "lab_result"] + laboratory
    candidates = _laboratory_rows_in_page_order(candidates)
    warnings.extend(coverage_warnings(layout, candidates))
    if language == "en":
        # English rules preserve source facts. They are not a German translation
        # and must be reviewed before any clinical persistence.
        for candidate in candidates:
            candidate.selected = False
            candidate.normalized["auto_select"] = False
            reasons = candidate.normalized.setdefault("review_reasons", [])
            if "english_source_requires_review" not in reasons:
                reasons.append("english_source_requires_review")
        warnings.append("English source text requires review; the original clinical facts have not been translated.")
    return ParseDraft(
        document_type=document_type,
        source_language=language,
        parser_version=PARSER_VERSION,
        raw_text=_normalize_text(_without_trailing_practice_footers(layout)),
        subject=_extract_document_subject(layout),
        candidates=candidates,
        warnings=list(dict.fromkeys(warnings)),
    )
