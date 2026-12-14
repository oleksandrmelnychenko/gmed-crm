use super::*;

pub(super) async fn get_lead_portal_intake(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::LeadsView) {
        return response;
    }
    let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {PERSONAL_DATA_COLUMNS}, l.portal_field_updates, l.portal_submitted_at,
                  ({CHANGED_SINCE_SUBMIT_SQL}) AS changed_since_submit,
                  l.portal_trusted_persons,
                  l.wizard_state->>'step1_fill_mode' AS fill_mode,
                  (SELECT u.role FROM users u WHERE u.id = l.portal_submitted_by) AS submitted_by_role,
                  EXISTS(
                      SELECT 1 FROM lead_portal_access a
                      WHERE a.lead_id = l.id AND a.user_id = l.portal_submitted_by AND a.kind = 'guardian'
                  ) AS submitted_by_guardian
           FROM leads l
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return internal(error, "load lead"),
    };
    let data = PersonalData::from_row(&row);
    let updates: Value = row
        .try_get("portal_field_updates")
        .unwrap_or_else(|_| json!({}));
    let changed_flag = row
        .try_get::<bool, _>("changed_since_submit")
        .unwrap_or(false);
    let statements_visible = lead_payer::may_view(&auth);
    let medical = auth.can(Capability::PatientsMedicalView);
    let subject_name = [data.first_name.as_str(), data.last_name.as_str()].join(" ");

    let (
        follow_up_opt,
        declaration,
        all_uploads,
        (identification, identification_updated_at),
        staff_identity_rows,
        consents,
        own_login_closed,
        payer_link,
        consent_form,
        guardians,
        rep_base,
    ) = match tokio::try_join!(
        Box::pin(async {
            if !(statements_visible || changed_flag) {
                return Ok(None);
            }
            let mut conn = state
                .db
                .acquire()
                .await
                .map_err(|error| internal(error, "load the follow-up state"))?;
            crate::risk::cabinet::follow_up_json(&mut conn, lead_id, auth.user_id)
                .await
                .map(Some)
                .map_err(|error| internal(error, "load the follow-up state"))
        }),
        Box::pin(async {
            let mut conn = state
                .db
                .acquire()
                .await
                .map_err(|error| internal(error, "load payer"))?;
            lead_payer::load_declaration(&mut conn, lead_id)
                .await
                .map_err(|error| internal(error, "load payer"))
        }),
        Box::pin(async {
            sqlx::query(
                r#"SELECT u.document_id, u.kind, u.created_at, u.access_kind, u.reviewed_at,
                          d.original_filename, d.auto_name, d.signed_at,
                          c.granted_at AS consent_given_at, c.revoked_at AS consent_revoked_at,
                          c.context->>'text_version' AS consent_version
                   FROM lead_portal_uploads u
                   JOIN documents d ON d.id = u.document_id
                   LEFT JOIN consent_records c ON c.id = u.consent_record_id
                   WHERE u.lead_id = $1 AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
                   ORDER BY u.created_at"#,
            )
            .bind(lead_id)
            .fetch_all(&state.db)
            .await
            .map_err(|error| internal(error, "load uploads"))
        }),
        Box::pin(async {
            if !statements_visible {
                return Ok((Identification::default(), None));
            }
            load_identification(&state.db, lead_id)
                .await
                .map_err(|error| internal(error, "load identification"))
        }),
        Box::pin(async {
            if !statements_visible {
                return Ok(Vec::new());
            }
            sqlx::query(
                r#"SELECT d.id AS document_id, d.created_at, d.original_filename, d.auto_name,
                          d.signed_at, NULL::timestamptz AS reviewed_at
                   FROM documents d
                   WHERE d.lead_id = $1
                     AND (d.art = 'identity' OR d.compliance_kind = 'identity')
                     AND d.status = 'active'
                     AND d.file_deleted_at IS NULL
                     AND NOT d.is_medical
                     AND NOT EXISTS (
                         SELECT 1 FROM lead_portal_uploads u WHERE u.document_id = d.id)
                   ORDER BY d.created_at"#,
            )
            .bind(lead_id)
            .fetch_all(&state.db)
            .await
            .map_err(|error| internal(error, "load staff identity documents"))
        }),
        Box::pin(async {
            sqlx::query(
                r#"SELECT c.id, c.consent_type, c.granted_at, c.revoked_at,
                          c.context->>'text_version' AS version,
                          c.context->>'access_kind' AS access_kind,
                          c.context->'recorded_by_staff'->>'how' AS recorded_how,
                          c.context->'recorded_by_staff'->>'note' AS recorded_note
                   FROM consent_records c
                   WHERE c.lead_id = $1 AND c.consent_type = ANY($2) AND c.granted = true
                   ORDER BY c.granted_at"#,
            )
            .bind(lead_id)
            .bind(
                ConsentPurpose::ALL
                    .iter()
                    .map(|purpose| purpose.consent_type())
                    .collect::<Vec<_>>(),
            )
            .fetch_all(&state.db)
            .await
            .map_err(|error| internal(error, "load consents"))
        }),
        Box::pin(async {
            sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
                r#"SELECT l.portal_user_id IS NOT NULL AND {OWN_LOGIN_CLOSED_SQL}
                   FROM leads l WHERE l.id = $1"#
            )))
            .bind(lead_id)
            .fetch_optional(&state.db)
            .await
            .map(|value| value.unwrap_or(false))
            .map_err(|error| internal(error, "check the minor's own login"))
        }),
        Box::pin(async {
            if !statements_visible {
                return Ok(Value::Null);
            }
            crate::routes::lead_payer_link::intake_summary(&state, lead_id)
                .await
                .map_err(|error| internal(error, "load payer link"))
        }),
        Box::pin(async {
            if !statements_visible {
                return Ok(Value::Null);
            }
            crate::routes::lead_portal_consent_view::load(&state.db, lead_id, &subject_name)
                .await
                .map_err(|error| internal(error, "load consent choices"))
        }),
        Box::pin(async {
            if !statements_visible {
                return Ok(Value::Null);
            }
            crate::routes::lead_portal_guardians::guardian_access_summary(&state.db, lead_id)
                .await
                .map_err(|error| internal(error, "load guardians"))
        }),
        Box::pin(async {
            if !statements_visible {
                return Ok(None);
            }
            let mut conn = state
                .db
                .acquire()
                .await
                .map_err(|error| internal(error, "load representation"))?;
            let loaded = lead_representatives::load(&mut conn, lead_id)
                .await
                .map_err(|error| internal(error, "load representation"))?
                .unwrap_or_default();
            let (payer_extras, billing_extras) =
                crate::risk::cabinet::payer_extras(&mut conn, lead_id)
                    .await
                    .map_err(|error| internal(error, "load representation"))?;
            let stored_recipient = lead_invoice_recipient::load(&mut conn, lead_id)
                .await
                .map_err(|error| internal(error, "load representation"))?;
            Ok(Some((
                loaded,
                payer_extras,
                billing_extras,
                stored_recipient,
            )))
        }),
    ) {
        Ok(loaded) => loaded,
        Err(response) => return response,
    };

    let changed_since_submit = changed_flag
        && follow_up_opt
            .as_ref()
            .is_some_and(|value| value["required"] == json!(true));
    let payer_marker = declaration.as_ref().and_then(|declaration| {
        let update = updates.get(PAYER_MARKER)?;
        let current = value_marker(
            lead_id,
            PAYER_MARKER,
            Some(&lead_payer::portal_marker_value(declaration)),
        );
        (update.get("hash").and_then(Value::as_str) == Some(current.as_str())).then(|| {
            json!({
                "at": update.get("at").cloned().unwrap_or(Value::Null),
                "access_kind": update.get("kind").cloned().unwrap_or(Value::Null),
            })
        })
    });
    let billing_updated_at = declaration.as_ref().and_then(|declaration| {
        let update = updates.get(BILLING_MARKER)?;
        let current = value_marker(
            lead_id,
            BILLING_MARKER,
            Some(&declaration.billing_marker_value()),
        );
        if update.get("hash").and_then(Value::as_str) == Some(current.as_str()) {
            update.get("at").cloned()
        } else {
            None
        }
    });
    let uploads_of = |kind: UploadKind| -> Vec<&PgRow> {
        all_uploads
            .iter()
            .filter(|upload| {
                upload.try_get::<String, _>("kind").ok().as_deref() == Some(kind.as_str())
            })
            .collect()
    };
    let (identity_uploads, uploads) = (
        uploads_of(UploadKind::Identity),
        uploads_of(UploadKind::Medical),
    );
    let staff_file = |upload: &&PgRow| {
        json!({
            "id": upload.try_get::<Uuid, _>("document_id").ok(),
            "file_name": upload_file_name(upload),
            "uploaded_at": upload.try_get::<DateTime<Utc>, _>("created_at").ok(),
            "reviewed": upload_taken_over(upload),
        })
    };
    let mut identity_documents: Vec<Value> = identity_uploads
        .iter()
        .filter(|_| statements_visible)
        .map(staff_file)
        .collect();
    let staff_identity_documents: Vec<Value> = staff_identity_rows
        .iter()
        .map(|row| {
            let mut file = staff_file(&row);
            file["uploaded_by_staff"] = json!(true);
            file
        })
        .collect();
    let need_reused_identity =
        statements_visible && identity_documents.is_empty() && staff_identity_documents.is_empty();
    let enhanced_updated_at = if statements_visible {
        updates.get(ENHANCED_DETAILS_MARKER).and_then(|update| {
            let current = value_marker(
                lead_id,
                ENHANCED_DETAILS_MARKER,
                Some(&enhanced_marker_value(
                    declaration.as_ref(),
                    &identification,
                )),
            );
            (update.get("hash").and_then(Value::as_str) == Some(current.as_str()))
                .then(|| update.get("at").cloned())
                .flatten()
        })
    } else {
        None
    };
    let rep_prepped = rep_base.map(|(loaded, payer_extras, billing_extras, stored_recipient)| {
        let mut recipient = stored_recipient.unwrap_or_default();
        let _ = lead_invoice_recipient::resolve_parent(&mut recipient, &loaded.representation);
        let recipient_updated_at = updates
            .get(INVOICE_RECIPIENT_MARKER)
            .filter(|update| {
                update.get("hash").and_then(Value::as_str)
                    == Some(
                        value_marker(
                            lead_id,
                            INVOICE_RECIPIENT_MARKER,
                            Some(&recipient.marker_value()),
                        )
                        .as_str(),
                    )
            })
            .and_then(|update| update.get("at").cloned());
        (
            loaded,
            payer_extras,
            billing_extras,
            recipient,
            recipient_updated_at,
        )
    });
    let enhanced_updated_is_present = enhanced_updated_at
        .as_ref()
        .is_some_and(|value| !value.is_null());
    let recipient_updated_is_present = rep_prepped
        .as_ref()
        .and_then(|(_, _, _, _, at)| at.as_ref())
        .is_some_and(|value| !value.is_null());

    let (
        identification_updated_by,
        reused_identity,
        extra_opt,
        (identification_json, patient_request_reason),
        (unsent_changes, unsent_fields),
    ) = match tokio::try_join!(
        Box::pin(async {
            if identification_updated_at.is_none() {
                return Ok(None);
            }
            sqlx::query_scalar::<_, String>(
                "SELECT u.role FROM lead_gwg_declarations g JOIN users u ON u.id = g.updated_by              WHERE g.lead_id = $1",
            )
            .bind(lead_id)
            .fetch_optional(&state.db)
            .await
            .map(|role| role.map(|role| if role == "patient" { "self" } else { "staff" }))
            .map_err(|error| internal(error, "load identification author"))
        }),
        Box::pin(async {
            if !need_reused_identity {
                return Ok(Vec::new());
            }
            let mut conn = state
                .db
                .acquire()
                .await
                .map_err(|error| internal(error, "load reused identity documents"))?;
            reused_own_identity_documents(&mut conn, lead_id, crate::app_time::today())
                .await
                .map_err(|error| internal(error, "load reused identity documents"))
        }),
        Box::pin(async {
            let Some((loaded, _, _, _, _)) = rep_prepped.as_ref() else {
                return Ok(None);
            };
            let mut conn = state
                .db
                .acquire()
                .await
                .map_err(|error| internal(error, "load representation"))?;
            extra_state(
                &mut conn,
                lead_id,
                declaration.as_ref(),
                &loaded.representation,
                None,
            )
            .await
            .map(Some)
            .map_err(|error| internal(error, "load representation"))
        }),
        Box::pin(async {
            crate::risk::cabinet::staff_statements(
                &state.db,
                lead_id,
                identification.to_json(),
                statements_visible,
                medical,
            )
            .await
            .map_err(|error| internal(error, "load statements"))
        }),
        Box::pin(async {
            if !statements_visible {
                return Ok((Vec::new(), Map::new()));
            }
            let personal = patient_field_markers(lead_id, &data, &updates);
            let identification_hash = value_marker(
                lead_id,
                IDENTIFICATION_MARKER,
                Some(&identification.marker_value()),
            );
            let current = |key: &str, hash: &str| match key {
                PAYER_MARKER => payer_marker.is_some(),
                BILLING_MARKER => billing_updated_at.is_some(),
                ENHANCED_DETAILS_MARKER => enhanced_updated_is_present,
                INVOICE_RECIPIENT_MARKER => recipient_updated_is_present,
                IDENTIFICATION_MARKER => hash == identification_hash,
                key if EDITABLE_FIELDS.contains(&key) => personal.get(key).is_some(),
                _ => true,
            };
            let mut conn = state
                .db
                .acquire()
                .await
                .map_err(|error| internal(error, "load unsent changes"))?;
            crate::risk::cabinet::unsent_client_changes(&mut conn, lead_id, &updates, current)
                .await
                .map_err(|error| internal(error, "load unsent changes"))
        }),
    ) {
        Ok(loaded) => loaded,
        Err(response) => return response,
    };

    for doc in reused_identity {
        identity_documents.push(json!({
            "id": doc.document_id,
            "file_name": doc.file_name,
            "uploaded_at": doc.uploaded_at,
            "reviewed": doc.reviewed,
            "from_other_request": true,
        }));
    }
    let (
        representation,
        representation_updated_at,
        billing,
        billing_updated_at,
        enhanced_details,
        payer_organisation,
    ) = if let (
        Some((loaded, payer_extras, billing_extras, recipient, recipient_updated_at)),
        Some(extra),
    ) = (rep_prepped, extra_opt)
    {
        let route_by = payment_route_by(declaration.as_ref(), &loaded.representation, None);
        let mut enhanced_details = extra.questions.to_json();
        enhanced_details["check_required"] = json!(extra.questions.check_required);
        enhanced_details["answers"] = enhanced_answers_json(declaration.as_ref(), &identification);
        enhanced_details["funds_proof_documents"] = json!(
            uploads_of(UploadKind::SelfFundsProof)
                .iter()
                .map(staff_file)
                .collect::<Vec<_>>()
        );
        enhanced_details["updated_at"] = json!(enhanced_updated_at);
        let follow_up = follow_up_opt.unwrap_or(Value::Null);
        enhanced_details["relationship_proof_requested"] = json!(
            declaration
                .as_ref()
                .is_some_and(|payer| payer.is_third_party())
                && follow_up["blocks"]
                    .as_array()
                    .is_some_and(|blocks| blocks.iter().any(|block| block == "B"))
        );
        enhanced_details["missing"] =
            json!(missing_extra(declaration.as_ref(), &identification, extra));
        enhanced_details["relationship_proof_documents"] = json!(
            uploads_of(UploadKind::RelationshipProof)
                .iter()
                .map(staff_file)
                .collect::<Vec<_>>()
        );
        let mut billing = declaration
            .clone()
            .unwrap_or_default()
            .billing_staff_json(route_by);
        crate::risk::cabinet::merge_into(&mut billing, billing_extras);
        crate::risk::cabinet::merge_into(&mut billing, recipient.portal_json());
        billing["recipient_updated_at"] = json!(recipient_updated_at);
        let mut representation = lead_representatives::staff_payload(&loaded);
        if !auth.can(Capability::PatientsView) {
            lead_representatives::mask_patient_linked(&loaded, &mut representation);
        }
        (
            representation,
            lead_representatives::updated_at(&loaded, &updates),
            billing,
            billing_updated_at,
            enhanced_details,
            declaration
                .as_ref()
                .filter(|payer| payer.is_organisation() && payer_marker.is_some())
                .map(|_| {
                    json!({
                        "legal_form": payer_extras["organisation_legal_form"],
                        "register_number": payer_extras["organisation_register_number"],
                        "contact_name": payer_extras["organisation_contact_name"],
                    })
                })
                .unwrap_or(Value::Null),
        )
    } else {
        (
            Value::Null,
            None,
            Value::Null,
            None,
            Value::Null,
            Value::Null,
        )
    };
    let trusted_persons = if statements_visible {
        row.try_get::<Value, _>("portal_trusted_persons")
            .ok()
            .filter(Value::is_array)
            .unwrap_or_else(|| json!([]))
    } else {
        Value::Null
    };
    let time = |row: &PgRow, column: &str| {
        row.try_get::<Option<DateTime<Utc>>, _>(column)
            .ok()
            .flatten()
    };
    let submitted_at = time(&row, "portal_submitted_at");
    let upload_items: Vec<Value> = if medical {
        uploads
            .iter()
            .map(|upload| {
                json!({
                    "document_id": upload.try_get::<Uuid, _>("document_id").ok(),
                    "uploaded_at": time(upload, "created_at"),
                    "added_after_submit": submitted_at
                        .zip(time(upload, "created_at"))
                        .is_some_and(|(sent, uploaded)| uploaded > sent),
                    "access_kind": upload.try_get::<String, _>("access_kind").ok(),
                    "reviewed_at": time(upload, "reviewed_at"),
                    "consent_given_at": time(upload, "consent_given_at"),
                    "consent_revoked_at": time(upload, "consent_revoked_at"),
                    "consent_version": upload.try_get::<Option<String>, _>("consent_version").ok().flatten(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let consent_items: Vec<Value> = consents
        .iter()
        .filter(|consent| {
            statements_visible
                && (medical
                    || consent.try_get::<String, _>("consent_type").ok().as_deref()
                        != Some("health_data_processing"))
        })
        .map(|consent| {
            json!({
                "id": consent.try_get::<Uuid, _>("id").ok(),
                "type": consent.try_get::<String, _>("consent_type").ok(),
                "given_at": time(consent, "granted_at"),
                "revoked_at": time(consent, "revoked_at"),
                "version": consent.try_get::<Option<String>, _>("version").ok().flatten(),
                "access_kind": consent.try_get::<Option<String>, _>("access_kind").ok().flatten(),
                "recorded_how": consent.try_get::<Option<String>, _>("recorded_how").ok().flatten(),
                "recorded_note": consent.try_get::<Option<String>, _>("recorded_note").ok().flatten(),
            })
        })
        .collect();
    let fill_mode = match row
        .try_get::<Option<String>, _>("fill_mode")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("patient") => "patient",
        _ => "staff",
    };
    let submitted_by = if !statements_visible {
        None
    } else if row
        .try_get::<bool, _>("submitted_by_guardian")
        .unwrap_or(false)
    {
        Some("guardian")
    } else {
        row.try_get::<Option<String>, _>("submitted_by_role")
            .ok()
            .flatten()
            .map(|role| if role == "patient" { "self" } else { "staff" })
    };
    Json(json!({
        "lead_id": lead_id,
        "fill_mode": fill_mode,
        "unsent_changes": unsent_changes,
        "unsent_fields": unsent_fields,
        "patient_fields": patient_field_markers(lead_id, &data, &updates),
        "patient_payer": payer_marker,
        "payer_organisation": payer_organisation,
        "progress": {
            "filled": data.filled_count(),
            "total": PROGRESS_FIELDS.len(),
            "documents": uploads.len(),
            "submitted_at": time(&row, "portal_submitted_at"),
        },
        "submitted_at": time(&row, "portal_submitted_at"),
        "changed_since_submit": changed_since_submit,
        "submitted_by": submitted_by,
        "consents": consent_items,
        "consent_form": consent_form,
        "disclosure": consent_form.get("disclosure").cloned().unwrap_or(Value::Null),
        "trusted_persons": trusted_persons,
        "uploads": upload_items,
        "uploads_hidden": !medical,
        "identification": identification_json,
        "identification_updated_at": identification_updated_at,
        "identification_updated_by": identification_updated_by,
        "marker_kinds": if statements_visible { marker_kinds(&updates) } else { json!({}) },
        "patient_request_reason": patient_request_reason,
        "identification_hidden": !statements_visible,
        "identity_documents": identity_documents,
        "staff_identity_documents": staff_identity_documents,
        "representation": representation,
        "representation_updated_at": representation_updated_at,
        "billing": billing,
        "billing_updated_at": billing_updated_at,
        "enhanced_details": enhanced_details,
        "payer_link": payer_link,
        "guardians": guardians,
        "minor": crate::routes::leads::is_minor_on(data.date_of_birth, crate::app_time::today()),
        "own_login_closed": own_login_closed,
        "can_issue": crate::routes::lead_portal_account::may_issue_portal_password(auth.role),
        "can_review_uploads": medical && auth.can(Capability::LeadsEdit),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct FillModeRequest {
    pub(super) mode: String,
}

pub(super) async fn set_step1_fill_mode(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<FillModeRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mode = body.mode.trim();
    if mode != "patient" && mode != "staff" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Mode must be patient or staff",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let previous: Option<Option<String>> = match sqlx::query_scalar(
        r#"UPDATE leads AS l
           SET wizard_state = jsonb_set(l.wizard_state, '{step1_fill_mode}', to_jsonb($2::text)),
               updated_at = now()
           FROM leads AS before
           WHERE l.id = $1 AND before.id = l.id
             AND l.qualification_status <> 'deleted'
             AND l.converted_patient_id IS NULL
           RETURNING before.wizard_state->>'step1_fill_mode'"#,
    )
    .bind(lead_id)
    .bind(mode)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(previous) => previous,
        Err(error) => return internal(error, "set fill mode"),
    };
    let Some(previous) = previous else {
        return err(StatusCode::NOT_FOUND, "Lead not found");
    };
    if previous.as_deref() != Some(mode)
        && let Err(error) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "set_lead_step1_fill_mode",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "mode": mode, "previous": previous }),
            ),
        )
        .await
    {
        return internal(error, "audit fill mode");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit fill mode");
    }
    Json(json!({ "fill_mode": mode })).into_response()
}

pub(crate) fn upload_document_meta(
    kind: UploadKind,
    person: &str,
    file_name: &str,
) -> Option<(String, &'static str, &'static str, &'static str)> {
    Some(match kind {
        UploadKind::Medical => (
            file_name.to_string(),
            "patient_medical_upload",
            "medical",
            "medical",
        ),
        UploadKind::Identity => (
            "Ausweisdokument".to_string(),
            "identity",
            "identity",
            "internal",
        ),
        UploadKind::RepresentativeIdentity => (
            format!("Ausweisdokument – {person}"),
            lead_representatives::UPLOAD_IDENTITY,
            "identity",
            "internal",
        ),
        UploadKind::RepresentativeAuthority => (
            format!("Vertretungsnachweis – {person}"),
            lead_representatives::UPLOAD_AUTHORITY,
            "administrative",
            "internal",
        ),
        UploadKind::SelfFundsProof => (
            "Nachweis der Mittelherkunft".to_string(),
            SELF_FUNDS_PROOF_KIND,
            "finance",
            "financial",
        ),
        UploadKind::RelationshipProof => (
            "Nachweis der Beziehung zur zahlenden Person".to_string(),
            RELATIONSHIP_PROOF_KIND,
            "administrative",
            "internal",
        ),
        UploadKind::PayerIdentity | UploadKind::PayerFundsProof => return None,
    })
}

pub(super) fn movable_upload_kind(value: &str) -> Option<UploadKind> {
    [
        UploadKind::Identity,
        UploadKind::RepresentativeIdentity,
        UploadKind::RepresentativeAuthority,
        UploadKind::SelfFundsProof,
        UploadKind::RelationshipProof,
    ]
    .into_iter()
    .find(|kind| kind.as_str() == value.trim())
}

#[derive(Deserialize)]
pub(super) struct MoveUploadRequest {
    pub(super) kind: String,
    #[serde(default)]
    pub(super) representative_id: Option<Uuid>,
}

pub(super) async fn move_portal_upload(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, document_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<MoveUploadRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    if !lead_payer::may_view(&auth) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let Some(target) = movable_upload_kind(&body.kind) else {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_upload_kind",
            "This is not a slot a file can be moved to",
            json!({}),
        );
    };
    let target_person = match (target.of_representative(), body.representative_id) {
        (false, _) => None,
        (true, Some(representative_id)) => {
            match lead_representatives::upload_target(&state, lead_id, representative_id).await {
                Ok(Some(name)) => Some((representative_id, name)),
                Ok(None) => return err(StatusCode::NOT_FOUND, "Representative not found"),
                Err(error) => return internal(error, "resolve representative"),
            }
        }
        (true, None) => return err(StatusCode::NOT_FOUND, "Representative not found"),
    };
    match crate::routes::documents::current_user_can_view_document(&state, &auth, document_id).await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let open: Option<i32> = match sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT 1 FROM leads l WHERE l.id = $1 AND {PORTAL_LEAD_SQL} FOR UPDATE"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(open) => open,
        Err(error) => return internal(error, "lock lead"),
    };
    if open.is_none() {
        return not_found();
    }
    let upload = match sqlx::query(
        r#"SELECT u.kind, u.representative_id, u.reviewed_at, u.content_sha256,
                  d.original_filename, d.patient_id, d.lead_id, d.signed_at,
                  COALESCE(u.created_at <= CASE u.kind
                    WHEN 'identity' THEN (SELECT g.id_data_entered_at FROM lead_gwg_declarations g WHERE g.lead_id = u.lead_id)
                    WHEN 'representative_identity' THEN (SELECT r.id_data_entered_at FROM lead_representatives r WHERE r.lead_id = u.lead_id AND r.contact_id = u.representative_id)
                  END, false) AS identity_in_use,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1 AND u.lead_id = $2
             AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
           FOR UPDATE OF u, d"#,
    )
    .bind(document_id)
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient upload not found"),
        Err(error) => return internal(error, "lock upload"),
    };
    let from_kind: String = upload.try_get("kind").unwrap_or_default();
    let from_representative: Option<Uuid> = upload.try_get("representative_id").ok().flatten();
    if movable_upload_kind(&from_kind).is_none() {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "upload_not_movable",
            "Medical documents and the payer's files stay where they are",
            json!({}),
        );
    }
    let in_use = upload
        .try_get::<Option<DateTime<Utc>>, _>("signed_at")
        .ok()
        .flatten()
        .is_some()
        || upload
            .try_get::<bool, _>("identity_in_use")
            .unwrap_or(false)
        || upload
            .try_get::<Option<Uuid>, _>("patient_id")
            .ok()
            .flatten()
            .is_some()
        || upload.try_get::<Option<Uuid>, _>("lead_id").ok().flatten() != Some(lead_id)
        || upload.try_get::<bool, _>("shared").unwrap_or(true)
        || upload.try_get::<bool, _>("in_review").unwrap_or(true);
    if in_use {
        return coded(
            StatusCode::CONFLICT,
            "upload_reviewed",
            "The file is already taken over; it can no longer be moved",
            json!({}),
        );
    }
    let to_representative = target_person.as_ref().map(|(id, _)| *id);
    if from_kind == target.as_str() && from_representative == to_representative {
        return Json(json!({
            "document_id": document_id,
            "kind": target.as_str(),
            "representative_id": to_representative,
            "moved": false,
        }))
        .into_response();
    }
    if let Some(representative_id) = to_representative {
        match lead_representatives::ensure_row_for_upload(
            &mut tx,
            lead_id,
            representative_id,
            auth.user_id,
        )
        .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::NOT_FOUND, "Representative not found"),
            Err(error) => return internal(error, "prepare representative"),
        }
    }
    if let Some(sha256) = upload
        .try_get::<Option<String>, _>("content_sha256")
        .ok()
        .flatten()
    {
        match is_duplicate_upload(&mut tx, lead_id, target, to_representative, &sha256).await {
            Ok(false) => {}
            Ok(true) => return duplicate_document(),
            Err(error) => return internal(error, "check duplicate upload"),
        }
    }
    let file_name: String = upload
        .try_get::<Option<String>, _>("original_filename")
        .ok()
        .flatten()
        .unwrap_or_default();
    let person = target_person
        .as_ref()
        .map(|(_, name)| name.as_str())
        .unwrap_or_default();
    let Some((auto_name, art, category, access_category)) =
        upload_document_meta(target, person, &file_name)
    else {
        return not_found();
    };
    let result = async {
        sqlx::query(
            r#"UPDATE documents
               SET art = $2, category = $3, access_category = $4, auto_name = $5,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(document_id)
        .bind(art)
        .bind(category)
        .bind(access_category)
        .bind(&auto_name)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE lead_portal_uploads SET kind = $2, representative_id = $3 WHERE document_id = $1",
        )
        .bind(document_id)
        .bind(target.as_str())
        .bind(to_representative)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_portal_upload_moved",
                Some(auth.user_id),
                "document",
                Some(document_id),
                json!({
                    "lead_id": lead_id,
                    "from_kind": from_kind,
                    "to_kind": target.as_str(),
                    "from_representative_id": from_representative,
                    "to_representative_id": to_representative,
                }),
            ),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = result {
        return internal(error, "move upload");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "document_moved", "document_id": document_id }),
    )
    .await;
    Json(json!({
        "document_id": document_id,
        "kind": target.as_str(),
        "representative_id": to_representative,
        "moved": true,
    }))
    .into_response()
}

pub(super) async fn review_portal_upload(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, document_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    if let Err(response) = crate::routes::leads::refuse_if_converted(&mut *tx, lead_id).await {
        return response;
    }
    let kind: Option<String> = match sqlx::query_scalar(
        "SELECT kind FROM lead_portal_uploads WHERE document_id = $1 AND lead_id = $2 AND withdrawn_at IS NULL FOR UPDATE"
    ).bind(document_id).bind(lead_id).fetch_optional(&mut *tx).await {
        Ok(kind) => kind,
        Err(error) => return internal(error, "load upload kind"),
    };
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalView) {
        return response;
    }
    if kind.is_some() {
        match crate::routes::documents::current_user_can_view_document(&state, &auth, document_id)
            .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(response) => return response,
        }
    }
    let reviewed: Option<DateTime<Utc>> = match sqlx::query_scalar(
        r#"UPDATE lead_portal_uploads
           SET reviewed_at = COALESCE(reviewed_at, now()),
               reviewed_by = COALESCE(reviewed_by, $3)
           WHERE document_id = $1 AND lead_id = $2 AND withdrawn_at IS NULL
           RETURNING reviewed_at"#,
    )
    .bind(document_id)
    .bind(lead_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return internal(error, "review upload"),
    };
    let Some(reviewed_at) = reviewed else {
        return err(StatusCode::NOT_FOUND, "Patient upload not found");
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "review_lead_portal_upload",
            Some(auth.user_id),
            "document",
            Some(document_id),
            json!({ "lead_id": lead_id }),
        ),
    )
    .await
    {
        return internal(error, "audit review");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit review");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "document_reviewed", "document_id": document_id }),
    )
    .await;
    Json(json!({ "document_id": document_id, "reviewed_at": reviewed_at })).into_response()
}

pub(crate) async fn attach_list_progress(db: &gmed_db::DbPool, leads: &mut [Value]) {
    let ids: Vec<Uuid> = leads
        .iter()
        .filter_map(|lead| lead.get("id").and_then(Value::as_str))
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect();
    if ids.is_empty() {
        return;
    }
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id, {PERSONAL_DATA_COLUMNS}, l.portal_submitted_at,
                  -- The medical documents, as before; a copy of the identity
                  -- document is not one of "N documents".
                  (SELECT count(*) FROM lead_portal_uploads u
                   JOIN documents d ON d.id = u.document_id
                   WHERE u.lead_id = l.id AND u.kind = 'medical' AND u.withdrawn_at IS NULL
                     AND d.file_deleted_at IS NULL) AS documents,
                  (SELECT count(*) FROM lead_portal_access a
                   WHERE a.lead_id = l.id AND a.revoked_at IS NULL) AS guardians
           FROM leads l
           WHERE l.id = ANY($1)"#
    )))
    .bind(&ids)
    .fetch_all(db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "load lead portal progress for the list");
            return;
        }
    };
    let by_id: std::collections::HashMap<Uuid, Value> = rows
        .iter()
        .filter_map(|row| {
            let id = row.try_get::<Uuid, _>("id").ok()?;
            let data = PersonalData::from_row(row);
            Some((
                id,
                json!({
                    "filled": data.filled_count(),
                    "total": PROGRESS_FIELDS.len(),
                    "documents": row.try_get::<i64, _>("documents").unwrap_or(0),
                    "guardians": row.try_get::<i64, _>("guardians").unwrap_or(0),
                    "submitted_at": row
                        .try_get::<Option<DateTime<Utc>>, _>("portal_submitted_at")
                        .ok()
                        .flatten(),
                }),
            ))
        })
        .collect();
    for lead in leads.iter_mut() {
        let Some(id) = lead
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
        else {
            continue;
        };
        if let (Some(object), Some(progress)) = (lead.as_object_mut(), by_id.get(&id)) {
            object.insert("portal_intake".into(), progress.clone());
        }
    }
}

pub(crate) async fn purge_portal_intake_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM consent_form_choices WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM lead_gwg_declarations WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    crate::routes::lead_identification::purge_in_tx(tx, lead_id).await?;
    crate::routes::lead_payer_link::purge_in_tx(tx, lead_id).await?;
    sqlx::query(
        r#"UPDATE leads
           SET portal_field_updates = '{}'::jsonb,
               portal_trusted_persons = '[]'::jsonb,
               portal_submitted_at = NULL,
               portal_submitted_by = NULL
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM lead_portal_uploads WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
