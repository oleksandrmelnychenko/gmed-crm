use super::*;

#[derive(Deserialize)]
pub(super) struct MarkDocumentSignedRequest {
    pub(super) compliance_kind: String,
    pub(super) signed_at: Option<String>,
}

pub(crate) const OTHER_PERSON_DOCUMENT_ARTS: [&str; 4] = [
    "representative_identity",
    "representative_authority",
    "payer_identity",
    "payer_funds_proof",
];

pub(crate) fn is_other_person_document(art: &str) -> bool {
    let art = art.trim().to_lowercase();
    OTHER_PERSON_DOCUMENT_ARTS.contains(&art.as_str())
}

pub(super) fn document_satisfies_compliance_kind(
    compliance_kind: &str,
    generated_template_id: Option<&str>,
    art: &str,
) -> bool {
    let document_kind = generated_template_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| art.trim());
    let matches_document_kind = |allowed: &[&str]| allowed.contains(&document_kind);

    match compliance_kind {
        "dsgvo" => matches_document_kind(&[
            "consent",
            "privacy_consents",
            "consent_data_release",
            "consent_data_release_child",
            "consent_data_release_single",
        ]),
        "confidentiality_release" => matches_document_kind(&["confidentiality_release"]),
        "identity" => {
            matches_document_kind(&["identity", "passport", "passport_scan", "reisepass"])
        }
        "framework_contract" => matches_document_kind(&["framework_contract"]),
        "enhanced_due_diligence" => matches_document_kind(&["enhanced_due_diligence"]),
        "cost_coverage_declaration" => matches_document_kind(&["cost_coverage_declaration"]),
        "other" => true,
        _ => false,
    }
}

pub(crate) fn is_dsgvo_consent_or_identity_document(
    compliance_kind: Option<&str>,
    generated_template_id: Option<&str>,
    art: &str,
) -> bool {
    if let Some(kind) = compliance_kind
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
    {
        return matches!(kind, "dsgvo" | "identity");
    }
    let template = generated_template_id.map(|template| template.trim().to_lowercase());
    let art = art.trim().to_lowercase();
    ["dsgvo", "identity"]
        .into_iter()
        .any(|kind| document_satisfies_compliance_kind(kind, template.as_deref(), &art))
}

pub(super) fn consent_type_for_compliance_kind(compliance_kind: &str) -> Option<&'static str> {
    match compliance_kind {
        "dsgvo" => Some("dsgvo_data_transfer"),
        "confidentiality_release" => Some("schweigepflicht_release"),
        "framework_contract" => Some("treatment_contract"),
        _ => None,
    }
}

pub(crate) async fn document_in_active_signature_request<'e, E>(
    executor: E,
    document_id: Uuid,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar(
        r#"SELECT EXISTS(
               SELECT 1 FROM document_signature_requests request
               WHERE request.status IN ('submitting', 'submission_unknown', 'pending')
                 AND (request.source_document_id = $1
                      OR EXISTS(SELECT 1 FROM document_signature_members member
                                WHERE member.request_id = request.id
                                  AND member.document_id = $1))
           )"#,
    )
    .bind(document_id)
    .fetch_one(executor)
    .await
}

pub(super) fn document_locked_by_active_order() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "document_locked_by_active_order",
            "message": "The order is open: a new version of this document is made only when the order changes",
            "message_ru": "Заказ открыт: новая версия этого документа создаётся только при изменении заказа",
            "message_de": "Der Auftrag ist offen: Eine neue Version dieses Dokuments entsteht nur durch eine Änderung des Auftrags",
        })),
    )
        .into_response()
}

pub(super) fn signature_pending_response() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "signature_pending",
            "message": "The document is out for electronic signature. Withdraw the signature request first.",
        })),
    )
        .into_response()
}

pub(super) async fn ensure_no_active_signature_request(
    state: &AppState,
    document_id: Uuid,
) -> Result<(), axum::response::Response> {
    match document_in_active_signature_request(&state.db, document_id).await {
        Ok(false) => Ok(()),
        Ok(true) => Err(signature_pending_response()),
        Err(error) => {
            tracing::error!(error = %error, document_id = %document_id, "check active signature request");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to check the signature status",
            ))
        }
    }
}

pub(super) fn is_signature_compliance_kind(kind: &str) -> bool {
    matches!(
        kind,
        "dsgvo"
            | "confidentiality_release"
            | "identity"
            | "framework_contract"
            | "enhanced_due_diligence"
            | "cost_coverage_declaration"
            | "other"
    )
}

pub(crate) const CHILD_CONSENT_FORM_TYPES: [&str; 3] = [
    "consent_data_release_child",
    "consent_data_release_single",
    "consent_data_release",
];

pub(crate) fn is_child_consent_form(generated_template_id: Option<&str>, art: &str) -> bool {
    let document_type = generated_template_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| art.trim());
    CHILD_CONSENT_FORM_TYPES.contains(&document_type)
}

pub(crate) fn legal_status_kinds_of_signed_document(
    compliance_kind: &str,
    generated_template_id: Option<&str>,
    art: &str,
) -> Vec<&'static str> {
    match compliance_kind {
        "dsgvo" if is_child_consent_form(generated_template_id, art) => {
            vec!["dsgvo", "confidentiality_release"]
        }
        "dsgvo" => vec!["dsgvo"],
        "confidentiality_release" => vec!["confidentiality_release"],
        _ => Vec::new(),
    }
}

pub(super) struct SignedDocumentLegalEffect {
    pub(super) key: &'static str,
    pub(super) value: Value,
    pub(super) consent_type: Option<&'static str>,
    pub(super) revoked_key: Option<&'static str>,
}

pub(super) fn legal_status_effects_of_signed_document(
    kind: &str,
    generated_template_id: Option<&str>,
    art: &str,
) -> Vec<SignedDocumentLegalEffect> {
    let mut effects = legal_status_kinds_of_signed_document(kind, generated_template_id, art)
        .into_iter()
        .filter_map(|covered| {
            crate::routes::patients::DOCUMENT_BOUND_LEGAL_ITEMS
                .iter()
                .find(|item| item.compliance_kind == covered)
        })
        .map(|item| SignedDocumentLegalEffect {
            key: item.key,
            value: Value::Bool(true),
            consent_type: Some(item.consent_type),
            revoked_key: Some(item.revoked_key),
        })
        .collect::<Vec<_>>();
    match kind {
        "identity" => effects.push(SignedDocumentLegalEffect {
            key: "identity_verified",
            value: Value::Bool(true),
            consent_type: None,
            revoked_key: None,
        }),
        "framework_contract" => effects.push(SignedDocumentLegalEffect {
            key: "contract_status",
            value: Value::String("signed".to_string()),
            consent_type: consent_type_for_compliance_kind(kind),
            revoked_key: None,
        }),
        _ => {}
    }
    effects
}

#[cfg(test)]
mod payer_fingerprint_tests {
    use super::DocPartyBlock;
    use sha2::Digest;

    fn payer() -> DocPartyBlock {
        DocPartyBlock {
            name: "Anna Zahler".into(),
            birth_date: chrono::NaiveDate::from_ymd_opt(1980, 1, 15),
            street: Some("Ringstr. 9".into()),
            zip: Some("1010".into()),
            city: Some("Wien".into()),
            country: Some("AT".into()),
            email: Some("anna.zahler@example.com".into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_payer_without_an_address_supplement_keeps_the_earlier_fingerprint() {
        let earlier = r#"{"birth_date":"1980-01-15","city":"Wien","country":"AT","email":"anna.zahler@example.com","name":"Anna Zahler","phone":null,"street":"Ringstr. 9","zip":"1010"}"#;
        let expected = hex::encode(sha2::Sha256::digest(earlier.as_bytes()));
        assert_eq!(payer().payer_fingerprint(), expected);
        let blank = DocPartyBlock {
            address_supplement: Some("  ".into()),
            ..payer()
        };
        assert_eq!(blank.payer_fingerprint(), expected);
    }

    #[test]
    fn a_recorded_address_supplement_changes_the_fingerprint() {
        let with = DocPartyBlock {
            address_supplement: Some("c/o Kanzlei Beispiel".into()),
            ..payer()
        };
        assert_ne!(with.payer_fingerprint(), payer().payer_fingerprint());
    }
}

#[cfg(test)]
mod signed_document_legal_effect_tests {
    use super::{
        is_child_consent_form, legal_status_effects_of_signed_document,
        legal_status_kinds_of_signed_document,
    };

    #[test]
    fn a_signed_child_consent_form_covers_both_items() {
        for template in ["consent_data_release_child", "consent_data_release_single"] {
            assert!(is_child_consent_form(
                Some(template),
                "consent_data_release"
            ));
            assert_eq!(
                legal_status_kinds_of_signed_document(
                    "dsgvo",
                    Some(template),
                    "consent_data_release"
                ),
                vec!["dsgvo", "confidentiality_release"]
            );
            let effects = legal_status_effects_of_signed_document(
                "dsgvo",
                Some(template),
                "consent_data_release",
            );
            let keys = effects.iter().map(|effect| effect.key).collect::<Vec<_>>();
            assert_eq!(keys, ["dsgvo_signed", "confidentiality_release_signed"]);
            let consents = effects
                .iter()
                .filter_map(|effect| effect.consent_type)
                .collect::<Vec<_>>();
            assert_eq!(consents, ["dsgvo_data_transfer", "schweigepflicht_release"]);
        }
        assert!(is_child_consent_form(None, "consent_data_release"));
        assert!(is_child_consent_form(Some("  "), "consent_data_release"));
        assert!(!is_child_consent_form(
            Some("privacy_consents"),
            "privacy_consents"
        ));
        assert_eq!(
            legal_status_kinds_of_signed_document(
                "dsgvo",
                Some("privacy_consents"),
                "privacy_consents"
            ),
            vec!["dsgvo"]
        );
        assert_eq!(
            legal_status_kinds_of_signed_document(
                "confidentiality_release",
                Some("confidentiality_release"),
                "confidentiality_release"
            ),
            vec!["confidentiality_release"]
        );
        assert!(legal_status_kinds_of_signed_document("identity", None, "passport").is_empty());
        let identity = legal_status_effects_of_signed_document("identity", None, "passport");
        assert_eq!(identity.len(), 1);
        assert_eq!(identity[0].key, "identity_verified");
        assert!(identity[0].revoked_key.is_none());
        let contract = legal_status_effects_of_signed_document(
            "framework_contract",
            Some("framework_contract"),
            "framework_contract",
        );
        assert_eq!(contract.len(), 1);
        assert_eq!(contract[0].consent_type, Some("treatment_contract"));
        assert!(legal_status_effects_of_signed_document("other", None, "other").is_empty());
    }
}

pub(crate) fn compliance_kind_for_signed_document(
    generated_template_id: Option<&str>,
    art: &str,
) -> Option<&'static str> {
    [
        "framework_contract",
        "dsgvo",
        "confidentiality_release",
        "enhanced_due_diligence",
        "cost_coverage_declaration",
    ]
    .into_iter()
    .find(|kind| document_satisfies_compliance_kind(kind, generated_template_id, art))
}

pub(crate) struct DocumentSignatureRecord<'a> {
    pub(crate) document_id: Uuid,
    pub(crate) patient_id: Option<Uuid>,
    pub(crate) lead_id: Option<Uuid>,
    pub(crate) compliance_kind: &'a str,
    pub(crate) signed_at: chrono::DateTime<chrono::Utc>,
    pub(crate) signed_by: Option<Uuid>,
    pub(crate) actor_id: Uuid,
    pub(crate) consent_context: Value,
    pub(crate) converted_lead_is_error: bool,
}

pub(crate) enum DocumentSignatureRecordError {
    ConvertedLead,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for DocumentSignatureRecordError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

pub(crate) async fn record_document_signature_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    record: &DocumentSignatureRecord<'_>,
) -> Result<bool, DocumentSignatureRecordError> {
    let kind = record.compliance_kind;
    let signed_document = sqlx::query(
        r#"UPDATE documents
           SET signed_at = $2,
               signed_by = $3,
               compliance_kind = $4,
               status = CASE WHEN status = 'draft' THEN 'active' ELSE status END,
               updated_at = now()
           WHERE id = $1
           RETURNING generated_template_id, COALESCE(art, '') AS art"#,
    )
    .bind(record.document_id)
    .bind(record.signed_at)
    .bind(record.signed_by)
    .bind(kind)
    .fetch_optional(&mut **tx)
    .await?;
    let template = signed_document
        .as_ref()
        .and_then(|row| {
            row.try_get::<Option<String>, _>("generated_template_id")
                .ok()
        })
        .flatten();
    let art = signed_document
        .as_ref()
        .and_then(|row| row.try_get::<String, _>("art").ok())
        .unwrap_or_default();

    let mut compliance_updated = false;
    let mut granted_consents = Vec::new();
    if let Some(pid) = record.patient_id {
        let effects = legal_status_effects_of_signed_document(kind, template.as_deref(), &art);
        let stored: Value = if effects.iter().any(|effect| effect.revoked_key.is_some()) {
            sqlx::query_scalar::<_, Option<Value>>(
                "SELECT legal_status FROM patients WHERE id = $1 FOR UPDATE",
            )
            .bind(pid)
            .fetch_optional(&mut **tx)
            .await?
            .flatten()
            .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        let mut patch = serde_json::Map::new();
        let mut cleared = Vec::new();
        for effect in effects {
            let revoked_at = effect
                .revoked_key
                .and_then(|key| stored.get(key))
                .and_then(Value::as_str)
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                .map(|value| value.with_timezone(&chrono::Utc));
            if revoked_at.is_some_and(|revoked_at| record.signed_at <= revoked_at) {
                continue;
            }
            patch.insert(effect.key.to_string(), effect.value);
            if let Some(revoked_key) = effect.revoked_key {
                cleared.push(revoked_key.to_string());
            }
            if let Some(consent_type) = effect.consent_type {
                granted_consents.push(consent_type);
            }
        }
        if !patch.is_empty() {
            sqlx::query(
                r#"UPDATE patients
                   SET legal_status = (COALESCE(legal_status, '{}'::jsonb) || $2) - $3::text[],
                       updated_at = now()
                   WHERE id = $1"#,
            )
            .bind(pid)
            .bind(Value::Object(patch))
            .bind(&cleared)
            .execute(&mut **tx)
            .await?;
            compliance_updated = true;
        }
        for consent_type in granted_consents {
            record_signed_consent_tx(tx, pid, consent_type, record).await?;
        }
    }
    if let Some(lead_id) = record.lead_id
        && kind == "dsgvo"
    {
        let result = sqlx::query(
            r#"UPDATE leads
               SET compliance_status = 'signed', updated_at = now()
               WHERE id = $1 AND converted_patient_id IS NULL"#,
        )
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
        if result.rows_affected() == 1 {
            compliance_updated = true;
        } else if record.converted_lead_is_error {
            return Err(DocumentSignatureRecordError::ConvertedLead);
        }
    }
    Ok(compliance_updated)
}

pub(super) async fn record_signed_consent_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    pid: Uuid,
    consent_type: &str,
    record: &DocumentSignatureRecord<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"WITH existing_evidence AS (
               SELECT EXISTS (
                   SELECT 1
                   FROM consent_records
                   WHERE patient_id = $1
                     AND consent_type = $2
                     AND granted = true
                     AND revoked_at IS NULL
                     AND context->>'source_document_id' = $3::text
               ) AS found
           ), closed AS (
               UPDATE consent_records
               SET revoked_at = GREATEST($4, COALESCE(granted_at, created_at))
               WHERE patient_id = $1
                 AND consent_type = $2
                 AND granted = true
                 AND revoked_at IS NULL
                 AND NOT (SELECT found FROM existing_evidence)
               RETURNING id
           )
           INSERT INTO consent_records (
               patient_id, user_id, consent_type, granted,
               granted_at, expires_at, context
           )
           SELECT $1, $5, $2, true, $4, $4 + INTERVAL '1 year',
                  $7::jsonb || jsonb_build_object(
                    'source_document_id', $3,
                    'compliance_kind', $6
                  )
           WHERE NOT (SELECT found FROM existing_evidence)"#,
    )
    .bind(pid)
    .bind(consent_type)
    .bind(record.document_id)
    .bind(record.signed_at)
    .bind(record.actor_id)
    .bind(record.compliance_kind)
    .bind(&record.consent_context)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) fn is_payer_gwg_sheet(
    generated_template_id: Option<&str>,
    generated_bindings: Option<&Value>,
) -> bool {
    generated_template_id.map(str::trim) == Some("gwg_identification")
        && generated_bindings
            .and_then(|bindings| bindings.get("gwg_identification"))
            .and_then(|sheet| sheet.get("subject"))
            .and_then(Value::as_str)
            == Some("payer")
}

#[cfg(test)]
mod payer_gwg_sheet_proof_tests {
    use super::is_payer_gwg_sheet;
    use serde_json::json;

    #[test]
    fn only_the_payers_gwg_sheet_needs_the_scan() {
        let payer = json!({"gwg_identification": {"subject": "payer"}});
        let organisation =
            json!({"gwg_identification": {"subject": "payer", "form": "legal_entity"}});
        let own = json!({"gwg_identification": {"subject": "contract_partner"}});
        let parent = json!({"gwg_identification": {"subject": "representative:1"}});
        assert!(is_payer_gwg_sheet(Some("gwg_identification"), Some(&payer)));
        assert!(is_payer_gwg_sheet(
            Some("gwg_identification"),
            Some(&organisation)
        ));
        assert!(!is_payer_gwg_sheet(Some("gwg_identification"), Some(&own)));
        assert!(!is_payer_gwg_sheet(
            Some("gwg_identification"),
            Some(&parent)
        ));
        assert!(!is_payer_gwg_sheet(Some("gwg_identification"), None));
        assert!(!is_payer_gwg_sheet(
            Some("enhanced_due_diligence"),
            Some(&payer)
        ));
        assert!(!is_payer_gwg_sheet(None, Some(&payer)));
    }
}

pub(super) async fn mark_document_signed(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(document_id): Path<Uuid>,
    Json(body): Json<MarkDocumentSignedRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsManage) {
        return resp;
    }

    let kind = body.compliance_kind.trim();
    if !is_signature_compliance_kind(kind) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid compliance_kind");
    }

    let signed_at: chrono::DateTime<chrono::Utc> = match body.signed_at.as_deref() {
        Some(value) if !value.trim().is_empty() => {
            match chrono::DateTime::parse_from_rfc3339(value.trim()) {
                Ok(dt) => dt.with_timezone(&chrono::Utc),
                Err(_) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid signed_at (expected RFC 3339)",
                    );
                }
            }
        }
        _ => chrono::Utc::now(),
    };
    if let Some(refused) = crate::routes::contracts::future_signed_at_refusal(signed_at) {
        return refused;
    }

    let document = match fetch_document_row(&state, document_id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let baseline_view = can_view_document_row(&auth, &document, &assignment_set);
    for capability in [AccessCapability::View, AccessCapability::Edit] {
        let allowed = match document_row_capability_allowed(
            &state,
            &auth,
            &document,
            capability,
            baseline_view,
        )
        .await
        {
            Ok(allowed) => allowed,
            Err(response) => return response,
        };
        if !allowed {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
    }
    let patient_id: Option<Uuid> = document.try_get("patient_id").ok().flatten();
    let lead_id: Option<Uuid> = document.try_get("lead_id").ok().flatten();
    let generated_template_id = document
        .try_get::<Option<String>, _>("generated_template_id")
        .ok()
        .flatten();
    let document_art = document.try_get::<String, _>("art").unwrap_or_default();
    let document_status = document.try_get::<String, _>("status").unwrap_or_default();
    let file_deleted = document
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
        .ok()
        .flatten()
        .is_some();
    if let Some(patient_id) = patient_id {
        match crate::routes::patients::has_patient_edit_access(&state, &auth, patient_id).await {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::FORBIDDEN,
                    "Patient manager is not assigned to this patient.",
                );
            }
            Err(resp) => return resp,
        }
    }
    if file_deleted {
        return err(
            StatusCode::GONE,
            "Deleted documents cannot be marked as signed evidence",
        );
    }
    if document_status == "archived" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Archived documents cannot be marked as signed evidence",
        );
    }

    let mut satisfies_compliance =
        document_satisfies_compliance_kind(kind, generated_template_id.as_deref(), &document_art);
    if !satisfies_compliance && document_art == "signature_evidence" {
        let source_documents = sqlx::query(
            r#"SELECT signed.generated_template_id, signed.art
               FROM document_signature_requests request
               JOIN documents signed ON signed.id = request.source_document_id
               WHERE request.result_document_id = $1
                 AND request.status = 'completed'
                 AND NOT request.test_mode
               UNION ALL
               SELECT signed.generated_template_id, signed.art
               FROM document_signature_requests request
               JOIN document_signature_members member ON member.request_id = request.id
               JOIN documents signed ON signed.id = member.document_id
               WHERE (request.result_document_id = $1 OR member.result_document_id = $1)
                 AND request.status = 'completed'
                 AND NOT request.test_mode"#,
        )
        .bind(document_id)
        .fetch_all(&state.db)
        .await;
        match source_documents {
            Ok(sources) => {
                satisfies_compliance = sources.iter().any(|source| {
                    let source_template_id = source
                        .try_get::<Option<String>, _>("generated_template_id")
                        .ok()
                        .flatten();
                    let source_art = source.try_get::<String, _>("art").unwrap_or_default();
                    document_satisfies_compliance_kind(
                        kind,
                        source_template_id.as_deref(),
                        &source_art,
                    )
                });
            }
            Err(error) => {
                tracing::error!(
                    error = %error,
                    document_id = %document_id,
                    "load source document for signature evidence"
                );
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    if !satisfies_compliance {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document type does not satisfy the selected compliance requirement",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin mark-signed tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if !is_dsgvo_consent_or_identity_document(
        Some(kind),
        generated_template_id.as_deref(),
        &document_art,
    ) && !crate::document_signatures::signed_by_patient_side_only(
        generated_template_id.as_deref(),
        Some(kind),
        &document_art,
    ) {
        let bindings = document
            .try_get::<Option<Value>, _>("generated_bindings")
            .ok()
            .flatten();
        let details = crate::routes::lead_representatives::SignatureDetails::of_document(
            generated_template_id.as_deref(),
            &document_art,
            bindings.as_ref(),
        );
        match crate::routes::lead_representatives::signature_details_missing(
            &mut tx,
            details,
            bindings.as_ref(),
            lead_id,
            patient_id,
            document.try_get("order_id").unwrap_or_default(),
        )
        .await
        {
            Ok(missing) if !missing.is_empty() => {
                return crate::routes::lead_representatives::signature_details_incomplete(
                    details, &missing,
                );
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(error = %error, "validate representatives before marking signature");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check representatives",
                );
            }
        }
    }
    if let Err(response) =
        crate::routes::lead_representatives::check_identity_confirmation(&mut tx, kind, lead_id)
            .await
    {
        return response;
    }
    let already_signed = document
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at")
        .ok()
        .flatten()
        .is_some();
    if crate::routes::contracts::mark_signed_needs_proof(
        kind,
        generated_template_id.as_deref(),
        already_signed,
    ) {
        return crate::routes::contracts::signature_proof_required_response();
    }
    if !already_signed
        && is_payer_gwg_sheet(
            generated_template_id.as_deref(),
            document
                .try_get::<Option<Value>, _>("generated_bindings")
                .ok()
                .flatten()
                .as_ref(),
        )
    {
        return crate::routes::contracts::signature_proof_required_response();
    }
    let is_latest_version: bool = match sqlx::query_scalar(
        r#"SELECT NOT EXISTS(SELECT 1 FROM documents v WHERE v.replaces_document_id = d.id)
           FROM documents d WHERE d.id = $1 FOR UPDATE"#,
    )
    .bind(document_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %document_id, "lock document for mark-signed");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if !is_latest_version {
        return crate::routes::contracts::coded_err(
            StatusCode::CONFLICT,
            "document_superseded",
            "A newer version of this document exists",
        );
    }
    match document_in_active_signature_request(&mut *tx, document_id).await {
        Ok(false) => {}
        Ok(true) => {
            return crate::routes::contracts::coded_err(
                StatusCode::CONFLICT,
                "signature_already_pending",
                "The document is out for signature",
            );
        }
        Err(error) => {
            tracing::error!(%error, %document_id, "check signature requests for mark-signed");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if kind == "framework_contract"
        && lead_id.is_some()
        && let Err(response) =
            crate::routes::lead_payer::check_contract_agency_signature(&mut tx, None, lead_id).await
    {
        return response;
    }
    if kind == "framework_contract" {
        match sqlx::query_scalar::<_, Option<bool>>("SELECT document_terms_current($1)")
            .bind(document_id)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(Some(false)) => {
                return crate::routes::contracts::coded_err(
                    StatusCode::CONFLICT,
                    "framework_document_outdated",
                    "The contracting parent changed after this document was generated",
                );
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, %document_id, "check framework document for mark-signed");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    let compliance_updated = match record_document_signature_tx(
        &mut tx,
        &DocumentSignatureRecord {
            document_id,
            patient_id,
            lead_id,
            compliance_kind: kind,
            signed_at,
            signed_by: Some(auth.user_id),
            actor_id: auth.user_id,
            consent_context: json!({ "source": "document_signature" }),
            converted_lead_is_error: true,
        },
    )
    .await
    {
        Ok(updated) => updated,
        Err(DocumentSignatureRecordError::ConvertedLead) => {
            return err(
                StatusCode::CONFLICT,
                "Converted lead must use its patient context",
            );
        }
        Err(DocumentSignatureRecordError::Database(e)) => {
            tracing::error!(error = %e, document_id = %document_id, "record document signature");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit mark-signed tx");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if lead_id.is_some() {
        crate::realtime::publish_lead_document_signed(&state, Some(auth.user_id), document_id)
            .await;
    }

    state.audit_sender.try_send(audit::domain_event(
        "mark_document_signed",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "compliance_kind": kind,
            "patient_id": patient_id,
            "lead_id": lead_id,
        }),
    ));

    Json(json!({
        "ok": true,
        "document_id": document_id,
        "signed_at": signed_at.to_rfc3339(),
        "compliance_kind": kind,
        "patient_id": patient_id,
        "lead_id": lead_id,
        "compliance_updated": compliance_updated,
    }))
    .into_response()
}
