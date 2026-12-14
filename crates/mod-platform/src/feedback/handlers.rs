use super::*;

pub(super) async fn list_my_feedback<D: FeedbackDeps>(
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

    let rows = match sqlx::query(
        r#"SELECT f.id, f.patient_id, f.appointment_id, f.provider_id, f.doctor_id, f.source,
                  f.status, f.overall_score, f.patient_manager_score, f.interpreter_score,
                  f.concierge_score, f.treatment_score, f.doctor_score, f.organization_score,
                  f.service_score, f.infrastructure_score, f.price_value_score,
                  f.treatment_success, f.complication_reported, f.nps_score,
                  f.comments, f.improvement_notes, f.submitted_at, f.reviewed_at,
                  a.title AS appointment_title, a.date AS appointment_date,
                  p.name AS provider_name, d.name AS doctor_name,
                  pm.name AS patient_manager_name, i.name AS interpreter_name,
                  c.name AS concierge_name
           FROM patient_feedback_forms f
           LEFT JOIN appointments a ON a.id = f.appointment_id
           LEFT JOIN providers p ON p.id = f.provider_id
           LEFT JOIN provider_doctors d ON d.id = f.doctor_id
           LEFT JOIN users pm ON pm.id = f.patient_manager_id
           LEFT JOIN users i ON i.id = f.interpreter_id
           LEFT JOIN users c ON c.id = f.concierge_id
           WHERE f.patient_id = $1
           ORDER BY f.submitted_at DESC, f.created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my feedback");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load feedback history",
            );
        }
    };

    Json(
        rows.into_iter()
            .map(|row| feedback_row_json(row, false, false))
            .collect::<Vec<_>>(),
    )
    .into_response()
}

pub(super) async fn create_my_feedback<D: FeedbackDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateFeedbackRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if let Some(appointment_id) = body.appointment_id {
        match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM appointments WHERE id = $1 AND portal_released_at IS NULL)",
        )
        .bind(appointment_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(false) => {}
            Ok(true) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %appointment_id, "check feedback appointment release");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate appointment feedback context",
                );
            }
        }
    }

    match create_feedback_record(&state, &auth, patient_id, body, "patient_portal", false).await {
        Ok(response) => response,
        Err(resp) => resp,
    }
}

pub(super) async fn list_feedback<D: FeedbackDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<FeedbackListQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::FeedbackView) {
        return resp;
    }

    let rows = match load_feedback_rows(&state, &auth, &query, None).await {
        Ok(rows) => rows,
        Err(resp) => return resp,
    };
    let scoped_rows: Vec<_> =
        match filter_accessible_feedback_rows(&deps, &state, &auth, rows).await {
            Ok(rows) => rows.into_iter().take(250).collect(),
            Err(resp) => return resp,
        };
    let redact_clinical = feedback_role_redacts_clinical(auth.role);

    Json(
        scoped_rows
            .into_iter()
            .map(|row| feedback_row_json(row, true, redact_clinical))
            .collect::<Vec<_>>(),
    )
    .into_response()
}

pub(super) async fn create_staff_feedback<D: FeedbackDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateFeedbackRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::FeedbackCapture) {
        return resp;
    }

    let patient_id = match body.patient_id {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Patient is required for staff feedback capture",
            );
        }
    };

    if !auth.role.has_full_access() {
        let allowed = match deps.has_patient_access(&state, &auth, patient_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        if !allowed {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
    }

    match create_feedback_record(&state, &auth, patient_id, body, "staff_capture", true).await {
        Ok(response) => response,
        Err(resp) => resp,
    }
}

pub(super) async fn review_feedback<D: FeedbackDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(feedback_id): Path<Uuid>,
    Json(body): Json<ReviewFeedbackRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::FeedbackView) {
        return resp;
    }
    if !feedback_role_can_review(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let status = match body.status.trim() {
        "reviewed" => "reviewed",
        "archived" => "archived",
        _ => {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid review status");
        }
    };

    let feedback_row = match sqlx::query(
        r#"SELECT f.id, f.patient_id, f.interpreter_score, f.concierge_score
           FROM patient_feedback_forms f
           WHERE f.id = $1"#,
    )
    .bind(feedback_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Feedback record not found"),
        Err(e) => {
            tracing::error!(error = %e, feedback_id = %feedback_id, "load feedback review target");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to review feedback",
            );
        }
    };

    let patient_id = feedback_row
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    if let Err(resp) = ensure_feedback_access(
        &deps,
        &state,
        &auth,
        patient_id,
        feedback_row
            .try_get::<Option<i32>, _>("interpreter_score")
            .unwrap_or_default(),
        feedback_row
            .try_get::<Option<i32>, _>("concierge_score")
            .unwrap_or_default(),
    )
    .await
    {
        return resp;
    }

    let review_note = normalize_optional(body.review_note.as_deref());
    let reviewed_at = Utc::now();

    if let Err(e) = sqlx::query(
        r#"UPDATE patient_feedback_forms
           SET status = $2,
               review_note = $3,
               reviewed_by = $4,
               reviewed_at = $5,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(feedback_id)
    .bind(status)
    .bind(review_note.clone())
    .bind(auth.user_id)
    .bind(reviewed_at)
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, feedback_id = %feedback_id, "update feedback review");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to review feedback",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "feedback_reviewed",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "feedback_id": feedback_id,
            "status": status,
            "review_note": review_note,
        }),
    ));

    realtime::publish_feedback_event(
        &state,
        Some(auth.user_id),
        "feedback.reviewed",
        feedback_id,
        json!({
            "patient_id": patient_id,
            "status": status,
            "reviewed_at": reviewed_at.to_rfc3339(),
        }),
    )
    .await;

    Json(json!({
        "ok": true,
        "status": status,
        "review_note": review_note,
        "reviewed_at": reviewed_at.to_rfc3339(),
    }))
    .into_response()
}
