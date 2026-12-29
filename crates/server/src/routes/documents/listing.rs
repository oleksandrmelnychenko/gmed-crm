use super::*;

#[derive(Deserialize)]
pub(super) struct DocumentListQuery {
    pub(super) search: Option<String>,
    pub(super) patient_id: Option<String>,
    pub(super) lead_id: Option<String>,
    pub(super) order_id: Option<String>,
    pub(super) appointment_id: Option<String>,
    pub(super) status: Option<String>,
    pub(super) visibility: Option<String>,
    pub(super) art: Option<String>,
    pub(super) category: Option<String>,
    pub(super) date_from: Option<String>,
    pub(super) date_to: Option<String>,
    pub(super) klinik: Option<String>,
    pub(super) ursprung: Option<String>,
    pub(super) document_direction: Option<String>,
    pub(super) document_variant: Option<String>,
    pub(super) access_category: Option<String>,
    pub(super) financial_status: Option<String>,
    pub(super) validity: Option<String>,
    pub(super) signature_state: Option<String>,
    pub(super) include_archived_versions: Option<bool>,
    pub(super) sort: Option<String>,
    pub(super) paged: Option<bool>,
    pub(super) offset: Option<i64>,
    pub(super) limit: Option<i64>,
    pub(super) content_sha256: Option<String>,
}

pub(super) const DOCUMENT_LIST_BATCH: i64 = 300;
pub(super) const DOCUMENT_LIST_MAX_PAGE: i64 = 1000;
pub(super) const DOCUMENT_LIST_MAX_OFFSET: i64 = 10_000;

pub(super) fn normalized_query_value(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

pub(super) fn parse_required_uuid_query_filter(
    value: Option<&str>,
    field: &str,
) -> Result<Option<Uuid>, axum::response::Response> {
    let Some(value) = normalized_query_value(value) else {
        return Ok(None);
    };
    Uuid::parse_str(&value).map(Some).map_err(|_| {
        let message = match field {
            "patient_id" => "Invalid patient_id filter",
            "lead_id" => "Invalid lead_id filter",
            "order_id" => "Invalid order_id filter",
            "appointment_id" => "Invalid appointment_id filter",
            _ => "Invalid document filter",
        };
        err(StatusCode::BAD_REQUEST, message)
    })
}

pub(super) fn parse_uuid_or_text_query_filter(
    value: Option<&str>,
) -> (Option<Uuid>, Option<String>) {
    let Some(value) = normalized_query_value(value) else {
        return (None, None);
    };
    match Uuid::parse_str(&value) {
        Ok(uuid) => (Some(uuid), None),
        Err(_) => (None, Some(value)),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct UpdateDocumentRequest {
    pub(super) patient_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) appointment_id: Option<Uuid>,
    pub(super) auto_name: Option<String>,
    pub(super) art: Option<String>,
    pub(super) category: Option<String>,
    pub(super) status: Option<String>,
    pub(super) visibility: Option<String>,
    pub(super) is_medical: Option<bool>,
    pub(super) klinik: Option<String>,
    pub(super) ursprung: Option<String>,
    pub(super) notes: Option<String>,
    #[serde(default)]
    pub(super) document_direction: NullableJsonField,
    #[serde(default)]
    pub(super) document_variant: NullableJsonField,
    #[serde(default)]
    pub(super) document_language: NullableJsonField,
    #[serde(default)]
    pub(super) access_category: NullableJsonField,
    #[serde(default)]
    pub(super) medical_specialty: NullableJsonField,
    #[serde(default)]
    pub(super) document_date: NullableJsonField,
    #[serde(default)]
    pub(super) source_person: NullableJsonField,
    #[serde(default)]
    pub(super) source_institution: NullableJsonField,
    #[serde(default)]
    pub(super) source_provider_id: NullableJsonField,
    #[serde(default)]
    pub(super) addressee_person: NullableJsonField,
    #[serde(default)]
    pub(super) addressee_institution: NullableJsonField,
    #[serde(default)]
    pub(super) financial_status: NullableJsonField,
    #[serde(default)]
    pub(super) payment_due_date: NullableJsonField,
    #[serde(default)]
    pub(super) payment_date: NullableJsonField,
    #[serde(default)]
    pub(super) payment_method: NullableJsonField,
    #[serde(default)]
    pub(super) valid_until: NullableJsonField,
}

#[derive(Deserialize)]
pub(super) struct DeleteDocumentFileRequest {
    pub(super) reason: String,
}

#[derive(Deserialize)]
pub(super) struct CreateShareRequest {
    pub(super) shared_with_provider_id: Option<Uuid>,
    pub(super) shared_with_user_id: Option<Uuid>,
    pub(super) channel: Option<String>,
    pub(super) requires_confirmation: Option<bool>,
    pub(super) message: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct BulkCreateShareRequest {
    pub(super) document_ids: Vec<Uuid>,
    pub(super) shared_with_provider_id: Option<Uuid>,
    pub(super) shared_with_user_id: Option<Uuid>,
    pub(super) channel: Option<String>,
    pub(super) requires_confirmation: Option<bool>,
    pub(super) message: Option<String>,
}

#[derive(Deserialize, Default)]
pub(super) struct PortalReleaseRequest {
    pub(super) channel: Option<String>,
    pub(super) requires_confirmation: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct CreateDocumentTranslationRequest {
    pub(super) requested_language: String,
    pub(super) note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct PreviewDocumentTranslation {
    pub(super) source_language: Option<String>,
    pub(super) target_language: String,
}

#[derive(Deserialize)]
pub(super) struct CreateDocumentTranslation {
    pub(super) source_language: Option<String>,
    pub(super) target_language: String,
    pub(super) source_text: Option<String>,
    pub(super) translated_text: String,
    pub(super) provider: Option<String>,
    pub(super) auto_name: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateDocumentTranslationMachineDraft {
    pub(super) source_text: Option<String>,
    pub(super) source_language: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateDocumentTranslationRequest {
    pub(super) status: String,
    #[serde(default)]
    pub(super) assigned_to: NullableJsonField,
    #[serde(default)]
    pub(super) note: NullableJsonField,
    #[serde(default)]
    pub(super) source_language: NullableJsonField,
    #[serde(default)]
    pub(super) source_text: NullableJsonField,
    #[serde(default)]
    pub(super) translated_text: NullableJsonField,
    pub(super) create_translated_document: Option<bool>,
    pub(super) translated_document_auto_name: Option<String>,
}

#[derive(Default)]
pub(super) enum NullableJsonField {
    #[default]
    Missing,
    Null,
    Value(serde_json::Value),
}

impl<'de> Deserialize<'de> for NullableJsonField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value {
            serde_json::Value::Null => Self::Null,
            value => Self::Value(value),
        })
    }
}

pub(super) fn nullable_trimmed_text(
    field: &NullableJsonField,
    invalid_message: &'static str,
) -> Result<Option<Option<String>>, axum::response::Response> {
    match field {
        NullableJsonField::Missing => Ok(None),
        NullableJsonField::Null => Ok(Some(None)),
        NullableJsonField::Value(serde_json::Value::String(raw)) => {
            let value = raw.trim();
            Ok(Some(if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }))
        }
        NullableJsonField::Value(_) => Err(err(StatusCode::UNPROCESSABLE_ENTITY, invalid_message)),
    }
}

pub(super) fn nullable_uuid_field(
    field: &NullableJsonField,
    invalid_message: &'static str,
) -> Result<Option<Option<Uuid>>, axum::response::Response> {
    match field {
        NullableJsonField::Missing => Ok(None),
        NullableJsonField::Null => Ok(Some(None)),
        NullableJsonField::Value(serde_json::Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(Some(None))
            } else {
                Uuid::parse_str(trimmed)
                    .map(|id| Some(Some(id)))
                    .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, invalid_message))
            }
        }
        NullableJsonField::Value(_) => Err(err(StatusCode::UNPROCESSABLE_ENTITY, invalid_message)),
    }
}

pub(super) fn resolve_source_institution(
    explicit: Option<&str>,
    provider_name: Option<&str>,
) -> Option<String> {
    explicit
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            provider_name
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .map(ToOwned::to_owned)
}

pub(super) async fn resolve_source_provider_name(
    state: &AppState,
    provider_id: Option<Uuid>,
) -> Result<Option<String>, axum::response::Response> {
    let Some(provider_id) = provider_id else {
        return Ok(None);
    };
    match sqlx::query_scalar::<_, String>("SELECT name FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(name)) => Ok(Some(name)),
        Ok(None) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Selected provider does not exist",
        )),
        Err(error) => {
            tracing::error!(%error, %provider_id, "lookup document source provider");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))
        }
    }
}

pub(super) fn nullable_translation_source_language(
    field: &NullableJsonField,
) -> Result<Option<Option<String>>, axum::response::Response> {
    let Some(value) = nullable_trimmed_text(field, "Unknown translation source language")? else {
        return Ok(None);
    };
    let Some(raw_language) = value else {
        return Ok(Some(None));
    };
    match normalize_translation_source_language(Some(raw_language.as_str())) {
        Some(language) => Ok(Some(Some(language.to_string()))),
        None => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown translation source language",
        )),
    }
}

pub(super) fn nullable_document_enum(
    field: &NullableJsonField,
    allowed: &[&str],
    invalid_message: &'static str,
) -> Result<Option<Option<String>>, axum::response::Response> {
    let Some(value) = nullable_trimmed_text(field, invalid_message)? else {
        return Ok(None);
    };
    let Some(raw_value) = value else {
        return Ok(Some(None));
    };
    let normalized = raw_value.to_lowercase().replace('-', "_");
    if allowed.contains(&normalized.as_str()) {
        Ok(Some(Some(normalized)))
    } else {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, invalid_message))
    }
}

pub(super) fn nullable_document_language(
    field: &NullableJsonField,
) -> Result<Option<Option<String>>, axum::response::Response> {
    let Some(value) = nullable_trimmed_text(field, "Unknown document language")? else {
        return Ok(None);
    };
    let Some(raw_language) = value else {
        return Ok(Some(None));
    };
    match normalize_stored_document_language(Some(raw_language.as_str())) {
        Some(language) => Ok(Some(Some(language))),
        None => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown document language",
        )),
    }
}

pub(super) fn nullable_document_date(
    field: &NullableJsonField,
    invalid_message: &'static str,
) -> Result<Option<Option<NaiveDate>>, axum::response::Response> {
    let Some(value) = nullable_trimmed_text(field, invalid_message)? else {
        return Ok(None);
    };
    let Some(raw_date) = value else {
        return Ok(Some(None));
    };
    NaiveDate::parse_from_str(raw_date.as_str(), "%Y-%m-%d")
        .map(|value| Some(Some(value)))
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, invalid_message))
}

pub(super) const DOCUMENT_LIST_SQL: &str = r#"SELECT d.id, d.document_number, d.patient_id, d.lead_id, d.order_id, d.appointment_id,
                  d.auto_name, d.original_filename, d.art, d.category, d.status, d.visibility,
                  d.is_medical, d.mime_type, d.file_size, d.storage_key, d.klinik, d.ursprung,
                  d.document_direction, d.document_variant, d.document_language, d.access_category,
                  (SELECT COALESCE(
                       (SELECT latest.id FROM documents latest
                         WHERE COALESCE(latest.version_root_document_id, latest.id)
                               = COALESCE(src.version_root_document_id, src.id)
                         ORDER BY latest.version_number DESC LIMIT 1),
                       dt.document_id)
                    FROM document_translations dt
                    JOIN documents src ON src.id = dt.document_id
                    WHERE dt.translated_document_id = d.id
                    ORDER BY dt.created_at DESC LIMIT 1) AS translation_source_document_id,
                  d.medical_specialty, d.document_date, d.source_person, d.source_institution, d.source_provider_id,
                  source_provider.name AS source_provider_name, d.addressee_person,
                  d.addressee_institution, d.financial_status, d.payment_due_date, d.payment_date,
                  d.payment_method, d.valid_until, d.generated_template_id, d.generated_bindings,
                  d.generated_manual_text,
                  d.signed_at, d.signed_by, d.compliance_kind,
                  document_signature_state(d.id) AS signature_state,
                  document_signature_sent_at(d.id) AS signature_sent_at,
                  d.notes, d.version_root_document_id, d.replaces_document_id,
                  d.version_number, d.uploaded_by, d.created_at, d.updated_at,
                  d.file_deleted_at, d.file_deleted_by, d.file_delete_reason,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  trim(concat_ws(' ', l.first_name, l.last_name)) AS lead_name,
                  o.order_number,
                  a.title AS appointment_title,
                  a.appointment_type AS linked_appointment_type,
                  a.interpreter_id AS appointment_interpreter_id,
                  a.owner_user_id AS appointment_owner_id,
                  u.name AS uploaded_by_name,
                  deleter.name AS file_deleted_by_name,
                  COALESCE((SELECT count(*)::bigint FROM document_shares ds WHERE ds.document_id = d.id AND ds.revoked_at IS NULL), 0) AS share_count,
                  -- Data taken into the clinical record from this document
                  -- (client 2026-12-12: «already processed by OCR»).
                  EXISTS(SELECT 1 FROM clinical_document_imports clinical_import
                         WHERE clinical_import.document_id = d.id
                           AND clinical_import.status = 'applied'
                           AND clinical_import.deleted_at IS NULL) AS clinical_import_applied,
                  -- The furthest any recognition of it came (owner 2026-12-27).
                  (SELECT CASE
                              WHEN bool_or(run.status = 'applied') THEN 'applied'
                              WHEN bool_or(run.status IN ('review_required', 'applying')) THEN 'review_required'
                              WHEN bool_or(run.status IN ('queued', 'processing')) THEN 'processing'
                              WHEN bool_or(run.status = 'failed') THEN 'failed'
                          END
                     FROM clinical_document_imports run
                    WHERE run.document_id = d.id AND run.deleted_at IS NULL) AS clinical_import_state,
                  (d.signed_at IS NOT NULL
                   OR EXISTS(SELECT 1 FROM document_shares protected_share WHERE protected_share.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_review_events review_event WHERE review_event.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_requests signature_request
                             WHERE signature_request.source_document_id = d.id OR signature_request.result_document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_attachments signature_attachment
                             WHERE signature_attachment.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_members signature_member
                             WHERE signature_member.document_id = d.id
                                OR signature_member.result_document_id = d.id)) AS deletion_protected,
                  COALESCE((SELECT count(*)::bigint FROM documents dv WHERE dv.version_root_document_id = d.version_root_document_id), 1) AS version_count,
                  (SELECT dv.id FROM documents dv WHERE dv.replaces_document_id = d.id ORDER BY dv.created_at DESC LIMIT 1) AS superseded_by_document_id,
                  NOT EXISTS(
                    SELECT 1 FROM documents dv WHERE dv.replaces_document_id = d.id
                  ) AS is_latest_version,
                  document_terms_current(d.id) AS terms_current,
                  document_manual_version_locked(d.id) AS manual_version_locked,
                  EXISTS(
                    SELECT 1 FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $13
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $13
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $13
                      AND own_request.status IN ('pending', 'in_progress', 'completed')
                  ) AS own_translation_document,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests team_request
                    WHERE team_request.document_id = d.id
                       OR team_request.translated_document_id = d.id
                  ) AS translation_request_document,
                  EXISTS(
                    SELECT 1
                    FROM document_signature_members consent_member
                    JOIN documents member_document ON member_document.id = consent_member.document_id
                    WHERE consent_member.result_document_id = d.id
                      AND (member_document.category = 'consent'
                           OR member_document.art IN ('confidentiality_release', 'privacy_consents',
                               'privacy_information', 'consent_data_release', 'consent', 'consent_form',
                               'gdpr_consent', 'einverstaendniserklaerung')
                           OR member_document.generated_template_id IN ('confidentiality_release',
                               'privacy_consents', 'privacy_information', 'consent_data_release_child',
                               'consent_data_release_single')
                           OR member_document.compliance_kind IN ('dsgvo', 'confidentiality_release'))
                  ) AS bundles_consent_document,
                  document_translates_consent(d.id) AS translates_consent_document,
                  document_derives_from_medical_visit_paper(d.id) AS derives_from_medical_visit_paper,
                  document_translates_closed_paper(d.id) AS translates_closed_paper,
                  EXISTS(
                    SELECT 1
                    FROM patient_assignments pa
                    JOIN users portal_user ON portal_user.id = pa.user_id
                    WHERE pa.patient_id = d.patient_id
                      AND pa.revoked_at IS NULL
                      AND portal_user.is_active = true
                      AND portal_user.role = 'patient'
                  ) AS has_active_patient_portal_user,
                  EXISTS(
                    SELECT 1
                    FROM document_shares portal_release
                    WHERE portal_release.document_id = d.id
                      AND portal_release.channel = 'patient_portal'
                      AND portal_release.revoked_at IS NULL
                  ) AS has_active_portal_release,
                  provider_context.provider_context_ids
           FROM documents d
           LEFT JOIN patients p ON p.id = d.patient_id
           LEFT JOIN leads l ON l.id = d.lead_id
           LEFT JOIN orders o ON o.id = d.order_id
           LEFT JOIN appointments a ON a.id = d.appointment_id
           LEFT JOIN users u ON u.id = d.uploaded_by
           LEFT JOIN users deleter ON deleter.id = d.file_deleted_by
           LEFT JOIN providers source_provider ON source_provider.id = d.source_provider_id
           LEFT JOIN LATERAL (
                SELECT COALESCE(
                    array_agg(DISTINCT provider_id) FILTER (WHERE provider_id IS NOT NULL),
                    ARRAY[]::uuid[]
                ) AS provider_context_ids
                FROM (
                    SELECT appointment.provider_id
                    FROM appointments appointment
                    WHERE d.appointment_id IS NOT NULL
                      AND appointment.id = d.appointment_id

                    UNION

                    SELECT leistung.provider_id
                    FROM order_leistungen leistung
                    WHERE d.order_id IS NOT NULL
                      AND leistung.order_id = d.order_id

                    UNION

                    SELECT order_appointment.provider_id
                    FROM appointments order_appointment
                    WHERE d.order_id IS NOT NULL
                      AND order_appointment.order_id = d.order_id
                ) provider_context_source
           ) provider_context ON TRUE
           WHERE ($1::text IS NULL
                  OR de_normalize(concat_ws(' ',
                       d.document_number, d.auto_name, d.original_filename, d.category, d.art,
                       d.generated_template_id, d.notes, d.klinik, d.mime_type,
                       d.document_direction, d.document_variant, d.document_language,
                       d.access_category, d.source_person, d.source_institution,
                       source_provider.name,
                       d.addressee_person, d.addressee_institution, d.financial_status,
                       p.patient_id, p.first_name, p.last_name,
                       l.first_name, l.last_name, l.email, l.phone,
                       o.order_number, a.title,
                       u.name, deleter.name
                     )) LIKE '%' || de_normalize($1) || '%')
             AND ($2::uuid IS NULL OR d.patient_id = $2)
             AND ($3::uuid IS NULL OR d.order_id = $3)
             AND ($4::uuid IS NULL OR d.appointment_id = $4)
             AND ($5::text IS NULL OR d.status = $5)
             AND ($6::text IS NULL OR d.visibility = $6)
             AND ($7::text IS NULL OR d.art = canonical_document_type($7))
             AND ($8::text IS NULL OR d.category = $8 OR d.medical_specialty = $8)
             AND ($9::date IS NULL OR d.created_at::date >= $9)
             AND ($10::date IS NULL OR d.created_at::date <= $10)
             AND ($11::text IS NULL OR COALESCE(d.klinik, '') ILIKE '%' || $11 || '%')
             AND ($12::text IS NULL OR COALESCE(d.ursprung, '') ILIKE '%' || $12 || '%')
             AND ($14::text IS NULL OR COALESCE(o.order_number, '') ILIKE '%' || $14 || '%')
             AND ($15::text IS NULL OR COALESCE(a.title, '') ILIKE '%' || $15 || '%')
             AND ($16::text IS NULL OR d.document_direction = $16)
             AND ($17::text IS NULL OR d.document_variant = $17)
             AND ($18::text IS NULL OR d.access_category = $18)
             AND ($19::text IS NULL OR d.financial_status = $19)
             AND ($20::uuid IS NULL OR d.lead_id = $20)
             AND ($21::boolean OR NOT EXISTS(
                   SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id
                 ))
             -- The earlier versions of the listed chains (fix-98).
             AND ($26::uuid[] IS NULL
                  OR (d.version_root_document_id = ANY($26)
                      AND EXISTS(SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id)))
             AND ($27::text IS NULL OR document_signature_state(d.id) = $27)
             AND ($29::text IS NULL OR d.content_sha256 = $29)
             -- Validity filter (services::document_validity, 30 days =
             -- EXPIRING_DAYS); $25 is the Berlin day.
             -- A signed Kostenvoranschlag is an accepted offer whose date no
             -- longer runs out (QA 2026-12-08 T1-12).
             AND ($24::text IS NULL
                  OR NOT (d.generated_template_id = 'order_cost_estimate' AND d.signed_at IS NOT NULL))
             AND ($24::text IS NULL
                  OR ($24 = 'expired' AND d.valid_until < $25::date)
                  OR ($24 = 'expiring' AND d.valid_until >= $25::date
                      AND d.valid_until <= $25::date + 30)
                  OR ($24 = 'attention' AND d.valid_until <= $25::date + 30))
           -- The id breaks ties, so batches read with OFFSET never skip or
           -- repeat a document.
           -- `$28 = 'document_date'`: by the date on the document (client
           -- 2026-12-12), undated documents by their upload day.
           ORDER BY CASE WHEN $28::text = 'document_date'
                         THEN COALESCE(d.document_date, (d.created_at AT TIME ZONE 'Europe/Berlin')::date)
                    END DESC NULLS LAST,
                    d.created_at DESC, d.id DESC
           LIMIT $22 OFFSET $23"#;

pub(super) async fn attach_previous_versions(
    state: &AppState,
    auth: &AuthUser,
    assignment_set: &DocumentPatientScope,
    view_acl: &DocumentAclCandidates,
    items: &mut [serde_json::Value],
) -> Result<(), axum::response::Response> {
    let chain_of = |item: &serde_json::Value| {
        item.get("version_root_document_id")
            .and_then(serde_json::Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
    };
    let roots: Vec<Uuid> = items
        .iter()
        .filter(|item| {
            item.get("is_latest_version")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true)
                && item
                    .get("version_count")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(1)
                    > 1
        })
        .filter_map(chain_of)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut previous: HashMap<Uuid, Vec<serde_json::Value>> = HashMap::new();
    if !roots.is_empty() {
        let rows = sqlx::query(DOCUMENT_LIST_SQL)
            .bind(None::<String>)
            .bind(None::<Uuid>)
            .bind(None::<Uuid>)
            .bind(None::<Uuid>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<NaiveDate>)
            .bind(None::<NaiveDate>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(auth.user_id)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<Uuid>)
            .bind(true)
            .bind(DOCUMENT_LIST_MAX_PAGE * 5)
            .bind(0_i64)
            .bind(None::<String>)
            .bind(crate::app_time::today())
            .bind(Some(roots))
            .bind(None::<String>)
            .bind(None::<String>)
            .bind(None::<String>)
            .fetch_all(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(%error, "list earlier document versions");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load documents",
                )
            })?;
        for row in rows.iter().filter(|row| {
            let document_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
            document_access_allowed(
                auth,
                row,
                can_view_document_row(auth, row, assignment_set),
                view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical),
            )
        }) {
            let version = document_json(row);
            if let Some(root) = chain_of(&version) {
                previous.entry(root).or_default().push(version);
            }
        }
    }
    for item in items.iter_mut() {
        let mut versions = if item
            .get("is_latest_version")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
        {
            chain_of(item)
                .and_then(|root| previous.remove(&root))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        versions.sort_by_key(|version| {
            std::cmp::Reverse(
                version
                    .get("version_number")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(1),
            )
        });
        if let Some(object) = item.as_object_mut() {
            object.insert(
                "previous_versions".to_string(),
                serde_json::Value::Array(versions),
            );
        }
    }
    Ok(())
}

pub(crate) async fn visible_patient_document_ids(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<Vec<Uuid>, axum::response::Response> {
    let (assignment_set, view_acl) = tokio::try_join!(
        load_assignment_set(state, auth),
        load_document_acl_candidates(state, auth, AccessCapability::View),
    )?;
    let rows = sqlx::query(DOCUMENT_LIST_SQL)
        .bind(None::<String>)
        .bind(patient_id)
        .bind(None::<Uuid>)
        .bind(None::<Uuid>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<NaiveDate>)
        .bind(None::<NaiveDate>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(auth.user_id)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<Uuid>)
        .bind(false)
        .bind(DOCUMENT_LIST_MAX_PAGE * 5)
        .bind(0_i64)
        .bind(None::<String>)
        .bind(crate::app_time::today())
        .bind(None::<Vec<Uuid>>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, "list visible patient documents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load documents",
            )
        })?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let document_id = row.try_get::<Uuid, _>("id").ok()?;
            let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(true);
            document_access_allowed(
                auth,
                row,
                can_view_document_row(auth, row, &assignment_set),
                view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical),
            )
            .then_some(document_id)
        })
        .collect())
}

pub(super) async fn list_documents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<DocumentListQuery>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsView) {
        return resp;
    }

    let (assignment_set, view_acl) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        load_document_acl_candidates(&state, &auth, AccessCapability::View),
    ) {
        Ok(values) => values,
        Err(resp) => return resp,
    };
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let list_sort = query
        .sort
        .as_deref()
        .filter(|value| *value == "document_date");
    let patient_id =
        match parse_required_uuid_query_filter(query.patient_id.as_deref(), "patient_id") {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let lead_id = match parse_required_uuid_query_filter(query.lead_id.as_deref(), "lead_id") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let (order_id, order_lookup) = parse_uuid_or_text_query_filter(query.order_id.as_deref());
    let (appointment_id, appointment_lookup) =
        parse_uuid_or_text_query_filter(query.appointment_id.as_deref());
    let date_from = match query
        .date_from
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => match NaiveDate::parse_from_str(value, "%Y-%m-%d") {
            Ok(value) => Some(value),
            Err(_) => return err(StatusCode::BAD_REQUEST, "Invalid date_from filter"),
        },
        None => None,
    };
    let date_to = match query
        .date_to
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => match NaiveDate::parse_from_str(value, "%Y-%m-%d") {
            Ok(value) => Some(value),
            Err(_) => return err(StatusCode::BAD_REQUEST, "Invalid date_to filter"),
        },
        None => None,
    };
    let klinik = query
        .klinik
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let ursprung = query
        .ursprung
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let document_direction = match normalize_document_direction(query.document_direction.as_deref())
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let document_variant = match normalize_document_variant(query.document_variant.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let access_category = match normalize_document_access_category(query.access_category.as_deref())
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let financial_status =
        match normalize_document_financial_status(query.financial_status.as_deref()) {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let Ok(validity_filter) =
        crate::services::document_validity::parse_filter(query.validity.as_deref())
    else {
        return err(StatusCode::BAD_REQUEST, "Invalid validity filter");
    };
    let validity_today = crate::app_time::today();
    let signature_state_filter = match query
        .signature_state
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(value @ ("not_sent" | "sent" | "signed")) => Some(value.to_string()),
        Some(_) => return err(StatusCode::BAD_REQUEST, "Invalid signature_state filter"),
    };

    let content_sha256_filter = query
        .content_sha256
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let paged = query.paged.unwrap_or(false);
    let requested_offset = query.offset.unwrap_or(0).max(0);
    if paged && requested_offset > DOCUMENT_LIST_MAX_OFFSET {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "document_list_offset_too_large",
                "message": "offset is larger than the document list allows",
                "max_offset": DOCUMENT_LIST_MAX_OFFSET,
            })),
        )
            .into_response();
    }
    let page_offset = if paged { requested_offset as usize } else { 0 };
    let page_limit = if paged {
        query
            .limit
            .unwrap_or(DOCUMENT_LIST_BATCH)
            .clamp(1, DOCUMENT_LIST_MAX_PAGE) as usize
    } else {
        DOCUMENT_LIST_BATCH as usize
    };
    let wanted = page_offset + page_limit + 1;
    let mut visible: Vec<serde_json::Value> = Vec::new();
    let mut batch_offset: i64 = 0;
    loop {
        let rows = match sqlx::query(DOCUMENT_LIST_SQL)
            .bind(search)
            .bind(patient_id)
            .bind(order_id)
            .bind(appointment_id)
            .bind(query.status.as_deref())
            .bind(query.visibility.as_deref())
            .bind(query.art.as_deref())
            .bind(query.category.as_deref())
            .bind(date_from)
            .bind(date_to)
            .bind(klinik)
            .bind(ursprung)
            .bind(auth.user_id)
            .bind(order_lookup.as_deref())
            .bind(appointment_lookup.as_deref())
            .bind(document_direction.as_deref())
            .bind(document_variant.as_deref())
            .bind(access_category.as_deref())
            .bind(financial_status.as_deref())
            .bind(lead_id)
            .bind(query.include_archived_versions.unwrap_or(false))
            .bind(DOCUMENT_LIST_BATCH)
            .bind(batch_offset)
            .bind(validity_filter)
            .bind(validity_today)
            .bind(None::<Vec<Uuid>>)
            .bind(signature_state_filter.as_deref())
            .bind(list_sort)
            .bind(content_sha256_filter.as_deref())
            .fetch_all(&state.db)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::error!(error = %e, "list documents");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load documents",
                );
            }
        };
        let fetched = rows.len() as i64;

        visible.extend(
            rows.iter()
                .filter(|row| {
                    let document_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
                    let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
                    document_access_allowed(
                        &auth,
                        row,
                        can_view_document_row(&auth, row, &assignment_set),
                        view_acl.decision(
                            auth.role,
                            document_id,
                            AccessCapability::View,
                            is_medical,
                        ),
                    )
                })
                .map(document_json),
        );

        if !paged || visible.len() >= wanted || fetched < DOCUMENT_LIST_BATCH {
            break;
        }
        batch_offset += DOCUMENT_LIST_BATCH;
    }

    let with_previous_versions = !query.include_archived_versions.unwrap_or(false);
    if !paged {
        if with_previous_versions
            && let Err(resp) =
                attach_previous_versions(&state, &auth, &assignment_set, &view_acl, &mut visible)
                    .await
        {
            return resp;
        }
        if let Err(resp) = attach_invoice_payer(&state, &auth, &mut visible).await {
            return resp;
        }
        if let Err(resp) = attach_directory_names(&state, &mut visible).await {
            return resp;
        }
        return Json(visible).into_response();
    }
    let has_more = visible.len() > page_offset + page_limit
        && page_offset + page_limit <= DOCUMENT_LIST_MAX_OFFSET as usize;
    let mut items: Vec<_> = visible
        .into_iter()
        .skip(page_offset)
        .take(page_limit)
        .collect();
    if with_previous_versions
        && let Err(resp) =
            attach_previous_versions(&state, &auth, &assignment_set, &view_acl, &mut items).await
    {
        return resp;
    }
    if let Err(resp) = attach_invoice_payer(&state, &auth, &mut items).await {
        return resp;
    }
    if let Err(resp) = attach_directory_names(&state, &mut items).await {
        return resp;
    }
    Json(json!({
        "items": items,
        "offset": page_offset,
        "has_more": has_more,
    }))
    .into_response()
}

pub(super) async fn list_document_intake_queue(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) =
        auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::TeamleadInterpreter])
    {
        return resp;
    }

    let intake_rows_fut = async {
        sqlx::query(
            r#"SELECT d.id, d.document_number, d.patient_id, d.lead_id, d.order_id, d.appointment_id,
                  d.auto_name, d.original_filename, d.art, d.category, d.status, d.visibility,
                  d.is_medical, d.mime_type, d.file_size, d.storage_key, d.klinik, d.ursprung,
                  d.document_direction, d.document_variant, d.document_language, d.access_category,
                  (SELECT COALESCE(
                       (SELECT latest.id FROM documents latest
                         WHERE COALESCE(latest.version_root_document_id, latest.id)
                               = COALESCE(src.version_root_document_id, src.id)
                         ORDER BY latest.version_number DESC LIMIT 1),
                       dt.document_id)
                    FROM document_translations dt
                    JOIN documents src ON src.id = dt.document_id
                    WHERE dt.translated_document_id = d.id
                    ORDER BY dt.created_at DESC LIMIT 1) AS translation_source_document_id,
                  d.medical_specialty, d.document_date, d.source_person, d.source_institution, d.source_provider_id,
                  source_provider.name AS source_provider_name, d.addressee_person,
                  d.addressee_institution, d.financial_status, d.payment_due_date, d.payment_date,
                  d.payment_method, d.valid_until, d.generated_template_id, d.generated_bindings,
                  d.generated_manual_text,
                  d.signed_at, d.signed_by, d.compliance_kind,
                  d.notes, d.version_root_document_id, d.replaces_document_id,
                  d.version_number, d.uploaded_by, d.created_at, d.updated_at,
                  d.file_deleted_at, d.file_deleted_by, d.file_delete_reason,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  -- A lead-cabinet upload names its lead, as in the document
                  -- list (QA 2026-10-12 B2-12).
                  NULLIF(trim(concat_ws(' ', l.first_name, l.last_name)), '') AS lead_name,
                  o.order_number,
                  a.title AS appointment_title,
                  a.appointment_type AS linked_appointment_type,
                  a.interpreter_id AS appointment_interpreter_id,
                  a.owner_user_id AS appointment_owner_id,
                  u.name AS uploaded_by_name,
                  u.role AS uploaded_by_role,
                  deleter.name AS file_deleted_by_name,
                  COALESCE((SELECT count(*)::bigint FROM document_shares ds WHERE ds.document_id = d.id AND ds.revoked_at IS NULL), 0) AS share_count,
                  (d.signed_at IS NOT NULL
                   OR EXISTS(SELECT 1 FROM document_shares protected_share WHERE protected_share.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_review_events review_event WHERE review_event.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_requests signature_request
                             WHERE signature_request.source_document_id = d.id OR signature_request.result_document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_attachments signature_attachment
                             WHERE signature_attachment.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_members signature_member
                             WHERE signature_member.document_id = d.id
                                OR signature_member.result_document_id = d.id)) AS deletion_protected,
                  COALESCE((SELECT count(*)::bigint FROM documents dv WHERE dv.version_root_document_id = d.version_root_document_id), 1) AS version_count,
                  (SELECT dv.id FROM documents dv WHERE dv.replaces_document_id = d.id ORDER BY dv.created_at DESC LIMIT 1) AS superseded_by_document_id,
                  NOT EXISTS(
                    SELECT 1 FROM documents dv WHERE dv.replaces_document_id = d.id
                  ) AS is_latest_version,
                  document_terms_current(d.id) AS terms_current,
                  document_manual_version_locked(d.id) AS manual_version_locked,
                  EXISTS(
                    SELECT 1 FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $1
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $1
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $1
                      AND own_request.status IN ('pending', 'in_progress', 'completed')
                  ) AS own_translation_document,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests team_request
                    WHERE team_request.document_id = d.id
                       OR team_request.translated_document_id = d.id
                  ) AS translation_request_document,
                  EXISTS(
                    SELECT 1
                    FROM document_signature_members consent_member
                    JOIN documents member_document ON member_document.id = consent_member.document_id
                    WHERE consent_member.result_document_id = d.id
                      AND (member_document.category = 'consent'
                           OR member_document.art IN ('confidentiality_release', 'privacy_consents',
                               'privacy_information', 'consent_data_release', 'consent', 'consent_form',
                               'gdpr_consent', 'einverstaendniserklaerung')
                           OR member_document.generated_template_id IN ('confidentiality_release',
                               'privacy_consents', 'privacy_information', 'consent_data_release_child',
                               'consent_data_release_single')
                           OR member_document.compliance_kind IN ('dsgvo', 'confidentiality_release'))
                  ) AS bundles_consent_document,
                  document_translates_consent(d.id) AS translates_consent_document,
                  document_derives_from_medical_visit_paper(d.id) AS derives_from_medical_visit_paper,
                  document_translates_closed_paper(d.id) AS translates_closed_paper,
                  EXISTS(
                    SELECT 1
                    FROM patient_assignments pa
                    JOIN users portal_user ON portal_user.id = pa.user_id
                    WHERE pa.patient_id = d.patient_id
                      AND pa.revoked_at IS NULL
                      AND portal_user.is_active = true
                      AND portal_user.role = 'patient'
                  ) AS has_active_patient_portal_user,
                  EXISTS(
                    SELECT 1
                    FROM document_shares portal_release
                    WHERE portal_release.document_id = d.id
                      AND portal_release.channel = 'patient_portal'
                      AND portal_release.revoked_at IS NULL
                  ) AS has_active_portal_release
           FROM documents d
           LEFT JOIN patients p ON p.id = d.patient_id
           LEFT JOIN leads l ON l.id = d.lead_id
           LEFT JOIN orders o ON o.id = d.order_id
           LEFT JOIN appointments a ON a.id = d.appointment_id
           LEFT JOIN users u ON u.id = d.uploaded_by
           LEFT JOIN users deleter ON deleter.id = d.file_deleted_by
           LEFT JOIN providers source_provider ON source_provider.id = d.source_provider_id
           WHERE d.status <> 'archived'
             AND (
                -- no category or no specific document type
                -- (document_needs_categorization); the origin does not count,
                -- so a classified portal upload leaves the queue
                btrim(COALESCE(d.category, '')) = ''
                OR lower(btrim(d.category)) = 'portal_upload'
                OR lower(btrim(COALESCE(d.art, ''))) = ANY($2)
                -- a classified scan stays "for review" until it is linked and
                -- released (is_document_intake_queue_candidate)
                OR (d.ursprung = 'manual_intake' AND d.status = 'draft')
                OR (d.ursprung = 'interpreter_upload' AND d.status = 'draft')
             )
           ORDER BY d.created_at DESC
           LIMIT 200"#,
        )
        .bind(auth.user_id)
        .bind(UNSPECIFIC_DOCUMENT_ARTS)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "list document intake queue");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load document intake queue",
            )
        })
    };

    let (assignment_set, view_acl, rows) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        load_document_acl_candidates(&state, &auth, AccessCapability::View),
        intake_rows_fut,
    ) {
        Ok(values) => values,
        Err(resp) => return resp,
    };

    let items: Vec<_> = rows
        .iter()
        .filter(|row| can_review_document_intake_row(&auth, row, &assignment_set))
        .filter(|row| {
            let document_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
            document_access_allowed(
                &auth,
                row,
                true,
                view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical),
            )
        })
        .filter(|row| is_document_intake_queue_candidate(row))
        .map(document_json)
        .collect();

    Json(items).into_response()
}

pub(super) async fn get_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsView) {
        return resp;
    }

    let (assignment_set, row) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        fetch_document_row(&state, id, auth.user_id),
    ) {
        Ok((assignment_set, Some(row))) => (assignment_set, row),
        Ok((_, None)) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
    let (receipt_access, view_access) = match tokio::try_join!(
        concierge_expense_receipt_access(&state, &auth, id, &assignment_set),
        resolve_document_explicit_access(&state, &auth, id, AccessCapability::View, is_medical),
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    let baseline_view =
        receipt_access.unwrap_or_else(|| can_view_document_row(&auth, &row, &assignment_set));
    if !document_access_allowed(&auth, &row, baseline_view, view_access) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let mut document = document_json(&row);
    if let Err(resp) =
        attach_invoice_payer(&state, &auth, std::slice::from_mut(&mut document)).await
    {
        return resp;
    }
    if let Err(resp) = attach_directory_names(&state, std::slice::from_mut(&mut document)).await {
        return resp;
    }
    match document_date_reading(&state, id).await {
        Ok(reading) => document["date_reading"] = json!(reading),
        Err(resp) => return resp,
    }
    Json(document).into_response()
}

pub(super) async fn list_document_versions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsView) {
        return resp;
    }

    let (assignment_set, row, view_acl) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        fetch_document_row(&state, id, auth.user_id),
        load_document_acl_candidates(&state, &auth, AccessCapability::View),
    ) {
        Ok((assignment_set, Some(row), view_acl)) => (assignment_set, row, view_acl),
        Ok((_, None, _)) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let doc_id = match row.try_get::<Uuid, _>("id") {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "decode document id for ACL");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate document access",
            );
        }
    };
    let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
    let allowed = document_access_allowed(
        &auth,
        &row,
        baseline_view,
        view_acl.decision(auth.role, doc_id, AccessCapability::View, is_medical),
    );
    if !allowed {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let version_root_document_id = row
        .try_get::<Uuid, _>("version_root_document_id")
        .unwrap_or(id);

    let rows = match sqlx::query(
        r#"SELECT d.id, d.document_number, d.patient_id, d.lead_id, d.order_id, d.appointment_id,
                  d.auto_name, d.original_filename, d.art, d.category, d.status, d.visibility,
                  d.is_medical, d.mime_type, d.file_size, d.storage_key, d.klinik, d.ursprung,
                  d.document_direction, d.document_variant, d.document_language, d.access_category,
                  (SELECT COALESCE(
                       (SELECT latest.id FROM documents latest
                         WHERE COALESCE(latest.version_root_document_id, latest.id)
                               = COALESCE(src.version_root_document_id, src.id)
                         ORDER BY latest.version_number DESC LIMIT 1),
                       dt.document_id)
                    FROM document_translations dt
                    JOIN documents src ON src.id = dt.document_id
                    WHERE dt.translated_document_id = d.id
                    ORDER BY dt.created_at DESC LIMIT 1) AS translation_source_document_id,
                  d.medical_specialty, d.document_date, d.source_person, d.source_institution, d.source_provider_id,
                  source_provider.name AS source_provider_name, d.addressee_person,
                  d.addressee_institution, d.financial_status, d.payment_due_date, d.payment_date,
                  d.payment_method, d.valid_until, d.generated_template_id, d.generated_bindings,
                  d.generated_manual_text,
                  d.signed_at, d.signed_by, d.compliance_kind,
                  d.notes, d.version_root_document_id, d.replaces_document_id,
                  d.version_number, d.uploaded_by, d.created_at, d.updated_at,
                  d.file_deleted_at, d.file_deleted_by, d.file_delete_reason,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  o.order_number,
                  a.title AS appointment_title,
                  a.appointment_type AS linked_appointment_type,
                  a.interpreter_id AS appointment_interpreter_id,
                  a.owner_user_id AS appointment_owner_id,
                  u.name AS uploaded_by_name,
                  deleter.name AS file_deleted_by_name,
                  COALESCE((SELECT count(*)::bigint FROM document_shares ds WHERE ds.document_id = d.id AND ds.revoked_at IS NULL), 0) AS share_count,
                  (d.signed_at IS NOT NULL
                   OR EXISTS(SELECT 1 FROM document_shares protected_share WHERE protected_share.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_review_events review_event WHERE review_event.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_requests signature_request
                             WHERE signature_request.source_document_id = d.id OR signature_request.result_document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_attachments signature_attachment
                             WHERE signature_attachment.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_members signature_member
                             WHERE signature_member.document_id = d.id
                                OR signature_member.result_document_id = d.id)) AS deletion_protected,
                  COALESCE((SELECT count(*)::bigint FROM documents dv WHERE dv.version_root_document_id = d.version_root_document_id), 1) AS version_count,
                  (SELECT dv.id FROM documents dv WHERE dv.replaces_document_id = d.id ORDER BY dv.created_at DESC LIMIT 1) AS superseded_by_document_id,
                  NOT EXISTS(
                    SELECT 1 FROM documents dv WHERE dv.replaces_document_id = d.id
                  ) AS is_latest_version,
                  document_terms_current(d.id) AS terms_current,
                  document_manual_version_locked(d.id) AS manual_version_locked,
                  EXISTS(
                    SELECT 1 FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $2
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $2
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $2
                      AND own_request.status IN ('pending', 'in_progress', 'completed')
                  ) AS own_translation_document,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests team_request
                    WHERE team_request.document_id = d.id
                       OR team_request.translated_document_id = d.id
                  ) AS translation_request_document,
                  EXISTS(
                    SELECT 1
                    FROM document_signature_members consent_member
                    JOIN documents member_document ON member_document.id = consent_member.document_id
                    WHERE consent_member.result_document_id = d.id
                      AND (member_document.category = 'consent'
                           OR member_document.art IN ('confidentiality_release', 'privacy_consents',
                               'privacy_information', 'consent_data_release', 'consent', 'consent_form',
                               'gdpr_consent', 'einverstaendniserklaerung')
                           OR member_document.generated_template_id IN ('confidentiality_release',
                               'privacy_consents', 'privacy_information', 'consent_data_release_child',
                               'consent_data_release_single')
                           OR member_document.compliance_kind IN ('dsgvo', 'confidentiality_release'))
                  ) AS bundles_consent_document,
                  document_translates_consent(d.id) AS translates_consent_document,
                  document_derives_from_medical_visit_paper(d.id) AS derives_from_medical_visit_paper,
                  document_translates_closed_paper(d.id) AS translates_closed_paper,
                  EXISTS(
                    SELECT 1
                    FROM patient_assignments pa
                    JOIN users portal_user ON portal_user.id = pa.user_id
                    WHERE pa.patient_id = d.patient_id
                      AND pa.revoked_at IS NULL
                      AND portal_user.is_active = true
                      AND portal_user.role = 'patient'
                  ) AS has_active_patient_portal_user,
                  EXISTS(
                    SELECT 1
                    FROM document_shares portal_release
                    WHERE portal_release.document_id = d.id
                      AND portal_release.channel = 'patient_portal'
                      AND portal_release.revoked_at IS NULL
                  ) AS has_active_portal_release
           FROM documents d
           LEFT JOIN patients p ON p.id = d.patient_id
           LEFT JOIN orders o ON o.id = d.order_id
           LEFT JOIN appointments a ON a.id = d.appointment_id
           LEFT JOIN users u ON u.id = d.uploaded_by
           LEFT JOIN users deleter ON deleter.id = d.file_deleted_by
           LEFT JOIN providers source_provider ON source_provider.id = d.source_provider_id
           WHERE d.version_root_document_id = $1
           ORDER BY d.version_number DESC, d.created_at DESC"#,
    )
    .bind(version_root_document_id)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "list document versions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load document versions",
            );
        }
    };

    let mut items = Vec::with_capacity(rows.len());
    for version_row in &rows {
        let baseline_view = can_view_document_row(&auth, version_row, &assignment_set);
        let version_id = match version_row.try_get::<Uuid, _>("id") {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, "decode document id for ACL");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate document access",
                );
            }
        };
        let version_is_medical = version_row
            .try_get::<bool, _>("is_medical")
            .unwrap_or(false);
        let allowed = document_access_allowed(
            &auth,
            version_row,
            baseline_view,
            view_acl.decision(
                auth.role,
                version_id,
                AccessCapability::View,
                version_is_medical,
            ),
        );
        if allowed {
            items.push(document_json(version_row));
        }
    }

    Json(items).into_response()
}

pub(super) async fn list_document_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsView) {
        return resp;
    }

    match sqlx::query(
        r#"SELECT id, name, role
           FROM users
           WHERE is_active = true
             AND role IN ('ceo', 'patient_manager', 'teamlead_interpreter', 'interpreter', 'concierge', 'billing', 'it_admin')
           ORDER BY role, name"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let items: Vec<_> = rows
                .into_iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "name": row.try_get::<String, _>("name").unwrap_or_default(),
                        "role": row.try_get::<String, _>("role").unwrap_or_default(),
                    })
                })
                .collect();
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list document staff");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load document staff")
        }
    }
}

pub(super) async fn get_document_upload_access(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    let upload_roles = [
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ];
    if !upload_roles.contains(&auth.role) {
        return Json(json!({ "can_upload": false })).into_response();
    }
    let upload_access = match resolve_document_explicit_access(
        &state,
        &auth,
        Uuid::nil(),
        AccessCapability::Upload,
        false,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let can_upload = match upload_access {
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => false,
        ResourceAccessDecision::Allow(_) if auth.role == Role::Concierge => {
            match has_explicit_all_document_upload_allow(&state, &auth).await {
                Ok(allowed) => allowed,
                Err(response) => return response,
            }
        }
        _ => auth.role != Role::Concierge,
    };
    Json(json!({ "can_upload": can_upload })).into_response()
}

pub(super) async fn list_document_categories(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsView) {
        return resp;
    }

    let (categories_res, arts_res) = tokio::join!(
        sqlx::query(
            r#"SELECT c.id,
                  c.name_de,
                  c.name_en,
                  c.is_medical,
                  c.description,
                  c.portal_group,
                  c.sort_order,
                  c.patient_visible,
                  c.parent_id,
                  c.level,
                  c.short_code,
                  c.access_category,
                  c.aliases,
                  c.selectable,
                  c.name_ru,
                  c.replaced_by,
                  parent.name_de AS parent_name_de,
                  parent.name_en AS parent_name_en,
                  parent.name_ru AS parent_name_ru
           FROM ref_document_categories c
           LEFT JOIN ref_document_categories parent ON parent.id = c.parent_id
           ORDER BY c.sort_order, c.name_en"#,
        )
        .fetch_all(&state.db),
        sqlx::query(
            r#"SELECT DISTINCT art
           FROM documents
           WHERE art IS NOT NULL AND art <> ''
             -- A specialty is a field of its own, not a type.
             AND NOT EXISTS (
                 SELECT 1 FROM ref_document_categories specialty
                 WHERE specialty.id = documents.art
                   AND specialty.parent_id = 'medical'
                   AND specialty.level = 'subcategory'
             )
           ORDER BY art"#,
        )
        .fetch_all(&state.db),
    );

    let categories = match categories_res {
        Ok(rows) => rows
            .into_iter()
            .map(|row| {
                json!({
                    "key": row.try_get::<String, _>("id").unwrap_or_default(),
                    "label": row.try_get::<String, _>("name_en").unwrap_or_default(),
                    "label_ru": row.try_get::<Option<String>, _>("name_ru").unwrap_or_default(),
                    "replaced_by": row.try_get::<Option<String>, _>("replaced_by").unwrap_or_default(),
                    "label_de": row.try_get::<String, _>("name_de").unwrap_or_default(),
                    "label_en": row.try_get::<String, _>("name_en").unwrap_or_default(),
                    "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
                    "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                    "portal_group": row.try_get::<String, _>("portal_group").unwrap_or_else(|_| "other".to_string()),
                    "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or(100),
                    "patient_visible": row.try_get::<bool, _>("patient_visible").unwrap_or(true),
                    "parent_key": row.try_get::<Option<String>, _>("parent_id").unwrap_or_default(),
                    "level": row.try_get::<String, _>("level").unwrap_or_else(|_| "type".to_string()),
                    "short_code": row.try_get::<Option<String>, _>("short_code").unwrap_or_default(),
                    "access_category": row.try_get::<Option<String>, _>("access_category").unwrap_or_default(),
                    "aliases": row.try_get::<Vec<String>, _>("aliases").unwrap_or_default(),
                    "selectable": row.try_get::<bool, _>("selectable").unwrap_or(true),
                    "breadcrumb_label": match row.try_get::<Option<String>, _>("parent_name_en").unwrap_or_default() {
                        Some(parent) if !parent.is_empty() => format!("{} / {}", parent, row.try_get::<String, _>("name_en").unwrap_or_default()),
                        _ => row.try_get::<String, _>("name_en").unwrap_or_default(),
                    },
                    "breadcrumb_label_de": match row.try_get::<Option<String>, _>("parent_name_de").unwrap_or_default() {
                        Some(parent) if !parent.is_empty() => format!("{} / {}", parent, row.try_get::<String, _>("name_de").unwrap_or_default()),
                        _ => row.try_get::<String, _>("name_de").unwrap_or_default(),
                    },
                    "parent_label_de": row.try_get::<Option<String>, _>("parent_name_de").unwrap_or_default(),
                    "parent_label_ru": row.try_get::<Option<String>, _>("parent_name_ru").unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>(),
        Err(_) => Vec::new(),
    };

    let arts = match arts_res {
        Ok(rows) => rows
            .into_iter()
            .map(|row| row.try_get::<String, _>("art").unwrap_or_default())
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>(),
        Err(_) => Vec::new(),
    };

    Json(json!({ "categories": categories, "arts": arts })).into_response()
}
