use super::*;

pub(super) async fn list_document_translation_request_queue(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<DocumentTranslationQueueQuery>,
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

    let statuses = match parse_translation_queue_statuses(query.status.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let source = match query
        .source
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        Some("staff") => Some("staff"),
        Some("patient_portal") => Some("patient_portal"),
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid translation request source",
            );
        }
        None => None,
    };
    let can_view_all = matches!(auth.role, Role::Ceo | Role::CeoAssistant | Role::Billing);
    let own_requests_only = interpreter_sees_only_own_translation_requests(auth.role);
    let has_view_allow_all = view_acl
        .candidates
        .iter()
        .any(|candidate| candidate.resource_id.is_none() && !candidate.deny);
    let view_allow_document_ids = view_acl
        .candidates
        .iter()
        .filter_map(|candidate| (!candidate.deny).then_some(candidate.resource_id).flatten())
        .collect::<Vec<_>>();
    let status_sql = statuses
        .iter()
        .map(|status| format!("'{status}'"))
        .collect::<Vec<_>>()
        .join(", ");

    let sql = format!(
        r#"SELECT dtr.id, dtr.document_id, dtr.patient_id, dtr.requested_language,
                  dtr.status, dtr.note, dtr.source_language, dtr.source_text,
                  dtr.translated_text, dtr.requested_by, dtr.translated_by,
                  dtr.assigned_to, dtr.assigned_at, dtr.translated_document_id,
                  dtr.request_source, dtr.requested_at, dtr.completed_at,
                  dtr.translated_at, dtr.updated_at,
                  requester.name AS requested_by_name,
                  assignee.name AS assigned_to_name,
                  translator.name AS translated_by_name,
                  translated_document.auto_name AS translated_document_name,
                  d.auto_name AS document_name,
                  d.art AS document_art,
                  d.category AS document_category,
                  d.lead_id, d.visibility, d.is_medical, d.access_category, d.art, d.category,
                  d.generated_template_id, d.compliance_kind,
                  d.ursprung, d.uploaded_by, d.appointment_id,
                  a.appointment_type AS linked_appointment_type,
                  a.interpreter_id AS appointment_interpreter_id,
                  a.owner_user_id AS appointment_owner_id,
                  EXISTS(
                    SELECT 1 FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $4
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $4
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $4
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
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name
           FROM document_translation_requests dtr
           JOIN documents d ON d.id = dtr.document_id
           LEFT JOIN appointments a ON a.id = d.appointment_id
           LEFT JOIN patients p ON p.id = dtr.patient_id
           LEFT JOIN users requester ON requester.id = dtr.requested_by
           LEFT JOIN users assignee ON assignee.id = dtr.assigned_to
           LEFT JOIN users translator ON translator.id = dtr.translated_by
           LEFT JOIN documents translated_document ON translated_document.id = dtr.translated_document_id
           WHERE dtr.status IN ({status_sql})
             AND ($1::text IS NULL OR dtr.request_source = $1)
             AND ($2::uuid IS NULL OR dtr.patient_id = $2)
             AND ($7::boolean = false OR dtr.assigned_to = $4 OR dtr.assigned_to IS NULL)
             AND (
                $3::boolean = true
                OR EXISTS (
                    SELECT 1
                    FROM patient_assignments pa
                    WHERE pa.patient_id = dtr.patient_id
                      AND pa.user_id = $4
                      AND pa.revoked_at IS NULL
                )
                OR $5::boolean = true
                OR d.id = ANY($6::uuid[])
                OR dtr.assigned_to = $4
                OR ($8::boolean = true AND dtr.status IN ('pending', 'in_progress'))
             )
           ORDER BY dtr.requested_at DESC, dtr.created_at DESC
           LIMIT 1000"#
    );

    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(source)
        .bind(query.patient_id)
        .bind(can_view_all)
        .bind(auth.user_id)
        .bind(has_view_allow_all)
        .bind(view_allow_document_ids)
        .bind(own_requests_only)
        .bind(auth.role == Role::TeamleadInterpreter)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, "list document translation queue");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load translation queue",
            );
        }
    };

    let mut items = rows
        .iter()
        .filter_map(|row| {
            let document_id = row
                .try_get::<Uuid, _>("document_id")
                .unwrap_or_else(|_| Uuid::nil());
            let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
            let decision =
                view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical);
            let explicitly_denied = matches!(decision, ResourceAccessDecision::Deny(_));
            let opens_document = document_access_allowed(
                &auth,
                row,
                can_view_document_row(&auth, row, &assignment_set),
                decision,
            );
            let request_status = row.try_get::<String, _>("status").unwrap_or_default();
            if opens_document {
                let mut item = document_translation_request_json(row);
                item["can_open_document"] = json!(true);
                Some(item)
            } else if !explicitly_denied
                && teamlead_distributes_translation_request(auth.role, &request_status, row)
            {
                Some(distribution_only_translation_request_json(row))
            } else {
                None
            }
        })
        .take(100)
        .collect::<Vec<_>>();
    if let Err(resp) = attach_directory_names(&state, &mut items).await {
        return resp;
    }

    Json(items).into_response()
}

pub(super) async fn list_document_translation_requests(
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

    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let allowed = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::View,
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

    let rows = match sqlx::query(
        r#"SELECT dtr.id, dtr.document_id, dtr.patient_id, dtr.requested_language,
                  dtr.status, dtr.note, dtr.source_language, dtr.source_text,
                  dtr.translated_text, dtr.requested_by, dtr.translated_by,
                  dtr.assigned_to, dtr.assigned_at, dtr.translated_document_id,
                  dtr.request_source, dtr.requested_at, dtr.completed_at, dtr.translated_at, dtr.updated_at,
                  requester.name AS requested_by_name,
                  assignee.name AS assigned_to_name,
                  translator.name AS translated_by_name,
                  translated_document.auto_name AS translated_document_name
           FROM document_translation_requests dtr
           LEFT JOIN users requester ON requester.id = dtr.requested_by
           LEFT JOIN users assignee ON assignee.id = dtr.assigned_to
           LEFT JOIN users translator ON translator.id = dtr.translated_by
           LEFT JOIN documents translated_document ON translated_document.id = dtr.translated_document_id
           WHERE dtr.document_id = $1
             AND ($2::boolean = false OR dtr.assigned_to = $3 OR dtr.assigned_to IS NULL)
           ORDER BY dtr.requested_at DESC, dtr.created_at DESC"#,
    )
    .bind(id)
    .bind(interpreter_sees_only_own_translation_requests(auth.role))
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "list document translation requests");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load translation requests",
            );
        }
    };

    Json(
        rows.into_iter()
            .map(|request_row| document_translation_request_json(&request_row))
            .collect::<Vec<_>>(),
    )
    .into_response()
}

pub(super) async fn create_document_translation_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateDocumentTranslationRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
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

    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let can_view = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::View,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    let can_use = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::Use,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if !can_view || !can_use {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        && let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
            &state,
            patient_id,
            "creating a translation request",
        )
        .await
    {
        return resp;
    }

    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Translation requests require a patient-linked document",
        );
    };

    let Some(requested_language) =
        normalize_translation_source_language(Some(&body.requested_language))
            .filter(|language| *language != "de-ru")
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown translation target language",
        );
    };
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let prefilled_source_text = row
        .try_get::<Option<String>, _>("extracted_text")
        .unwrap_or_default();

    let request_id: Uuid = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO document_translation_requests (
                document_id, patient_id, requested_language, status, requested_by, note, source_text
           ) VALUES (
                $1, $2, $3, 'pending', $4, $5, $6
           )
           RETURNING id"#,
    )
    .bind(id)
    .bind(patient_id)
    .bind(requested_language)
    .bind(auth.user_id)
    .bind(note)
    .bind(prefilled_source_text.as_deref())
    .fetch_one(&state.db)
    .await
    {
        Ok(request_id) => request_id,
        Err(sqlx::Error::Database(db_error))
            if db_error.constraint() == Some("idx_document_translation_requests_active") =>
        {
            return crate::routes::patient_document_requests::translation_request_active_exists();
        }
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "create document translation request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create translation request",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "create_document_translation_request",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "request_id": request_id,
            "requested_language": requested_language,
            "patient_id": patient_id,
        }),
    ));

    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.translation_requested",
        id,
        json!({
            "request_id": request_id,
            "requested_language": requested_language,
            "patient_id": patient_id,
        }),
    )
    .await;

    let response_row = match sqlx::query(
        r#"SELECT dtr.id, dtr.document_id, dtr.patient_id, dtr.requested_language,
                  dtr.status, dtr.note, dtr.source_language, dtr.source_text,
                  dtr.translated_text, dtr.requested_by, dtr.translated_by,
                  dtr.assigned_to, dtr.assigned_at, dtr.translated_document_id,
                  dtr.request_source, dtr.requested_at, dtr.completed_at, dtr.translated_at, dtr.updated_at,
                  requester.name AS requested_by_name,
                  assignee.name AS assigned_to_name,
                  translator.name AS translated_by_name,
                  translated_document.auto_name AS translated_document_name
           FROM document_translation_requests dtr
           LEFT JOIN users requester ON requester.id = dtr.requested_by
           LEFT JOIN users assignee ON assignee.id = dtr.assigned_to
           LEFT JOIN users translator ON translator.id = dtr.translated_by
           LEFT JOIN documents translated_document ON translated_document.id = dtr.translated_document_id
           WHERE dtr.id = $1"#,
    )
    .bind(request_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "reload document translation request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load translation request",
            );
        }
    };

    Json(document_translation_request_json(&response_row)).into_response()
}

pub(super) async fn update_document_translation_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
    Json(body): Json<UpdateDocumentTranslationRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return resp;
    }

    let Some(next_status) = normalize_translation_request_status(&body.status) else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid translation request status",
        );
    };

    let request_row = match sqlx::query(
        r#"SELECT dtr.id, dtr.document_id, dtr.patient_id, dtr.status, dtr.requested_language,
                  dtr.source_text, dtr.translated_text, dtr.assigned_to,
                  dtr.translated_document_id, dtr.request_source
           FROM document_translation_requests dtr
           WHERE dtr.id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Translation request not found"),
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load document translation request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load translation request",
            );
        }
    };

    if auth.role == Role::Interpreter {
        let current_assignee = request_row
            .try_get::<Option<Uuid>, _>("assigned_to")
            .unwrap_or_default();
        let assigns_self = matches!(
            &body.assigned_to,
            NullableJsonField::Value(serde_json::Value::String(raw))
                if Uuid::parse_str(raw.trim()).ok() == Some(auth.user_id)
        );
        if current_assignee != Some(auth.user_id) && !(current_assignee.is_none() && assigns_self) {
            return err(
                StatusCode::FORBIDDEN,
                "Interpreters can only work on translation requests assigned to them",
            );
        }
    }
    let document_id = request_row
        .try_get::<Uuid, _>("document_id")
        .unwrap_or_else(|_| Uuid::nil());
    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let document_row = match fetch_document_row(&state, document_id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    let baseline_view = can_view_document_row(&auth, &document_row, &assignment_set);
    let can_view = match document_row_capability_allowed(
        &state,
        &auth,
        &document_row,
        AccessCapability::View,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    let can_edit = match document_row_capability_allowed(
        &state,
        &auth,
        &document_row,
        AccessCapability::Edit,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    let distribution_only = !(can_view && can_edit)
        && teamlead_distributes_translation_request(
            auth.role,
            request_row
                .try_get::<String, _>("status")
                .unwrap_or_default()
                .as_str(),
            &document_row,
        )
        && match resolve_document_explicit_access(
            &state,
            &auth,
            document_id,
            AccessCapability::View,
            document_row
                .try_get::<bool, _>("is_medical")
                .unwrap_or(false),
        )
        .await
        {
            Ok(decision) => !matches!(decision, ResourceAccessDecision::Deny(_)),
            Err(response) => return response,
        };
    if (!can_view || !can_edit) && !distribution_only {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let note_update = match nullable_trimmed_text(&body.note, "Invalid translation note") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let source_language_update = match nullable_translation_source_language(&body.source_language) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let source_text_update =
        match nullable_trimmed_text(&body.source_text, "Invalid translation source text") {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let translated_text_update =
        match nullable_trimmed_text(&body.translated_text, "Invalid translation translated text") {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let note = note_update.clone().flatten();
    let source_language = source_language_update.clone().flatten();
    let source_text = source_text_update.clone().flatten();
    let translated_text = translated_text_update.clone().flatten();
    let current_translated_text = request_row
        .try_get::<Option<String>, _>("translated_text")
        .unwrap_or_default();
    let next_translated_text = translated_text_update
        .clone()
        .unwrap_or_else(|| current_translated_text.clone());
    let current_status = request_row
        .try_get::<String, _>("status")
        .unwrap_or_else(|_| "pending".to_string());
    if !translation_status_transition_allowed(&current_status, next_status, auth.role) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("Translation request cannot move from {current_status} to {next_status}"),
        );
    }
    if next_status == "completed"
        && next_translated_text
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Completed translation requests require translated text",
        );
    }

    let previous_assigned_to = request_row
        .try_get::<Option<Uuid>, _>("assigned_to")
        .unwrap_or_default();
    let assigned_to_update = match &body.assigned_to {
        NullableJsonField::Null => Some(None),
        NullableJsonField::Value(serde_json::Value::String(raw_user_id))
            if raw_user_id.trim().is_empty() =>
        {
            Some(None)
        }
        NullableJsonField::Value(serde_json::Value::String(raw_user_id)) => {
            let Ok(user_id) = Uuid::parse_str(raw_user_id.trim()) else {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid translation assignee",
                );
            };
            if user_id == Uuid::nil() {
                Some(None)
            } else {
                let current_assignee = request_row
                    .try_get::<Option<Uuid>, _>("assigned_to")
                    .unwrap_or_default();
                if current_assignee != Some(user_id)
                    && let Err(resp) = validate_translation_assignee(&state, user_id).await
                {
                    return resp;
                }
                Some(Some(user_id))
            }
        }
        NullableJsonField::Value(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid translation assignee",
            );
        }
        NullableJsonField::Missing
            if next_status == "in_progress" && current_status != "in_progress" =>
        {
            Some(Some(auth.user_id))
        }
        NullableJsonField::Missing => None,
    };
    let assigned_to_provided = assigned_to_update.is_some();
    if distribution_only
        && (!assigned_to_provided
            || !matches!(next_status, "pending" | "in_progress")
            || note_update.is_some()
            || source_language_update.is_some()
            || source_text_update.is_some()
            || translated_text_update.is_some()
            || body.create_translated_document.unwrap_or(false))
    {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let assigned_to = assigned_to_update.flatten();

    let current_assignee = request_row
        .try_get::<Option<Uuid>, _>("assigned_to")
        .unwrap_or_default();
    let assigns_translator = assigned_to.is_some() && assigned_to != current_assignee;
    if assigns_translator
        && let (Some(assignee), Some(document_id)) = (
            assigned_to,
            request_row
                .try_get::<Option<Uuid>, _>("document_id")
                .unwrap_or_default(),
        )
        && let Err(response) = refuse_aml_paper_assignment(&state, document_id, assignee).await
    {
        return response;
    }
    if assigns_translator
        && let (Some(assignee), Some(document_id)) = (
            assigned_to,
            request_row
                .try_get::<Option<Uuid>, _>("document_id")
                .unwrap_or_default(),
        )
        && let Err(response) = refuse_medical_paper_assignment(&state, document_id, assignee).await
    {
        return response;
    }
    let files_translation =
        body.create_translated_document.unwrap_or(false) && next_status == "completed";
    if (assigns_translator || files_translation)
        && let Some(patient_id) = request_row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default()
        && let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
            &state,
            patient_id,
            if assigns_translator {
                "assigning the translation"
            } else {
                "filing the translated document"
            },
        )
        .await
    {
        return resp;
    }

    let requested_language = request_row
        .try_get::<String, _>("requested_language")
        .unwrap_or_else(|_| "en".to_string());
    let request_source = request_row
        .try_get::<String, _>("request_source")
        .unwrap_or_else(|_| "staff".to_string());
    let current_translated_document_id = request_row
        .try_get::<Option<Uuid>, _>("translated_document_id")
        .unwrap_or_default();
    let translated_text_changed = translated_text_update.as_ref().is_some_and(|next| {
        next.as_deref().map(str::trim).unwrap_or_default()
            != current_translated_text
                .as_deref()
                .map(str::trim)
                .unwrap_or_default()
    });
    let should_create_translated_document = body.create_translated_document.unwrap_or(false)
        && next_status == "completed"
        && (current_translated_document_id.is_none() || translated_text_changed);

    if let Err(e) = sqlx::query(
        r#"UPDATE document_translation_requests
           SET status = $2,
               note = CASE WHEN $10 THEN $3 ELSE note END,
               source_language = CASE WHEN $11 THEN $4 ELSE source_language END,
               source_text = CASE WHEN $12 THEN $5 ELSE source_text END,
               translated_text = CASE WHEN $13 THEN $6 ELSE translated_text END,
               assigned_to = CASE WHEN $9 THEN $8 ELSE assigned_to END,
               assigned_at = CASE
                   WHEN $9 AND $8 IS NULL THEN NULL
                   WHEN $9 AND $8 IS NOT NULL AND assigned_to IS DISTINCT FROM $8 THEN now()
                   ELSE assigned_at
               END,
               translated_by = CASE
                   WHEN $11 OR $12 OR $13 OR ($2 = 'completed' AND $14 <> 'completed')
                       THEN $7
                   ELSE translated_by
               END,
               translated_at = CASE
                   WHEN $11 OR $12 OR $13 OR ($2 = 'completed' AND $14 <> 'completed')
                       THEN now()
                   ELSE translated_at
               END,
               completed_at = CASE
                   WHEN $2 <> 'completed' THEN NULL
                   WHEN $14 = 'completed' THEN COALESCE(completed_at, now())
                   ELSE now()
               END
           WHERE id = $1 AND status = $14"#,
    )
    .bind(request_id)
    .bind(next_status)
    .bind(note)
    .bind(source_language)
    .bind(source_text)
    .bind(translated_text)
    .bind(auth.user_id)
    .bind(assigned_to)
    .bind(assigned_to_provided)
    .bind(note_update.is_some())
    .bind(source_language_update.is_some())
    .bind(source_text_update.is_some())
    .bind(translated_text_update.is_some())
    .bind(&current_status)
    .execute(&state.db)
    .await
    .map_err(Some)
    .and_then(|result| {
        if result.rows_affected() == 0 {
            Err(None)
        } else {
            Ok(result)
        }
    }) {
        return match e {
            None => err(
                StatusCode::CONFLICT,
                "Translation request was changed in the meantime",
            ),
            Some(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
                err(
                    StatusCode::CONFLICT,
                    "An open translation request for this document and language already exists",
                )
            }
            Some(e) => {
                tracing::error!(error = %e, request_id = %request_id, "update document translation request");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update translation request",
                )
            }
        };
    }

    let translated_document_id = if should_create_translated_document {
        let translated_body = next_translated_text.clone().unwrap_or_default();
        match create_translated_document_from_request(
            &state,
            auth.user_id,
            request_id,
            &document_row,
            requested_language.as_str(),
            translated_body.as_str(),
            body.translated_document_auto_name.as_deref(),
            request_source.as_str(),
            current_translated_document_id,
        )
        .await
        {
            Ok(id) => {
                if let Err(e) = sqlx::query(
                    "UPDATE document_translation_requests SET translated_document_id = $2 WHERE id = $1",
                )
                .bind(request_id)
                .bind(id)
                .execute(&state.db)
                .await
                {
                    tracing::error!(error = %e, request_id = %request_id, translated_document_id = %id, "link translated document to request");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update translation request",
                    );
                }
                Some(id)
            }
            Err(resp) => return resp,
        }
    } else if body.create_translated_document.unwrap_or(false) && next_status == "completed" {
        current_translated_document_id
    } else {
        None
    };

    state.audit_sender.try_send(audit::domain_event(
        "update_document_translation_request",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "request_id": request_id,
            "status": next_status,
            "assigned_to": assigned_to,
            "translated_document_id": translated_document_id,
        }),
    ));

    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.translation_updated",
        document_id,
        json!({
            "request_id": request_id,
            "status": next_status,
            "assigned_to": assigned_to,
            "translated_document_id": translated_document_id,
        }),
    )
    .await;
    if let Some(assignee_id) = assigned_to
        && assigned_to != previous_assigned_to
        && assignee_id != auth.user_id
    {
        let doc_label = document_row
            .try_get::<Option<String>, _>("auto_name")
            .ok()
            .flatten()
            .or_else(|| {
                document_row
                    .try_get::<Option<String>, _>("original_filename")
                    .ok()
                    .flatten()
            })
            .unwrap_or_else(|| "Document".to_string());
        if let Ok(Some(notification_id)) = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               SELECT u.id, 'translation_request_assigned', $2, $3, 'translation_request', $4
               FROM users u
               WHERE u.id = $1 AND u.is_active = true
               RETURNING id"#,
        )
        .bind(assignee_id)
        .bind(format!(
            "Translation assigned ({})",
            requested_language.to_uppercase()
        ))
        .bind(format!(
            "You were assigned a translation request for {} ({}).",
            doc_label,
            requested_language.to_uppercase()
        ))
        .bind(request_id)
        .fetch_optional(&state.db)
        .await
        {
            crate::realtime::publish_notification_event(
                &state,
                assignee_id,
                "notification.created",
                Some(notification_id),
                json!({ "entity_type": "translation_request", "entity_id": request_id }),
            )
            .await;
        }
    }
    crate::routes::patient_document_requests::close_translation_request_task(
        &state,
        request_id,
        next_status,
        auth.user_id,
    )
    .await;

    let response_row = match sqlx::query(
        r#"SELECT dtr.id, dtr.document_id, dtr.patient_id, dtr.requested_language,
                  dtr.status, dtr.note, dtr.source_language, dtr.source_text,
                  dtr.translated_text, dtr.requested_by, dtr.translated_by,
                  dtr.assigned_to, dtr.assigned_at, dtr.translated_document_id,
                  dtr.request_source, dtr.requested_at, dtr.completed_at, dtr.translated_at, dtr.updated_at,
                  requester.name AS requested_by_name,
                  assignee.name AS assigned_to_name,
                  translator.name AS translated_by_name,
                  translated_document.auto_name AS translated_document_name
           FROM document_translation_requests dtr
           LEFT JOIN users requester ON requester.id = dtr.requested_by
           LEFT JOIN users assignee ON assignee.id = dtr.assigned_to
           LEFT JOIN users translator ON translator.id = dtr.translated_by
           LEFT JOIN documents translated_document ON translated_document.id = dtr.translated_document_id
           WHERE dtr.id = $1"#,
    )
    .bind(request_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "reload updated translation request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load translation request",
            );
        }
    };

    if distribution_only {
        return Json(distribution_only_translation_request_json(&response_row)).into_response();
    }
    Json(document_translation_request_json(&response_row)).into_response()
}

pub(super) async fn get_document_machine_translation_capability(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return resp;
    }
    Json(json!(state.machine_translation.capability())).into_response()
}

pub(super) const DOCUMENT_MT_RATE_LIMIT_WINDOW: std::time::Duration =
    std::time::Duration::from_secs(60);
pub(super) const DOCUMENT_MT_USER_PER_MIN: usize = 10;
pub(super) const DOCUMENT_MT_MAX_BUCKETS: usize = 2048;
pub(super) const DOCUMENT_MT_SLOT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

pub(super) static DOCUMENT_MT_RATE_LIMITS: std::sync::OnceLock<
    std::sync::Mutex<
        std::collections::HashMap<Uuid, std::collections::VecDeque<std::time::Instant>>,
    >,
> = std::sync::OnceLock::new();
pub(super) static DOCUMENT_MT_SLOTS: std::sync::OnceLock<tokio::sync::Semaphore> =
    std::sync::OnceLock::new();

pub(super) fn check_document_mt_rate_limit(user_id: Uuid) -> bool {
    let now = std::time::Instant::now();
    let Ok(mut buckets) = DOCUMENT_MT_RATE_LIMITS.get_or_init(Default::default).lock() else {
        return true;
    };
    if buckets.len() >= DOCUMENT_MT_MAX_BUCKETS {
        buckets.retain(|_, entries| {
            entries.retain(|ts| now.duration_since(*ts) < DOCUMENT_MT_RATE_LIMIT_WINDOW);
            !entries.is_empty()
        });
    }
    let entries = buckets.entry(user_id).or_default();
    while entries
        .front()
        .is_some_and(|ts| now.duration_since(*ts) >= DOCUMENT_MT_RATE_LIMIT_WINDOW)
    {
        entries.pop_front();
    }
    if entries.len() >= DOCUMENT_MT_USER_PER_MIN {
        return false;
    }
    entries.push_back(now);
    true
}

pub(super) fn mt_no_store_headers() -> [(axum::http::header::HeaderName, &'static str); 3] {
    [
        (axum::http::header::CACHE_CONTROL, "private, no-store"),
        (axum::http::header::PRAGMA, "no-cache"),
        (axum::http::header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ]
}

pub(super) async fn create_document_translation_machine_draft(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
    Json(body): Json<CreateDocumentTranslationMachineDraft>,
) -> axum::response::Response {
    use crate::services::machine_translation::{
        MAX_SOURCE_CHARS, MachineTranslationError, normalize_language,
    };

    if let Err(resp) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return resp;
    }

    if !check_document_mt_rate_limit(auth.user_id) {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many machine translation draft requests; try again shortly",
        );
    }

    let request_row = match sqlx::query(
        r#"SELECT dtr.id, dtr.document_id, dtr.status, dtr.requested_language,
                  dtr.source_language, dtr.source_text, dtr.assigned_to
           FROM document_translation_requests dtr
           WHERE dtr.id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Translation request not found"),
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load document translation request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load translation request",
            );
        }
    };

    if auth.role == Role::Interpreter
        && request_row
            .try_get::<Option<Uuid>, _>("assigned_to")
            .unwrap_or_default()
            != Some(auth.user_id)
    {
        return err(
            StatusCode::FORBIDDEN,
            "Interpreters can only work on translation requests assigned to them",
        );
    }

    let document_id = request_row
        .try_get::<Uuid, _>("document_id")
        .unwrap_or_else(|_| Uuid::nil());
    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let document_row = match fetch_document_row(&state, document_id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    let baseline_view = can_view_document_row(&auth, &document_row, &assignment_set);
    for capability in [AccessCapability::View, AccessCapability::Edit] {
        match document_row_capability_allowed(
            &state,
            &auth,
            &document_row,
            capability,
            baseline_view,
        )
        .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(response) => return response,
        }
    }

    if let Some(patient_id) = document_row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        && let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
            &state,
            patient_id,
            "creating a machine translation draft",
        )
        .await
    {
        return resp;
    }

    let status = request_row
        .try_get::<String, _>("status")
        .unwrap_or_else(|_| "pending".to_string());
    if status != "pending" && status != "in_progress" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Machine translation drafts are only available for open translation requests",
        );
    }

    let capability = state.machine_translation.capability();
    if !capability.external_calls_enabled {
        return err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Machine translation is not configured on this server",
        );
    }

    let source_text = body
        .source_text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            request_row
                .try_get::<Option<String>, _>("source_text")
                .unwrap_or_default()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        });
    let Some(source_text) = source_text else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Add the source text before requesting a machine translation draft",
        );
    };
    if source_text.chars().count() > MAX_SOURCE_CHARS {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Source text is too long for a machine translation draft",
        );
    }

    let source_language = body
        .source_language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            request_row
                .try_get::<Option<String>, _>("source_language")
                .unwrap_or_default()
        });
    let source_language = match source_language.as_deref().map(normalize_language) {
        None => None,
        Some(Ok(language)) => Some(language),
        Some(Err(_)) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Machine translation does not support the selected source language",
            );
        }
    };
    let requested_language = request_row
        .try_get::<String, _>("requested_language")
        .unwrap_or_default();
    let target_language = match normalize_language(&requested_language) {
        Ok(language) => language,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Machine translation does not support the requested language",
            );
        }
    };
    if source_language == Some(target_language) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Source and requested language must differ",
        );
    }

    let _mt_permit = match tokio::time::timeout(
        DOCUMENT_MT_SLOT_WAIT,
        DOCUMENT_MT_SLOTS
            .get_or_init(|| tokio::sync::Semaphore::new(2))
            .acquire(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        Ok(Err(_)) => {
            return err(
                StatusCode::SERVICE_UNAVAILABLE,
                "Machine translation is unavailable on this server",
            );
        }
        Err(_) => {
            return err(
                StatusCode::TOO_MANY_REQUESTS,
                "The machine translation service is busy; try again later",
            );
        }
    };

    let request_document_id = request_row
        .try_get::<Uuid, _>("document_id")
        .unwrap_or_else(|_| Uuid::nil());
    let protected = document_translation_protected_terms(&state, request_document_id).await;
    let glossary =
        crate::routes::translation_glossary::load_active_glossary_entries(&state.db).await;
    let translation = match state
        .machine_translation
        .translate_protected_with_glossary(
            &source_text,
            source_language,
            target_language,
            &protected,
            &glossary,
        )
        .await
    {
        Ok(translation) => translation,
        Err(error) => {
            tracing::warn!(
                request_id = %request_id,
                error_code = error.code(),
                "machine translation draft failed"
            );
            let (status, message) = match error {
                MachineTranslationError::Unavailable => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Machine translation is not configured on this server",
                ),
                MachineTranslationError::UnsupportedLanguage => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Machine translation does not support this language pair",
                ),
                MachineTranslationError::EmptyText => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Add the source text before requesting a machine translation draft",
                ),
                MachineTranslationError::TooLarge => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Source text is too long for a machine translation draft",
                ),
                MachineTranslationError::Busy | MachineTranslationError::UpstreamStatus(429) => (
                    StatusCode::TOO_MANY_REQUESTS,
                    "The machine translation service is busy; try again later",
                ),
                MachineTranslationError::Timeout | MachineTranslationError::UpstreamStatus(504) => {
                    (
                        StatusCode::GATEWAY_TIMEOUT,
                        "The machine translation request timed out; try again or split the text",
                    )
                }
                MachineTranslationError::UpstreamStatus(503) => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "The machine translation service is busy; try again later",
                ),
                _ => (
                    StatusCode::BAD_GATEWAY,
                    "The machine translation provider did not return a draft",
                ),
            };
            return err(status, message);
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "create_document_translation_machine_draft",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "request_id": request_id,
            "provider": capability.provider,
            "source_language": source_language,
            "detected_source_language": translation.detected_source_language.clone(),
            "target_language": target_language,
            "characters": translation.characters,
        }),
    ));

    (
        mt_no_store_headers(),
        Json(json!({
            "provider": capability.provider,
            "source_language": source_language,
            "detected_source_language": translation.detected_source_language,
            "target_language": target_language,
            "characters": translation.characters,
            "translated_text": translation.text,
        })),
    )
        .into_response()
}
