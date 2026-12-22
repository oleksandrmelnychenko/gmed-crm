use super::*;

pub(super) async fn export_patient_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Query(query): Query<PatientExportQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }
    match crate::routes::patients::load_clinical_field_visibility(&state, &auth).await {
        Ok(visibility) if visibility.all_visible() => {}
        Ok(_) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let format = match parse_patient_export_format(query.format.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match export_patient_data_response(
        &state,
        patient_id,
        auth.user_id,
        format,
        PatientExportAudience::StaffHandler,
    )
    .await
    {
        Ok(response) => response,
        Err(resp) => resp,
    }
}

pub(super) async fn load_patient_export_chat_logins(
    state: &AppState,
    patient_id: Uuid,
) -> Result<(Vec<Uuid>, Vec<Value>), axum::response::Response> {
    let rows = require_patient_export_section(
        sqlx::query(
            r#"SELECT u.id, u.name,
                      pa.revoked_at IS NULL
                      -- Ever another record, an ended one too (F-017): an
                      -- untagged message may be about that other child.
                      AND NOT EXISTS (
                          SELECT 1 FROM patient_assignments other
                          WHERE other.user_id = u.id
                            AND other.patient_id <> $1
                      )
                      AND NOT EXISTS (
                          SELECT 1 FROM leads l
                          WHERE (l.portal_user_id = u.id
                                 OR EXISTS (
                                     SELECT 1 FROM lead_portal_access access
                                     WHERE access.lead_id = l.id
                                       AND access.user_id = u.id
                                       AND access.revoked_at IS NULL
                                 ))
                            AND l.qualification_status <> 'deleted'
                            AND l.converted_patient_id IS DISTINCT FROM $1
                            AND l.prospect_patient_id IS DISTINCT FROM $1
                            AND l.repeat_patient_id IS DISTINCT FROM $1
                      ) AS only_this_patient,
                      (SELECT count(*) FROM direct_messages dm
                       WHERE (dm.from_user = u.id OR dm.to_user = u.id)
                         AND dm.patient_id IS NULL) AS message_count
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $1
                 AND u.role = 'patient'"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "patient_users",
    )?;
    let mut logins = Vec::new();
    let mut manual_review = Vec::new();
    for row in rows {
        let user_id =
            require_patient_export_section(row.try_get::<Uuid, _>("id"), "patient_users_decode")?;
        if row.try_get::<bool, _>("only_this_patient").unwrap_or(false) {
            logins.push(user_id);
            continue;
        }
        let message_count = row.try_get::<i64, _>("message_count").unwrap_or(0);
        if message_count > 0 {
            manual_review.push(json!({
                "user_id": user_id,
                "user_name": row.try_get::<String, _>("name").unwrap_or_default(),
                "message_count": message_count,
            }));
        }
    }
    Ok((logins, manual_review))
}

pub(crate) async fn build_patient_export_payload(
    state: &AppState,
    patient_id: Uuid,
    actor_id: Uuid,
    audience: PatientExportAudience,
) -> Result<Value, axum::response::Response> {
    let patient = sqlx::query!(
        r#"SELECT id, patient_id, first_name, last_name, birth_date, gender, email,
                  phone_primary, phone_secondary, nationality, languages, functional_labels,
                  insurance_type, insurance_provider, insurance_number,
                  notes, is_active, created_at, updated_at
           FROM patients WHERE id = $1"#,
        patient_id
    )
    .fetch_optional(&state.db)
    .await;

    let patient = require_patient_export_section(patient, "patient")?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;
    let patient_residence = require_patient_export_section(
        sqlx::query_scalar::<_, Value>(
            r#"SELECT jsonb_build_object(
                   'address_supplement', address_supplement,
                   'address_street', address_street,
                   'address_zip', address_zip,
                   'address_city', address_city,
                   'address_country', address_country,
                   'residence_country', residence_country,
                   'citizenships', COALESCE(to_jsonb(citizenships), '[]'::jsonb))
               FROM patients WHERE id = $1"#,
        )
        .bind(patient_id)
        .fetch_one(&state.db)
        .await,
        "patient",
    )?;

    let portal_login = audience.portal_login(actor_id);
    let portal = portal_login.is_some();

    let appointments = require_patient_export_section(sqlx::query!(
        "SELECT id, title, date, time_start, time_end, appointment_type, status, location, notes, end_date FROM appointments WHERE patient_id = $1 ORDER BY date DESC",
        patient_id
    ).fetch_all(&state.db).await, "appointments")?;
    let unreleased_appointment_ids: std::collections::HashSet<Uuid> = if portal {
        require_patient_export_section(
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM appointments WHERE patient_id = $1 AND portal_released_at IS NULL",
            )
            .bind(patient_id)
            .fetch_all(&state.db)
            .await,
            "appointments",
        )?
        .into_iter()
        .collect()
    } else {
        std::collections::HashSet::new()
    };

    let cases =require_patient_export_section(sqlx::query(
        "SELECT id, case_id, status, hauptanfragegrund, intake_snapshot, notes, created_at FROM cases WHERE patient_id = $1 ORDER BY created_at DESC",
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await, "cases")?;

    let orders = require_patient_export_section(sqlx::query!(
        "SELECT id, order_number, phase, status, notes, created_at FROM orders WHERE patient_id = $1 ORDER BY created_at DESC",
        patient_id
    ).fetch_all(&state.db).await, "orders")?;

    let assignments = require_patient_export_section(sqlx::query!(
        r#"SELECT pa.user_id, u.name AS "user_name!", u.role AS "role!", pa.assigned_at
           FROM patient_assignments pa JOIN users u ON u.id = pa.user_id WHERE pa.patient_id = $1 AND pa.revoked_at IS NULL"#,
        patient_id
    ).fetch_all(&state.db).await, "assignments")?;

    let consents = require_patient_export_section(sqlx::query(
        r#"SELECT cr.id, cr.consent_type, cr.granted, cr.granted_at, cr.expires_at, cr.revoked_at,
                  cr.context, cr.created_at, u.name AS managed_by_name
           FROM consent_records cr
           JOIN users u ON u.id = cr.user_id
           WHERE cr.patient_id = $1
           ORDER BY cr.created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await, "consents")?;

    let documents = require_patient_export_section(
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT d.id, d.order_id, d.appointment_id, d.auto_name, d.original_filename, d.art,
                  d.category, d.status, d.visibility, d.is_medical, d.mime_type, d.file_size,
                  d.klinik, d.ursprung, d.notes, d.version_number, d.created_at, d.updated_at,
                  {} AS other_person
           FROM documents d
           WHERE d.patient_id = $1
             AND {}
           ORDER BY d.created_at DESC"#,
            other_person_document_sql(),
            export_documents_selection_sql()
        )))
        .bind(patient_id)
        .bind(portal_login)
        .bind(&PORTAL_EXPORT_CLOSED_TYPES[..])
        .fetch_all(&state.db)
        .await,
        "documents",
    )?;

    let invoices = require_patient_export_section(
        sqlx::query(
            r#"SELECT id, quote_id, order_id, invoice_number, invoice_type, status, issued_at,
                  due_date, total_net, total_vat, total_gross, paid_amount, paid_at,
                  line_items, notes, internal_note, created_at, updated_at,
                  portal_visible, hide_amounts_from_patient, line_items_visible_to_patient,
                  pdf_visible_to_patient
           FROM invoices
           WHERE patient_id = $1
             AND ($2::boolean = false OR (released_at IS NOT NULL AND portal_visible = true))
           ORDER BY issued_at DESC, created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "invoices",
    )?;

    let invoice_dunning_events = require_patient_export_section(
        sqlx::query(
            r#"SELECT ide.id, ide.invoice_id, ide.level, ide.note, ide.due_date_snapshot,
                  ide.balance_due, ide.sent_at, ide.created_at
           FROM invoice_dunning_events ide
           JOIN invoices i ON i.id = ide.invoice_id
           WHERE i.patient_id = $1
             AND ($2::boolean = false
                  OR (i.released_at IS NOT NULL AND i.portal_visible = true
                      AND i.hide_amounts_from_patient = false
                      AND i.pdf_visible_to_patient = true))
           ORDER BY ide.sent_at DESC, ide.created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "invoice_dunning_events",
    )?;

    let quotes = require_patient_export_section(
        sqlx::query(
            r#"SELECT q.id, q.order_id, q.quote_number, q.status, q.valid_until,
                  q.total_net, q.total_vat, q.total_gross, q.paid_amount, q.paid_at,
                  q.line_items, q.notes, q.internal_note, q.created_at, q.updated_at,
                  true AS portal_visible,
                  EXISTS (
                      SELECT 1 FROM invoices hidden
                      WHERE hidden.order_id = q.order_id
                        AND (hidden.hide_amounts_from_patient OR NOT hidden.portal_visible)
                  ) AS hide_amounts_from_patient,
                  true AS line_items_visible_to_patient,
                  true AS pdf_visible_to_patient
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE o.patient_id = $1
             AND ($2::boolean = false OR q.status IN ('sent', 'accepted', 'rejected', 'expired'))
           ORDER BY q.created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "quotes",
    )?;

    let tasks = require_patient_export_section(
        sqlx::query(
            r#"SELECT DISTINCT t.id, t.title, t.description, t.assigned_to, t.assigned_by,
                  t.patient_id, t.order_id, t.appointment_id, t.due_date, t.priority,
                  t.status, t.completed_at, t.created_at, t.updated_at,
                  assignee.name AS assigned_to_name,
                  creator.name AS assigned_by_name
           FROM tasks t
           LEFT JOIN users assignee ON assignee.id = t.assigned_to
           LEFT JOIN users creator ON creator.id = t.assigned_by
           WHERE t.patient_id = $1
              OR t.order_id IN (SELECT id FROM orders WHERE patient_id = $1)
              OR t.appointment_id IN (SELECT id FROM appointments WHERE patient_id = $1)
           ORDER BY t.created_at DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "tasks",
    )?;

    let reminders = require_patient_export_section(
        sqlx::query(
            r#"SELECT r.id, r.appointment_id, r.user_id, r.remind_at, r.title, r.description,
                  r.is_completed, r.completed_at, r.created_at,
                  u.name AS user_name,
                  a.title AS appointment_title,
                  a.date AS appointment_date
           FROM reminders r
           JOIN appointments a ON a.id = r.appointment_id
           LEFT JOIN users u ON u.id = r.user_id
           WHERE a.patient_id = $1
           ORDER BY r.remind_at DESC, r.created_at DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "reminders",
    )?;

    let (patient_user_ids, messages_manual_review) = match portal_login {
        Some(login) => (vec![login], Vec::new()),
        None => load_patient_export_chat_logins(state, patient_id).await?,
    };

    let messages = if portal_login.is_some() {
        require_patient_export_section(
            sqlx::query(
                r#"SELECT dm.id, dm.from_user, dm.to_user, dm.message, dm.message_ciphertext,
                      dm.message_nonce, dm.encryption_key_id, dm.is_read, dm.read_at, dm.created_at,
                      dm.attachment_filename, dm.attachment_mime, dm.attachment_size,
                      dm.redacted_at, dm.redaction_reason,
                      fu.name AS from_user_name, fu.role AS from_user_role,
                      tu.name AS to_user_name, tu.role AS to_user_role
               FROM direct_messages dm
               LEFT JOIN users fu ON fu.id = dm.from_user
               LEFT JOIN users tu ON tu.id = dm.to_user
               WHERE (dm.from_user = ANY($1::uuid[]) OR dm.to_user = ANY($1::uuid[]))
                 AND dm.patient_id = $2
               ORDER BY dm.created_at DESC"#,
            )
            .bind(&patient_user_ids)
            .bind(patient_id)
            .fetch_all(&state.db)
            .await,
            "messages",
        )?
    } else {
        require_patient_export_section(
            sqlx::query(
                r#"SELECT dm.id, dm.from_user, dm.to_user, dm.message, dm.message_ciphertext,
                      dm.message_nonce, dm.encryption_key_id, dm.is_read, dm.read_at, dm.created_at,
                      dm.attachment_filename, dm.attachment_mime, dm.attachment_size,
                      dm.redacted_at, dm.redaction_reason,
                      fu.name AS from_user_name, fu.role AS from_user_role,
                      tu.name AS to_user_name, tu.role AS to_user_role
               FROM direct_messages dm
               LEFT JOIN users fu ON fu.id = dm.from_user
               LEFT JOIN users tu ON tu.id = dm.to_user
               WHERE dm.patient_id = $2
                  OR (dm.patient_id IS NULL
                      AND (dm.from_user = ANY($1::uuid[]) OR dm.to_user = ANY($1::uuid[])))
               ORDER BY dm.created_at DESC"#,
            )
            .bind(&patient_user_ids)
            .bind(patient_id)
            .fetch_all(&state.db)
            .await,
            "messages",
        )?
    };

    let clinical_record = if portal {
        Value::Null
    } else {
        require_patient_export_section(
            crate::routes::patients::load_patient_clinical_record_export(state, patient_id).await,
            "clinical_record",
        )?
    };

    let recommendations = require_patient_export_section(
        sqlx::query_scalar::<_, Value>(
            r#"SELECT to_jsonb(r) - 'patient_id'
           FROM patient_recommendations r
           WHERE r.patient_id = $1
             AND ($2::boolean = false OR r.portal_visible = true)
           ORDER BY r.created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "recommendations",
    )?;

    let feedback = require_patient_export_section(
        sqlx::query_scalar::<_, Value>(
            r#"SELECT to_jsonb(f) - 'patient_id'
           FROM patient_feedback_forms f
           WHERE f.patient_id = $1
           ORDER BY f.submitted_at DESC, f.created_at DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "feedback",
    )?;

    let medication_evidence_reviews = require_patient_export_section(
        sqlx::query(
            r#"SELECT request.id, request.status, request.requested_by,
                  request.requested_at, request.completed_at,
                  bundle.id AS bundle_id, bundle.bundle_version,
                  bundle.intelligence_fingerprint, bundle.evidence_snapshot,
                  bundle.created_at AS bundle_created_at,
                  draft.id AS draft_id, draft.status AS draft_status,
                  draft.evidence_summary, draft.verification_questions,
                  draft.limitations, draft.citation_refs,
                  draft.created_at AS draft_created_at
           FROM medication_evidence_review_requests request
           JOIN medication_evidence_bundles bundle ON bundle.id = request.bundle_id
           LEFT JOIN medication_evidence_review_drafts draft ON draft.request_id = request.id
           WHERE request.patient_id = $1
           ORDER BY request.requested_at DESC, request.id DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "medication_evidence_reviews",
    )?;

    let medication_ai_analyses = require_patient_export_section(
        sqlx::query(
            r#"SELECT id, review_id, bundle_id, status, provider_kind, provider_model,
                  input_schema_version, prompt_version, input_fingerprint,
                  requested_by, requested_at, started_at, completed_at,
                  output_json, output_fingerprint, provider_response_id,
                  provider_response_model, error_code, updated_at
           FROM medication_ai_analyses
           WHERE patient_id = $1
           ORDER BY requested_at DESC, id DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "medication_ai_analyses",
    )?;

    let medication_ai_analysis_events = require_patient_export_section(
        sqlx::query(
            r#"SELECT event.id, event.analysis_id, event.from_status, event.to_status,
                  event.reason_code, event.actor_id, event.created_at
           FROM medication_ai_analysis_events event
           JOIN medication_ai_analyses analysis ON analysis.id = event.analysis_id
           WHERE analysis.patient_id = $1
           ORDER BY event.created_at, event.id"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "medication_ai_analysis_events",
    )?;

    let medication_evidence_reviews = require_patient_export_section(
        medication_evidence_reviews
            .into_iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                let completed_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("completed_at")?;
                let draft_id: Option<Uuid> = row.try_get("draft_id")?;
                let draft_status: Option<String> = row.try_get("draft_status")?;
                let evidence_summary: Option<Value> = row.try_get("evidence_summary")?;
                let verification_questions: Option<Value> =
                    row.try_get("verification_questions")?;
                let limitations: Option<Value> = row.try_get("limitations")?;
                let citation_refs: Option<Value> = row.try_get("citation_refs")?;
                let draft_created_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("draft_created_at")?;
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "status": row.try_get::<String, _>("status")?,
                    "requested_by": row.try_get::<Uuid, _>("requested_by")?,
                    "requested_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at")?
                        .to_rfc3339(),
                    "completed_at": completed_at.map(|value| value.to_rfc3339()),
                    "bundle": {
                        "id": row.try_get::<Uuid, _>("bundle_id")?,
                        "version": row.try_get::<String, _>("bundle_version")?,
                        "intelligence_fingerprint": row.try_get::<String, _>("intelligence_fingerprint")?,
                        "evidence_snapshot": row.try_get::<Value, _>("evidence_snapshot")?,
                        "created_at": row
                            .try_get::<chrono::DateTime<chrono::Utc>, _>("bundle_created_at")?
                            .to_rfc3339(),
                    },
                    "draft": draft_id.map(|draft_id| json!({
                        "id": draft_id,
                        "status": draft_status,
                        "evidence_summary": evidence_summary,
                        "verification_questions": verification_questions,
                        "limitations": limitations,
                        "citation_refs": citation_refs,
                        "created_at": draft_created_at.map(|value| value.to_rfc3339()),
                    })),
                }))
            })
            .collect::<Result<Vec<_>, _>>(),
        "medication_evidence_reviews_decode",
    )?;

    let medication_ai_analyses = require_patient_export_section(
        medication_ai_analyses
            .into_iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                let started_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("started_at")?;
                let completed_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("completed_at")?;
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "review_id": row.try_get::<Uuid, _>("review_id")?,
                    "bundle_id": row.try_get::<Uuid, _>("bundle_id")?,
                    "status": row.try_get::<String, _>("status")?,
                    "provider_kind": row.try_get::<String, _>("provider_kind")?,
                    "provider_model": row.try_get::<String, _>("provider_model")?,
                    "input_schema_version": row.try_get::<String, _>("input_schema_version")?,
                    "prompt_version": row.try_get::<String, _>("prompt_version")?,
                    "input_fingerprint": row.try_get::<String, _>("input_fingerprint")?,
                    "requested_by": row.try_get::<Uuid, _>("requested_by")?,
                    "requested_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at")?
                        .to_rfc3339(),
                    "started_at": started_at.map(|value| value.to_rfc3339()),
                    "completed_at": completed_at.map(|value| value.to_rfc3339()),
                    "output": row.try_get::<Option<Value>, _>("output_json")?,
                    "output_fingerprint": row.try_get::<Option<String>, _>("output_fingerprint")?,
                    "provider_response_id": row.try_get::<Option<String>, _>("provider_response_id")?,
                    "provider_response_model": row.try_get::<Option<String>, _>("provider_response_model")?,
                    "error_code": row.try_get::<Option<String>, _>("error_code")?,
                    "updated_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")?
                        .to_rfc3339(),
                }))
            })
            .collect::<Result<Vec<_>, _>>(),
        "medication_ai_analyses_decode",
    )?;

    let medication_ai_analysis_events = require_patient_export_section(
        medication_ai_analysis_events
            .into_iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "analysis_id": row.try_get::<Uuid, _>("analysis_id")?,
                    "from_status": row.try_get::<Option<String>, _>("from_status")?,
                    "to_status": row.try_get::<String, _>("to_status")?,
                    "reason_code": row.try_get::<String, _>("reason_code")?,
                    "actor_id": row.try_get::<Option<Uuid>, _>("actor_id")?,
                    "created_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")?
                        .to_rfc3339(),
                }))
            })
            .collect::<Result<Vec<_>, _>>(),
        "medication_ai_analysis_events_decode",
    )?;
    let consent_choice_history = require_patient_export_section(
        crate::consent_choices::patient::export_history(&state.db, patient_id, !portal).await,
        "consent_choice_history",
    )?;
    let video_calls = require_patient_export_section(
        crate::video::privacy::export_patient_calls(&state.db, patient_id).await,
        "video_calls",
    )?;
    let imaging_studies = require_patient_export_section(
        crate::routes::imaging::export_patient_imaging(&state.db, patient_id).await,
        "imaging_studies",
    )?;
    let self_measurements = require_patient_export_section(
        crate::routes::me_measurements::export_self_measurements(&state.db, patient_id).await,
        "self_measurements",
    )?;

    let mut export = serde_json::json!({
        "export_type": "DSGVO Art. 15 - Right of Access",
        "exported_at": chrono::Utc::now(),
        "exported_by": actor_id,
        "patient": {
            "id": patient.id, "patient_id": patient.patient_id,
            "first_name": patient.first_name, "last_name": patient.last_name,
            "birth_date": patient.birth_date, "gender": patient.gender,
            "email": patient.email, "phone_primary": patient.phone_primary,
            "phone_secondary": patient.phone_secondary,
            "nationality": patient.nationality, "languages": patient.languages,
            "functional_labels": patient.functional_labels,
            "insurance_type": patient.insurance_type,
            "insurance_provider": patient.insurance_provider,
            "insurance_number": patient.insurance_number,
            "notes": patient.notes, "is_active": patient.is_active,
            "created_at": patient.created_at, "updated_at": patient.updated_at,
        },
        "appointments": appointments.into_iter().filter(|a| !portal || (a.appointment_type != "internal" && !unreleased_appointment_ids.contains(&a.id))).map(|a| serde_json::json!({
            "id": a.id, "title": a.title, "date": a.date,
            "time_start": a.time_start, "time_end": a.time_end,
            "end_date": a.end_date,
            "type": a.appointment_type, "status": a.status,
            "location": a.location, "notes": a.notes,
        })).collect::<Vec<_>>(),
        "cases": cases.into_iter().map(|c| serde_json::json!({
            "id": c.try_get::<uuid::Uuid, _>("id").unwrap_or_default(),
            "case_id": c.try_get::<String, _>("case_id").unwrap_or_default(),
            "status": c.try_get::<String, _>("status").unwrap_or_default(),
            "hauptanfragegrund": c.try_get::<Option<String>, _>("hauptanfragegrund").unwrap_or_default(),
            "intake_snapshot": c.try_get::<Option<serde_json::Value>, _>("intake_snapshot").unwrap_or_default(),
            "notes": c.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "created_at": c.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok(),
        })).collect::<Vec<_>>(),
        "orders": orders.into_iter().map(|o| serde_json::json!({
            "id": o.id, "order_number": o.order_number, "phase": o.phase,
            "status": o.status, "notes": o.notes, "created_at": o.created_at,
        })).collect::<Vec<_>>(),
        "assignments": assignments.into_iter().map(|a| serde_json::json!({
            "user_id": a.user_id, "user_name": a.user_name,
            "role": a.role, "assigned_at": a.assigned_at,
        })).collect::<Vec<_>>(),
        "consents": consents.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
            "granted": row.try_get::<bool, _>("granted").unwrap_or(false),
            "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "revoked_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "managed_by_name": row.try_get::<String, _>("managed_by_name").unwrap_or_default(),
            "context": row.try_get::<Option<serde_json::Value>, _>("context").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "documents": documents.into_iter().map(|row| if row.try_get::<bool, _>("other_person").unwrap_or(true) {
            other_person_document_entry(&row)
        } else { serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
            "auto_name": row.try_get::<String, _>("auto_name").unwrap_or_default(),
            "original_filename": row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
            "art": row.try_get::<String, _>("art").unwrap_or_default(),
            "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "visibility": row.try_get::<String, _>("visibility").unwrap_or_default(),
            "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
            "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
            "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
            "klinik": row.try_get::<Option<String>, _>("klinik").unwrap_or_default(),
            "ursprung": row.try_get::<Option<String>, _>("ursprung").unwrap_or_default(),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "version_number": row.try_get::<i32, _>("version_number").unwrap_or(1),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })}).collect::<Vec<_>>(),
        "invoices": invoices.into_iter().map(|row| with_internal_note(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
            "invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "issued_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("issued_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "due_date": row.try_get::<Option<chrono::NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
            "total_net": row.try_get::<rust_decimal::Decimal, _>("total_net").unwrap_or_default().to_string(),
            "total_vat": row.try_get::<rust_decimal::Decimal, _>("total_vat").unwrap_or_default().to_string(),
            "total_gross": row.try_get::<rust_decimal::Decimal, _>("total_gross").unwrap_or_default().to_string(),
            "paid_amount": row.try_get::<rust_decimal::Decimal, _>("paid_amount").unwrap_or_default().to_string(),
            "paid_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "line_items": row.try_get::<serde_json::Value, _>("line_items").unwrap_or_else(|_| serde_json::json!([])),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        }), &row, audience)).collect::<Vec<_>>(),
        "invoice_dunning_events": invoice_dunning_events.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_else(|_| Uuid::nil()),
            "level": row.try_get::<String, _>("level").unwrap_or_default(),
            "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
            "due_date_snapshot": row.try_get::<Option<chrono::NaiveDate>, _>("due_date_snapshot").unwrap_or_default().map(|value| value.to_string()),
            "balance_due": row.try_get::<rust_decimal::Decimal, _>("balance_due").unwrap_or_default().to_string(),
            "sent_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("sent_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "quotes": quotes.into_iter().map(|row| with_internal_note(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_else(|_| Uuid::nil()),
            "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "valid_until": row.try_get::<Option<chrono::NaiveDate>, _>("valid_until").unwrap_or_default().map(|value| value.to_string()),
            "total_net": row.try_get::<rust_decimal::Decimal, _>("total_net").unwrap_or_default().to_string(),
            "total_vat": row.try_get::<rust_decimal::Decimal, _>("total_vat").unwrap_or_default().to_string(),
            "total_gross": row.try_get::<rust_decimal::Decimal, _>("total_gross").unwrap_or_default().to_string(),
            "paid_amount": row.try_get::<rust_decimal::Decimal, _>("paid_amount").unwrap_or_default().to_string(),
            "paid_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "line_items": row.try_get::<serde_json::Value, _>("line_items").unwrap_or_else(|_| serde_json::json!([])),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        }), &row, audience)).collect::<Vec<_>>(),
        "tasks": tasks.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
            "assigned_to": row.try_get::<Uuid, _>("assigned_to").unwrap_or_else(|_| Uuid::nil()),
            "assigned_to_name": row.try_get::<Option<String>, _>("assigned_to_name").unwrap_or_default(),
            "assigned_by": row.try_get::<Uuid, _>("assigned_by").unwrap_or_else(|_| Uuid::nil()),
            "assigned_by_name": row.try_get::<Option<String>, _>("assigned_by_name").unwrap_or_default(),
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
            "due_date": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_date").unwrap_or_default().map(|value| value.to_rfc3339()),
            "priority": row.try_get::<String, _>("priority").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "reminders": reminders.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
            "user_id": row.try_get::<Uuid, _>("user_id").unwrap_or_else(|_| Uuid::nil()),
            "user_name": row.try_get::<Option<String>, _>("user_name").unwrap_or_default(),
            "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
            "appointment_date": row.try_get::<Option<chrono::NaiveDate>, _>("appointment_date").unwrap_or_default().map(|value| value.to_string()),
            "remind_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("remind_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
            "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or(false),
            "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "messages": messages.into_iter().map(|row| {
            let ciphertext = row.try_get::<Option<Vec<u8>>, _>("message_ciphertext").ok().flatten();
            let nonce = row.try_get::<Option<Vec<u8>>, _>("message_nonce").ok().flatten();
            let key_id = row
                .try_get::<Option<String>, _>("encryption_key_id")
                .ok()
                .flatten()
                .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string());
            let legacy_plain = row.try_get::<Option<String>, _>("message").unwrap_or_default();
            let from_user = row.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil());
            let to_user = row.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil());
            let body_aad = crate::routes::messages::message_body_aad(from_user, to_user);
            let message = match (ciphertext, nonce) {
                (Some(ciphertext), Some(nonce)) => state
                    .message_keys
                    .decrypt_to_string_aad(
                        &key_id,
                        crate::crypto::Domain::DirectMessages,
                        body_aad.as_bytes(),
                        &ciphertext,
                        &nonce,
                    )
                    .unwrap_or_else(|_| "[decryption failed]".to_string()),
                _ => legacy_plain.unwrap_or_default(),
            };
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "from_user": row.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil()),
                "from_user_name": row.try_get::<Option<String>, _>("from_user_name").unwrap_or_default(),
                "from_user_role": row.try_get::<Option<String>, _>("from_user_role").unwrap_or_default(),
                "to_user": row.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil()),
                "to_user_name": row.try_get::<Option<String>, _>("to_user_name").unwrap_or_default(),
                "to_user_role": row.try_get::<Option<String>, _>("to_user_role").unwrap_or_default(),
                "message": message,
                "is_read": row.try_get::<bool, _>("is_read").unwrap_or(false),
                "read_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("read_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "attachment_filename": row.try_get::<Option<String>, _>("attachment_filename").unwrap_or_default(),
                "attachment_mime": row.try_get::<Option<String>, _>("attachment_mime").unwrap_or_default(),
                "attachment_size": row.try_get::<Option<i64>, _>("attachment_size").unwrap_or_default(),
                "redacted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("redacted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "redaction_reason": row.try_get::<Option<String>, _>("redaction_reason").unwrap_or_default(),
            })
        }).collect::<Vec<_>>(),
        "messages_manual_review": messages_manual_review,
        "clinical_record": clinical_record,
        "recommendations": recommendations,
        "feedback": feedback,
        "medication_evidence_reviews": medication_evidence_reviews,
        "medication_ai_analyses": medication_ai_analyses,
        "medication_ai_analysis_events": medication_ai_analysis_events,
        "consent_choice_history": consent_choice_history,
        "video_calls": video_calls,
        "imaging_studies": imaging_studies,
        "self_measurements": self_measurements,
    });
    if let (Some(fields), Value::Object(residence)) = (
        export.get_mut("patient").and_then(Value::as_object_mut),
        patient_residence,
    ) {
        fields.extend(residence);
    }
    let portal_medical_record = if portal {
        Some(crate::routes::me_clinical::portal_clinical_view(state, patient_id).await?)
    } else {
        None
    };

    state.audit_sender.try_send(audit::domain_event(
        "dsgvo_data_export",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "article": "Art. 15",
            "audience": audience.name(),
            "internal_notes_included": audience.includes_internal_notes(),
        }),
    ));

    Ok(match audience {
        PatientExportAudience::StaffHandler => export,
        PatientExportAudience::PatientPortal => {
            let mut narrowed = narrow_export_for_patient(&export);
            if let (Some(fields), Some(record)) = (narrowed.as_object_mut(), portal_medical_record)
            {
                fields.insert("medical_record".to_string(), record);
            }
            narrowed
        }
    })
}

pub(super) static DSAR_ZIP_EXPORT_SEMAPHORE: std::sync::OnceLock<tokio::sync::Semaphore> =
    std::sync::OnceLock::new();

pub(super) fn dsar_zip_export_semaphore() -> &'static tokio::sync::Semaphore {
    DSAR_ZIP_EXPORT_SEMAPHORE.get_or_init(|| tokio::sync::Semaphore::new(2))
}

pub(crate) async fn export_patient_data_response(
    state: &AppState,
    patient_id: Uuid,
    actor_id: Uuid,
    format: PatientExportFormat,
    audience: PatientExportAudience,
) -> Result<axum::response::Response, axum::response::Response> {
    let payload = build_patient_export_payload(state, patient_id, actor_id, audience).await?;
    match format {
        PatientExportFormat::Json => Ok(Json(payload).into_response()),
        PatientExportFormat::Zip => {
            let _permit = match tokio::time::timeout(
                std::time::Duration::from_secs(30),
                dsar_zip_export_semaphore().acquire(),
            )
            .await
            {
                Ok(Ok(permit)) => permit,
                _ => {
                    return Err((
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({
                            "error": "export_busy",
                            "message": "Another data export archive is currently being prepared. Please retry shortly."
                        })),
                    )
                        .into_response());
                }
            };
            let documents =
                load_patient_export_files(state, patient_id, audience.portal_login(actor_id))
                    .await?;
            let disposition =
                crate::content_disposition::attachment(&patient_export_archive_name(&payload));
            let zip_bytes = match tokio::task::spawn_blocking(move || {
                build_patient_export_zip(&payload, &documents, audience)
            })
            .await
            {
                Ok(result) => result?,
                Err(error) => {
                    tracing::error!(
                        error = %error,
                        patient_id = %patient_id,
                        "build patient export zip task"
                    );
                    return Err(err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build export bundle",
                    ));
                }
            };
            axum::response::Response::builder()
                .header("content-type", "application/zip")
                .header("content-disposition", disposition)
                .header("cache-control", "private, no-store")
                .header("x-content-type-options", "nosniff")
                .body(Body::from(zip_bytes))
                .map_err(|error| {
                    tracing::error!(error = %error, "build patient export zip response");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build patient export",
                    )
                })
        }
    }
}

pub(super) fn patient_export_archive_name(payload: &Value) -> String {
    let patient_pid = payload
        .get("patient")
        .and_then(|value| value.get("patient_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("patient");
    format!(
        "{patient_pid}-dsgvo-export-{}.zip",
        crate::app_time::today().format("%Y-%m-%d")
    )
}

pub(super) const EXPORT_FILES_BYTE_BUDGET: usize = 400 * 1024 * 1024;

pub(super) struct ExportedDocumentFiles {
    pub(super) files: Vec<(String, Vec<u8>)>,
    pub(super) skipped: Vec<String>,
    pub(super) other_person: Vec<String>,
}

pub(super) async fn load_patient_export_files(
    state: &AppState,
    patient_id: Uuid,
    portal_login: Option<Uuid>,
) -> Result<ExportedDocumentFiles, axum::response::Response> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id, d.auto_name, d.original_filename, d.mime_type, d.storage_key,
                  d.art, d.created_at, {} AS other_person
           FROM documents d
           WHERE d.patient_id = $1
             AND d.storage_key IS NOT NULL
             AND d.file_deleted_at IS NULL
             AND {}
           ORDER BY d.created_at"#,
        other_person_document_sql(),
        export_documents_selection_sql()
    )))
    .bind(patient_id)
    .bind(portal_login)
    .bind(&PORTAL_EXPORT_CLOSED_TYPES[..])
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load patient export files");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient export",
        )
    })?;

    let mut exported = ExportedDocumentFiles {
        files: Vec::new(),
        skipped: Vec::new(),
        other_person: Vec::new(),
    };
    let mut used = 0usize;
    for (index, row) in rows.iter().enumerate() {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        if row.try_get::<bool, _>("other_person").unwrap_or(true) {
            let created = row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|value| {
                    crate::app_time::date_of(value)
                        .format("%d.%m.%Y")
                        .to_string()
                })
                .unwrap_or_default();
            exported.other_person.push(format!(
                "{} ({created}, {id})",
                row.try_get::<String, _>("art").unwrap_or_default()
            ));
            continue;
        }
        let auto_name = row.try_get::<String, _>("auto_name").unwrap_or_default();
        let original = row
            .try_get::<Option<String>, _>("original_filename")
            .unwrap_or_default();
        let mime_type = row
            .try_get::<Option<String>, _>("mime_type")
            .unwrap_or_default();
        let storage_key = row
            .try_get::<Option<String>, _>("storage_key")
            .unwrap_or_default()
            .unwrap_or_default();
        let label = original.clone().unwrap_or_else(|| auto_name.clone());

        let bytes = match crate::routes::documents::read_document_storage_bytes(
            id,
            &storage_key,
            mime_type.as_deref(),
            original.as_deref(),
            Some(auto_name.as_str()),
        )
        .await
        {
            Ok(bytes) => bytes,
            Err(_) => {
                exported.skipped.push(format!("{label} (file missing)"));
                continue;
            }
        };
        if used + bytes.len() > EXPORT_FILES_BYTE_BUDGET {
            exported.skipped.push(format!("{label} (size limit)"));
            continue;
        }
        used += bytes.len();

        let safe: String = label
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        exported
            .files
            .push((format!("documents/{:03}-{}", index + 1, safe.trim()), bytes));
    }
    Ok(exported)
}

#[allow(clippy::result_large_err)]
pub(super) fn build_patient_export_zip(
    payload: &Value,
    documents: &ExportedDocumentFiles,
    audience: PatientExportAudience,
) -> Result<Vec<u8>, axum::response::Response> {
    let export_json = serde_json::to_vec_pretty(payload).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build export bundle",
        )
    })?;
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let json_file_options =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let readme_file_options =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    archive
        .start_file("patient-export.json", json_file_options)
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
    archive.write_all(&export_json).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build export bundle",
        )
    })?;

    archive
        .start_file("README.txt", readme_file_options)
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
    let mut readme = String::from(match audience {
        PatientExportAudience::StaffHandler => {
            "DSGVO Art. 15 export bundle\r\n\r\nThis archive contains the structured patient export in patient-export.json\r\nand the stored files of the patient in the documents folder.\r\n"
        }
        PatientExportAudience::PatientPortal => {
            "Datenexport nach Art. 15 DSGVO\r\n\r\nDieses Archiv enthält Ihre Daten aus dem Patientenportal in patient-export.json\r\nund im Ordner documents die für Sie freigegebenen Dokumente und Ihre eigenen Uploads.\r\nEine vollständige Kopie können Sie bei GMED anfordern.\r\n\r\nЭкспорт данных по ст. 15 DSGVO\r\n\r\nВ архиве — ваши данные из портала пациента в файле patient-export.json,\r\nа в папке documents — открытые для вас документы и ваши собственные загрузки.\r\nПолную копию можно запросить у GMED.\r\n\r\nDSGVO Art. 15 export bundle\r\n\r\nThis archive contains your data from the patient portal in patient-export.json,\r\nand in the documents folder the documents released to you and your own uploads.\r\nA complete copy can be requested from GMED.\r\n"
        }
    });
    if !documents.skipped.is_empty() {
        readme.push_str("\r\nNot included, hand over separately:\r\n");
        for label in &documents.skipped {
            readme.push_str(&format!("- {label}\r\n"));
        }
    }
    if !documents.other_person.is_empty() {
        readme.push_str(
            "\r\nDocuments of other persons (payer, representative), not included (Art. 15 Abs. 4 DSGVO):\r\n",
        );
        for label in &documents.other_person {
            readme.push_str(&format!("- {label}: {OTHER_PERSON_DOCUMENT_NOTE}\r\n"));
        }
    }
    if let Some(logins) = payload["messages_manual_review"]
        .as_array()
        .filter(|logins| !logins.is_empty())
    {
        readme.push_str(
            "\r\nChat not included, it also concerns other records (review by hand):\r\n",
        );
        for login in logins {
            readme.push_str(&format!(
                "- {} ({} messages)\r\n",
                login["user_name"].as_str().unwrap_or_default(),
                login["message_count"]
            ));
        }
    }
    archive.write_all(readme.as_bytes()).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build export bundle",
        )
    })?;

    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in &documents.files {
        archive.start_file(name.as_str(), stored).map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
        archive.write_all(bytes).map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
    }

    archive
        .finish()
        .map(|cursor| cursor.into_inner())
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })
}
