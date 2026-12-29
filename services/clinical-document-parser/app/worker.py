from __future__ import annotations

from collections import Counter
import json
import logging
import os
import re
import signal
import socket
import stat
import threading
import time
import uuid
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

from .blob_envelope import (
    _require_encrypted_blobs,
    open_blob,
    parse_key_registry,
)
from .extraction import (
    MAX_FILE_BYTES,
    OCR_LOW_CONFIDENCE_THRESHOLD,
    ExtractionMetadata,
    ExtractionResult,
    OcrBlockMetadata,
    PageExtractionMetadata,
    close_paddle_runtime,
)
from .extraction_runner import (
    close_extraction_runner,
    extract_document_isolated,
)
from .models import ClinicalCandidate, DraftExtractionMetadata, ParseDraft
from .naming import DocumentNameSuggestion, find_document_date, suggest_document_name
from .parser import parse_clinical_text
from .translation import with_german_translation


logging.basicConfig(level=os.getenv("LOG_LEVEL", "INFO"))
LOGGER = logging.getLogger("gmed.clinical_document_parser")
DATABASE_URL = os.environ.get("DATABASE_URL", "")
UPLOAD_DIR = Path(os.environ.get("GMED_UPLOAD_DIR", "/app/uploads/documents"))
POLL_SECONDS = float(os.environ.get("PARSER_POLL_SECONDS", "2"))
LEASE_SECONDS = max(1, int(os.environ.get("PARSER_LEASE_SECONDS", "900")))
MAX_SERIALIZED_DRAFT_BYTES = int(os.environ.get("PARSER_MAX_SERIALIZED_DRAFT_BYTES", str(2 * 1024 * 1024)))
OCR_LOW_CONFIDENCE_WORD_RATIO_THRESHOLD = float(
    os.environ.get("PARSER_OCR_LOW_CONFIDENCE_WORD_RATIO_THRESHOLD", "0.35")
)
LOW_EXTRACTION_QUALITY_THRESHOLD = float(
    os.environ.get("PARSER_LOW_EXTRACTION_QUALITY_THRESHOLD", "0.60")
)
# off: not used; shadow: read beside the rules, counts in the log; on: proposed to the reviewer.
TABLE_READER_MODE = os.environ.get("PARSER_TABLE_READER", "off").lower()
WORKER_NAME = os.environ.get("PARSER_WORKER_ID", socket.gethostname())
WORKER_ID = f"{WORKER_NAME}:{os.getpid()}:{uuid.uuid4().hex[:12]}"
PUBLIC_ERROR_CODE = "CLINICAL_DOCUMENT_PARSER_FAILED"
PUBLIC_ERROR_MESSAGE = "The document could not be parsed. Review the file and try again."
PUBLIC_ERROR = f"{PUBLIC_ERROR_CODE}: {PUBLIC_ERROR_MESSAGE}"
# A job whose worker never finished (crash, out of memory) is claimed again
# after its lease; after this many claims it fails instead of looping forever
# (owner decision 2026-09-28, Q10).
MAX_ATTEMPTS = 3
ATTEMPTS_EXHAUSTED_CODE = "CLINICAL_DOCUMENT_PARSER_ATTEMPTS_EXHAUSTED"
ATTEMPTS_EXHAUSTED_ERROR = (
    f"{ATTEMPTS_EXHAUSTED_CODE}: Parsing stopped after {MAX_ATTEMPTS} attempts without a result. "
    "Check the file (size, pages, scan quality) and retry or rescan it."
)
LOW_OCR_WARNING = "Low-confidence OCR evidence requires manual review."
INCOMPLETE_OCR_WARNING = (
    "OCR did not finish for every page; all proposed clinical facts require manual review."
)
INCOMPLETE_OCR_ROUTE_REASONS = {
    "document_ocr_deadline_exhausted",
    "ocr_failed_native_fragment_preserved",
    "ocr_timeout_native_fragment_preserved",
    "ocr_timeout_no_text",
    "pdf_page_count_disagreement",
    "pdf_render_failed",
}


class LeaseLostError(RuntimeError):
    pass


@dataclass(frozen=True)
class CandidateExtractionEvidence:
    source: str
    page_numbers: tuple[int, ...]
    extraction_quality: float | None
    ocr_confidence: float | None
    native_quality: float | None
    low_ocr_confidence: bool
    ocr_block_numbers: tuple[int, ...] = ()


CandidateBlockIndex = dict[
    int, tuple[tuple[OcrBlockMetadata, frozenset[str]], ...]
]


def claim_job(connection: Any) -> dict[str, Any] | None:
    from psycopg.rows import dict_row

    with connection.transaction(), connection.cursor(row_factory=dict_row) as cursor:
        # Jobs whose lease ran out after MAX_ATTEMPTS claims fail for good.
        cursor.execute(
            """
            UPDATE clinical_document_imports
            SET status = 'failed', error_message = %s, worker_id = NULL, locked_at = NULL,
                completed_at = now(), updated_at = now()
            WHERE deleted_at IS NULL
              AND status = 'processing'
              AND locked_at < now() - (%s * interval '1 second')
              AND attempts >= %s
            """,
            (ATTEMPTS_EXHAUSTED_ERROR, LEASE_SECONDS, MAX_ATTEMPTS),
        )
        if cursor.rowcount:
            LOGGER.warning(
                "clinical imports failed after exhausting attempts",
                extra={"count": cursor.rowcount},
            )
        cursor.execute(
            """
            WITH next_job AS (
                SELECT id
                FROM clinical_document_imports
                WHERE deleted_at IS NULL
                  AND (
                    status = 'queued'
                    OR (status = 'processing' AND locked_at < now() - (%s * interval '1 second'))
                  )
                  AND attempts < %s
                ORDER BY CASE WHEN status = 'queued' THEN 0 ELSE 1 END, created_at
                FOR UPDATE SKIP LOCKED
                LIMIT 1
            )
            UPDATE clinical_document_imports AS import
            SET status = 'processing', worker_id = %s, locked_at = now(), updated_at = now(),
                attempts = import.attempts + 1
            FROM next_job
            WHERE import.id = next_job.id
            RETURNING import.id, import.document_id, import.force_reextract, import.attempts
            """,
            (LEASE_SECONDS, MAX_ATTEMPTS, WORKER_ID),
        )
        claimed = cursor.fetchone()
        if not claimed:
            return None
        cursor.execute(
            """
            SELECT d.storage_key, d.mime_type, d.extracted_text
            FROM documents d
            WHERE d.id = %s AND d.file_deleted_at IS NULL
            """,
            (claimed["document_id"],),
        )
        document = cursor.fetchone()
        if not document:
            return {**claimed, "storage_key": None, "mime_type": None, "extracted_text": None}
        job = {**claimed, **document}
        if job.get("force_reextract"):
            # A rescan must read the source file even if stale cached text was
            # repopulated by another document workflow after it was queued.
            job["extracted_text"] = None
        return job


def finish_job(connection: Any, job_id: str, draft: dict[str, Any]) -> None:
    serialized_draft = _serialize_draft(draft)
    with connection.transaction(), connection.cursor() as cursor:
        cursor.execute(
            """
            UPDATE clinical_document_imports
            SET status = 'review_required', document_type = %s, source_language = %s,
                parser_version = %s, draft = %s::jsonb, completed_at = now(),
                error_message = NULL, updated_at = now()
            WHERE id = %s AND status = 'processing' AND worker_id = %s
              AND deleted_at IS NULL
              AND locked_at >= now() - (%s * interval '1 second')
            """,
            (
                draft["document_type"],
                draft.get("source_language"),
                draft["parser_version"],
                serialized_draft,
                job_id,
                WORKER_ID,
                LEASE_SECONDS,
            ),
        )
        _require_guarded_update(cursor.rowcount, job_id, "finish")


def fail_job(connection: Any, job_id: str, error: Exception) -> None:
    # The exception is intentionally not persisted: it may contain paths,
    # document fragments, driver details, or other sensitive information.
    del error
    with connection.transaction(), connection.cursor() as cursor:
        cursor.execute(
            """
            UPDATE clinical_document_imports
            SET status = 'failed', error_message = %s, completed_at = now(), updated_at = now()
            WHERE id = %s AND status = 'processing' AND worker_id = %s
              AND deleted_at IS NULL
              AND locked_at >= now() - (%s * interval '1 second')
            """,
            (PUBLIC_ERROR, job_id, WORKER_ID, LEASE_SECONDS),
        )
        _require_guarded_update(cursor.rowcount, job_id, "fail")


_FINANCIAL_TYPES = frozenset({"Rechnung", "Kostenvoranschlag", "Zahlungsbeleg"})


def claim_naming_job(connection: Any) -> dict[str, Any] | None:
    from psycopg.rows import dict_row

    with connection.transaction(), connection.cursor(row_factory=dict_row) as cursor:
        # Naming jobs whose lease ran out after MAX_ATTEMPTS claims fail for good
        # so poison/OOM PDFs never starve clinical imports in an infinite loop.
        cursor.execute(
            """
            UPDATE document_auto_naming_jobs
            SET status = 'failed',
                error_code = 'DOCUMENT_AUTO_NAMING_ATTEMPTS_EXHAUSTED',
                worker_id = NULL,
                locked_at = NULL,
                completed_at = now(),
                updated_at = now()
            WHERE status = 'processing'
              AND locked_at < now() - (%s * interval '1 second')
              AND attempts >= %s
            """,
            (LEASE_SECONDS, MAX_ATTEMPTS),
        )
        if cursor.rowcount:
            LOGGER.warning(
                "document auto naming jobs failed after exhausting attempts",
                extra={"count": cursor.rowcount},
            )
        cursor.execute(
            """
            WITH next_job AS (
                SELECT id
                FROM document_auto_naming_jobs
                WHERE (
                    status = 'queued'
                    OR (status = 'processing' AND locked_at < now() - (%s * interval '1 second'))
                )
                  AND attempts < %s
                ORDER BY CASE WHEN status = 'queued' THEN 0 ELSE 1 END, created_at
                FOR UPDATE SKIP LOCKED
                LIMIT 1
            )
            UPDATE document_auto_naming_jobs AS job
            SET status = 'processing',
                worker_id = %s,
                locked_at = now(),
                updated_at = now(),
                attempts = job.attempts + 1
            FROM next_job
            WHERE job.id = next_job.id
            RETURNING job.id, job.document_id, job.provisional_auto_name, job.requested_by,
                      job.attempts, job.rename
            """,
            (LEASE_SECONDS, MAX_ATTEMPTS, WORKER_ID),
        )
        claimed = cursor.fetchone()
        if not claimed:
            return None
        cursor.execute(
            """
            SELECT d.storage_key, d.mime_type, d.original_filename, d.extracted_text,
                   d.art, d.category, d.is_medical,
                   NULLIF(trim(concat_ws(' ', p.first_name, p.last_name)), '') AS patient_name,
                   p.patient_id AS patient_number
            FROM documents d
            LEFT JOIN patients p ON p.id = d.patient_id
            WHERE d.id = %s AND d.file_deleted_at IS NULL
            """,
            (claimed["document_id"],),
        )
        document = cursor.fetchone()
        if not document:
            return {**claimed, "storage_key": None}
        return {**claimed, **document}


def finish_naming_job(
    connection: Any,
    job: dict[str, Any],
    extracted_text: str,
    extraction: ExtractionMetadata,
    suggestion: DocumentNameSuggestion,
) -> None:
    extraction_method = "parser_ocr" if extraction.used_ocr else "parser_native"
    with connection.transaction(), connection.cursor() as cursor:
        # Somebody may have saved the document while its file was being read.
        cursor.execute(
            """
            SELECT job.rename,
                   EXISTS (SELECT 1 FROM external_invoices invoice
                           WHERE invoice.source_document_id = job.document_id)
            FROM document_auto_naming_jobs job
            WHERE job.id = %s
            FOR UPDATE OF job
            """,
            (job["id"],),
        )
        stored = cursor.fetchone()
        rename = bool(stored and stored[0])
        invoice_source = bool(stored and stored[1])
        # A document someone named or filed keeps its classification: the reading only
        # fills what is empty, and a clinic's invoice does not become a medical document.
        filed = (job.get("category") or "").strip().casefold() not in {"", "portal_upload"}
        financial = invoice_source or suggestion.recognized_type in _FINANCIAL_TYPES
        classify = rename or (suggestion.is_medical and not financial)
        medical = suggestion.is_medical and not invoice_source and (rename or not (filed or financial))
        cursor.execute(
            """
            UPDATE documents
            SET extracted_text = %s,
                text_extraction_status = 'completed',
                text_extraction_method = %s,
                text_extracted_at = now(),
                text_extracted_by = %s
            WHERE id = %s
            """,
            (
                extracted_text,
                extraction_method,
                job["requested_by"],
                job["document_id"],
            ),
        )
        # Every parameter names its type: PostgreSQL cannot tell the type of a bare
        # `%s IS NOT NULL` and refuses the whole statement.
        cursor.execute(
            """
            UPDATE documents
            SET auto_name = CASE
                    WHEN %(rename)s::boolean AND auto_name = %(provisional_name)s::text
                        THEN %(auto_name)s::text
                    ELSE auto_name
                END,
                art = CASE
                    WHEN %(type)s::text IS NOT NULL AND lower(trim(art)) IN (
                        '', 'report', 'document', 'uploaded_document',
                        'patient_upload', 'patient_medical_upload',
                        'patient_correspondence_upload', 'patient_analysis_upload',
                        'patient_conclusion_upload'
                    ) THEN %(type)s::text
                    ELSE art
                END,
                category = CASE
                    WHEN %(classify)s::boolean AND (
                        lower(trim(COALESCE(category, ''))) IN ('', 'portal_upload')
                        OR (%(rename)s::boolean AND lower(trim(category)) IN (
                            'medical', 'medical_report', 'lab_analysis', 'clinic_correspondence'
                        ))
                    ) THEN %(category)s::text
                    ELSE category
                END,
                is_medical = is_medical OR %(medical)s::boolean,
                access_category = CASE
                    WHEN %(medical)s::boolean THEN 'medical'
                    ELSE access_category
                END,
                document_date = COALESCE(document_date, %(document_date)s::date),
                source_person = CASE
                    WHEN %(source_person)s::text IS NOT NULL
                        AND lower(COALESCE(trim(source_person), '')) IN (
                            '', 'patient_portal', 'interpreter_upload', 'teamlead_upload'
                        ) THEN %(source_person)s::text
                    ELSE source_person
                END,
                source_institution = CASE
                    WHEN %(source_institution)s::text IS NOT NULL
                        AND COALESCE(trim(source_institution), '') = ''
                        THEN %(source_institution)s::text
                    ELSE source_institution
                END
            WHERE id = %(document_id)s
            RETURNING auto_name = %(auto_name)s::text
            """,
            {
                "rename": rename,
                "provisional_name": job["provisional_auto_name"],
                "auto_name": suggestion.auto_name,
                "type": suggestion.recognized_type,
                "classify": classify,
                "category": suggestion.category,
                "medical": medical,
                "document_date": suggestion.document_date,
                "source_person": suggestion.source_person,
                "source_institution": suggestion.source_institution,
                "document_id": job["document_id"],
            },
        )
        renamed = cursor.fetchone()
        rename_applied = bool(rename and renamed and renamed[0])
        result = json.dumps(
            {
                "specialty_code": suggestion.specialty_code,
                "document_type": suggestion.document_type,
                "document_date": suggestion.document_date.isoformat() if suggestion.document_date else None,
                "used_ocr": extraction.used_ocr,
                "rename_applied": rename_applied,
            },
            ensure_ascii=False,
        )
        cursor.execute(
            """
            UPDATE document_auto_naming_jobs
            SET status = 'completed', result = %s::jsonb, error_code = NULL,
                completed_at = now(), updated_at = now()
            WHERE id = %s AND status = 'processing' AND worker_id = %s
              AND locked_at >= now() - (%s * interval '1 second')
            """,
            (result, job["id"], WORKER_ID, LEASE_SECONDS),
        )
        _require_guarded_update(cursor.rowcount, str(job["id"]), "finish naming")


def fail_naming_job(connection: Any, job: dict[str, Any], error: Exception) -> None:
    del error
    with connection.transaction(), connection.cursor() as cursor:
        cursor.execute(
            """
            UPDATE documents
            SET text_extraction_status = 'failed', text_extraction_method = 'parser',
                text_extracted_at = now(), text_extracted_by = %s
            WHERE id = %s AND text_extraction_status = 'not_started'
            """,
            (job["requested_by"], job["document_id"]),
        )
        cursor.execute(
            """
            UPDATE document_auto_naming_jobs
            SET status = 'failed', error_code = 'DOCUMENT_AUTO_NAMING_FAILED',
                completed_at = now(), updated_at = now()
            WHERE id = %s AND status = 'processing' AND worker_id = %s
              AND locked_at >= now() - (%s * interval '1 second')
            """,
            (job["id"], WORKER_ID, LEASE_SECONDS),
        )
        _require_guarded_update(cursor.rowcount, str(job["id"]), "fail naming")


def _serialize_draft(draft: dict[str, Any]) -> str:
    serialized = json.dumps(draft, ensure_ascii=False)
    if len(serialized.encode("utf-8")) > MAX_SERIALIZED_DRAFT_BYTES:
        raise ValueError("Parser draft exceeds the serialized size limit")
    return serialized


def enrich_draft_with_extraction(
    draft: ParseDraft,
    metadata: ExtractionMetadata,
    extracted_text: str | None = None,
) -> ParseDraft:
    """Attach PHI-free extraction provenance and calibrate review confidence.

    Candidate confidence after this step is a prioritization signal for human
    review. It is neither OCR confidence nor a probability that a diagnosis is
    medically true. The parser's semantic score remains separately available
    in ``normalized.semantic_confidence``.
    """

    extraction = DraftExtractionMetadata.model_validate(asdict(metadata))
    block_index = _build_candidate_block_index(metadata, extracted_text)
    document_incomplete = _document_extraction_incomplete(metadata)
    candidates = [
        _enrich_candidate_with_extraction(
            candidate,
            metadata,
            extracted_text,
            block_index,
            document_incomplete,
        )
        for candidate in draft.candidates
    ]
    warnings = list(draft.warnings)
    if any(
        "low_ocr_confidence" in candidate.normalized.get("review_reasons", [])
        for candidate in candidates
    ):
        warnings.append(LOW_OCR_WARNING)
    if document_incomplete:
        warnings.append(INCOMPLETE_OCR_WARNING)
    return draft.model_copy(
        update={
            "candidates": candidates,
            "warnings": list(dict.fromkeys(warnings)),
            "extraction": extraction,
        }
    )


def _enrich_candidate_with_extraction(
    candidate: ClinicalCandidate,
    metadata: ExtractionMetadata,
    extracted_text: str | None = None,
    block_index: CandidateBlockIndex | None = None,
    document_incomplete: bool = False,
) -> ClinicalCandidate:
    evidence = _candidate_extraction_evidence(
        metadata,
        candidate.source.page,
        candidate.source.text,
        extracted_text,
        block_index,
    )
    normalized = dict(candidate.normalized)
    stored_semantic = normalized.get("semantic_confidence")
    semantic_confidence = (
        _clamp_unit(float(stored_semantic))
        if isinstance(stored_semantic, int | float)
        else _clamp_unit(candidate.confidence)
    )
    review_confidence = _review_confidence(
        semantic_confidence,
        evidence.extraction_quality,
    )

    semantic_basis = normalized.get("semantic_confidence_basis")
    if semantic_basis is None and normalized.get("confidence_basis") is not None:
        semantic_basis = normalized["confidence_basis"]
    if semantic_basis is not None:
        normalized["semantic_confidence_basis"] = semantic_basis

    review_reasons = [
        value
        for value in normalized.get("review_reasons", [])
        if isinstance(value, str)
    ]
    low_extraction_quality = (
        evidence.extraction_quality is not None
        and evidence.extraction_quality < LOW_EXTRACTION_QUALITY_THRESHOLD
    )
    extraction_quality_unavailable = evidence.extraction_quality is None
    if evidence.low_ocr_confidence:
        review_reasons.append("low_ocr_confidence")
    if low_extraction_quality:
        review_reasons.append("low_extraction_quality")
    if extraction_quality_unavailable:
        review_reasons.append("extraction_quality_unavailable")
    if document_incomplete:
        review_reasons.append("incomplete_document_extraction")
    review_reasons = list(dict.fromkeys(review_reasons))

    assertion = normalized.get("assertion")
    semantic_role = normalized.get("semantic_role")
    semantic_risk = (
        normalized.get("auto_select") is False
        or assertion in {"suspected", "negated", "rule_out"}
        or semantic_role in {"diagnostic_intent", "negative_finding"}
    )
    selected = bool(
        candidate.selected
        and not semantic_risk
        and not evidence.low_ocr_confidence
        and not low_extraction_quality
        and not extraction_quality_unavailable
        and not document_incomplete
    )

    normalized.update(
        {
            "semantic_confidence": semantic_confidence,
            "review_confidence": review_confidence,
            "confidence_kind": "review_confidence_not_medical_accuracy",
            "confidence_basis": {
                "method": "semantic_extraction_review_v1",
                "semantic_confidence": semantic_confidence,
                "extraction_quality": evidence.extraction_quality,
                "formula": "semantic * (0.5 + 0.5 * extraction_quality)",
                "missing_quality_factor": 0.75,
                "extraction_source": evidence.source,
                "document_extraction_complete": not document_incomplete,
            },
            "extraction_source": evidence.source,
            "document_extraction_complete": not document_incomplete,
            "extraction_pages": list(evidence.page_numbers),
            "extraction_quality": evidence.extraction_quality,
            "ocr_confidence": evidence.ocr_confidence,
            "ocr_block_numbers": list(evidence.ocr_block_numbers),
            "native_quality": evidence.native_quality,
            "review_reasons": review_reasons,
            "auto_select": selected,
        }
    )
    return ClinicalCandidate.model_validate(
        {
            **candidate.model_dump(),
            "normalized": normalized,
            "confidence": review_confidence,
            "selected": selected,
        }
    )


def _document_extraction_incomplete(metadata: ExtractionMetadata) -> bool:
    return any(
        page.route_reason in INCOMPLETE_OCR_ROUTE_REASONS
        for page in metadata.pages
    )


def _candidate_extraction_evidence(
    metadata: ExtractionMetadata,
    page_number: int | None,
    candidate_text: str | None = None,
    extracted_text: str | None = None,
    block_index: CandidateBlockIndex | None = None,
) -> CandidateExtractionEvidence:
    pages = _pages_for_candidate(metadata, page_number)
    if not pages:
        return CandidateExtractionEvidence(
            source="unavailable",
            page_numbers=(),
            extraction_quality=None,
            ocr_confidence=None,
            native_quality=None,
            low_ocr_confidence=False,
        )

    block_evidence = _candidate_block_evidence(
        pages,
        page_number,
        candidate_text,
        extracted_text,
        block_index,
    )

    qualities = [
        (quality, _page_weight(page))
        for page in pages
        if (quality := _page_extraction_quality(page)) is not None
    ]
    ocr_confidences = [
        (page.ocr_confidence, _page_weight(page))
        for page in pages
        if page.ocr_confidence is not None
    ]
    native_qualities = [
        (page.native_quality, _page_weight(page))
        for page in pages
        if page.native_quality is not None
    ]
    sources = list(dict.fromkeys(page.source for page in pages))
    page_numbers = tuple(
        page.page_number for page in pages if page.page_number is not None
    )
    if block_evidence is not None:
        block_quality, block_confidence, block_is_low, block_numbers = block_evidence
        return CandidateExtractionEvidence(
            source="ocr",
            page_numbers=page_numbers,
            extraction_quality=block_quality,
            ocr_confidence=block_confidence,
            native_quality=_weighted_average(native_qualities),
            low_ocr_confidence=block_is_low,
            ocr_block_numbers=block_numbers,
        )
    return CandidateExtractionEvidence(
        source=sources[0] if len(sources) == 1 else "mixed",
        page_numbers=page_numbers,
        extraction_quality=_weighted_average(qualities),
        ocr_confidence=_weighted_average(ocr_confidences),
        native_quality=_weighted_average(native_qualities),
        low_ocr_confidence=any(_is_low_confidence_ocr(page) for page in pages),
    )


def _candidate_block_evidence(
    pages: list[PageExtractionMetadata],
    page_number: int | None,
    candidate_text: str | None,
    extracted_text: str | None,
    block_index: CandidateBlockIndex | None,
) -> tuple[float | None, float | None, bool, tuple[int, ...]] | None:
    if not candidate_text or page_number is None:
        return None
    page = next(
        (
            item
            for item in pages
            if item.page_number == page_number and item.source == "ocr" and item.blocks
        ),
        None,
    )
    if page is None:
        return None
    candidate_tokens = _evidence_tokens(candidate_text)
    if not candidate_tokens:
        return None

    indexed_blocks = (block_index or {}).get(page_number)
    if indexed_blocks is None:
        indexed_blocks = _index_page_blocks(page, page_number, extracted_text)
    if not indexed_blocks:
        return None

    matches: list[OcrBlockMetadata] = []
    for block, block_tokens in indexed_blocks:
        common = candidate_tokens & block_tokens
        containment = len(common) / max(1, min(len(candidate_tokens), len(block_tokens)))
        if containment >= 0.60:
            matches.append(block)
    if not matches:
        return None

    confidences = [
        (block.confidence, max(1, block.word_count))
        for block in matches
        if block.confidence is not None
    ]
    confidence = _weighted_average(confidences)
    quality = _clamp_unit(confidence / 100.0) if confidence is not None else None
    is_low = any(
        block.confidence is None or block.confidence < OCR_LOW_CONFIDENCE_THRESHOLD
        for block in matches
    )
    return quality, confidence, is_low, tuple(block.block_number for block in matches)


def _build_candidate_block_index(
    metadata: ExtractionMetadata, extracted_text: str | None
) -> CandidateBlockIndex:
    if not extracted_text:
        return {}
    index: CandidateBlockIndex = {}
    for page in metadata.pages:
        if page.page_number is None or page.source != "ocr" or not page.blocks:
            continue
        indexed = _index_page_blocks(page, page.page_number, extracted_text)
        if indexed:
            index[page.page_number] = indexed
    return index


def _index_page_blocks(
    page: PageExtractionMetadata,
    page_number: int,
    extracted_text: str | None,
) -> tuple[tuple[OcrBlockMetadata, frozenset[str]], ...]:
    if not extracted_text:
        return ()
    document_pages = extracted_text.split("\f")
    if page_number > len(document_pages):
        return ()
    page_text = document_pages[page_number - 1].strip()
    indexed: list[tuple[OcrBlockMetadata, frozenset[str]]] = []
    for block in page.blocks:
        if block.start_char < 0 or block.end_char > len(page_text):
            continue
        tokens = frozenset(
            _evidence_tokens(page_text[block.start_char : block.end_char])
        )
        if tokens:
            indexed.append((block, tokens))
    return tuple(indexed)


def _evidence_tokens(value: str) -> set[str]:
    return {
        token.casefold()
        for token in re.findall(r"[^\W_]+", value, flags=re.UNICODE)
        if len(token) >= 2 or token.isdigit()
    }


def _pages_for_candidate(
    metadata: ExtractionMetadata,
    page_number: int | None,
) -> list[PageExtractionMetadata]:
    pages = list(metadata.pages)
    if page_number is None:
        return pages
    exact = [page for page in pages if page.page_number == page_number]
    if exact:
        return exact
    document_level = [page for page in pages if page.page_number is None]
    if document_level:
        return document_level
    return pages if len(pages) == 1 else []


def _page_extraction_quality(page: PageExtractionMetadata) -> float | None:
    if page.source == "ocr":
        if page.ocr_confidence is None:
            return None
        quality = _clamp_unit(page.ocr_confidence / 100.0)
        if page.low_confidence_word_ratio is not None:
            quality *= 1.0 - 0.35 * _clamp_unit(page.low_confidence_word_ratio)
        return round(_clamp_unit(quality), 4)
    if page.native_quality is None:
        return None
    return round(_clamp_unit(page.native_quality), 4)


def _is_low_confidence_ocr(page: PageExtractionMetadata) -> bool:
    if page.source != "ocr":
        return False
    return bool(
        page.ocr_confidence is None
        or page.ocr_confidence < OCR_LOW_CONFIDENCE_THRESHOLD
        or (
            page.low_confidence_word_ratio is not None
            and page.low_confidence_word_ratio
            > OCR_LOW_CONFIDENCE_WORD_RATIO_THRESHOLD
        )
    )


def _review_confidence(
    semantic_confidence: float,
    extraction_quality: float | None,
) -> float:
    semantic = _clamp_unit(semantic_confidence)
    if extraction_quality is None:
        return round(semantic * 0.75, 2)
    extraction = _clamp_unit(extraction_quality)
    return round(semantic * (0.5 + 0.5 * extraction), 2)


def _weighted_average(values: list[tuple[float, int]]) -> float | None:
    total_weight = sum(weight for _, weight in values)
    if total_weight <= 0:
        return None
    return round(
        sum(value * weight for value, weight in values) / total_weight,
        4,
    )


def _page_weight(page: PageExtractionMetadata) -> int:
    return max(page.word_count, page.native_char_count, 1)


def _clamp_unit(value: float) -> float:
    return max(0.0, min(1.0, value))


def _require_guarded_update(rows_affected: int, job_id: str, action: str) -> None:
    if rows_affected != 1:
        raise LeaseLostError(f"Cannot {action} import {job_id}: worker lease is no longer current")


def log_extraction_metrics(metadata: ExtractionMetadata, duration_seconds: float) -> None:
    """Emit aggregate operational signals without text, paths, or identifiers."""

    sources = Counter(page.source for page in metadata.pages)
    engines = Counter(
        page.ocr_engine for page in metadata.pages if page.ocr_engine is not None
    )
    route_reasons = Counter(page.route_reason for page in metadata.pages)
    low_confidence_pages = sum(
        _is_low_confidence_ocr(page) for page in metadata.pages
    )
    timed_out_pages = sum(
        "deadline" in page.route_reason or "timeout" in page.route_reason
        for page in metadata.pages
    )
    payload = {
        "event": "clinical_document_extraction",
        "duration_ms": round(max(0.0, duration_seconds) * 1000),
        "page_count": metadata.page_count,
        "text_chars": metadata.text_chars,
        "used_ocr": metadata.used_ocr,
        "sources": dict(sorted(sources.items())),
        "engines": dict(sorted(engines.items())),
        "route_reasons": dict(sorted(route_reasons.items())),
        "low_confidence_pages": low_confidence_pages,
        "timed_out_pages": timed_out_pages,
    }
    LOGGER.info("parser_metric %s", json.dumps(payload, sort_keys=True))


def log_candidate_metrics(draft: ParseDraft) -> None:
    """Emit review-routing counts without candidate values or identifiers."""

    def has_reason(candidate: ClinicalCandidate, reason: str) -> bool:
        reasons = candidate.normalized.get("review_reasons", [])
        return isinstance(reasons, list) and reason in reasons

    payload = {
        "event": "clinical_candidate_review",
        "candidate_count": len(draft.candidates),
        "selected_count": sum(candidate.selected for candidate in draft.candidates),
        "block_matched_count": sum(
            bool(candidate.normalized.get("ocr_block_numbers"))
            for candidate in draft.candidates
        ),
        "low_ocr_candidate_count": sum(
            has_reason(candidate, "low_ocr_confidence")
            for candidate in draft.candidates
        ),
        "low_extraction_candidate_count": sum(
            has_reason(candidate, "low_extraction_quality")
            for candidate in draft.candidates
        ),
    }
    LOGGER.info("parser_metric %s", json.dumps(payload, sort_keys=True))


# Allow headroom for the GMEDENC2 at-rest encryption header, key id, nonce,
# and AES-GCM tag before enforcing MAX_FILE_BYTES on the decrypted plaintext.
ENVELOPE_OVERHEAD_BYTES = 4096
HEARTBEAT_PATH = Path(
    os.environ.get("PARSER_HEARTBEAT_PATH", "/tmp/gmed-parser-worker.alive")
)
_SHUTDOWN_EVENT = threading.Event()


def _safe_rollback(connection: Any) -> None:
    try:
        if not getattr(connection, "closed", False):
            connection.rollback()
    except Exception:
        pass


def _validate_startup_config() -> None:
    """Fail fast on malformed encryption configuration before claiming DB jobs."""

    registry = parse_key_registry(os.environ.get("MESSAGE_ENCRYPTION_KEYS"))
    if _require_encrypted_blobs() and not registry:
        raise RuntimeError(
            "REQUIRE_ENCRYPTED_BLOBS is enabled but MESSAGE_ENCRYPTION_KEYS is empty"
        )


def parse_with_tables(extraction: ExtractionResult) -> ParseDraft:
    """Parses a document, with the table reader as far as it is switched on."""

    if TABLE_READER_MODE == "on":
        return parse_clinical_text(extraction.text, extraction.page_words)
    draft = parse_clinical_text(extraction.text)
    if TABLE_READER_MODE == "shadow" and extraction.page_words:
        try:
            other = parse_clinical_text(extraction.text, extraction.page_words)
        except Exception as exc:
            LOGGER.warning("table reader comparison failed (%s)", type(exc).__name__)
            return draft
        rows, table_rows = (
            [candidate for candidate in parsed.candidates if candidate.target == "lab_result"] for parsed in (draft, other)
        )
        # Counts only: no name and no value of a patient reaches the log.
        LOGGER.info(
            "table reader comparison: rows=%d selected=%d table_rows=%d table_selected=%d",
            len(rows), sum(row.selected for row in rows), len(table_rows), sum(row.selected for row in table_rows),
        )
    return draft


def _touch_heartbeat() -> None:
    try:
        HEARTBEAT_PATH.parent.mkdir(parents=True, exist_ok=True)
        HEARTBEAT_PATH.write_text(f"{int(time.time())}\n", encoding="utf-8")
    except OSError:
        pass


def _install_signal_handlers() -> None:
    def _handle_shutdown(signum: int, _frame: Any) -> None:
        LOGGER.info("parser worker received signal %s; shutting down after current step", signum)
        _SHUTDOWN_EVENT.set()

    for sig_name in ("SIGTERM", "SIGINT"):
        sig = getattr(signal, sig_name, None)
        if sig is None:
            continue
        try:
            signal.signal(sig, _handle_shutdown)
        except (ValueError, OSError):
            pass


def _validate_storage_key(storage_key: str) -> str:
    trimmed = storage_key.strip()
    if (
        not trimmed
        or trimmed in {".", ".."}
        or "\x00" in trimmed
        or "/" in trimmed
        or "\\" in trimmed
        or ":" in trimmed
    ):
        raise RuntimeError("Invalid source document storage path")
    parts = Path(trimmed).parts
    if len(parts) != 1 or parts[0] != trimmed:
        raise RuntimeError("Invalid source document storage path")
    return trimmed


def _read_sealed_document(storage_key: str) -> bytes:
    safe_key = _validate_storage_key(storage_key)
    upload_root = UPLOAD_DIR.resolve()
    candidate = upload_root / safe_key
    if candidate.is_symlink():
        raise RuntimeError("Invalid source document storage path")
    resolved = candidate.resolve()
    if not resolved.is_relative_to(upload_root) or resolved.parent != upload_root:
        raise RuntimeError("Invalid source document storage path")

    max_sealed_bytes = MAX_FILE_BYTES + ENVELOPE_OVERHEAD_BYTES
    open_flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    try:
        fd = os.open(candidate, open_flags)
    except OSError as exc:
        raise RuntimeError("Source document could not be opened") from exc

    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise RuntimeError("Invalid source document storage path")
        if st.st_size > max_sealed_bytes:
            raise ValueError("Document exceeds the parser size limit")
    except BaseException:
        os.close(fd)
        raise

    with os.fdopen(fd, "rb") as handle:
        raw = handle.read(max_sealed_bytes + 1)
    if len(raw) > max_sealed_bytes:
        raise ValueError("Document exceeds the parser size limit")

    # Uploads are sealed at rest; the parser opens them with the shared keys.
    data = open_blob(raw)
    if len(data) > MAX_FILE_BYTES:
        raise ValueError("Document exceeds the parser size limit")
    return data


def extract_document(
    data: bytes,
    mime_type: str | None,
    existing_text: str | None = None,
    *,
    prefer_ocr_for_scan_pdf: bool = False,
    prefer_source_file: bool = False,
) -> ExtractionResult:
    """Run untrusted PDF/image extraction inside the secret-free child process."""

    return extract_document_isolated(
        data,
        mime_type,
        existing_text,
        prefer_ocr_for_scan_pdf=prefer_ocr_for_scan_pdf,
        prefer_source_file=prefer_source_file,
    )


def run() -> None:
    if not DATABASE_URL:
        raise RuntimeError("DATABASE_URL is required")
    try:
        os.umask(0o077)
    except OSError:
        pass
    _validate_startup_config()
    _SHUTDOWN_EVENT.clear()
    _install_signal_handlers()
    import psycopg

    try:
        while not _SHUTDOWN_EVENT.is_set():
            try:
                with psycopg.connect(DATABASE_URL) as connection:
                    LOGGER.info("parser worker %s started", WORKER_ID)
                    _touch_heartbeat()
                    while not _SHUTDOWN_EVENT.is_set():
                        _touch_heartbeat()
                        naming_job: dict[str, Any] | None = None
                        job: dict[str, Any] | None = None
                        try:
                            naming_job = claim_naming_job(connection)
                            if naming_job:
                                if not naming_job.get("storage_key"):
                                    raise RuntimeError("Source document is unavailable")
                                data = _read_sealed_document(str(naming_job["storage_key"]))
                                extraction_started = time.monotonic()
                                # Without page layout or OCR confidence the upload-time
                                # text is weaker, but often enough for a date alone.
                                quick = not naming_job.get("rename", True) and bool(
                                    find_document_date(naming_job.get("extracted_text") or "")
                                )
                                extracted = extract_document(
                                    data,
                                    naming_job.get("mime_type"),
                                    naming_job.get("extracted_text"),
                                    prefer_source_file=not quick,
                                )
                                log_extraction_metrics(
                                    extracted.metadata, time.monotonic() - extraction_started
                                )
                                suggestion = suggest_document_name(
                                    extracted_text=extracted.text,
                                    original_filename=naming_job.get("original_filename"),
                                    art=naming_job.get("art"),
                                    category=naming_job.get("category"),
                                    is_medical=bool(naming_job.get("is_medical")),
                                    patient_name=(
                                        naming_job.get("patient_name")
                                        or naming_job.get("patient_number")
                                    ),
                                )
                                finish_naming_job(
                                    connection,
                                    naming_job,
                                    extracted.text,
                                    extracted.metadata,
                                    suggestion,
                                )
                                LOGGER.info("named uploaded patient document")
                                _touch_heartbeat()
                                continue
                            job = claim_job(connection)
                            if not job:
                                _SHUTDOWN_EVENT.wait(POLL_SECONDS)
                                continue
                            if not job.get("storage_key"):
                                raise RuntimeError("Source document is unavailable")
                            data = _read_sealed_document(str(job["storage_key"]))
                            extraction_started = time.monotonic()
                            # The upload-time text of the backend has no page boundaries,
                            # column layout or OCR confidence, so a first import would see
                            # a weaker text than a rescan of the same file. It only stands
                            # in when the file itself cannot be read.
                            extraction = extract_document(
                                data,
                                job.get("mime_type"),
                                job.get("extracted_text"),
                                prefer_source_file=True,
                            )
                            log_extraction_metrics(
                                extraction.metadata, time.monotonic() - extraction_started
                            )
                            parsed = parse_with_tables(extraction)
                            enriched = enrich_draft_with_extraction(
                                parsed, extraction.metadata, extraction.text
                            )
                            log_candidate_metrics(enriched)
                            enriched = with_german_translation(enriched)
                            draft = enriched.model_dump()
                            finish_job(connection, str(job["id"]), draft)
                            LOGGER.info("parsed clinical document import")
                            _touch_heartbeat()
                        except LeaseLostError:
                            _safe_rollback(connection)
                            LOGGER.warning("parser lease lost; result discarded")
                        except (psycopg.OperationalError, psycopg.InterfaceError) as db_exc:
                            LOGGER.warning(
                                "parser database connection lost (%s); reconnecting",
                                type(db_exc).__name__,
                            )
                            break
                        except Exception as exc:  # keep the queue alive after a bad document
                            _safe_rollback(connection)
                            if getattr(connection, "closed", False):
                                LOGGER.warning(
                                    "parser database connection closed after error (%s); reconnecting",
                                    type(exc).__name__,
                                )
                                break
                            if naming_job and naming_job.get("id"):
                                LOGGER.error("document auto naming failed (%s)", type(exc).__name__)
                                try:
                                    fail_naming_job(connection, naming_job, exc)
                                except LeaseLostError:
                                    _safe_rollback(connection)
                                    LOGGER.warning("parser lease lost; naming failure not persisted")
                                except Exception as persist_exc:
                                    _safe_rollback(connection)
                                    LOGGER.error(
                                        "could not persist document naming failure (%s)",
                                        type(persist_exc).__name__,
                                    )
                                    _SHUTDOWN_EVENT.wait(POLL_SECONDS)
                            elif job and job.get("id"):
                                LOGGER.error(
                                    "clinical document parsing failed (%s)", type(exc).__name__
                                )
                                try:
                                    fail_job(connection, str(job["id"]), exc)
                                except LeaseLostError:
                                    _safe_rollback(connection)
                                    LOGGER.warning("parser lease lost; failure not persisted")
                                except Exception as persist_exc:
                                    _safe_rollback(connection)
                                    LOGGER.error(
                                        "could not persist clinical document parser failure (%s)",
                                        type(persist_exc).__name__,
                                    )
                                    _SHUTDOWN_EVENT.wait(POLL_SECONDS)
                            else:
                                _SHUTDOWN_EVENT.wait(POLL_SECONDS)
            except Exception as conn_exc:
                LOGGER.error(
                    "parser database connect failed (%s); retrying",
                    type(conn_exc).__name__,
                )
                _SHUTDOWN_EVENT.wait(POLL_SECONDS)
    finally:
        close_extraction_runner()
        close_paddle_runtime()
        LOGGER.info("parser worker %s stopped", WORKER_ID)


if __name__ == "__main__":
    run()
