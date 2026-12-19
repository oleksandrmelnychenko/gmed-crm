-- Whether a document is a copy of a paper of a medical visit: a translation of
-- it or its signed copy (single or package), in any depth and in any version
-- of each. Owner decision 2026-12-19: the concierge sees a medical visit but
-- none of its papers; a copy repeats the content of its source while carrying
-- none of its marks (art `translated_document`, `signature_evidence` or
-- `signed_document_package`, no template, the appointment only sometimes), so
-- documents::medical_visit_document_closed_to_role reads this as
-- `derives_from_medical_visit_paper`.
--
-- The walk is the one of document_translates_consent, extended by the links of
-- a signature request to its signed result. A paper of a medical visit is the
-- generated appointment confirmation or any document bound to an appointment
-- of the type 'medical'.
CREATE OR REPLACE FUNCTION document_derives_from_medical_visit_paper(target UUID)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
AS $$
    WITH RECURSIVE links AS (
        SELECT document_id, translated_document_id AS derived_document_id
        FROM document_translations
        WHERE translated_document_id IS NOT NULL
        UNION ALL
        SELECT document_id, translated_document_id
        FROM document_translation_requests
        WHERE translated_document_id IS NOT NULL
        UNION ALL
        SELECT source_document_id, result_document_id
        FROM document_signature_requests
        WHERE result_document_id IS NOT NULL
        UNION ALL
        SELECT document_id, result_document_id
        FROM document_signature_members
        WHERE result_document_id IS NOT NULL
    ), sources (document_id, depth) AS (
        SELECT link.document_id, 1
        FROM links link
        JOIN documents derived ON derived.id = link.derived_document_id
        WHERE COALESCE(derived.version_root_document_id, derived.id) = (
            SELECT COALESCE(target_document.version_root_document_id, target_document.id)
            FROM documents target_document
            WHERE target_document.id = target
        )
        UNION
        SELECT link.document_id, sources.depth + 1
        FROM sources
        JOIN documents source_document ON source_document.id = sources.document_id
        JOIN links link ON true
        JOIN documents derived ON derived.id = link.derived_document_id
        WHERE COALESCE(derived.version_root_document_id, derived.id)
              = COALESCE(source_document.version_root_document_id, source_document.id)
          AND sources.depth < 16
    )
    SELECT EXISTS (
        SELECT 1
        FROM sources
        JOIN documents visit_paper ON visit_paper.id = sources.document_id
        LEFT JOIN appointments visit ON visit.id = visit_paper.appointment_id
        WHERE btrim(COALESCE(visit_paper.art, '')) = 'appointment_confirmation'
           OR btrim(COALESCE(visit_paper.generated_template_id, '')) = 'appointment_confirmation'
           OR visit.appointment_type = 'medical'
    )
$$;
