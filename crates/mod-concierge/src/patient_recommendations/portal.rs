use super::*;

fn recommendation_type_label(kind: &str, russian: bool) -> &'static str {
    match (kind, russian) {
        ("consultation", true) => "Консультация",
        ("consultation", false) => "Konsultation",
        ("lab_test", true) => "Лабораторный анализ",
        ("lab_test", false) => "Laboranalyse",
        ("imaging", true) => "Визуализация",
        ("imaging", false) => "Bildgebung",
        ("document", true) => "Документ",
        ("document", false) => "Dokument",
        ("medication_review", true) => "Проверка назначений",
        ("medication_review", false) => "Medikationsprüfung",
        ("other", true) => "Другое",
        ("other", false) => "Sonstiges",
        (_, true) => "Контрольный визит",
        (_, false) => "Kontrolltermin",
    }
}

pub(super) fn recommendation_request_texts(
    title: &str,
    recommendation_type: &str,
    note: Option<&str>,
    russian: bool,
) -> (String, String, &'static str) {
    let reason = if russian {
        format!("Рекомендация: {title}")
    } else {
        format!("Empfehlung: {title}")
    };
    let notes = match (note, russian) {
        (Some(value), true) => format!("Примечание: {value}"),
        (Some(value), false) => format!("Anmerkung: {value}"),
        (None, true) => "Создано из рекомендации в портале пациента.".to_string(),
        (None, false) => "Aus einer Empfehlung im Patientenportal erstellt.".to_string(),
    };
    (
        reason,
        notes,
        recommendation_type_label(recommendation_type, russian),
    )
}

pub(super) async fn list_my_recommendations<D: PatientRecommendationsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&recommendation_select_sql(
        "WHERE pr.patient_id = $1 AND pr.portal_visible = true \
         AND portal_item_visible(pr.patient_id, 'recommendation', pr.id::text)",
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(portal_recommendation_json)
                .collect::<Vec<serde_json::Value>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list my recommendations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recommendations",
            )
        }
    }
}

pub(super) async fn create_my_recommendation_decision<D: PatientRecommendationsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(recommendation_id): Path<Uuid>,
    Json(body): Json<RecommendationDecisionRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let decision = match normalize_patient_decision(&body.decision) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let note = normalize_optional_text(body.note.as_deref());

    let row = match load_portal_recommendation_row(&state, patient_id, recommendation_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => return resp,
    };
    let current_status = row.try_get::<String, _>("status").unwrap_or_default();
    if !matches!(current_status.as_str(), "active" | "completed" | "declined") {
        return err(
            StatusCode::CONFLICT,
            "Recommendation is not available for patient decisions",
        );
    }

    let next_status = match decision {
        "already_done" => "completed",
        "declined" => "declined",
        _ => "active",
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO patient_recommendation_decisions (
                recommendation_id, patient_id, decided_by, decision, note
           ) VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(decision)
    .bind(note.as_deref())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "insert recommendation decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save recommendation decision",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "begin recommendation decision");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation decision",
            );
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE patient_recommendations
           SET patient_decision = $2,
               decision_note = $3,
               decided_at = now(),
               status = $4,
               lifecycle_status = $7,
               updated_by = $5
           WHERE id = $1 AND patient_id = $6"#,
    )
    .bind(recommendation_id)
    .bind(decision)
    .bind(note.as_deref())
    .bind(next_status)
    .bind(auth.user_id)
    .bind(patient_id)
    .bind(lifecycle_for_status(next_status))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "update recommendation decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation decision",
        );
    }
    let due_day = row
        .try_get::<Option<DateTime<Utc>>, _>("due_at")
        .unwrap_or_default()
        .map(app_time::date_of);
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        recommendation_task_plan(
            Some((current_status.as_str(), due_day)),
            (next_status, due_day),
        ),
        auth.user_id,
        false,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "update the task of a decided recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation decision",
            );
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "commit recommendation decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation decision",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, false, task_change).await;

    if matches!(decision, "declined" | "already_done")
        && let Some(request_id) = row
            .try_get::<Option<Uuid>, _>("appointment_request_id")
            .unwrap_or_default()
    {
        let response = deps
            .cancel_open_appointment_request(
                &state,
                &auth,
                request_id,
                Some(patient_id),
                None,
                true,
            )
            .await;
        if response.status().is_server_error() {
            tracing::error!(%recommendation_id, %request_id, "withdraw the request of a closed recommendation");
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_patient_decision",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "decision": decision,
            "status": next_status,
        }),
    ));

    notify_assigned_staff(
        &state,
        patient_id,
        recommendation_id,
        "recommendation_decision",
        "Patient decision on recommendation",
        &format!("Patient selected {decision}."),
        &json!({ "decision": decision }),
    )
    .await;

    realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.patient_decision",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "decision": decision,
            "status": next_status,
        }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => Json(portal_recommendation_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn create_my_recommendation_appointment_request<D: PatientRecommendationsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(recommendation_id): Path<Uuid>,
    Json(body): Json<RecommendationAppointmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "begin recommendation appointment request tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment request",
            );
        }
    };
    let locked = match sqlx::query(
        r#"SELECT pr.status, pr.patient_decision, pr.appointment_request_id,
                  pr.title, pr.recommendation_type, pr.source_doctor_id, pr.source_order_id,
                  request.status AS appointment_request_status
           FROM patient_recommendations pr
           LEFT JOIN patient_appointment_requests request ON request.id = pr.appointment_request_id
           WHERE pr.id = $1 AND pr.patient_id = $2 AND pr.portal_visible = true
           FOR UPDATE OF pr"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "lock portal recommendation for request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recommendation",
            );
        }
    };
    let rec_status = locked.try_get::<String, _>("status").unwrap_or_default();
    if rec_status != "active" {
        return err(
            StatusCode::CONFLICT,
            "Only an active recommendation can be scheduled",
        );
    }
    let current_decision = locked
        .try_get::<Option<String>, _>("patient_decision")
        .unwrap_or_default();
    if matches!(
        current_decision.as_deref(),
        Some("declined" | "already_done")
    ) {
        return err(
            StatusCode::CONFLICT,
            "Cannot create an appointment request for a declined or completed recommendation",
        );
    }
    let request_closed = matches!(
        locked
            .try_get::<Option<String>, _>("appointment_request_status")
            .unwrap_or_default()
            .as_deref(),
        Some("cancelled" | "rejected")
    );
    if locked
        .try_get::<Option<Uuid>, _>("appointment_request_id")
        .unwrap_or_default()
        .is_some()
        && !request_closed
    {
        return err(
            StatusCode::CONFLICT,
            "An appointment request already exists for this recommendation",
        );
    }

    let title = locked.try_get::<String, _>("title").unwrap_or_default();
    let recommendation_type = locked
        .try_get::<String, _>("recommendation_type")
        .unwrap_or_else(|_| "follow_up".to_string());
    let source_doctor_id = locked
        .try_get::<Option<Uuid>, _>("source_doctor_id")
        .unwrap_or_default();
    let source_order_id = locked
        .try_get::<Option<Uuid>, _>("source_order_id")
        .unwrap_or_default();
    let note = normalize_optional_text(body.note.as_deref());
    let russian = body
        .language
        .as_deref()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("ru"));
    let (request_reason, request_notes, request_topic) =
        recommendation_request_texts(&title, &recommendation_type, note.as_deref(), russian);

    let request_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_appointment_requests (
                patient_id, requested_by, order_id, appointment_type, care_path_kind,
                requested_provider_id, requested_doctor_id, specialty, reason, notes
           ) VALUES (
                $1, $2, $3, 'medical', 'followup',
                (SELECT provider_id FROM provider_doctors WHERE id = $4),
                $4, $5, $6, $7
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(source_order_id)
    .bind(source_doctor_id)
    .bind(request_topic)
    .bind(&request_reason)
    .bind(&request_notes)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return crate::coded_err(
                StatusCode::CONFLICT,
                "appointment_request_open_exists",
                "An open appointment request of this kind already exists",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "create appointment request from recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment request",
            );
        }
    };

    if let Err(e) = sqlx::query(
        r#"UPDATE patient_recommendations
           SET patient_decision = 'schedule',
               decision_note = COALESCE($3, decision_note),
               decided_at = now(),
               appointment_request_id = $2,
               updated_by = $4
           WHERE id = $1 AND patient_id = $5"#,
    )
    .bind(recommendation_id)
    .bind(request_id)
    .bind(note.as_deref())
    .bind(auth.user_id)
    .bind(patient_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, request_id = %request_id, "link appointment request to recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link appointment request",
        );
    }

    if let Err(e) = sqlx::query(
        r#"INSERT INTO patient_recommendation_decisions (
                recommendation_id, patient_id, decided_by, decision, note
           ) VALUES ($1, $2, $3, 'schedule', $4)"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(note.as_deref())
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "log recommendation schedule decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record recommendation decision",
        );
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "commit recommendation appointment request");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment request",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_appointment_requested",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "appointment_request_id": request_id,
        }),
    ));

    notify_assigned_staff(
        &state,
        patient_id,
        recommendation_id,
        "recommendation_appointment_request",
        "Patient requested appointment",
        &format!("Appointment requested for recommendation: {title}"),
        &json!({ "title": title }),
    )
    .await;

    realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.appointment_requested",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "appointment_request_id": request_id,
        }),
    )
    .await;
    realtime::publish_appointment_request_event(
        &state,
        Some(auth.user_id),
        "appointment_request.created",
        request_id,
        patient_id,
        Some(auth.user_id),
        json!({
            "source": "recommendation",
            "recommendation_id": recommendation_id,
        }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => Json(portal_recommendation_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}
