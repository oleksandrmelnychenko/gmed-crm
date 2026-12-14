use super::*;

pub(super) async fn retired_case_clinical_route(
    Path(_case_uuid): Path<Uuid>,
) -> axum::response::Response {
    err(
        StatusCode::GONE,
        "Case clinical sections moved to the patient record (/patients/{id}/...)",
    )
}

pub(super) async fn retired_case_medication_route(
    Path((_case_uuid, _medication_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    err(
        StatusCode::GONE,
        "Case medications moved to the patient record (/patients/{id}/medications)",
    )
}

fn normalize_case_text_snippet_label(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn normalize_case_text_snippet_body(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn normalize_case_text_snippet_category(value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| "general".to_string())
}

pub(super) async fn list_case_text_snippets(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::PatientManager, Role::Ceo, Role::CeoAssistant]) {
        return e;
    }

    match sqlx::query(
        r#"SELECT s.id, s.label, s.category, s.body, s.is_active,
                  s.created_at, s.updated_at,
                  created_user.name AS created_by_name,
                  updated_user.name AS updated_by_name
           FROM case_text_snippets s
           LEFT JOIN users created_user ON created_user.id = s.created_by
           LEFT JOIN users updated_user ON updated_user.id = s.updated_by
           ORDER BY s.is_active DESC, s.category, s.label, s.created_at DESC"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "label": row.try_get::<String, _>("label").unwrap_or_default(),
                        "category": row.try_get::<String, _>("category").unwrap_or_else(|_| "general".to_string()),
                        "body": row.try_get::<String, _>("body").unwrap_or_default(),
                        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "created_by_name": row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default(),
                        "updated_by_name": row.try_get::<Option<String>, _>("updated_by_name").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "list case text snippets");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load case text snippets",
            )
        }
    }
}

pub(super) async fn create_case_text_snippet(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CaseTextSnippetRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    let Some(label) = normalize_case_text_snippet_label(&body.label) else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Snippet label is required",
        );
    };
    let Some(snippet_body) = normalize_case_text_snippet_body(&body.body) else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Snippet body is required");
    };
    let category = normalize_case_text_snippet_category(body.category.as_deref());
    let is_active = body.is_active.unwrap_or(true);

    match sqlx::query(
        r#"INSERT INTO case_text_snippets (
                label, category, body, is_active, created_by, updated_by
           ) VALUES ($1, $2, $3, $4, $5, $5)
           RETURNING id, created_at, updated_at"#,
    )
    .bind(label.clone())
    .bind(category.clone())
    .bind(snippet_body.clone())
    .bind(is_active)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let snippet_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "create_case_text_snippet",
                Some(auth.user_id),
                "case_text_snippet",
                Some(snippet_id),
                serde_json::json!({
                    "label": label,
                    "category": category,
                    "is_active": is_active,
                }),
            ));

            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "id": snippet_id,
                    "label": label,
                    "category": category,
                    "body": snippet_body,
                    "is_active": is_active,
                    "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                })),
            )
                .into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, "create case text snippet");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create case text snippet",
            )
        }
    }
}

pub(super) async fn update_case_text_snippet(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(snippet_id): Path<Uuid>,
    Json(body): Json<CaseTextSnippetRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    let Some(label) = normalize_case_text_snippet_label(&body.label) else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Snippet label is required",
        );
    };
    let Some(snippet_body) = normalize_case_text_snippet_body(&body.body) else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Snippet body is required");
    };
    let category = normalize_case_text_snippet_category(body.category.as_deref());
    let is_active = body.is_active.unwrap_or(true);

    match sqlx::query(
        r#"UPDATE case_text_snippets
           SET label = $2,
               category = $3,
               body = $4,
               is_active = $5,
               updated_by = $6,
               updated_at = now()
           WHERE id = $1
           RETURNING updated_at"#,
    )
    .bind(snippet_id)
    .bind(label.clone())
    .bind(category.clone())
    .bind(snippet_body.clone())
    .bind(is_active)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => {
            state.audit_sender.try_send(audit::domain_event(
                "update_case_text_snippet",
                Some(auth.user_id),
                "case_text_snippet",
                Some(snippet_id),
                serde_json::json!({
                    "label": label,
                    "category": category,
                    "is_active": is_active,
                }),
            ));

            Json(serde_json::json!({
                "id": snippet_id,
                "label": label,
                "category": category,
                "body": snippet_body,
                "is_active": is_active,
                "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            }))
            .into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Case text snippet not found"),
        Err(error) => {
            tracing::error!(error = %error, snippet_id = %snippet_id, "update case text snippet");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update case text snippet",
            )
        }
    }
}

pub(super) async fn update_anamnesis<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<UpdateAnamnesisRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let zuweiser_label =
        match resolve_case_doctor_label(&state, body.zuweiser_doctor_id, body.zuweiser.as_deref())
            .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "overview").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load overview snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let result = sqlx::query(
        "UPDATE cases
         SET hauptanfragegrund = COALESCE($2, hauptanfragegrund),
             zuweiser_doctor_id = COALESCE($3, zuweiser_doctor_id),
             zuweiser = COALESCE($4, zuweiser)
         WHERE id = $1",
    )
    .bind(case_uuid)
    .bind(body.hauptanfragegrund.clone())
    .bind(body.zuweiser_doctor_id)
    .bind(zuweiser_label)
    .execute(&state.db)
    .await;
    if let Err(e) = result {
        tracing::error!(error = %e, "update anamnesis");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "overview").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload overview snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "overview",
        old_value,
        new_value,
    )
    .await;

    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn update_intake_completion<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<UpdateIntakeCompletionRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, case_id = %case_uuid, "begin case intake completion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    match sqlx::query(
        r#"UPDATE cases
           SET hauptanfragegrund = COALESCE($2, hauptanfragegrund)
           WHERE id = $1
           RETURNING id"#,
    )
    .bind(case_uuid)
    .bind(body.hauptanfragegrund.clone())
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Case not found"),
        Err(error) => {
            tracing::error!(error = %error, case_id = %case_uuid, "load case intake completion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    let row = match sqlx::query(
        r#"UPDATE cases
           SET intake_completed_at = CASE WHEN $2 THEN now() ELSE NULL END,
               intake_completed_by = CASE WHEN $2 THEN $3 ELSE NULL END
           WHERE id = $1
           RETURNING intake_completed_at, intake_completed_by"#,
    )
    .bind(case_uuid)
    .bind(body.completed)
    .bind(auth.user_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Case not found"),
        Err(error) => {
            tracing::error!(error = %error, case_id = %case_uuid, "update case intake completion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let intake_audit_event = audit::domain_event(
        if body.completed {
            "complete_case_intake"
        } else {
            "reopen_case_intake"
        },
        Some(auth.user_id),
        "case",
        Some(case_uuid),
        serde_json::json!({ "completed": body.completed }),
    );
    if let Err(error) = audit::write_in_transaction(&mut transaction, &intake_audit_event).await {
        tracing::error!(error = %error, case_id = %case_uuid, "write case intake completion audit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, case_id = %case_uuid, "commit case intake completion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    realtime::publish_case_event(
        &state,
        Some(auth.user_id),
        "case.intake_completion_changed",
        case_uuid,
        serde_json::json!({ "completed": body.completed }),
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "completed": body.completed,
        "intake_completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("intake_completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "intake_completed_by": row.try_get::<Option<Uuid>, _>("intake_completed_by").unwrap_or_default(),
    }))
    .into_response()
}

pub(super) async fn update_case_status<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<UpdateCaseStatusRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    if !is_valid_case_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let current = match sqlx::query(
        "SELECT status, closed_reason, closed_at FROM cases WHERE id = $1",
    )
    .bind(case_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Case not found"),
        Err(error) => {
            tracing::error!(error = %error, case_id = %case_uuid, "load case before status change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let current_status: String = current.try_get("status").unwrap_or_default();
    let current_closed_reason: Option<String> =
        current.try_get("closed_reason").unwrap_or_default();
    if !case_status_transition_allowed(&current_status, &body.status) {
        return err(StatusCode::CONFLICT, "Status transition is not allowed");
    }

    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if body.status == "closed" {
        let Some(reason) = reason else {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Close reason is required");
        };
        if !is_valid_case_close_reason(reason) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid close reason");
        }
    }

    if current_status == body.status {
        return Json(serde_json::json!({ "ok": true, "status": current_status })).into_response();
    }

    let row = match sqlx::query(
        r#"UPDATE cases
           SET status = $2,
               closed_reason = CASE WHEN $2 = 'closed' THEN $3 ELSE NULL END,
               closed_at = CASE WHEN $2 = 'closed' THEN now() ELSE NULL END,
               status_changed_at = now(),
               updated_at = now()
           WHERE id = $1
           RETURNING status, closed_reason, closed_at, status_changed_at"#,
    )
    .bind(case_uuid)
    .bind(&body.status)
    .bind(reason)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Case not found"),
        Err(error) => {
            tracing::error!(error = %error, case_id = %case_uuid, "update case status");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let audit_action = match body.status.as_str() {
        "closed" => "close_case",
        "in_progress" if current_status == "closed" => "reopen_case",
        _ => "update_case_status",
    };
    state.audit_sender.try_send(audit::domain_event(
        audit_action,
        Some(auth.user_id),
        "case",
        Some(case_uuid),
        serde_json::json!({
            "from_status": current_status,
            "status": body.status,
            "reason": reason,
        }),
    ));
    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "status",
        serde_json::json!({
            "status": current_status,
            "closed_reason": current_closed_reason,
        }),
        serde_json::json!({
            "status": body.status,
            "closed_reason": reason,
        }),
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "closed_reason": row.try_get::<Option<String>, _>("closed_reason").unwrap_or_default(),
        "closed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("closed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "status_changed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("status_changed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
    }))
    .into_response()
}
