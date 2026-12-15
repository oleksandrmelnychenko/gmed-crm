use super::*;

pub(super) async fn create_lead(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(mut body): Json<CreateLeadRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsEdit) {
        return e;
    }

    if let Some(patient_id) = body.repeat_patient_id {
        return match create_repeat_intake(&state, &auth, patient_id, body.creation_key).await {
            Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
            Err(response) => response,
        };
    }

    let (source_person, mut prefilled_fields) = match body.source_person {
        Some(request) => {
            let data = match crate::routes::lead_source_person::load(&state, &auth, request).await {
                Ok(data) => data,
                Err(response) => return response,
            };
            let filled = crate::routes::lead_source_person::fill_body(
                &data,
                crate::routes::lead_source_person::BodyFields {
                    first_name: &mut body.first_name,
                    last_name: &mut body.last_name,
                    date_of_birth: &mut body.date_of_birth,
                    phone: &mut body.phone,
                    email: &mut body.email,
                    country: &mut body.country,
                    citizenships: &mut body.citizenships,
                },
            );
            (Some(data), filled)
        }
        None => (None, Vec::new()),
    };

    if body.first_name.trim().is_empty() || body.last_name.trim().is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Name required");
    }
    body.first_name = crate::services::person_fields::one_line(&body.first_name);
    body.last_name = crate::services::person_fields::one_line(&body.last_name);
    if let Some(field) = new_name_too_long(&[
        ("first_name", &body.first_name, None),
        ("last_name", &body.last_name, None),
    ]) {
        return field_err(field, "Name is too long");
    }
    let date_of_birth = match body.date_of_birth.as_deref() {
        Some(value) if !value.trim().is_empty() => {
            match NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d") {
                Ok(value) => match plausible_birth_date(value, crate::app_time::today()) {
                    Ok(value) => Some(value),
                    Err(message) => return field_err("date_of_birth", message),
                },
                Err(_) => {
                    return field_err("date_of_birth", "Invalid date_of_birth (YYYY-MM-DD)");
                }
            }
        }
        _ => None,
    };
    let minor = is_minor_on(date_of_birth, crate::app_time::today());
    let email_given = body
        .email
        .as_deref()
        .is_some_and(|email| !email.trim().is_empty());
    let portal_email =
        crate::routes::lead_portal_account::normalize_portal_email(body.email.as_deref());
    if portal_email.is_none() && (email_given || !minor) {
        return field_err("email", "A valid email is required");
    }
    if body.phone.as_deref().map(str::trim).is_some_and(|phone| {
        !phone.is_empty() && !crate::services::person_fields::is_valid_phone(phone)
    }) {
        return field_err("phone", "Invalid phone");
    }
    if !lead_source_known(body.source.as_deref()) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "invalid_field",
                "code": "invalid_field",
                "message": "Unknown lead source",
                "field": "source",
            })),
        )
            .into_response();
    }
    let account_email = portal_email.clone().filter(|_| !minor);
    let internal_note: Option<String> = body
        .internal_note
        .as_deref()
        .or(body.notes.as_deref())
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(str::to_string);
    if internal_note
        .as_deref()
        .is_some_and(|note| note.chars().count() > SERVICES_INTERNAL_NOTE_MAX_CHARS)
    {
        return field_err("internal_note", "Comment is too long");
    }

    if let Some(creation_key) = body.creation_key {
        match sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM leads WHERE created_by = $1 AND creation_key = $2",
        )
        .bind(auth.user_id)
        .bind(creation_key)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(id)) => {
                return Json(json!({"id":id,"idempotent_replay":true})).into_response();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, "resolve lead creation key");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
            }
        }
    }

    let trusted_contacts = match body.trusted_contacts.as_deref() {
        Some(contacts) => match normalize_trusted_contacts(contacts) {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
        None => json!([]),
    };
    let custody = match new_lead_custody(body.custody.as_deref(), minor) {
        Ok(custody) => custody,
        Err(()) => {
            return field_err(
                "custody",
                "joint, sole_parent or guardian is stated for a minor only",
            );
        }
    };
    let contacts_checked =
        if custody.as_deref() == Some(crate::routes::lead_representatives::CUSTODY_GUARDIAN) {
            match changed_trusted_contact_issue(&trusted_contacts, &json!([]), false)
                .or_else(|| parent_under_guardianship_issue(&trusted_contacts, &json!([])))
            {
                Some(issue) => Err(trusted_contact_issue_response(&issue)),
                None => Ok(()),
            }
        } else {
            check_changed_trusted_contacts(&state, None, &trusted_contacts, &json!([]), minor).await
        };
    if let Err(response) = contacts_checked {
        return response;
    }
    let citizenships = match crate::services::citizenships::normalize_citizenships(
        body.citizenships.as_deref().unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, "begin lead creation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
        }
    };
    if let Some(email) = account_email.as_deref() {
        let name = format!("{} {}", body.first_name.trim(), body.last_name.trim());
        let existing = match crate::routes::lead_portal_account::existing_parent_patients_in_tx(
            &mut tx,
            email,
            &name,
            date_of_birth,
        )
        .await
        {
            Ok(patients) => patients,
            Err(error) => {
                tracing::error!(%error,"check existing parent patient before lead creation");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
            }
        };
        if !existing.is_empty() {
            drop(tx);
            let patient_id = if let [patient] = existing.as_slice() {
                match crate::routes::patients::has_patient_edit_access(&state, &auth, *patient)
                    .await
                {
                    Ok(true) => Some(*patient),
                    Ok(false) => None,
                    Err(response) => return response,
                }
            } else {
                None
            };
            return (StatusCode::CONFLICT,Json(json!({
                "error":"existing_parent_patient_use_repeat_intake",
                "code":"existing_parent_patient_use_repeat_intake",
                "message":"This parent already has a patient record. Open that record to activate the existing login or start a repeat intake.",
                "patient_id":patient_id,
            }))).into_response();
        }
    }
    if let Err(response) = validate_lead_contact_identity_from(
        &state,
        &LeadContactIdentity {
            lead_id: None,
            patient_ids: Vec::new(),
            first_name: body.first_name.trim(),
            last_name: body.last_name.trim(),
            date_of_birth,
            email: portal_email.as_deref(),
            phone: body.phone.as_deref(),
            guardians: &trusted_contacts,
        },
        source_person.as_ref(),
    )
    .await
    {
        return response;
    }

    let inserted = sqlx::query_as::<_, (Uuid, bool)>(
        r#"INSERT INTO leads (
                first_name, last_name, email, phone, source, country,
                -- Staff's remark: the staff-only comment, never `notes` (the
                -- client's own wishes, shown in the cabinet).
                services_internal_note, created_by, intake_source, creation_key, date_of_birth,
                trusted_contacts,
                -- The legacy single-contact columns mirror the first entry,
                -- as `update_lead` keeps them (older readers still use them).
                trusted_contact_name, trusted_contact_phone, trusted_contact_relation,
                trusted_contact_birth_date, trusted_contact_address, trusted_contact_email
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'manual', $9, $10, $11,
                     NULLIF($11::jsonb #>> '{0,name}', ''),
                     NULLIF($11::jsonb #>> '{0,phone}', ''),
                     NULLIF($11::jsonb #>> '{0,relation}', ''),
                     NULLIF($11::jsonb #>> '{0,birth_date}', '')::date,
                     NULLIF($11::jsonb #>> '{0,address}', ''),
                     NULLIF($11::jsonb #>> '{0,email}', ''))
           ON CONFLICT(created_by,creation_key) WHERE creation_key IS NOT NULL
           DO UPDATE SET creation_key=EXCLUDED.creation_key
           RETURNING id, (xmax = 0)"#,
    )
    .bind(body.first_name.trim())
    .bind(body.last_name.trim())
    .bind(portal_email.as_deref())
    .bind(body.phone.as_deref())
    .bind(body.source.as_deref())
    .bind(body.country.as_deref())
    .bind(internal_note.as_deref())
    .bind(auth.user_id)
    .bind(body.creation_key)
    .bind(date_of_birth)
    .bind(&trusted_contacts)
    .fetch_one(&mut *tx)
    .await;
    let (id, portal_account) = match (inserted, account_email.as_deref()) {
        (Ok((id, false)), _) => {
            return Json(json!({"id":id,"idempotent_replay":true})).into_response();
        }
        (Ok((id, true)), None) => (id, None),
        (Ok((id, true)), Some(account_email)) => {
            let name = format!("{} {}", body.first_name.trim(), body.last_name.trim());
            match crate::routes::lead_portal_account::create_for_lead_in_tx(
                &mut tx,
                id,
                account_email,
                &name,
                auth.user_id,
            )
            .await
            {
                Ok(account) => (id, Some(account)),
                Err(error) if crate::routes::lead_portal_account::is_unique_violation(&error) => {
                    drop(tx);
                    return match crate::routes::lead_portal_account::email_owner(
                        &state.db,
                        account_email,
                        None,
                    )
                    .await
                    {
                        Ok(Some(owner)) => {
                            crate::routes::lead_portal_account::email_taken_response_for_caller(
                                &state, &auth, owner,
                            )
                            .await
                        }
                        _ => err(StatusCode::CONFLICT, "Email already belongs to an account"),
                    };
                }
                Err(error) => {
                    tracing::error!(%error, lead = %id, "create lead portal account");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
                }
            }
        }
        (Err(e), _) => {
            tracing::error!(error = %e, "create lead");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if !citizenships.is_empty()
        && let Err(error) =
            crate::routes::lead_payer::set_lead_citizenships(&mut tx, id, &citizenships).await
    {
        tracing::error!(%error, lead = %id, "store lead citizenships");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
    }
    if let Some(custody) = custody.as_deref() {
        let stored = async {
            sqlx::query(
                r#"INSERT INTO lead_gwg_declarations (lead_id, custody, custody_set_by_staff)
                   VALUES ($1, $2, true)
                   ON CONFLICT (lead_id) DO UPDATE SET
                       custody = EXCLUDED.custody,
                       custody_set_by_staff = true"#,
            )
            .bind(id)
            .bind(custody)
            .execute(&mut *tx)
            .await?;
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "set_lead_custody",
                    Some(auth.user_id),
                    "lead",
                    Some(id),
                    json!({ "custody": custody, "previous": null, "with_new_lead": true }),
                ),
            )
            .await
        }
        .await;
        if let Err(error) = stored {
            tracing::error!(%error, lead = %id, "store the custody of a new lead");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
        }
    }
    if let Some(data) = source_person.as_ref() {
        match crate::routes::lead_source_person::apply_in_tx(
            &mut tx,
            id,
            data,
            std::mem::take(&mut prefilled_fields),
            auth.user_id,
        )
        .await
        {
            Ok(fields) => prefilled_fields = fields,
            Err(error) => {
                tracing::error!(%error, lead = %id, "pre-fill the lead from its source person");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
            }
        }
    }
    if let Err(error) = crate::routes::lead_portal_guardians::auto_link_parent_logins_in_tx(
        &mut tx,
        id,
        Some(auth.user_id),
    )
    .await
    {
        tracing::error!(%error, lead = %id, "link parents' logins to the new lead");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "create_lead",
            Some(auth.user_id),
            "lead",
            Some(id),
            json!({}),
        ),
    )
    .await
    {
        tracing::error!(%error, lead = %id, "audit lead creation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, lead = %id, "commit lead creation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create lead");
    }
    if let Err(resp) = crate::routes::workflow_lifecycle::record_event(
        &state,
        crate::routes::workflow_lifecycle::RecordEvent {
            entity_type: "lead",
            entity_id: id,
            from_stage: None,
            to_stage: "new",
            transition_kind: "created",
            changed_by: Some(auth.user_id),
            note: None,
            metadata: json!({
                "source": body.source,
                "intake_source": "manual",
            }),
        },
    )
    .await
    {
        return resp;
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.created",
        id,
        json!({
            "source": body.source,
            "intake_source": "manual",
        }),
    )
    .await;
    tracing::info!(by = %auth.user_id, lead = %id, "Lead created manually");
    let mut response = json!({
        "id": id,
        "portal_account": portal_account.as_ref().map(|account| {
            crate::routes::lead_portal_account::new_account_payload(account, auth.role)
        }),
    });
    if let Some(data) = source_person.as_ref() {
        response["prefilled_from_source"] =
            crate::routes::lead_source_person::response_fragment(data, &prefilled_fields);
    }
    (StatusCode::CREATED, Json(response)).into_response()
}

pub(super) async fn retired_repeat_patient_intake() -> axum::response::Response {
    err(
        StatusCode::GONE,
        "Repeat intake has been retired. Create a new order for the existing patient.",
    )
}

pub(super) async fn get_lead(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsView) {
        return e;
    }

    let row = match sqlx::query(
        r#"SELECT id, first_name, middle_name, last_name, suffix,
                  date_of_birth, legal_sex,
                  email, email_consent, phone, primary_phone_type, phones,
                  whatsapp_consent, whatsapp_number,
                  source, country, citizenships, address_supplement, street_address, city, state, zip_code,
                  primary_language, needs_interpreter,
                  location, location_detailed, wants_membership, selected_program,
                  can_travel, has_medical_records, records_in_accepted_language,
                  has_travel_documents, currently_in_treatment, has_health_risk_for_travel,
                  primary_concern_text, additional_concerns,
                  services, has_insurance, insurance_covers_germany,
                  insurance_provider, insurance_number, insurance_type,
                  trusted_contact_name, trusted_contact_phone, trusted_contact_email,
                  trusted_contact_relation,
                  trusted_contact_birth_date, trusted_contact_address, trusted_contacts,
                  preferred_location, visit_timing, message,
                  consent_automated_contact, consent_healthcare,
                  consent_opt_out, consent_privacy_practices,
                  raw_payload, intake_source, flow, locale, submitted_at,
                  console_promoted_at, console_promoted_by,
                  compliance_status, qualification_status, converted_patient_id,
                  failed_outcome_status, failed_from_status, failed_reason, failed_note,
                  failed_processed_at, failed_processed_by,
                  notes, services_internal_note, user_agent, created_at, updated_at,
                  requested_specialties, wizard_state, status_changed_at,
                  intake_model, prospect_patient_id, referrer_patient_id,
                  repeat_patient_id, retention_warning_sent_at,
                  source_relation_id, source_contact_lead_id, source_contact_id,
                  portal_user_id,
                  (SELECT u.is_active FROM users u WHERE u.id = leads.portal_user_id) AS portal_active,
                  (SELECT u.password_reset_required FROM users u WHERE u.id = leads.portal_user_id)
                      AS portal_password_change_pending,
                  (SELECT max(tf.created_at) FROM token_families tf WHERE tf.user_id = leads.portal_user_id)
                      AS portal_last_login_at,
                  (SELECT max(r.created_at) FROM portal_access_requests r
                    WHERE r.user_id = leads.portal_user_id AND r.resolved_at IS NULL)
                      AS portal_access_requested_at,
                  (SELECT max(e.created_at) FROM portal_login_emails e
                    WHERE e.lead_id = leads.id AND e.user_id = leads.portal_user_id
                      AND e.status = 'sent')
                      AS portal_login_emailed_at,
                  (SELECT e.delivery_status FROM portal_login_emails e
                    WHERE e.lead_id = leads.id AND e.user_id = leads.portal_user_id
                      AND e.status = 'sent'
                    ORDER BY e.created_at DESC
                    LIMIT 1)
                      AS portal_login_email_delivery,
                  (
                      SELECT p.patient_id FROM patients p
                      WHERE p.id = leads.repeat_patient_id
                  ) AS repeat_patient_pid,
                  (
                      SELECT p.patient_id FROM patients p
                      WHERE p.id = leads.referrer_patient_id
                  ) AS referrer_patient_pid,
                  (
                      SELECT NULLIF(concat_ws(' ', p.title, p.first_name, p.last_name), '')
                      FROM patients p
                      WHERE p.id = leads.referrer_patient_id
                  ) AS referrer_patient_name,
                  (
                      SELECT p.lifecycle_status FROM patients p
                      WHERE p.id = leads.prospect_patient_id
                  ) AS prospect_patient_lifecycle,
                  (
                      SELECT c.id FROM cases c
                      WHERE c.source_lead_id = leads.id
                      ORDER BY c.created_at DESC, c.id DESC
                      LIMIT 1
                  ) AS prospect_case_id
           FROM leads
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, "get lead");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let converted_patient_id: Option<Uuid> = row
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .ok()
        .flatten();
    let converted_patient_accessible = match converted_patient_id {
        Some(patient_id) => {
            match crate::routes::patients::has_patient_access(&state, &auth, patient_id).await {
                Ok(allowed) => allowed,
                Err(response) => return response,
            }
        }
        None => true,
    };

    let attachments = if !converted_patient_accessible {
        Vec::new()
    } else {
        match sqlx::query(
            r#"SELECT attachment.id, attachment.file_name, attachment.content_type,
                      attachment.size_bytes, attachment.uploaded_at,
                      attachment.imported_document_id, attachment.imported_at,
                      attachment.import_refused_at, attachment.import_refusal_code,
                      imported.category, imported.art, imported.generated_template_id,
                      imported.compliance_kind, imported.patient_id AS imported_patient_id,
                      COALESCE(imported.is_medical, false) AS imported_is_medical
               FROM lead_attachments attachment
               LEFT JOIN documents imported ON imported.id = attachment.imported_document_id
               WHERE attachment.lead_id = $1
               ORDER BY attachment.uploaded_at ASC"#,
        )
        .bind(lead_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => {
                let mut visible = Vec::with_capacity(rows.len());
                for r in rows {
                    if crate::routes::documents::consent_document_closed_to_role(auth.role, &r) {
                        continue;
                    }
                    let imported_patient_id: Option<Uuid> =
                        r.try_get("imported_patient_id").ok().flatten();
                    if let Some(patient_id) = imported_patient_id
                        && Some(patient_id) != converted_patient_id
                    {
                        match crate::routes::patients::has_patient_access(&state, &auth, patient_id)
                            .await
                        {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(response) => return response,
                        }
                    }
                    let imported_id: Option<Uuid> =
                        r.try_get("imported_document_id").ok().flatten();
                    if let Some(doc_id) = imported_id {
                        let is_medical =
                            r.try_get::<bool, _>("imported_is_medical").unwrap_or(false);
                        match lead_attachment_document_denied(&state, &auth, doc_id, is_medical)
                            .await
                        {
                            Ok(true) => continue,
                            Ok(false) => {}
                            Err(response) => return response,
                        }
                    }
                    visible.push(json!({
                        "id": r.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "file_name": r.try_get::<String, _>("file_name").unwrap_or_default(),
                        "content_type": r.try_get::<Option<String>, _>("content_type").unwrap_or_default(),
                        "size_bytes": r.try_get::<i64, _>("size_bytes").unwrap_or(0),
                        "uploaded_at": r
                            .try_get::<chrono::DateTime<chrono::Utc>, _>("uploaded_at")
                            .map(|v| v.to_rfc3339())
                            .unwrap_or_default(),
                        "imported_document_id": imported_id,
                        "imported_at": r
                            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("imported_at")
                            .unwrap_or_default()
                            .map(|value| value.to_rfc3339()),
                        "import_refused_at": r
                            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("import_refused_at")
                            .unwrap_or_default()
                            .map(|value| value.to_rfc3339()),
                        "import_refusal_code": r
                            .try_get::<Option<String>, _>("import_refusal_code")
                            .unwrap_or_default(),
                    }));
                }
                visible
            }
            Err(e) => {
                tracing::error!(error = %e, "load lead attachments");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    };

    let mut obj = serde_json::Map::new();
    let rfc = |v: Option<chrono::DateTime<chrono::Utc>>| {
        v.map(|dt| Value::String(dt.to_rfc3339()))
            .unwrap_or(Value::Null)
    };
    let s_req =
        |row: &sqlx::postgres::PgRow, col: &str| row.try_get::<String, _>(col).unwrap_or_default();
    let s_opt = |row: &sqlx::postgres::PgRow, col: &str| {
        row.try_get::<Option<String>, _>(col)
            .ok()
            .flatten()
            .map(Value::String)
            .unwrap_or(Value::Null)
    };
    let b_opt = |row: &sqlx::postgres::PgRow, col: &str| {
        row.try_get::<Option<bool>, _>(col)
            .ok()
            .flatten()
            .map(Value::Bool)
            .unwrap_or(Value::Null)
    };
    let b_req =
        |row: &sqlx::postgres::PgRow, col: &str| row.try_get::<bool, _>(col).unwrap_or(false);

    obj.insert(
        "id".into(),
        json!(row.try_get::<Uuid, _>("id").unwrap_or_default()),
    );
    obj.insert(
        "first_name".into(),
        Value::String(s_req(&row, "first_name")),
    );
    obj.insert("middle_name".into(), s_opt(&row, "middle_name"));
    obj.insert("last_name".into(), Value::String(s_req(&row, "last_name")));
    obj.insert("suffix".into(), s_opt(&row, "suffix"));
    obj.insert(
        "date_of_birth".into(),
        row.try_get::<Option<NaiveDate>, _>("date_of_birth")
            .ok()
            .flatten()
            .map(|d| Value::String(d.format("%Y-%m-%d").to_string()))
            .unwrap_or(Value::Null),
    );
    obj.insert("legal_sex".into(), s_opt(&row, "legal_sex"));
    obj.insert("email".into(), s_opt(&row, "email"));
    obj.insert("email_consent".into(), b_opt(&row, "email_consent"));
    obj.insert("phone".into(), s_opt(&row, "phone"));
    obj.insert(
        "primary_phone_type".into(),
        s_opt(&row, "primary_phone_type"),
    );
    obj.insert(
        "phones".into(),
        row.try_get::<Value, _>("phones").unwrap_or(Value::Null),
    );
    obj.insert("whatsapp_consent".into(), b_opt(&row, "whatsapp_consent"));
    obj.insert("whatsapp_number".into(), s_opt(&row, "whatsapp_number"));
    obj.insert("source".into(), s_opt(&row, "source"));
    obj.insert("country".into(), s_opt(&row, "country"));
    obj.insert(
        "citizenships".into(),
        json!(
            row.try_get::<Vec<String>, _>("citizenships")
                .unwrap_or_default()
        ),
    );
    obj.insert(
        "address_supplement".into(),
        s_opt(&row, "address_supplement"),
    );
    obj.insert("street_address".into(), s_opt(&row, "street_address"));
    obj.insert("city".into(), s_opt(&row, "city"));
    obj.insert("state".into(), s_opt(&row, "state"));
    obj.insert("zip_code".into(), s_opt(&row, "zip_code"));
    obj.insert("primary_language".into(), s_opt(&row, "primary_language"));
    obj.insert("needs_interpreter".into(), b_opt(&row, "needs_interpreter"));
    obj.insert("location".into(), s_opt(&row, "location"));
    obj.insert("location_detailed".into(), s_opt(&row, "location_detailed"));
    obj.insert("wants_membership".into(), b_opt(&row, "wants_membership"));
    obj.insert("selected_program".into(), s_opt(&row, "selected_program"));
    obj.insert("can_travel".into(), b_opt(&row, "can_travel"));
    obj.insert(
        "has_medical_records".into(),
        s_opt(&row, "has_medical_records"),
    );
    obj.insert(
        "records_in_accepted_language".into(),
        b_opt(&row, "records_in_accepted_language"),
    );
    obj.insert(
        "has_travel_documents".into(),
        b_opt(&row, "has_travel_documents"),
    );
    obj.insert(
        "currently_in_treatment".into(),
        b_opt(&row, "currently_in_treatment"),
    );
    obj.insert(
        "has_health_risk_for_travel".into(),
        b_opt(&row, "has_health_risk_for_travel"),
    );
    obj.insert(
        "primary_concern_text".into(),
        s_opt(&row, "primary_concern_text"),
    );
    obj.insert(
        "additional_concerns".into(),
        s_opt(&row, "additional_concerns"),
    );
    obj.insert(
        "services".into(),
        json!(
            row.try_get::<Vec<String>, _>("services")
                .unwrap_or_default()
        ),
    );
    obj.insert("has_insurance".into(), b_opt(&row, "has_insurance"));
    obj.insert(
        "insurance_covers_germany".into(),
        s_opt(&row, "insurance_covers_germany"),
    );
    obj.insert(
        "insurance_provider".into(),
        s_opt(&row, "insurance_provider"),
    );
    obj.insert("insurance_number".into(), s_opt(&row, "insurance_number"));
    obj.insert("insurance_type".into(), s_opt(&row, "insurance_type"));
    obj.insert(
        "trusted_contact_name".into(),
        s_opt(&row, "trusted_contact_name"),
    );
    obj.insert(
        "trusted_contact_phone".into(),
        s_opt(&row, "trusted_contact_phone"),
    );
    obj.insert(
        "trusted_contact_email".into(),
        s_opt(&row, "trusted_contact_email"),
    );
    obj.insert(
        "trusted_contact_relation".into(),
        s_opt(&row, "trusted_contact_relation"),
    );
    obj.insert(
        "trusted_contact_birth_date".into(),
        row.try_get::<Option<NaiveDate>, _>("trusted_contact_birth_date")
            .ok()
            .flatten()
            .map(|date| Value::String(date.format("%Y-%m-%d").to_string()))
            .unwrap_or(Value::Null),
    );
    obj.insert(
        "trusted_contact_address".into(),
        s_opt(&row, "trusted_contact_address"),
    );
    let stored_trusted_contacts = row
        .try_get::<Value, _>("trusted_contacts")
        .unwrap_or_else(|_| json!([]));
    let trusted_contacts = if stored_trusted_contacts
        .as_array()
        .is_some_and(|contacts| !contacts.is_empty())
    {
        stored_trusted_contacts
    } else {
        let legacy_name = row
            .try_get::<Option<String>, _>("trusted_contact_name")
            .ok()
            .flatten()
            .and_then(|value| normalized_contact_text(Some(&value)));
        match legacy_name {
            Some(name) => json!([{
                "id": lead_id,
                "name": name,
                "email": row.try_get::<Option<String>, _>("trusted_contact_email").ok().flatten(),
                "phone": row.try_get::<Option<String>, _>("trusted_contact_phone").ok().flatten(),
                "relation": row.try_get::<Option<String>, _>("trusted_contact_relation").ok().flatten(),
                "birth_date": row
                    .try_get::<Option<NaiveDate>, _>("trusted_contact_birth_date")
                    .ok()
                    .flatten()
                    .map(|date| date.format("%Y-%m-%d").to_string()),
                "address": row.try_get::<Option<String>, _>("trusted_contact_address").ok().flatten(),
            }]),
            None => json!([]),
        }
    };
    obj.insert("trusted_contacts".into(), trusted_contacts);
    obj.insert("portal_account".into(), lead_portal_account_summary(&row));
    obj.insert(
        "preferred_location".into(),
        s_opt(&row, "preferred_location"),
    );
    obj.insert("visit_timing".into(), s_opt(&row, "visit_timing"));
    obj.insert("message".into(), s_opt(&row, "message"));
    obj.insert(
        "consent_automated_contact".into(),
        Value::Bool(b_req(&row, "consent_automated_contact")),
    );
    obj.insert(
        "consent_healthcare".into(),
        Value::Bool(b_req(&row, "consent_healthcare")),
    );
    obj.insert(
        "consent_opt_out".into(),
        Value::Bool(b_req(&row, "consent_opt_out")),
    );
    obj.insert(
        "consent_privacy_practices".into(),
        Value::Bool(b_req(&row, "consent_privacy_practices")),
    );
    obj.insert(
        "raw_payload".into(),
        row.try_get::<Option<Value>, _>("raw_payload")
            .ok()
            .flatten()
            .unwrap_or(Value::Null),
    );
    obj.insert("intake_source".into(), s_opt(&row, "intake_source"));
    obj.insert("flow".into(), s_opt(&row, "flow"));
    obj.insert(
        "lead_type".into(),
        Value::String(
            lead_type_from_origin(
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("console_promoted_at")
                    .unwrap_or_default()
                    .is_some(),
                row.try_get::<Option<String>, _>("intake_source")
                    .unwrap_or_default()
                    .as_deref(),
                row.try_get::<Option<String>, _>("source")
                    .unwrap_or_default()
                    .as_deref(),
                row.try_get::<Option<String>, _>("flow")
                    .unwrap_or_default()
                    .as_deref(),
            )
            .to_string(),
        ),
    );
    obj.insert(
        "console_promoted_at".into(),
        rfc(row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("console_promoted_at")
            .ok()
            .flatten()),
    );
    obj.insert(
        "console_promoted_by".into(),
        row.try_get::<Option<Uuid>, _>("console_promoted_by")
            .ok()
            .flatten()
            .map(|id| json!(id))
            .unwrap_or(Value::Null),
    );
    obj.insert("locale".into(), s_opt(&row, "locale"));
    obj.insert(
        "submitted_at".into(),
        rfc(row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("submitted_at")
            .ok()
            .flatten()),
    );
    obj.insert(
        "compliance_status".into(),
        Value::String(s_req(&row, "compliance_status")),
    );
    obj.insert(
        "qualification_status".into(),
        Value::String(s_req(&row, "qualification_status")),
    );
    obj.insert(
        "status_changed_at".into(),
        rfc(row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("status_changed_at")
            .ok()),
    );
    obj.insert(
        "converted_patient_id".into(),
        row.try_get::<Option<Uuid>, _>("converted_patient_id")
            .ok()
            .flatten()
            .map(|id| json!(id))
            .unwrap_or(Value::Null),
    );
    obj.insert(
        "intake_model".into(),
        Value::String(
            row.try_get::<String, _>("intake_model")
                .unwrap_or_else(|_| "legacy".to_string()),
        ),
    );
    obj.insert(
        "prospect_patient_id".into(),
        row.try_get::<Option<Uuid>, _>("prospect_patient_id")
            .ok()
            .flatten()
            .map(|id| json!(id))
            .unwrap_or(Value::Null),
    );
    obj.insert(
        "repeat_patient_id".into(),
        row.try_get::<Option<Uuid>, _>("repeat_patient_id")
            .ok()
            .flatten()
            .map(|id| json!(id))
            .unwrap_or(Value::Null),
    );
    obj.insert(
        "repeat_patient_pid".into(),
        s_opt(&row, "repeat_patient_pid"),
    );
    obj.insert(
        "referrer_patient_id".into(),
        row.try_get::<Option<Uuid>, _>("referrer_patient_id")
            .ok()
            .flatten()
            .map(|id| json!(id))
            .unwrap_or(Value::Null),
    );
    obj.insert(
        "referrer_patient_pid".into(),
        s_opt(&row, "referrer_patient_pid"),
    );
    obj.insert(
        "referrer_patient_name".into(),
        s_opt(&row, "referrer_patient_name"),
    );
    obj.insert(
        "prospect_patient_lifecycle".into(),
        row.try_get::<Option<String>, _>("prospect_patient_lifecycle")
            .ok()
            .flatten()
            .map(Value::String)
            .unwrap_or(Value::Null),
    );
    obj.insert(
        "prospect_case_id".into(),
        row.try_get::<Option<Uuid>, _>("prospect_case_id")
            .ok()
            .flatten()
            .map(|id| json!(id))
            .unwrap_or(Value::Null),
    );
    obj.insert("notes".into(), s_opt(&row, "notes"));
    obj.insert(
        "services_internal_note".into(),
        s_opt(&row, "services_internal_note"),
    );
    obj.insert(
        "requested_specialties".into(),
        row.try_get::<Value, _>("requested_specialties")
            .unwrap_or_else(|_| json!([])),
    );
    obj.insert(
        "wizard_state".into(),
        row.try_get::<Value, _>("wizard_state")
            .unwrap_or_else(|_| json!({})),
    );
    obj.insert("user_agent".into(), s_opt(&row, "user_agent"));
    obj.insert(
        "created_at".into(),
        rfc(row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            .ok()),
    );
    obj.insert(
        "updated_at".into(),
        rfc(row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")
            .ok()),
    );
    let source_id = |col: &str| row.try_get::<Option<Uuid>, _>(col).ok().flatten();
    let (source_relation_id, source_contact_lead_id, source_contact_id) = (
        source_id("source_relation_id"),
        source_id("source_contact_lead_id"),
        source_id("source_contact_id"),
    );
    obj.insert("source_relation_id".into(), json!(source_relation_id));
    obj.insert(
        "source_contact_lead_id".into(),
        json!(source_contact_lead_id),
    );
    obj.insert("source_contact_id".into(), json!(source_contact_id));
    let source_pep_hint = match crate::routes::lead_source_person::source_pep_hint(
        &state.db,
        source_relation_id,
        source_contact_lead_id,
        source_contact_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "load lead: source PEP hint");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load lead");
        }
    };
    obj.insert(
        "source_pep_hint".into(),
        crate::routes::lead_source_person::hint_json(source_pep_hint),
    );
    let readiness = match load_lead_conversion_readiness(&state, lead_id).await {
        Ok(Some(readiness)) => readiness,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(resp) => return resp,
    };
    let qualification_status = s_req(&row, "qualification_status");
    let failed_outcome_status = row
        .try_get::<String, _>("failed_outcome_status")
        .unwrap_or_else(|_| "none".to_string());
    let converted_patient_id = row
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .ok()
        .flatten();
    let created_at = row
        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let failed_processed_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("failed_processed_at")
        .unwrap_or_default();
    let lifecycle = match load_lead_lifecycle(
        &state,
        lead_id,
        &qualification_status,
        &failed_outcome_status,
        converted_patient_id,
        created_at,
        failed_processed_at,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    obj.insert("attachments".into(), Value::Array(attachments));
    obj.insert("readiness".into(), readiness.payload);
    obj.insert("failed_outcome".into(), failed_outcome_payload(&row));
    obj.insert("lifecycle".into(), lifecycle);
    let outside_purge = match leads_outside_unqualified_purge(&state.db, &[lead_id]).await {
        Ok(ids) => ids.contains(&lead_id),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "load lead: purge exceptions");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load lead");
        }
    };
    obj.insert(
        "retention_deadline_at".into(),
        lead_retention_deadline_json(
            load_unqualified_lead_retention(&state.db).await.as_ref(),
            &row,
            outside_purge,
        ),
    );
    let video_call_targets = if lead_service_grid_only(&auth) {
        Vec::new()
    } else {
        match crate::routes::lead_portal_intake::active_lead_portal_targets(&state.db, lead_id)
            .await
        {
            Ok(targets) => targets,
            Err(e) => {
                tracing::error!(error = %e, lead_id = %lead_id, "load lead: video call targets");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load lead");
            }
        }
    };
    obj.insert("video_call_targets".into(), json!(video_call_targets));

    let lead = Value::Object(obj);
    if lead_service_grid_only(&auth) {
        return Json(lead_service_grid_projection(&lead)).into_response();
    }
    if !lead_medical_visible(&auth) {
        return Json(lead_without_medical_fields(lead)).into_response();
    }
    Json(lead).into_response()
}

pub(super) fn lead_service_grid_only(auth: &AuthUser) -> bool {
    auth.can(Capability::LeadsView) && !crate::routes::lead_payer::may_view(auth)
}

pub(super) fn lead_medical_visible(auth: &AuthUser) -> bool {
    auth.can(Capability::PatientsMedicalView)
}

pub(super) const LEAD_MEDICAL_FIELDS: &[&str] = &[
    "primary_concern_text",
    "additional_concerns",
    "message",
    "notes",
    "selected_program",
    "currently_in_treatment",
    "has_health_risk_for_travel",
    "has_medical_records",
    "records_in_accepted_language",
    "has_insurance",
    "insurance_covers_germany",
    "insurance_provider",
    "insurance_number",
    "insurance_type",
    "raw_payload",
];

pub(super) fn lead_without_medical_fields(lead: Value) -> Value {
    let Value::Object(mut fields) = lead else {
        return lead;
    };
    for key in LEAD_MEDICAL_FIELDS {
        if fields.contains_key(*key) {
            fields.insert((*key).to_string(), Value::Null);
        }
    }
    fields.insert("requested_specialties".into(), json!([]));
    fields.insert("wizard_state".into(), json!({}));
    if let Some(outcome) = fields
        .get_mut("failed_outcome")
        .and_then(Value::as_object_mut)
    {
        if outcome.contains_key("note") {
            outcome.insert("note".into(), Value::Null);
        }
        if let Some(reason) = outcome.get("reason").and_then(Value::as_str) {
            let code = anonymised_failure_reason(reason).to_string();
            outcome.insert("reason".into(), json!(code));
        }
    }
    if let Some(history) = fields
        .get_mut("lifecycle")
        .and_then(|lifecycle| lifecycle.get_mut("history"))
        .and_then(Value::as_array_mut)
    {
        for event in history.iter_mut() {
            let transition = event["transition_kind"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let note = event["note"].as_str().map(str::to_string);
            let metadata = event["metadata"].clone();
            if let Some((next_note, next_metadata)) =
                scrubbed_lifecycle_event(&transition, note.as_deref(), &metadata)
            {
                event["note"] = json!(next_note);
                event["metadata"] = next_metadata;
            }
        }
    }
    if let Some(attachments) = fields.get("attachments").and_then(Value::as_array) {
        let count = attachments.len();
        fields.insert("attachment_count".into(), json!(count));
        fields.insert("attachments".into(), json!([]));
    }
    fields.insert("medical_fields_hidden".into(), Value::Bool(true));
    Value::Object(fields)
}

pub(super) fn lead_update_medical_fields(body: &UpdateLeadRequest) -> Vec<&'static str> {
    [
        ("notes", body.notes.is_some()),
        ("primary_concern_text", body.primary_concern_text.is_some()),
        ("additional_concerns", body.additional_concerns.is_some()),
        ("selected_program", body.selected_program.is_some()),
        ("has_medical_records", body.has_medical_records.is_some()),
        ("has_insurance", body.has_insurance.is_some()),
        (
            "insurance_covers_germany",
            body.insurance_covers_germany.is_some(),
        ),
        ("insurance_provider", body.insurance_provider.is_some()),
        ("insurance_number", body.insurance_number.is_some()),
        ("insurance_type", body.insurance_type.is_some()),
        (
            "requested_specialties",
            body.requested_specialties.is_some(),
        ),
        ("wizard_state", body.wizard_state.is_some()),
    ]
    .into_iter()
    .filter_map(|(field, sent)| sent.then_some(field))
    .collect()
}

pub(super) const LEAD_SERVICE_GRID_FIELDS: &[&str] = &[
    "id",
    "first_name",
    "last_name",
    "qualification_status",
    "status_changed_at",
    "submitted_at",
    "created_at",
    "updated_at",
    "lead_type",
    "source",
    "country",
    "city",
    "email",
    "phone",
    "primary_phone_type",
    "whatsapp_number",
    "whatsapp_consent",
    "primary_language",
    "locale",
    "needs_interpreter",
    "services",
    "preferred_location",
    "visit_timing",
    "location",
    "can_travel",
    "wants_membership",
    "repeat_patient_id",
    "attachment_count",
];

pub(super) fn lead_service_grid_projection(lead: &Value) -> Value {
    let Some(source) = lead.as_object() else {
        return Value::Null;
    };
    let mut projected = serde_json::Map::with_capacity(LEAD_SERVICE_GRID_FIELDS.len() + 8);
    for key in LEAD_SERVICE_GRID_FIELDS {
        if let Some(value) = source.get(*key) {
            projected.insert((*key).to_string(), value.clone());
        }
    }
    projected.insert("intake_source".into(), Value::Null);
    projected.insert("flow".into(), Value::Null);
    projected.insert("notes".into(), Value::Null);
    projected.insert("message".into(), Value::Null);
    projected.insert("attachments".into(), json!([]));
    projected.insert("trusted_contacts".into(), json!([]));
    projected.insert("requested_specialties".into(), json!([]));
    projected.insert("wizard_state".into(), json!({}));
    projected.insert("qualification_ready".into(), Value::Bool(false));
    projected.insert("conversion_ready".into(), Value::Bool(false));
    projected.insert(
        "readiness".into(),
        json!({
            "qualification_ready": false,
            "conversion_ready": false,
            "qualification_reasons": [],
            "blocking_reasons": [],
            "checks": [],
            "steps": [],
        }),
    );
    Value::Object(projected)
}

pub(super) async fn lead_pep_status_checked(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT COALESCE(
                  wizard_state #> '{aml_enhanced_due_diligence,pepStatusChecked}' = 'true'::jsonb,
                  false)
           FROM leads WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut **tx)
    .await
}

pub(super) fn pep_status_audit_action(previous: bool, current: bool) -> Option<&'static str> {
    match (previous, current) {
        (false, true) => Some("lead_pep_status_checked"),
        (true, false) => Some("lead_pep_status_unchecked"),
        _ => None,
    }
}
