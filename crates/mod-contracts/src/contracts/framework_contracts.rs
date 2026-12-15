use super::*;

pub(super) fn is_valid_contract_status(value: &str) -> bool {
    matches!(value, "draft" | "sent" | "signed" | "terminated")
}

pub(super) fn contract_status_rollback_blocked(
    current: &str,
    next: &str,
    _running_orders: i64,
) -> bool {
    current == "signed" && matches!(next, "draft" | "sent")
}

pub(super) fn changed_signed_contract_fields(
    stored: &FrameworkContractTerms,
    requested: &FrameworkContractTerms,
) -> Vec<&'static str> {
    let minute = |value: DateTime<Utc>| value.timestamp().div_euclid(60);
    let mut changed = Vec::new();
    if requested
        .signed_at
        .is_some_and(|value| stored.signed_at.map(minute) != Some(minute(value)))
    {
        changed.push("signed_at");
    }
    if requested.valid_from.is_some() && requested.valid_from != stored.valid_from {
        changed.push("valid_from");
    }
    if requested.valid_to.is_some() && requested.valid_to != stored.valid_to {
        changed.push("valid_to");
    }
    if requested.conditions.is_some() && requested.conditions != stored.conditions {
        changed.push("conditions");
    }
    changed
}

pub(super) fn patient_contract_status(framework_status: &str) -> &str {
    match framework_status {
        "draft" => "not_started",
        status => status,
    }
}

pub async fn effective_patient_contract_status<'e, E>(
    executor: E,
    patient_id: Uuid,
) -> Result<Option<String>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let framework_status = sqlx::query_scalar::<_, String>(
        r#"SELECT status
           FROM framework_contracts
           WHERE patient_id = $1
           ORDER BY CASE status
                      WHEN 'signed' THEN 0
                      WHEN 'sent' THEN 1
                      WHEN 'draft' THEN 2
                      WHEN 'terminated' THEN 3
                      ELSE 4
                    END,
                    updated_at DESC,
                    created_at DESC,
                    id DESC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_optional(executor)
    .await?;

    Ok(framework_status.map(|status| patient_contract_status(&status).to_string()))
}

pub async fn sync_patient_contract_status_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let Some(status) = effective_patient_contract_status(&mut **tx, patient_id).await? else {
        return Ok(None);
    };

    sqlx::query(
        r#"UPDATE patients
           SET legal_status = jsonb_set(
                   COALESCE(legal_status, '{}'::jsonb),
                   '{contract_status}',
                   to_jsonb($2::text),
                   true
               ),
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(&status)
    .execute(&mut **tx)
    .await?;

    Ok(Some(status))
}

pub(super) const PROOF_REQUIRED_SIGNATURE_KINDS: [&str; 5] = [
    "dsgvo",
    "confidentiality_release",
    "framework_contract",
    "enhanced_due_diligence",
    "cost_coverage_declaration",
];

pub(super) const PROOF_REQUIRED_SIGNATURE_TEMPLATES: [&str; 14] = [
    "privacy_consents",
    "consent_data_release",
    "consent_data_release_child",
    "consent_data_release_single",
    "confidentiality_release",
    "framework_contract",
    "enhanced_due_diligence",
    "cost_coverage_declaration",
    "lead_self_disclosure",
    "single_order",
    "order_cost_estimate",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
];

pub fn mark_signed_needs_proof(
    kind: &str,
    generated_template_id: Option<&str>,
    already_signed: bool,
) -> bool {
    let Some(template) = generated_template_id
        .map(str::trim)
        .filter(|template| !template.is_empty())
    else {
        return false;
    };
    !already_signed
        && (PROOF_REQUIRED_SIGNATURE_KINDS.contains(&kind)
            || PROOF_REQUIRED_SIGNATURE_TEMPLATES.contains(&template))
}

pub fn signature_proof_required_response() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "signature_evidence_required",
        "A generated document counts as signed only with the scan of the signed copy (paper signature) or an electronic signature",
    )
}

pub(super) async fn framework_contract_has_signed_document(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    contract_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM framework_contracts fc
               JOIN documents d
                 ON (fc.patient_id IS NOT NULL AND d.patient_id = fc.patient_id)
                 OR (fc.lead_id IS NOT NULL AND d.lead_id = fc.lead_id)
                 OR d.order_id IN (SELECT o.id FROM orders o WHERE o.contract_id = fc.id)
               WHERE fc.id = $1
                 AND d.signed_at IS NOT NULL
                 AND d.status <> 'archived'
                 AND d.file_deleted_at IS NULL
                 AND d.created_at >= fc.created_at
                 -- one naming a parent who no longer contracts proves nothing
                 AND document_terms_current(d.id) IS NOT FALSE
                 AND (d.generated_template_id = 'framework_contract'
                      OR d.art = 'framework_contract'
                      OR d.compliance_kind = 'framework_contract')
           )"#,
    )
    .bind(contract_id)
    .fetch_one(&mut **tx)
    .await
}

pub(super) async fn framework_contract_has_blocking_document(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    contract_id: Uuid,
) -> Result<bool, sqlx::Error> {
    if framework_contract_has_signed_document(tx, contract_id).await? {
        return Ok(true);
    }
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM framework_contracts fc
               JOIN documents d
                 ON (fc.patient_id IS NOT NULL AND d.patient_id = fc.patient_id)
                 OR (fc.lead_id IS NOT NULL AND d.lead_id = fc.lead_id)
                 OR d.order_id IN (SELECT o.id FROM orders o WHERE o.contract_id = fc.id)
               JOIN document_signature_requests r
                 ON r.source_document_id = d.id
                 OR EXISTS (
                     SELECT 1
                     FROM document_signature_members m
                     WHERE m.request_id = r.id
                       AND m.document_id = d.id
                 )
               WHERE fc.id = $1
                 AND d.status <> 'archived'
                 AND d.file_deleted_at IS NULL
                 AND d.created_at >= fc.created_at
                 AND document_terms_current(d.id) IS NOT FALSE
                 AND (d.generated_template_id = 'framework_contract'
                      OR d.art = 'framework_contract'
                      OR d.compliance_kind = 'framework_contract')
                 AND r.status IN ('submitting', 'submission_unknown', 'pending', 'needs_review', 'completed')
           )"#,
    )
    .bind(contract_id)
    .fetch_one(&mut **tx)
    .await
}

pub(super) fn can_delete_framework_contract(role: Role) -> bool {
    role.can(Capability::ContractsTerminate)
}

pub(super) fn framework_contract_delete_blocker(
    status: &str,
    has_signed_at: bool,
    has_orders: bool,
    has_settlements: bool,
    has_blocking_document: bool,
) -> Option<(&'static str, &'static str)> {
    if status != "draft" || has_signed_at {
        return Some((
            "framework_contract_delete_status_blocked",
            "Only unsigned draft framework contracts can be deleted",
        ));
    }
    if has_orders {
        return Some((
            "framework_contract_has_linked_orders",
            "A framework contract linked to orders cannot be deleted",
        ));
    }
    if has_settlements {
        return Some((
            "framework_contract_has_linked_orders",
            "A framework contract linked to termination settlements cannot be deleted",
        ));
    }
    if has_blocking_document {
        return Some((
            "framework_contract_has_signed_document",
            "A framework contract with a signed or pending signature document cannot be deleted",
        ));
    }
    None
}

pub(super) async fn load_contract_subject(
    state: &AppState,
    contract_id: Uuid,
) -> Result<Option<access::RecordSubject>, axum::response::Response> {
    let row = sqlx::query("SELECT patient_id, lead_id FROM framework_contracts WHERE id = $1")
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, contract_id = %contract_id, "load contract patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate framework contract",
            )
        })?;

    let Some(row) = row else {
        return Ok(None);
    };
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    access::RecordSubject::from_ids(patient_id, lead_id)
        .map(Some)
        .map_err(|error| {
            tracing::error!(?error, contract_id = %contract_id, "invalid framework contract subject");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Framework contract has invalid subject",
            )
        })
}

pub(super) async fn load_contract_detail(
    state: &AppState,
    contract_id: Uuid,
    auth: &AuthUser,
    deps: &impl ContractsDeps,
) -> Result<Option<Value>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT fc.id, fc.patient_id, fc.lead_id, fc.contract_number, fc.status, fc.signed_at,
                  fc.valid_from, fc.valid_to, fc.conditions, fc.client_reference,
                  fc.created_at, fc.updated_at,
                  fc.terminated_at, fc.termination_reason,
                  terminator.name AS terminated_by_name,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM framework_contracts fc
           LEFT JOIN patients p ON p.id = fc.patient_id
           LEFT JOIN leads l ON l.id = fc.lead_id
           LEFT JOIN users terminator ON terminator.id = fc.terminated_by
           WHERE fc.id = $1"#,
    )
    .bind(contract_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, contract_id = %contract_id, "load contract detail");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load framework contract",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let subject = access::RecordSubject::from_ids(
        row.try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default(),
    )
    .map_err(|error| {
        tracing::error!(?error, contract_id = %contract_id, "invalid framework contract subject");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Framework contract has invalid subject",
        )
    })?;
    ensure_subject_access(state, auth, subject, deps).await?;

    Ok(Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "patient_id": subject.patient_id(),
        "lead_id": subject.lead_id(),
        "patient_name": format!(
            "{} {}",
            row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
            row.try_get::<String, _>("subject_last_name").unwrap_or_default()
        ).trim().to_string(),
        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
        "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "signed_at": row.try_get::<Option<DateTime<Utc>>, _>("signed_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "valid_from": row.try_get::<Option<NaiveDate>, _>("valid_from").unwrap_or_default().map(|v| v.to_string()),
        "valid_to": row.try_get::<Option<NaiveDate>, _>("valid_to").unwrap_or_default().map(|v| v.to_string()),
        "conditions": row.try_get::<Option<Value>, _>("conditions").unwrap_or_default(),
        "client_reference": row.try_get::<Option<String>, _>("client_reference").unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "terminated_at": row.try_get::<Option<DateTime<Utc>>, _>("terminated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "termination_reason": row.try_get::<Option<String>, _>("termination_reason").unwrap_or_default(),
        "terminated_by_name": row.try_get::<Option<String>, _>("terminated_by_name").unwrap_or_default(),
    })))
}

pub(super) async fn list_framework_contracts<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListFrameworkContractsQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(ref status) = query.status
        && !is_valid_contract_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());

    match sqlx::query(
        r#"SELECT fc.id, fc.patient_id, fc.lead_id, fc.contract_number, fc.status, fc.signed_at,
                  fc.valid_from, fc.valid_to, fc.conditions, fc.client_reference,
                  fc.created_at, fc.updated_at,
                  fc.terminated_at, fc.termination_reason,
                  terminator.name AS terminated_by_name,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM framework_contracts fc
           LEFT JOIN patients p ON p.id = fc.patient_id
           LEFT JOIN leads l ON l.id = fc.lead_id
           LEFT JOIN users terminator ON terminator.id = fc.terminated_by
           WHERE ($1::text = '%%'
                    OR de_normalize(concat_ws(' ',
                         fc.contract_number,
                         p.first_name, p.last_name, p.patient_id,
                         p.email, p.phone_primary, p.phone_secondary,
                         p.insurance_number, p.insurance_provider,
                         l.first_name, l.last_name, l.email, l.phone
                       )) LIKE de_normalize($1)
                    OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                        AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary, l.phone)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%'))
             AND ($2::uuid IS NULL OR fc.patient_id = $2)
             AND ($3::uuid IS NULL OR fc.lead_id = $3)
             AND ($4::text IS NULL OR fc.status = $4)
           ORDER BY fc.created_at DESC
           LIMIT 200"#,
    )
    .bind(search_pattern)
    .bind(query.patient_id)
    .bind(query.lead_id)
    .bind(query.status)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let subject = match access::RecordSubject::from_ids(
                    row.try_get::<Option<Uuid>, _>("patient_id")
                        .unwrap_or_default(),
                    row.try_get::<Option<Uuid>, _>("lead_id")
                        .unwrap_or_default(),
                ) {
                    Ok(subject) => subject,
                    Err(error) => {
                        tracing::error!(?error, "invalid framework contract subject in list");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Framework contract has invalid subject",
                        );
                    }
                };
                match subject {
                    access::RecordSubject::Patient(patient_id) => {
                        match can_access_patient(&state, &auth, patient_id, &deps).await {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(resp) => return resp,
                        }
                    }
                    access::RecordSubject::Lead(_) => {
                        if !auth.can(Capability::LeadsView) {
                            continue;
                        }
                    }
                }

                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "patient_name": format!(
                        "{} {}",
                        row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                        row.try_get::<String, _>("subject_last_name").unwrap_or_default()
                    ).trim().to_string(),
                    "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                    "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "signed_at": row.try_get::<Option<DateTime<Utc>>, _>("signed_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "valid_from": row.try_get::<Option<NaiveDate>, _>("valid_from").unwrap_or_default().map(|v| v.to_string()),
                    "valid_to": row.try_get::<Option<NaiveDate>, _>("valid_to").unwrap_or_default().map(|v| v.to_string()),
                    "conditions": row.try_get::<Option<Value>, _>("conditions").unwrap_or_default(),
                    "client_reference": row.try_get::<Option<String>, _>("client_reference").unwrap_or_default(),
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "terminated_at": row.try_get::<Option<DateTime<Utc>>, _>("terminated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "termination_reason": row.try_get::<Option<String>, _>("termination_reason").unwrap_or_default(),
                    "terminated_by_name": row.try_get::<Option<String>, _>("terminated_by_name").unwrap_or_default(),
                }));
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list framework contracts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list framework contracts",
            )
        }
    }
}

pub(super) async fn create_framework_contract<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateFrameworkContractRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let patient_id =
        match parse_optional_subject_uuid(body.patient_id.as_deref(), "Invalid patient") {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
    let lead_id = match parse_optional_subject_uuid(body.lead_id.as_deref(), "Invalid lead") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let subject = match access::RecordSubject::from_ids(patient_id, lead_id) {
        Ok(subject) => subject,
        Err(access::RecordSubjectError::Missing) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Patient or lead is required",
            );
        }
        Err(access::RecordSubjectError::Ambiguous) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Contract cannot belong to patient and lead at the same time",
            );
        }
    };

    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return resp;
    }

    let status = body.status.unwrap_or_else(|| "draft".to_string());
    if !is_valid_contract_status(&status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    if status == "terminated" {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_cannot_start_terminated",
            "A new framework contract cannot start terminated",
        );
    }
    if status == "signed" {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_signature_evidence_required",
            "A framework contract becomes signed only through its signed document (QES or signed scan); create it as draft or sent",
        );
    }

    let signed_at = match parse_optional_datetime(body.signed_at.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Some(refused) = signed_at.and_then(future_signed_at_refusal) {
        return refused;
    }
    let valid_from = match parse_optional_date(body.valid_from.as_deref()) {
        Ok(value) => Some(value.unwrap_or_else(gmed_doc_engine::app_time::today)),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let valid_to: Option<NaiveDate> = None;
    let client_reference = body
        .client_reference
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let conditions = body.conditions.unwrap_or(Value::Null);

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin framework contract transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create contract",
            );
        }
    };

    match deps
        .contract_subject_details_missing(&mut tx, subject.lead_id(), subject.patient_id(), None)
        .await
    {
        Ok(missing) if !missing.is_empty() => {
            return deps.contract_details_incomplete(&missing);
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(error = %error, "validate contracting representatives");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to check representatives",
            );
        }
    }

    let seq: i64 = match sqlx::query_scalar("SELECT nextval('contract_number_seq')")
        .fetch_one(&mut *tx)
        .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "contract sequence");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create contract",
            );
        }
    };

    if status == "signed"
        && let Some(lead_id) = subject.lead_id()
        && let Err(response) = deps
            .check_contract_agency_signature(&mut tx, None, Some(lead_id))
            .await
    {
        return response;
    }
    let contract_number = gen_contract_number(seq);
    let signed_at = if status == "signed" && signed_at.is_none() {
        Some(Utc::now())
    } else {
        signed_at
    };

    match sqlx::query(
        r#"INSERT INTO framework_contracts (
                patient_id, lead_id, contract_number, signed_at, valid_from, valid_to,
                conditions, status, created_by, client_reference
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10
           )
           ON CONFLICT DO NOTHING
           RETURNING id, created_at, updated_at"#,
    )
    .bind(subject.patient_id())
    .bind(subject.lead_id())
    .bind(contract_number.clone())
    .bind(signed_at)
    .bind(valid_from)
    .bind(valid_to)
    .bind(conditions)
    .bind(status.clone())
    .bind(auth.user_id)
    .bind(client_reference.as_deref())
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => {
            let contract_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let patient_contract_status = if let Some(patient_id) = subject.patient_id() {
                match sync_patient_contract_status_tx(&mut tx, patient_id).await {
                    Ok(status) => status,
                    Err(e) => {
                        tracing::error!(error = %e, patient_id = %patient_id, contract_id = %contract_id, "sync patient contract status after contract creation");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to create contract",
                        );
                    }
                }
            } else {
                None
            };
            if let Err(e) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "create_framework_contract",
                    Some(auth.user_id),
                    "framework_contract",
                    Some(contract_id),
                    serde_json::json!({
                        "contract_number": contract_number,
                        "patient_id": subject.patient_id(),
                        "lead_id": subject.lead_id(),
                        "status": status,
                        "patient_contract_status": patient_contract_status,
                    }),
                ),
            )
            .await
            {
                tracing::error!(error = %e, contract_id = %contract_id, "audit framework contract creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create contract",
                );
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, contract_id = %contract_id, "commit framework contract creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create contract",
                );
            }
            gmed_server_core::realtime::publish_contract_event(
                &state,
                Some(auth.user_id),
                "framework_contract.created",
                contract_id,
                serde_json::json!({
                    "contract_number": contract_number.clone(),
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "status": status.clone(),
                }),
            )
            .await;

            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "id": contract_id,
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "contract_number": contract_number,
                    "status": status,
                    "signed_at": signed_at.map(|v| v.to_rfc3339()),
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                })),
            )
                .into_response()
        }
        Ok(None) => {
            let Some(client_reference) = client_reference else {
                tracing::error!(patient_id = ?subject.patient_id(), lead_id = ?subject.lead_id(), "contract insert returned no row without a client reference");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create contract",
                );
            };
            match sqlx::query(
                r#"SELECT id, contract_number, status, signed_at, created_at, updated_at
                   FROM framework_contracts
                   WHERE patient_id IS NOT DISTINCT FROM $1
                     AND lead_id IS NOT DISTINCT FROM $2
                     AND client_reference = $3"#,
            )
            .bind(subject.patient_id())
            .bind(subject.lead_id())
            .bind(&client_reference)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(Some(row)) => {
                    let contract_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
                    if let Some(patient_id) = subject.patient_id()
                        && let Err(e) = sync_patient_contract_status_tx(&mut tx, patient_id).await
                    {
                        tracing::error!(error = %e, patient_id = %patient_id, contract_id = %contract_id, "sync patient contract status on idempotent replay");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to create contract",
                        );
                    }
                    if let Err(e) = tx.commit().await {
                        tracing::error!(error = %e, contract_id = %contract_id, "commit idempotent framework contract replay");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to create contract",
                        );
                    }
                    Json(serde_json::json!({
                        "id": contract_id,
                        "patient_id": subject.patient_id(),
                        "lead_id": subject.lead_id(),
                        "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "signed_at": row.try_get::<Option<DateTime<Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "client_reference": client_reference,
                        "idempotent_replay": true,
                    }))
                    .into_response()
                }
                Ok(None) => {
                    tracing::error!(patient_id = ?subject.patient_id(), lead_id = ?subject.lead_id(), client_reference = %client_reference, "idempotent contract missing after conflict");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to create contract",
                    )
                }
                Err(e) => {
                    tracing::error!(error = %e, patient_id = ?subject.patient_id(), lead_id = ?subject.lead_id(), client_reference = %client_reference, "load idempotent contract");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to create contract",
                    )
                }
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "create framework contract");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create contract",
            )
        }
    }
}

pub(super) async fn get_framework_contract<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match load_contract_detail(&state, contract_id, &auth, &deps).await {
        Ok(Some(body)) => Json(body).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn delete_framework_contract<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_delete_framework_contract(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return response;
    }

    let failed = |error: sqlx::Error, step: &'static str| {
        tracing::error!(%error, %contract_id, step, "delete framework contract");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete framework contract",
        )
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin transaction"),
    };

    let contract = match sqlx::query(
        r#"SELECT patient_id, lead_id, contract_number, status, signed_at, created_by
           FROM framework_contracts
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(contract_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(error) => return failed(error, "lock contract"),
    };

    let patient_id = contract
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = contract
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    let contract_number = contract
        .try_get::<String, _>("contract_number")
        .unwrap_or_default();
    let status = contract.try_get::<String, _>("status").unwrap_or_default();
    let signed_at = contract
        .try_get::<Option<DateTime<Utc>>, _>("signed_at")
        .unwrap_or_default();
    let created_by = contract
        .try_get::<Option<Uuid>, _>("created_by")
        .unwrap_or_default();

    let has_orders = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE contract_id = $1)",
    )
    .bind(contract_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return failed(error, "check linked orders"),
    };
    let has_settlements = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM order_termination_settlements WHERE contract_id = $1)",
    )
    .bind(contract_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return failed(error, "check linked settlements"),
    };
    let has_blocking_document =
        match framework_contract_has_blocking_document(&mut tx, contract_id).await {
            Ok(value) => value,
            Err(error) => return failed(error, "check contract documents"),
        };

    if let Some((code, message)) = framework_contract_delete_blocker(
        &status,
        signed_at.is_some(),
        has_orders,
        has_settlements,
        has_blocking_document,
    ) {
        return coded_err(StatusCode::CONFLICT, code, message);
    }

    if let Err(error) = sqlx::query("DELETE FROM framework_contracts WHERE id = $1")
        .bind(contract_id)
        .execute(&mut *tx)
        .await
    {
        if error
            .as_database_error()
            .and_then(|database| database.code())
            .is_some_and(|code| code == "23503")
        {
            return coded_err(
                StatusCode::CONFLICT,
                "framework_contract_has_linked_orders",
                "A framework contract linked to orders cannot be deleted",
            );
        }
        return failed(error, "delete row");
    }

    if let Some(pid) = patient_id
        && let Err(error) = sync_patient_contract_status_tx(&mut tx, pid).await
    {
        return failed(error, "sync patient contract status");
    }

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "delete_framework_contract",
            Some(auth.user_id),
            "framework_contract",
            Some(contract_id),
            json!({
                "contract_number": contract_number,
                "patient_id": patient_id,
                "lead_id": lead_id,
                "status": status,
            }),
        ),
    )
    .await
    {
        return failed(error, "write audit");
    }

    if let Err(error) = tx.commit().await {
        return failed(error, "commit transaction");
    }

    gmed_server_core::realtime::publish_deleted_contract_event(
        &state,
        Some(auth.user_id),
        contract_id,
        patient_id,
        created_by,
        json!({ "contract_number": contract_number }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn set_framework_contract_party<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    Json(body): Json<SetFrameworkContractPartyRequest>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to set contracting party";
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Some(kind) = body.contracting_party.as_deref()
        && !gmed_ops_core::contracting_party::is_valid_party_kind(kind)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid contracting party",
        );
    }
    if body.contracting_relation_ids.len() > 4 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many legal representatives",
        );
    }
    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return resp;
    }
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %contract_id, "begin contracting party transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let current = match sqlx::query(
        r#"SELECT patient_id, status, contracting_party, contracting_relation_ids
           FROM framework_contracts WHERE id = $1 FOR UPDATE"#,
    )
    .bind(contract_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(error) => {
            tracing::error!(%error, %contract_id, "lock framework contract party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let status = current.try_get::<String, _>("status").unwrap_or_default();
    if status == "terminated" {
        return coded_err(
            StatusCode::CONFLICT,
            "framework_contract_terminated_locked",
            "A terminated framework contract cannot be changed",
        );
    }
    if status == "signed" {
        return coded_err(
            StatusCode::CONFLICT,
            "framework_contract_signed_locked",
            "A signed framework contract cannot change its contracting party",
        );
    }
    if !body.contracting_relation_ids.is_empty() {
        let Some(patient_id) = patient_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Legal representatives must be relations of the patient",
            );
        };
        match sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM patient_relations WHERE patient_id = $1 AND id = ANY($2)",
        )
        .bind(patient_id)
        .bind(&body.contracting_relation_ids)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(found) if found == body.contracting_relation_ids.len() as i64 => {}
            Ok(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Legal representatives must be relations of the patient",
                );
            }
            Err(error) => {
                tracing::error!(%error, %contract_id, "validate contracting relations");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE framework_contracts
           SET contracting_party = $2, contracting_relation_ids = $3
           WHERE id = $1"#,
    )
    .bind(contract_id)
    .bind(&body.contracting_party)
    .bind(&body.contracting_relation_ids)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %contract_id, "set framework contract party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let event = audit::domain_diff_event(
        "set_framework_contract_party",
        Some(auth.user_id),
        "framework_contract",
        Some(contract_id),
        json!({
            "contracting_party": current.try_get::<Option<String>, _>("contracting_party").unwrap_or_default(),
            "contracting_relation_ids": current.try_get::<Vec<Uuid>, _>("contracting_relation_ids").unwrap_or_default(),
        }),
        json!({
            "contracting_party": body.contracting_party,
            "contracting_relation_ids": body.contracting_relation_ids,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %contract_id, "audit framework contract party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let party_json = if let Some(patient_id) = patient_id {
        match gmed_ops_core::contracting_party::resolve(
            &mut transaction,
            patient_id,
            None,
            Some(contract_id),
            gmed_doc_engine::app_time::today(),
        )
        .await
        {
            Ok(party) => party.to_json(),
            Err(error) => {
                tracing::error!(%error, %contract_id, "resolve framework contract party");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else {
        json!({
            "kind": body.contracting_party,
            "explicit": body.contracting_party.is_some(),
            "representatives": [],
        })
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %contract_id, "commit framework contract party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    Json(json!({ "contract_id": contract_id, "contracting_party": party_json })).into_response()
}

pub(super) async fn update_framework_contract_status<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    Json(body): Json<UpdateFrameworkContractStatusRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if !is_valid_contract_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    if body.status == "terminated" {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_use_terminate",
            "Use the terminate action to end a framework contract",
        );
    }

    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return resp;
    }

    match sqlx::query_scalar::<_, String>("SELECT status FROM framework_contracts WHERE id = $1")
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(current)) if current == "terminated" => {
            return coded_err(
                StatusCode::CONFLICT,
                "framework_contract_terminated_locked",
                "A terminated framework contract cannot be changed",
            );
        }
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "load framework contract status");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            );
        }
    }

    let requested_signed_at = match parse_optional_datetime(body.signed_at.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Some(refused) = requested_signed_at.and_then(future_signed_at_refusal) {
        return refused;
    }
    let requested_valid_from = match parse_optional_date(body.valid_from.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let requested_valid_to = match parse_optional_date(body.valid_to.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "begin framework contract status transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            );
        }
    };

    let locked = match sqlx::query(
        r#"SELECT contract.status, contract.signed_at, contract.valid_from,
                  contract.valid_to, contract.conditions,
                  (SELECT COUNT(*) FROM orders o
                    WHERE o.contract_id = contract.id
                      AND o.status IN ('active', 'paused', 'completed')) AS running_orders
           FROM framework_contracts contract
           WHERE contract.id = $1
           FOR UPDATE OF contract"#,
    )
    .bind(contract_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "lock framework contract status");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            );
        }
    };
    let previous_status: String = locked.try_get("status").unwrap_or_default();
    let running_orders: i64 = locked.try_get("running_orders").unwrap_or(0);
    let stored_terms = FrameworkContractTerms {
        signed_at: locked.try_get("signed_at").unwrap_or_default(),
        valid_from: locked.try_get("valid_from").unwrap_or_default(),
        valid_to: locked.try_get("valid_to").unwrap_or_default(),
        conditions: locked.try_get("conditions").unwrap_or_default(),
    };
    let requested_terms = FrameworkContractTerms {
        signed_at: requested_signed_at,
        valid_from: requested_valid_from,
        valid_to: requested_valid_to,
        conditions: body.conditions,
    };
    let already_signed = previous_status == "signed" && body.status == "signed";
    if already_signed {
        let changed = changed_signed_contract_fields(&stored_terms, &requested_terms);
        if !changed.is_empty() {
            return coded_err(
                StatusCode::CONFLICT,
                "framework_contract_signed_locked",
                &format!(
                    "A signed framework contract cannot be changed ({})",
                    changed.join(", ")
                ),
            );
        }
    }
    let written_terms = if already_signed {
        FrameworkContractTerms {
            signed_at: None,
            valid_from: None,
            valid_to: None,
            conditions: None,
        }
    } else {
        FrameworkContractTerms {
            signed_at: requested_terms
                .signed_at
                .or_else(|| (body.status == "signed").then(Utc::now)),
            ..requested_terms
        }
    };
    let signed_at = if already_signed {
        stored_terms.signed_at
    } else {
        written_terms.signed_at
    };
    let terms_after = FrameworkContractTerms {
        signed_at: written_terms.signed_at.or(stored_terms.signed_at),
        valid_from: written_terms.valid_from.or(stored_terms.valid_from),
        valid_to: written_terms.valid_to.or(stored_terms.valid_to),
        conditions: written_terms
            .conditions
            .clone()
            .or_else(|| stored_terms.conditions.clone()),
    };
    if contract_status_rollback_blocked(&previous_status, &body.status, running_orders) {
        return coded_err(
            StatusCode::CONFLICT,
            "framework_contract_signed_locked",
            "A signed framework contract cannot go back to draft or sent; terminate it and create a new contract instead",
        );
    }
    if body.status == "signed"
        && previous_status != "signed"
        && let Err(response) = deps
            .check_contract_agency_signature(&mut tx, Some(contract_id), None)
            .await
    {
        return response;
    }
    if body.status == "signed" && previous_status != "signed" {
        match framework_contract_has_signed_document(&mut tx, contract_id).await {
            Ok(true) => {}
            Ok(false) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "framework_contract_signature_evidence_required",
                    "A framework contract becomes signed only through its signed document (QES or signed scan)",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, contract_id = %contract_id, "check signed framework contract document");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update framework contract",
                );
            }
        }
    }

    match sqlx::query(
        r#"UPDATE framework_contracts
           SET status = $2,
               signed_at = COALESCE($3, signed_at),
               valid_from = COALESCE($4, valid_from),
               valid_to = COALESCE($5, valid_to),
               conditions = COALESCE($6, conditions)
           WHERE id = $1 AND status <> 'terminated'"#,
    )
    .bind(contract_id)
    .bind(body.status.clone())
    .bind(written_terms.signed_at)
    .bind(written_terms.valid_from)
    .bind(written_terms.valid_to)
    .bind(written_terms.conditions)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let patient_contract_status = if let Some(patient_id) = subject.patient_id() {
                match sync_patient_contract_status_tx(&mut tx, patient_id).await {
                    Ok(status) => status,
                    Err(e) => {
                        tracing::error!(error = %e, patient_id = %patient_id, contract_id = %contract_id, "sync patient contract status after contract update");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update framework contract",
                        );
                    }
                }
            } else {
                None
            };
            let realtime_payload = serde_json::json!({
                "status": body.status,
                "signed_at": signed_at.map(|v| v.to_rfc3339()),
                "patient_contract_status": patient_contract_status,
            });
            let mut audit_context = realtime_payload.clone();
            audit_context["previous_status"] = serde_json::json!(previous_status);
            audit_context["terms_before"] = stored_terms.to_json();
            audit_context["terms_after"] = terms_after.to_json();
            if let Err(e) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "update_framework_contract_status",
                    Some(auth.user_id),
                    "framework_contract",
                    Some(contract_id),
                    audit_context,
                ),
            )
            .await
            {
                tracing::error!(error = %e, contract_id = %contract_id, "audit framework contract status update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update framework contract",
                );
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, contract_id = %contract_id, "commit framework contract status update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update framework contract",
                );
            }
            gmed_server_core::realtime::publish_contract_event(
                &state,
                Some(auth.user_id),
                "framework_contract.status_changed",
                contract_id,
                realtime_payload,
            )
            .await;

            match load_contract_detail(&state, contract_id, &auth, &deps).await {
                Ok(Some(value)) => Json(value).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => {
            tracing::error!(error = %e, "update framework contract");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            )
        }
    }
}

pub(super) async fn terminate_framework_contract<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    Json(body): Json<TerminateFrameworkContractRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ContractsTerminate) {
        return resp;
    }
    let reason = body.reason.as_deref().map(str::trim).unwrap_or_default();
    let reason_len = reason.chars().count();
    if !(3..=1000).contains(&reason_len) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "termination_reason_length",
            "A termination reason of 3 to 1000 characters is required",
        );
    }

    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, contract_id = %contract_id, "terminate framework contract");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to terminate framework contract",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let status = match sqlx::query_scalar::<_, String>(
        "SELECT status FROM framework_contracts WHERE id = $1 FOR UPDATE",
    )
    .bind(contract_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(status)) => status,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => return failed(e),
    };
    if !matches!(status.as_str(), "signed" | "sent") {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_not_terminable",
            "Only a signed or sent framework contract can be terminated",
        );
    }

    let mut terminated_orders =
        match termination_settlements::terminate_open_orders_tx(&mut tx, contract_id, auth.user_id)
            .await
        {
            Ok(value) => value,
            Err(e) => return failed(e),
        };
    let mut checklist_changes = Vec::new();
    for order in &mut terminated_orders {
        let order_id = order.order_id();
        match gmed_mod_concierge::workflow_checklists::resolve_items_of_cancelled_order_in_tx(
            &mut tx,
            order_id,
            auth.user_id,
        )
        .await
        {
            Ok(changes) => checklist_changes.extend(changes),
            Err(e) => return failed(e),
        }
        order.cancelled_appointment_ids = match deps
            .cancel_open_order_appointments_in_tx(&mut tx, order_id, auth.user_id)
            .await
        {
            Ok(cancelled) => cancelled,
            Err(resp) => return resp,
        };
        order.rejected_amendment_ids = match sqlx::query_scalar::<_, Uuid>(
            r#"UPDATE order_amendments
               SET status = 'rejected', decided_by = $2, decided_at = now(), decision_note = $3
               WHERE order_id = $1 AND status = 'pending'
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(auth.user_id)
        .bind(format!("Rahmenvertrag gekündigt: {reason}"))
        .fetch_all(&mut *tx)
        .await
        {
            Ok(ids) => ids,
            Err(e) => return failed(e),
        };
    }
    let detached_drafts =
        match termination_settlements::detach_draft_orders_tx(&mut tx, contract_id).await {
            Ok(value) => value,
            Err(e) => return failed(e),
        };
    if let Err(e) = termination_settlements::audit_termination_tx(
        &mut tx,
        auth.user_id,
        contract_id,
        &terminated_orders,
        &detached_drafts,
    )
    .await
    {
        return failed(e);
    }

    if let Err(e) = sqlx::query(
        r#"UPDATE framework_contracts
           SET status = 'terminated',
               terminated_at = now(),
               terminated_by = $2,
               termination_reason = $3
           WHERE id = $1"#,
    )
    .bind(contract_id)
    .bind(auth.user_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    {
        return failed(e);
    }
    let patient_contract_status = match subject.patient_id() {
        Some(patient_id) => match sync_patient_contract_status_tx(&mut tx, patient_id).await {
            Ok(status) => status,
            Err(e) => return failed(e),
        },
        None => None,
    };

    let payload = json!({
        "status": "terminated",
        "previous_status": status,
        "reason": reason,
        "patient_contract_status": patient_contract_status,
    });
    let mut audit_events = vec![audit::domain_event(
        "terminate_framework_contract",
        Some(auth.user_id),
        "framework_contract",
        Some(contract_id),
        payload.clone(),
    )];
    for order in &terminated_orders {
        audit_events.extend(order.rejected_amendment_ids.iter().map(|amendment_id| {
            audit::domain_event(
                "reject_order_amendment",
                Some(auth.user_id),
                "order_amendment",
                Some(*amendment_id),
                json!({
                    "order_id": order.order_id(),
                    "previous_status": "pending",
                    "status": "rejected",
                    "cause": "contract_terminated",
                    "contract_id": contract_id,
                }),
            )
        }));
    }
    for event in &audit_events {
        if let Err(e) = audit::write_in_transaction(&mut tx, event).await {
            return failed(e);
        }
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }
    gmed_mod_concierge::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;

    gmed_server_core::realtime::publish_contract_event(
        &state,
        Some(auth.user_id),
        "framework_contract.status_changed",
        contract_id,
        payload,
    )
    .await;
    deps.publish_terminated_orders(&state, auth.user_id, contract_id, &terminated_orders)
        .await;
    termination_settlements::publish_detached_draft_orders(
        &state,
        auth.user_id,
        contract_id,
        &detached_drafts,
    )
    .await;

    match load_contract_detail(&state, contract_id, &auth, &deps).await {
        Ok(Some(mut value)) => {
            value["settlements"] = Value::Array(
                terminated_orders
                    .iter()
                    .map(termination_settlements::TerminatedOrder::summary_json)
                    .collect(),
            );
            value["detached_draft_orders"] = Value::Array(
                detached_drafts
                    .iter()
                    .map(termination_settlements::DetachedDraftOrder::summary_json)
                    .collect(),
            );
            Json(value).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn preview_framework_contract_termination<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ContractsTerminate) {
        return resp;
    }
    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_access(&state, &auth, subject, &deps).await {
        return resp;
    }
    match deps.preview_open_orders(&state, contract_id).await {
        Ok(open_orders) => Json(json!({
            "contract_id": contract_id,
            "open_orders": open_orders,
        }))
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "preview framework contract termination");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to preview framework contract termination",
            )
        }
    }
}
