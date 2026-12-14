use super::*;

pub(super) async fn list_patient_recommendations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::CeoAssistant, Role::PatientManager])
    {
        return resp;
    }
    if auth.role == Role::CeoAssistant {
        match crate::routes::patients::has_patient_access(&state, &auth, patient_id).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(resp) => return resp,
        }
    } else if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }

    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&recommendation_select_sql(
        "WHERE pr.patient_id = $1",
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(recommendation_json)
                .collect::<Vec<serde_json::Value>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient recommendations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recommendations",
            )
        }
    }
}

pub(super) async fn create_patient_recommendation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<CreateRecommendationRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return resp;
    }
    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await {
        return resp;
    }
    if let Err(resp) = ensure_patient_exists(&state, patient_id).await {
        return resp;
    }
    if let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
        &state,
        patient_id,
        "creating a recommendation",
    )
    .await
    {
        return resp;
    }

    let title = match normalize_required_text(&body.title, "Recommendation title is required") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let recommendation_type =
        match normalize_recommendation_type(body.recommendation_type.as_deref()) {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let priority = match normalize_priority(body.priority.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let due_at = match parse_due_at(body.due_at) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let description = normalize_optional_text(body.description.as_deref());
    let portal_visible = body.portal_visible.unwrap_or(true);
    let lifecycle_status = match body.lifecycle_status.as_deref() {
        Some(value) => match normalize_lifecycle_status(value) {
            Ok(value) => value,
            Err(resp) => return resp,
        },
        None => "aktiv",
    };
    let initial_status = status_for_lifecycle(lifecycle_status, "active");
    let recommended_on = match validate_optional_date(body.recommended_on.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_from = match validate_optional_date(body.valid_from.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_to = match validate_optional_date(body.valid_to.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = validate_period(valid_from.as_deref(), valid_to.as_deref()) {
        return resp;
    }
    let reminder_at = match validate_optional_date(body.reminder_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_at = match validate_optional_date(body.outcome_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let reminder_lead_days = match validate_lead_days(body.reminder_lead_days) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_note = normalize_optional_text(body.outcome_note.as_deref());
    let note_intern = normalize_optional_text(body.note_intern.as_deref());

    if let Err(resp) = validate_sources(
        &state,
        patient_id,
        body.source_doctor_id,
        body.source_appointment_id,
        body.source_document_id,
        body.source_order_id,
    )
    .await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin create recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create recommendation",
            );
        }
    };
    let recommendation_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_recommendations (
                patient_id, title, description, recommendation_type,
                source_doctor_id, source_appointment_id, source_document_id, source_order_id,
                due_at, priority, status, portal_visible,
                recommended_on, valid_from, valid_to, reminder_lead_days, reminder_at,
                lifecycle_status, outcome_note, outcome_at, note_intern,
                created_by, updated_by
           ) VALUES (
                $1, $2, $3, $4,
                $5, $6, $7, $8,
                $9, $10, $22, $11,
                $12, $13, $14, $15, $16,
                $17, $18, $19, $20,
                $21, $21
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(&title)
    .bind(description.as_deref())
    .bind(&recommendation_type)
    .bind(body.source_doctor_id)
    .bind(body.source_appointment_id)
    .bind(body.source_document_id)
    .bind(body.source_order_id)
    .bind(due_at)
    .bind(&priority)
    .bind(portal_visible)
    .bind(recommended_on.as_deref())
    .bind(valid_from.as_deref())
    .bind(valid_to.as_deref())
    .bind(reminder_lead_days)
    .bind(reminder_at.as_deref())
    .bind(lifecycle_status)
    .bind(outcome_note.as_deref())
    .bind(outcome_at.as_deref())
    .bind(note_intern.as_deref())
    .bind(auth.user_id)
    .bind(initial_status)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "create recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create recommendation",
            );
        }
    };
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        recommendation_task_plan(None, (initial_status, due_at.map(crate::app_time::date_of))),
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, %recommendation_id, "create the task of a recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create recommendation",
            );
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit create recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create recommendation",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, true, task_change).await;

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_created",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "recommendation_type": recommendation_type,
            "portal_visible": portal_visible,
        }),
    ));

    if portal_visible {
        notify_patient_users(
            &state,
            patient_id,
            recommendation_id,
            "recommendation",
            "New recommendation",
            &title,
            &json!({ "title": title }),
        )
        .await;
    }

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.created",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "portal_visible": portal_visible,
        }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => (StatusCode::CREATED, Json(recommendation_json(&row))).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn update_patient_recommendation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, recommendation_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateRecommendationRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return resp;
    }
    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await {
        return resp;
    }

    if let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
        &state,
        patient_id,
        "changing a recommendation",
    )
    .await
    {
        return resp;
    }

    let current = match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => return resp,
    };
    let current_patient_id = current
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    if current_patient_id != patient_id {
        return err(StatusCode::NOT_FOUND, "Recommendation not found");
    }

    if let Err(resp) = validate_sources(
        &state,
        patient_id,
        body.source_doctor_id,
        body.source_appointment_id,
        body.source_document_id,
        body.source_order_id,
    )
    .await
    {
        return resp;
    }

    let title = match body.title.as_deref() {
        Some(value) => match normalize_required_text(value, "Recommendation title is required") {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let description = body
        .description
        .as_deref()
        .map(str::trim)
        .map(|value| value.to_string());
    let recommendation_type = match body.recommendation_type.as_deref() {
        Some(_) => match normalize_recommendation_type(body.recommendation_type.as_deref()) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let priority = match body.priority.as_deref() {
        Some(_) => match normalize_priority(body.priority.as_deref()) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let status = match body.status.as_deref() {
        Some(value) => match normalize_status(value) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let lifecycle_status = match body.lifecycle_status.as_deref() {
        Some(value) => match normalize_lifecycle_status(value) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let current_due_at = current
        .try_get::<Option<DateTime<Utc>>, _>("due_at")
        .unwrap_or_default();
    let (due_at_sent, due_at) = match body.due_at {
        Some(value) => match parse_due_at(value) {
            Ok(value) => (true, value),
            Err(resp) => return resp,
        },
        None => (false, None),
    };
    let current_due_day = current_due_at.map(crate::app_time::date_of);
    let next_due_day = if due_at_sent {
        due_at.map(crate::app_time::date_of)
    } else {
        current_due_day
    };
    let due_day_changed = next_due_day != current_due_day;
    let recommended_on = match validate_optional_date(body.recommended_on.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_from = match validate_optional_date(body.valid_from.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_to = match validate_optional_date(body.valid_to.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let stored_date = |column: &str| {
        current
            .try_get::<Option<String>, _>(column)
            .unwrap_or_default()
    };
    if let Err(resp) = validate_period(
        valid_from
            .clone()
            .or_else(|| stored_date("valid_from"))
            .as_deref(),
        valid_to
            .clone()
            .or_else(|| stored_date("valid_to"))
            .as_deref(),
    ) {
        return resp;
    }
    let reminder_at = match validate_optional_date(body.reminder_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_at = match validate_optional_date(body.outcome_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let reminder_lead_days = match validate_lead_days(body.reminder_lead_days) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_note = normalize_optional_text(body.outcome_note.as_deref());
    let note_intern = normalize_optional_text(body.note_intern.as_deref());
    let current_status = current.try_get::<String, _>("status").unwrap_or_default();
    let current_lifecycle = current
        .try_get::<String, _>("lifecycle_status")
        .unwrap_or_default();
    let (next_status, next_lifecycle) = match resolve_recommendation_state(
        &current_status,
        &current_lifecycle,
        status,
        lifecycle_status,
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "begin update recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation",
            );
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE patient_recommendations
           SET title = COALESCE($3, title),
               description = COALESCE($4, description),
               recommendation_type = COALESCE($5, recommendation_type),
               source_doctor_id = COALESCE($6, source_doctor_id),
               source_appointment_id = COALESCE($7, source_appointment_id),
               source_document_id = COALESCE($8, source_document_id),
               source_order_id = COALESCE($9, source_order_id),
               due_at = CASE WHEN $24::bool THEN $10::timestamptz ELSE due_at END,
               due_lead_reminder_sent_at = CASE
                   WHEN $25::bool THEN NULL ELSE due_lead_reminder_sent_at
               END,
               due_day_reminder_sent_at = CASE
                   WHEN $25::bool THEN NULL ELSE due_day_reminder_sent_at
               END,
               priority = COALESCE($11, priority),
               status = $12,
               portal_visible = COALESCE($13, portal_visible),
               recommended_on = COALESCE($14, recommended_on),
               valid_from = COALESCE($15, valid_from),
               valid_to = COALESCE($16, valid_to),
               reminder_lead_days = COALESCE($17, reminder_lead_days),
               reminder_at = COALESCE($18, reminder_at),
               lifecycle_status = $19,
               outcome_note = COALESCE($20, outcome_note),
               outcome_at = COALESCE($21, outcome_at),
               note_intern = COALESCE($22, note_intern),
               updated_by = $23
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(title.as_deref())
    .bind(description.as_deref())
    .bind(recommendation_type.as_deref())
    .bind(body.source_doctor_id)
    .bind(body.source_appointment_id)
    .bind(body.source_document_id)
    .bind(body.source_order_id)
    .bind(due_at)
    .bind(priority.as_deref())
    .bind(&next_status)
    .bind(body.portal_visible)
    .bind(recommended_on.as_deref())
    .bind(valid_from.as_deref())
    .bind(valid_to.as_deref())
    .bind(reminder_lead_days)
    .bind(reminder_at.as_deref())
    .bind(&next_lifecycle)
    .bind(outcome_note.as_deref())
    .bind(outcome_at.as_deref())
    .bind(note_intern.as_deref())
    .bind(auth.user_id)
    .bind(due_at_sent)
    .bind(due_day_changed)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "update recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation",
        );
    }
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        recommendation_task_plan(
            Some((current_status.as_str(), current_due_day)),
            (next_status.as_str(), next_due_day),
        ),
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "update the task of a recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation",
            );
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "commit update recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, true, task_change).await;

    let next_portal_visible = body.portal_visible.unwrap_or_else(|| {
        current
            .try_get::<bool, _>("portal_visible")
            .unwrap_or(false)
    });
    if (matches!(
        next_status.as_str(),
        "cancelled" | "superseded" | "completed"
    ) || !next_portal_visible)
        && let Some(request_id) = current
            .try_get::<Option<Uuid>, _>("appointment_request_id")
            .unwrap_or_default()
    {
        let response = crate::routes::appointments::cancel_open_appointment_request(
            &state, &auth, request_id, None, None, false,
        )
        .await;
        if response.status().is_server_error() {
            tracing::error!(%recommendation_id, %request_id, "cancel open request of closed/hidden recommendation");
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_updated",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "from_status": current_status,
            "status": next_status,
            "from_lifecycle_status": current_lifecycle,
            "lifecycle_status": next_lifecycle,
        }),
    ));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.updated",
        patient_id,
        json!({ "recommendation_id": recommendation_id }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => {
            if let Some((kind, title, body)) = patient_change_notice(&current, &row) {
                let recommendation_title = row.try_get::<String, _>("title").unwrap_or_default();
                notify_patient_users(
                    &state,
                    patient_id,
                    recommendation_id,
                    kind,
                    title,
                    body,
                    &json!({ "title": recommendation_title }),
                )
                .await;
            }
            Json(recommendation_json(&row)).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn delete_patient_recommendation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, recommendation_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return resp;
    }
    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await {
        return resp;
    }
    if let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
        &state,
        patient_id,
        "deleting a recommendation",
    )
    .await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "begin delete recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete recommendation",
            );
        }
    };
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        RecommendationTaskPlan::Close("cancelled"),
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "cancel the task of a deleted recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete recommendation",
            );
        }
    };
    let deleted = match sqlx::query(
        "DELETE FROM patient_recommendations WHERE id = $1 AND patient_id = $2
         RETURNING title, portal_visible, appointment_request_id",
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(deleted) => deleted,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "delete recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete recommendation",
            );
        }
    };

    let Some(deleted) = deleted else {
        return err(StatusCode::NOT_FOUND, "Recommendation not found");
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "commit delete recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete recommendation",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, true, task_change).await;
    if let Some(request_id) = deleted
        .try_get::<Option<Uuid>, _>("appointment_request_id")
        .unwrap_or_default()
    {
        let response = crate::routes::appointments::cancel_open_appointment_request(
            &state, &auth, request_id, None, None, false,
        )
        .await;
        if response.status().is_server_error() {
            tracing::error!(%recommendation_id, %request_id, "cancel open request of deleted recommendation");
        }
    }
    let portal_visible = deleted
        .try_get::<bool, _>("portal_visible")
        .unwrap_or(false);
    if portal_visible {
        let recommendation_title = deleted.try_get::<String, _>("title").unwrap_or_default();
        notify_patient_users(
            &state,
            patient_id,
            recommendation_id,
            "recommendation_withdrawn",
            "Recommendation withdrawn",
            "A recommendation was withdrawn by your care team.",
            &json!({ "title": recommendation_title }),
        )
        .await;
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_deleted",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({ "recommendation_id": recommendation_id }),
    ));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.deleted",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "portal_visible": portal_visible,
        }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}
