use super::*;

#[derive(Clone)]
pub(super) struct RequiredPatientDocumentRule {
    pub(super) key: String,
    pub(super) label: String,
    pub(super) art: Vec<String>,
    pub(super) category: Vec<String>,
    pub(super) signed: bool,
}

pub(super) struct RequiredDocumentCandidate<'a> {
    pub(super) art: &'a str,
    pub(super) generated_template_id: &'a str,
    pub(super) category: &'a str,
    pub(super) compliance_kind: &'a str,
    pub(super) signed: bool,
}

pub(super) const DSGVO_CONSENT_DOCUMENT_CODES: &[&str] = &[
    "dsgvo",
    "privacy_consents",
    "consent_data_release",
    "consent_data_release_child",
    "consent_data_release_single",
    "consent_form",
    "einverstaendniserklaerung",
    "gdpr_consent",
    "consent",
];

pub(super) fn is_dsgvo_consent_candidate(document: &RequiredDocumentCandidate<'_>) -> bool {
    document.compliance_kind == "dsgvo"
        || [document.art, document.generated_template_id]
            .into_iter()
            .any(|code| !code.is_empty() && DSGVO_CONSENT_DOCUMENT_CODES.contains(&code))
}

pub(super) fn normalized_document_code(value: &str) -> String {
    let mut normalized = String::with_capacity(value.len());
    for character in value.trim().to_lowercase().chars() {
        match character {
            'ä' => normalized.push_str("ae"),
            'ö' => normalized.push_str("oe"),
            'ü' => normalized.push_str("ue"),
            'ß' => normalized.push_str("ss"),
            ' ' | '-' => normalized.push('_'),
            other => normalized.push(other),
        }
    }
    normalized
}

#[derive(Clone)]
pub(crate) struct PatientDocumentAlertsSummary {
    pub(super) configured_rule_count: usize,
    pub(super) document_pack_complete: bool,
    pub(super) stored_document_pack_complete: bool,
    pub(super) out_of_sync: bool,
    pub(super) required_documents: Vec<Value>,
    pub(super) missing_documents: Vec<Value>,
    pub(super) missing_count: usize,
}

#[derive(Clone)]
pub(crate) struct PatientRecheckReadiness {
    pub(crate) can_create_order: bool,
    pub(crate) blocking_reasons: Vec<String>,
    pub(crate) payload: Value,
}

pub(super) async fn list_patient_documents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::DocumentsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let hide_medical_documents = auth.role == Role::Concierge;
    let document_view_acl =
        load_document_acl_candidates(&state, &auth, AccessCapability::View).await?;
    let document_assignment_set = load_assignment_set(&state, &auth).await?;

    let rows = sqlx::query(
        r#"SELECT d.id,
                  d.patient_id,
                  d.lead_id,
                  d.document_number,
                  d.generated_template_id,
                  d.order_id,
                  d.appointment_id,
                  (SELECT linked_appointment.interpreter_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_interpreter_id,
                  (SELECT linked_appointment.owner_user_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_owner_id,
                  (SELECT linked_appointment.appointment_type
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS linked_appointment_type,
                  d.version_root_document_id,
                  d.replaces_document_id,
                  d.version_number,
                  -- An order document made before the order's terms changed
                  -- needs a new version before it is signed (owner 2026-11-15).
                  document_terms_current(d.id) AS terms_current,
                  document_manual_version_locked(d.id) AS manual_version_locked,
                  d.file_size,
                  d.is_medical,
                  d.art,
                  d.compliance_kind,
                  d.visibility,
                  d.ursprung,
                  d.uploaded_by,
                  d.mime_type,
                  COALESCE(d.original_filename, d.auto_name, 'Document') AS filename,
                  d.auto_name,
                  COALESCE(d.category, d.art) AS category,
                  d.status,
                  d.document_direction,
                  d.document_variant,
                  d.document_language,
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
                  d.access_category,
                  d.medical_specialty,
                  d.document_date,
                  d.source_person,
                  d.source_institution,
                  d.addressee_person,
                  d.addressee_institution,
                  d.financial_status,
                  d.payment_due_date,
                  d.payment_date,
                  d.payment_method,
                  d.valid_until,
                  u.name AS uploaded_by_name,
                  d.created_at,
                  EXISTS(
                    SELECT 1
                    FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $3
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $3
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $3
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
                  NOT EXISTS (
                    SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id
                  ) AS is_latest_version,
                  d.signed_at,
                  -- As in the list of all documents (documents/listing.rs).
                  (SELECT CASE
                              WHEN bool_or(run.status = 'applied') THEN 'applied'
                              WHEN bool_or(run.status IN ('review_required', 'applying')) THEN 'review_required'
                              WHEN bool_or(run.status IN ('queued', 'processing')) THEN 'processing'
                              WHEN bool_or(run.status = 'failed') THEN 'failed'
                          END
                     FROM clinical_document_imports run
                    WHERE run.document_id = d.id AND run.deleted_at IS NULL) AS clinical_import_state,
                  document_signature_state(d.id) AS signature_state,
                  document_signature_sent_at(d.id) AS signature_sent_at
           FROM documents d
           LEFT JOIN users u ON u.id = d.uploaded_by
           WHERE d.patient_id = $1
             AND ($2::boolean = false OR COALESCE(d.is_medical, false) = false)
           -- Every version: the current one is the row, the earlier ones
           -- travel with it as `previous_versions` (fix-98).
           ORDER BY d.created_at DESC, d.version_number DESC"#,
    )
    .bind(patient_uuid)
    .bind(hide_medical_documents)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient documents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient documents",
        )
    })?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let document_id = row.try_get::<Uuid, _>("id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode patient document",
            )
        })?;
        let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
        let decision =
            document_view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical);
        let baseline_allowed = can_view_document_row(&auth, &row, &document_assignment_set);
        if !document_access_allowed(&auth, &row, baseline_allowed, decision) {
            continue;
        }

        let valid_until = row
            .try_get::<Option<chrono::NaiveDate>, _>("valid_until")
            .unwrap_or_default();
        let (validity_status, validity_days_left) =
            crate::services::document_validity::validity_fields(valid_until);
        items.push(serde_json::json!({
                "id": document_id,
                "document_number": row.try_get::<String, _>("document_number").unwrap_or_default(),
                "generated_template_id": row.try_get::<Option<String>, _>("generated_template_id").unwrap_or_default(),
                "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                "version_root_document_id": row.try_get::<Uuid, _>("version_root_document_id").unwrap_or_else(|_| Uuid::nil()),
                "replaces_document_id": row.try_get::<Option<Uuid>, _>("replaces_document_id").unwrap_or_default(),
                "version_number": row.try_get::<i32, _>("version_number").unwrap_or(1),
                "terms_current": row.try_get::<Option<bool>, _>("terms_current").ok().flatten(),
                "manual_version_locked": row.try_get::<Option<bool>, _>("manual_version_locked").ok().flatten().unwrap_or(false),
                "file_size": row.try_get::<i64, _>("file_size").unwrap_or_default(),
                "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
                "art": row.try_get::<String, _>("art").unwrap_or_default(),
                "compliance_kind": row.try_get::<Option<String>, _>("compliance_kind").unwrap_or_default(),
                "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
                "filename": row.try_get::<String, _>("filename").unwrap_or_default(),
                "auto_name": row.try_get::<Option<String>, _>("auto_name").unwrap_or_default(),
                "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "document_direction": row.try_get::<Option<String>, _>("document_direction").unwrap_or_default(),
                "document_variant": row.try_get::<Option<String>, _>("document_variant").unwrap_or_default(),
                "document_language": row.try_get::<Option<String>, _>("document_language").unwrap_or_default(),
                "translation_source_document_id": row.try_get::<Option<Uuid>, _>("translation_source_document_id").unwrap_or_default(),
                "access_category": row.try_get::<Option<String>, _>("access_category").unwrap_or_default(),
                "medical_specialty": row.try_get::<Option<String>, _>("medical_specialty").unwrap_or_default(),
                "document_date": row.try_get::<Option<chrono::NaiveDate>, _>("document_date").unwrap_or_default(),
                "source_person": row.try_get::<Option<String>, _>("source_person").unwrap_or_default(),
                "source_institution": row.try_get::<Option<String>, _>("source_institution").unwrap_or_default(),
                "addressee_person": row.try_get::<Option<String>, _>("addressee_person").unwrap_or_default(),
                "addressee_institution": row.try_get::<Option<String>, _>("addressee_institution").unwrap_or_default(),
                "financial_status": row.try_get::<Option<String>, _>("financial_status").unwrap_or_default(),
                "payment_due_date": row.try_get::<Option<chrono::NaiveDate>, _>("payment_due_date").unwrap_or_default(),
                "payment_date": row.try_get::<Option<chrono::NaiveDate>, _>("payment_date").unwrap_or_default(),
                "payment_method": row.try_get::<Option<String>, _>("payment_method").unwrap_or_default(),
                "valid_until": valid_until,
                "validity_status": validity_status,
                "validity_days_left": validity_days_left,
                "uploaded_by_name": row.try_get::<Option<String>, _>("uploaded_by_name").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "is_latest_version": row.try_get::<bool, _>("is_latest_version").unwrap_or(true),
                "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "clinical_import_state": row.try_get::<Option<String>, _>("clinical_import_state").unwrap_or_default(),
                "signature_state": row.try_get::<Option<String>, _>("signature_state").unwrap_or_default(),
                "signature_sent_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signature_sent_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            }));
    }

    let mut documents = nest_previous_document_versions(items);
    crate::routes::documents::attach_invoice_payer(&state, &auth, &mut documents).await?;
    crate::routes::documents::attach_directory_names(&state, &mut documents).await?;
    Ok(Json(documents))
}

pub(crate) fn nest_previous_document_versions(items: Vec<Value>) -> Vec<Value> {
    let chain_of = |item: &Value| {
        item.get("version_root_document_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|root| root != &Uuid::nil().to_string())
            .or_else(|| item.get("id").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default()
    };
    let is_latest = |item: &Value| {
        item.get("is_latest_version")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    };
    let mut previous: HashMap<String, Vec<Value>> = HashMap::new();
    let mut heads = Vec::new();
    for item in items {
        if is_latest(&item) {
            heads.push(item);
        } else {
            previous.entry(chain_of(&item)).or_default().push(item);
        }
    }
    for head in &mut heads {
        let mut versions = previous.remove(&chain_of(head)).unwrap_or_default();
        versions.sort_by_key(|version| {
            std::cmp::Reverse(
                version
                    .get("version_number")
                    .and_then(Value::as_i64)
                    .unwrap_or(1),
            )
        });
        if let Some(object) = head.as_object_mut() {
            object.insert("previous_versions".to_string(), Value::Array(versions));
        }
    }
    heads
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_required_patient_document_rules(
    value: &Value,
) -> Result<Vec<RequiredPatientDocumentRule>, axum::response::Response> {
    let items = value.as_array().ok_or_else(|| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Required patient document settings are invalid",
        )
    })?;

    let mut rules = Vec::with_capacity(items.len());
    for item in items {
        let object = item.as_object().ok_or_else(|| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Required patient document settings are invalid",
            )
        })?;

        let key = object
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Required patient document settings are invalid",
                )
            })?
            .to_string();
        let label = object
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Required patient document settings are invalid",
                )
            })?
            .to_string();

        let collect_values = |field: &str| -> Result<Vec<String>, axum::response::Response> {
            object
                .get(field)
                .map(|value| {
                    value
                        .as_array()
                        .ok_or_else(|| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Required patient document settings are invalid",
                            )
                        })?
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .map(normalized_document_code)
                                .ok_or_else(|| {
                                    err(
                                        StatusCode::INTERNAL_SERVER_ERROR,
                                        "Required patient document settings are invalid",
                                    )
                                })
                        })
                        .collect::<Result<Vec<_>, _>>()
                })
                .transpose()
                .map(|value| value.unwrap_or_default())
        };
        let signed = match object.get("signed") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Required patient document settings are invalid",
                ));
            }
        };

        rules.push(RequiredPatientDocumentRule {
            key,
            label,
            art: collect_values("art")?,
            category: collect_values("category")?,
            signed,
        });
    }

    Ok(rules)
}

pub(super) async fn load_required_patient_document_rules(
    state: &AppState,
) -> Result<Vec<RequiredPatientDocumentRule>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT value
           FROM system_settings
           WHERE key = 'required_patient_documents'"#,
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load required patient documents setting");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load required patient document settings",
        )
    })?;

    let Some(row) = row else {
        return Ok(Vec::new());
    };

    let value = row.try_get::<Value, _>("value").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Required patient document settings are invalid",
        )
    })?;

    let mut rules = parse_required_patient_document_rules(&value)?;
    // Documents carry one spelling of their type; a rule may still name another.
    for rule in &mut rules {
        let codes: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT canonical_document_type(value) FROM unnest($1::text[]) AS value",
        )
        .bind(&rule.art)
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "load document type spellings of the required documents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load required patient document settings",
            )
        })?;
        for code in codes {
            if !rule.art.contains(&code) {
                rule.art.push(code);
            }
        }
    }
    Ok(rules)
}

pub(crate) async fn load_patient_document_alerts_summary(
    state: &AppState,
    patient_uuid: Uuid,
) -> Result<PatientDocumentAlertsSummary, axum::response::Response> {
    evaluate_patient_document_alerts(state, patient_uuid, None).await
}

pub(super) async fn evaluate_patient_document_alerts(
    state: &AppState,
    patient_uuid: Uuid,
    visible_document_ids: Option<&HashSet<Uuid>>,
) -> Result<PatientDocumentAlertsSummary, axum::response::Response> {
    let rules = load_required_patient_document_rules(state).await?;

    let patient_row = sqlx::query(
        r#"SELECT legal_status
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient legal status for document alerts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient document alerts",
        )
    })?;

    let Some(patient_row) = patient_row else {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    };

    let legal_status = patient_row
        .try_get::<Value, _>("legal_status")
        .unwrap_or(Value::Null);
    let stored_document_pack_complete = legal_status
        .get("document_pack_complete")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let dsgvo_revoked_at = active_consent_revocations(&legal_status)
        .into_iter()
        .find(|(item, _)| item.compliance_kind == "dsgvo")
        .map(|(_, revoked_at)| revoked_at);

    let mut document_rows = sqlx::query(
        r#"SELECT d.id,
                  COALESCE(NULLIF(btrim(d.auto_name), ''), d.original_filename, 'Document') AS filename,
                  d.art,
                  d.category,
                  d.medical_specialty,
                  d.generated_template_id,
                  d.compliance_kind,
                  d.signed_at,
                  d.signed_at IS NOT NULL AS signed,
                  d.status,
                  COALESCE((
                      SELECT head.id FROM documents head
                      WHERE head.version_root_document_id = d.version_root_document_id
                        AND NOT EXISTS (
                            SELECT 1 FROM documents newer WHERE newer.replaces_document_id = head.id)
                      ORDER BY head.version_number DESC LIMIT 1
                  ), d.id) AS chain_head_id
           FROM documents d
           WHERE d.patient_id = $1
             -- A deleted upload proves nothing (QA 2026-10-31: it stood as «Скан паспорта»).
             AND d.file_deleted_at IS NULL
             AND ((d.status = 'active'
                   AND NOT EXISTS (
                       SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id
                   ))
                  OR document_signed_predecessor_in_force(d.id))
           ORDER BY d.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient documents for alerts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient document alerts",
        )
    })?;
    if let Some(visible_document_ids) = visible_document_ids {
        document_rows.retain(|row| {
            row.try_get::<Uuid, _>("id")
                .is_ok_and(|document_id| visible_document_ids.contains(&document_id))
                || row
                    .try_get::<Uuid, _>("chain_head_id")
                    .is_ok_and(|head_id| visible_document_ids.contains(&head_id))
        });
    }

    let mut evaluated_rules = Vec::with_capacity(rules.len());
    let mut missing_documents = Vec::new();
    for rule in &rules {
        let mut matching_documents = Vec::new();

        for row in &document_rows {
            let art =
                normalized_document_code(&row.try_get::<String, _>("art").unwrap_or_default());
            let generated_template_id = normalized_document_code(
                &row.try_get::<Option<String>, _>("generated_template_id")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            let category = normalized_document_code(
                &row.try_get::<Option<String>, _>("category")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            let compliance_kind = normalized_document_code(
                &row.try_get::<Option<String>, _>("compliance_kind")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            let medical_specialty = normalized_document_code(
                &row.try_get::<Option<String>, _>("medical_specialty")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            let mut candidate = RequiredDocumentCandidate {
                art: &art,
                generated_template_id: &generated_template_id,
                category: &category,
                compliance_kind: &compliance_kind,
                signed: row.try_get::<bool, _>("signed").unwrap_or(false),
            };
            if let Some(revoked_at) = dsgvo_revoked_at
                && candidate.signed
                && is_dsgvo_consent_candidate(&candidate)
            {
                let signed_at = row
                    .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at")
                    .unwrap_or_default();
                candidate.signed = signed_at.is_some_and(|signed_at| signed_at > revoked_at);
            }

            let matches_rule = required_document_rule_matches(rule, &candidate)
                || (!medical_specialty.is_empty()
                    && required_document_rule_matches(
                        rule,
                        &RequiredDocumentCandidate {
                            category: &medical_specialty,
                            ..candidate
                        },
                    ));
            if matches_rule {
                matching_documents.push(json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "filename": row.try_get::<String, _>("filename").unwrap_or_default(),
                    "art": row.try_get::<String, _>("art").unwrap_or_default(),
                    "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "current_version_id": row.try_get::<Uuid, _>("chain_head_id").ok(),
                }));
            }
        }

        let fulfilled = !matching_documents.is_empty();
        if !fulfilled {
            missing_documents.push(json!({
                "key": rule.key,
                "label": rule.label,
            }));
        }

        evaluated_rules.push(json!({
            "key": rule.key,
            "label": rule.label,
            "fulfilled": fulfilled,
            "matching_documents": matching_documents,
        }));
    }

    let missing_count = missing_documents.len();
    let document_pack_complete = missing_count == 0;
    let stored_document_pack_complete = if visible_document_ids.is_some() {
        document_pack_complete
    } else {
        stored_document_pack_complete
    };

    Ok(PatientDocumentAlertsSummary {
        configured_rule_count: rules.len(),
        document_pack_complete,
        stored_document_pack_complete,
        out_of_sync: stored_document_pack_complete != document_pack_complete,
        required_documents: evaluated_rules,
        missing_documents,
        missing_count,
    })
}

pub(super) fn required_document_rule_matches(
    rule: &RequiredPatientDocumentRule,
    document: &RequiredDocumentCandidate<'_>,
) -> bool {
    if crate::routes::documents::is_other_person_document(document.art) {
        return false;
    }
    if rule.signed && !document.signed {
        return false;
    }
    let matches_code = |code: &str| !code.is_empty() && rule.art.iter().any(|value| value == code);
    let matches_art = matches_code(document.art) || matches_code(document.generated_template_id);
    let matches_category = !document.category.is_empty()
        && rule.category.iter().any(|value| value == document.category);
    let matches_dsgvo_consent = document.signed
        && is_dsgvo_consent_candidate(document)
        && rule
            .art
            .iter()
            .any(|value| DSGVO_CONSENT_DOCUMENT_CODES.contains(&value.as_str()));
    matches_art || matches_category || matches_dsgvo_consent
}

pub(crate) fn patient_document_alerts_payload(summary: &PatientDocumentAlertsSummary) -> Value {
    json!({
        "configured_rule_count": summary.configured_rule_count,
        "document_pack_complete": summary.document_pack_complete,
        "stored_document_pack_complete": summary.stored_document_pack_complete,
        "out_of_sync": summary.out_of_sync,
        "required_documents": summary.required_documents,
        "missing_documents": summary.missing_documents,
        "missing_count": summary.missing_count,
    })
}

pub(crate) fn retain_visible_document_alert_matches(
    payload: &mut Value,
    visible_document_ids: &HashSet<Uuid>,
) {
    let Some(required_documents) = payload
        .get_mut("required_documents")
        .and_then(Value::as_array_mut)
    else {
        return;
    };

    for rule in required_documents {
        let Some(matching_documents) = rule
            .get_mut("matching_documents")
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        matching_documents.retain(|document| {
            ["id", "current_version_id"].iter().any(|key| {
                document
                    .get(*key)
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    .is_some_and(|document_id| visible_document_ids.contains(&document_id))
            })
        });
    }
}

pub(super) fn clear_document_alert_matches(payload: &mut Value) {
    let Some(required_documents) = payload
        .get_mut("required_documents")
        .and_then(Value::as_array_mut)
    else {
        return;
    };

    for rule in required_documents {
        if let Some(matching_documents) = rule
            .get_mut("matching_documents")
            .and_then(Value::as_array_mut)
        {
            matching_documents.clear();
        }
    }
}

pub(super) async fn load_staff_visible_patient_document_ids(
    state: &AppState,
    auth: &AuthUser,
    patient_uuid: Uuid,
    include_closed: bool,
) -> Result<HashSet<Uuid>, axum::response::Response> {
    let document_view_acl =
        load_document_acl_candidates(state, auth, AccessCapability::View).await?;
    let assignment_set = load_assignment_set(state, auth).await?;
    let rows = sqlx::query(
        r#"SELECT d.id,
                  d.patient_id,
                  d.lead_id,
                  d.appointment_id,
                  (SELECT linked_appointment.interpreter_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_interpreter_id,
                  (SELECT linked_appointment.owner_user_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_owner_id,
                  (SELECT linked_appointment.appointment_type
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS linked_appointment_type,
                  d.is_medical,
                  d.access_category,
                  d.art,
                  d.category,
                  d.generated_template_id,
                  d.compliance_kind,
                  d.visibility,
                  d.ursprung,
                  d.uploaded_by,
                  EXISTS(
                    SELECT 1
                    FROM document_shares ds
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
                  document_translates_closed_paper(d.id) AS translates_closed_paper
           FROM documents d
           WHERE d.patient_id = $1
             AND ($3::boolean OR d.status IN ('draft', 'active'))"#,
    )
    .bind(patient_uuid)
    .bind(auth.user_id)
    .bind(include_closed)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to load document alert access scope");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient document alerts",
        )
    })?;

    let mut visible_document_ids = HashSet::with_capacity(rows.len());
    for row in rows {
        let document_id = row.try_get::<Uuid, _>("id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient document alerts",
            )
        })?;
        let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
        let baseline_allowed = can_view_document_row(auth, &row, &assignment_set);
        let decision =
            document_view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical);
        if document_access_allowed(auth, &row, baseline_allowed, decision) {
            visible_document_ids.insert(document_id);
        }
    }

    Ok(visible_document_ids)
}

pub(super) const PASSPORT_EXPIRY_WARNING_DAYS: i64 = 90;

pub(super) fn passport_compliance_status(
    passport_expiry: Option<chrono::NaiveDate>,
    today: chrono::NaiveDate,
) -> (&'static str, Option<i64>) {
    match passport_expiry {
        None => ("unknown", None),
        Some(expiry) => {
            let days = (expiry - today).num_days();
            let status = if days < 0 {
                "expired"
            } else if days <= PASSPORT_EXPIRY_WARNING_DAYS {
                "expiring"
            } else {
                "valid"
            };
            (status, Some(days))
        }
    }
}

pub(crate) async fn load_patient_recheck_readiness(
    state: &AppState,
    patient_uuid: Uuid,
) -> Result<Option<PatientRecheckReadiness>, axum::response::Response> {
    let patient_row = sqlx::query(
        r#"SELECT id,
                  patient_id,
                  first_name,
                  last_name,
                  birth_date,
                  gender,
                  residence_country,
                  address_country,
                  languages,
                  phone_primary,
                  email,
                  passport_expiry,
                  legal_status
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient re-check context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient re-check",
        )
    })?;

    let Some(patient_row) = patient_row else {
        return Ok(None);
    };

    let patient_pid = patient_row
        .try_get::<String, _>("patient_id")
        .unwrap_or_default();
    let first_name = patient_row
        .try_get::<String, _>("first_name")
        .unwrap_or_default();
    let last_name = patient_row
        .try_get::<String, _>("last_name")
        .unwrap_or_default();
    let birth_date = patient_row
        .try_get::<chrono::NaiveDate, _>("birth_date")
        .ok()
        .map(|value| value.to_string());
    let gender = patient_row
        .try_get::<String, _>("gender")
        .unwrap_or_default();
    let residence_country = patient_row
        .try_get::<Option<String>, _>("residence_country")
        .unwrap_or_default();
    let address_country = patient_row
        .try_get::<Option<String>, _>("address_country")
        .unwrap_or_default();
    let passport_expiry = patient_row
        .try_get::<Option<chrono::NaiveDate>, _>("passport_expiry")
        .unwrap_or_default();
    let languages = patient_row
        .try_get::<Vec<String>, _>("languages")
        .unwrap_or_default();
    let phone_primary = patient_row
        .try_get::<Option<String>, _>("phone_primary")
        .unwrap_or_default();
    let email = patient_row
        .try_get::<Option<String>, _>("email")
        .unwrap_or_default();
    let legal_status = patient_row
        .try_get::<Value, _>("legal_status")
        .unwrap_or_else(|_| json!({}));
    let patient_name = format!("{first_name} {last_name}").trim().to_string();

    let existing_context = sqlx::query(
        r#"SELECT EXISTS(SELECT 1 FROM orders WHERE patient_id = $1) AS has_orders,
                  EXISTS(SELECT 1 FROM cases WHERE patient_id = $1) AS has_cases,
                  EXISTS(SELECT 1 FROM appointments WHERE patient_id = $1) AS has_appointments,
                  EXISTS(SELECT 1 FROM framework_contracts WHERE patient_id = $1) AS has_contracts,
                  EXISTS(SELECT 1 FROM invoices WHERE patient_id = $1) AS has_invoices"#,
    )
    .bind(patient_uuid)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load existing customer context for re-check");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient re-check",
        )
    })?;
    let requires_recheck = existing_context
        .try_get::<bool, _>("has_orders")
        .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_cases")
            .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_appointments")
            .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_contracts")
            .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_invoices")
            .unwrap_or(false);

    let revocations = active_consent_revocations(&legal_status);
    let revocation_reasons = revocations
        .iter()
        .map(|(item, revoked_at)| consent_revocation_reason(item, *revoked_at))
        .collect::<Vec<_>>();
    let revoked = |key: &str| revocations.iter().any(|(item, _)| item.key == key);
    let consent_revocations = json!({
        "dsgvo": revocations
            .iter()
            .find(|(item, _)| item.compliance_kind == "dsgvo")
            .map(|(_, at)| at.to_rfc3339()),
        "confidentiality_release": revocations
            .iter()
            .find(|(item, _)| item.compliance_kind == "confidentiality_release")
            .map(|(_, at)| at.to_rfc3339()),
    });

    if !requires_recheck {
        let (passport_status, passport_days_until_expiry) =
            passport_compliance_status(passport_expiry, crate::app_time::today());
        let can_create_order = revocation_reasons.is_empty();
        let checks = revocations
            .iter()
            .map(|(item, revoked_at)| {
                let check_key = if item.compliance_kind == "dsgvo" {
                    "compliance"
                } else {
                    "confidentiality_release"
                };
                json!({
                    "key": check_key,
                    "label": consent_revocation_reason(item, *revoked_at),
                    "passed": false,
                    "blocking_for": "create_order",
                    "revoked_at": revoked_at.to_rfc3339(),
                })
            })
            .collect::<Vec<_>>();
        return Ok(Some(PatientRecheckReadiness {
            can_create_order,
            blocking_reasons: revocation_reasons.clone(),
            payload: json!({
                "requires_recheck": false,
                "can_create_order": can_create_order,
                "base_data_ready": true,
                "compliance_ready": !revoked("dsgvo_signed"),
                "confidentiality_release_ready": !revoked("confidentiality_release_signed"),
                "identity_ready": true,
                "document_pack_ready": true,
                "contract_ready": true,
                "debt_hold": false,
                "passport_expired": passport_status == "expired",
                "passport_expiring": passport_status == "expiring",
                "passport_status": passport_status,
                "passport_expiry": passport_expiry.map(|value| value.to_string()),
                "passport_days_until_expiry": passport_days_until_expiry,
                "overdue_invoice_count": 0,
                "base_data_missing_fields": [],
                "blocking_reasons": revocation_reasons,
                "checks": checks,
                "consent_revocations": consent_revocations,
                "reason": "Existing-customer re-check is not required before the first operational order",
                "patient": {
                    "id": patient_uuid,
                    "patient_id": patient_pid,
                    "name": patient_name,
                    "birth_date": birth_date,
                    "gender": gender,
                    "phone_primary": phone_primary,
                    "email": email,
                    "residence_country": residence_country,
                    "address_country": address_country,
                    "languages": languages,
                },
                "legal_status": legal_status,
                "document_alerts": {
                    "configured_rule_count": 0,
                    "document_pack_complete": true,
                    "stored_document_pack_complete": true,
                    "out_of_sync": false,
                    "required_documents": [],
                    "missing_documents": [],
                    "missing_count": 0,
                },
                "latest_framework_contract": Value::Null,
            }),
        }));
    }

    let primary_contact_present = phone_primary
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || email
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
    let country_present = residence_country
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || address_country
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
    let language_present = !languages.is_empty();
    let base_data_ready = primary_contact_present && country_present && language_present;

    let dsgvo_signed = legal_status
        .get("dsgvo_signed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let confidentiality_release_signed = legal_status
        .get("confidentiality_release_signed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let identity_verified = legal_status
        .get("identity_verified")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let compliance_completed = legal_status
        .get("compliance_completed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let stored_contract_status = legal_status
        .get("contract_status")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let compliance_ready = compliance_completed && dsgvo_signed;

    let document_alerts = load_patient_document_alerts_summary(state, patient_uuid).await?;
    let mut document_alerts_payload = patient_document_alerts_payload(&document_alerts);
    clear_document_alert_matches(&mut document_alerts_payload);
    let document_pack_ready =
        document_alerts.document_pack_complete || document_alerts.stored_document_pack_complete;

    let contract_rows = sqlx::query(
        r#"SELECT id,
                  contract_number,
                  status,
                  signed_at,
                  valid_from,
                  valid_to,
                  created_at
           FROM framework_contracts
           WHERE patient_id = $1
           ORDER BY (status = 'signed') DESC,
                    COALESCE(signed_at, created_at) DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load framework contracts for re-check");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient re-check",
        )
    })?;

    let today = crate::app_time::today();
    let (passport_status, passport_days_until_expiry) =
        passport_compliance_status(passport_expiry, today);
    let passport_expired = passport_status == "expired";
    let passport_expiring = passport_status == "expiring";
    let latest_framework_contract = contract_rows.first().map(|row| {
        json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "valid_from": row.try_get::<Option<chrono::NaiveDate>, _>("valid_from").unwrap_or_default().map(|value| value.to_string()),
            "valid_to": row.try_get::<Option<chrono::NaiveDate>, _>("valid_to").unwrap_or_default().map(|value| value.to_string()),
        })
    });
    let valid_framework_contract = contract_rows.iter().any(|row| {
        crate::routes::order_intakes::contract_usable(
            &row.try_get::<String, _>("status").unwrap_or_default(),
        )
    });

    let contract_ready = stored_contract_status == "signed" || valid_framework_contract;

    let debt_management =
        crate::routes::debt_management::load_patient_debt_management_state(state, patient_uuid)
            .await?;
    let overdue_invoice_count = debt_management.overdue_invoice_count;
    let debt_hold = debt_management.blocking;

    let mut base_data_missing_fields = Vec::new();
    if !primary_contact_present {
        base_data_missing_fields.push("primary_contact".to_string());
    }
    if !country_present {
        base_data_missing_fields.push("country".to_string());
    }
    if !language_present {
        base_data_missing_fields.push("language".to_string());
    }

    let checks = vec![
        json!({
            "key": "base_data",
            "label": "Base data valid",
            "passed": base_data_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "compliance",
            "label": "Compliance documents valid",
            "passed": compliance_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "confidentiality_release",
            "label": "Medical confidentiality release signed",
            "passed": confidentiality_release_signed,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "identity",
            "label": "Identity verified",
            "passed": identity_verified,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "document_pack",
            "label": "Required patient documents complete",
            "passed": document_pack_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "contract",
            "label": "Contract documents valid",
            "passed": contract_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "debt_clear",
            "label": "Debt-management hold cleared",
            "passed": !debt_hold,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "passport_valid",
            "label": "Passport not expired",
            "passed": !passport_expired,
            "blocking_for": "none",
            "status": passport_status,
            "expiry": passport_expiry.map(|value| value.to_string()),
            "days_until_expiry": passport_days_until_expiry,
        }),
    ];

    let mut blocking_reasons = Vec::new();
    if !base_data_ready {
        if !primary_contact_present {
            blocking_reasons.push("Primary contact is missing".to_string());
        }
        if !country_present {
            blocking_reasons.push("Residence or address country is missing".to_string());
        }
        if !language_present {
            blocking_reasons.push("Preferred language is missing".to_string());
        }
    }
    if !compliance_ready {
        if !compliance_completed {
            blocking_reasons.push("Compliance status is not completed".to_string());
        }
        if !dsgvo_signed {
            blocking_reasons.push("DSGVO/compliance documents are not signed".to_string());
        }
    }
    if !confidentiality_release_signed {
        blocking_reasons.push("Medical confidentiality release is not signed".to_string());
    }
    blocking_reasons.extend(revocation_reasons);
    if !identity_verified {
        blocking_reasons.push("Identity is not verified".to_string());
    }
    if !document_pack_ready {
        blocking_reasons.push(format!(
            "{} required patient document(s) are missing",
            document_alerts.missing_count
        ));
    }
    if !contract_ready {
        blocking_reasons.push("Valid contract documentation is missing".to_string());
    }
    if debt_hold {
        blocking_reasons.push(
            debt_management
                .blocking_reason
                .clone()
                .unwrap_or_else(|| "Patient is still in debt-management hold".to_string()),
        );
    }

    let can_create_order = blocking_reasons.is_empty();

    Ok(Some(PatientRecheckReadiness {
        can_create_order,
        blocking_reasons: blocking_reasons.clone(),
        payload: json!({
            "requires_recheck": true,
            "can_create_order": can_create_order,
            "base_data_ready": base_data_ready,
            "compliance_ready": compliance_ready,
            "confidentiality_release_ready": confidentiality_release_signed,
            "identity_ready": identity_verified,
            "document_pack_ready": document_pack_ready,
            "contract_ready": contract_ready,
            "debt_hold": debt_hold,
            "passport_expired": passport_expired,
            "passport_expiring": passport_expiring,
            "passport_status": passport_status,
            "passport_expiry": passport_expiry.map(|value| value.to_string()),
            "passport_days_until_expiry": passport_days_until_expiry,
            "overdue_invoice_count": overdue_invoice_count,
            "debt_management": debt_management.payload,
            "outstanding_balance": debt_management.outstanding_balance.round_cents().normalize().to_string(),
            "base_data_missing_fields": base_data_missing_fields,
            "blocking_reasons": blocking_reasons,
            "checks": checks,
            "consent_revocations": consent_revocations,
            "patient": {
                "id": patient_uuid,
                "patient_id": patient_pid,
                "name": patient_name,
                "birth_date": birth_date,
                "gender": gender,
                "phone_primary": phone_primary,
                "email": email,
                "residence_country": residence_country,
                "address_country": address_country,
                "languages": languages,
            },
            "legal_status": {
                "dsgvo_signed": dsgvo_signed,
                "confidentiality_release_signed": confidentiality_release_signed,
                "identity_verified": identity_verified,
                "compliance_completed": compliance_completed,
                "contract_status": stored_contract_status,
            },
            "document_alerts": document_alerts_payload,
            "latest_framework_contract": latest_framework_contract,
        }),
    }))
}

pub(super) async fn get_patient_document_alerts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
        Role::Interpreter,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let visible_document_ids =
        load_staff_visible_patient_document_ids(&state, &auth, patient_uuid, false).await?;
    let summary = evaluate_patient_document_alerts(
        &state,
        patient_uuid,
        matches!(
            auth.role,
            Role::Interpreter | Role::TeamleadInterpreter | Role::Billing
        )
        .then_some(&visible_document_ids),
    )
    .await?;
    let mut payload = patient_document_alerts_payload(&summary);
    retain_visible_document_alert_matches(&mut payload, &visible_document_ids);
    Ok(Json(payload))
}

pub(super) async fn get_patient_recheck(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::InvoicesView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let Some(readiness) = load_patient_recheck_readiness(&state, patient_uuid).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    };

    state.audit_sender.try_send(audit::domain_event(
        "view_patient_recheck",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "can_create_order": readiness.can_create_order,
            "blocking_reasons": readiness.blocking_reasons.clone(),
        }),
    ));

    Ok(Json(readiness.payload))
}
