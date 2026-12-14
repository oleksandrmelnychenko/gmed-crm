use super::*;

pub(super) async fn submit_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<SubmitReport>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_exact_role(&[Role::Interpreter, Role::TeamleadInterpreter, Role::Ceo])
    {
        return e;
    }
    if !body.hours.is_finite() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "hours must be a finite decimal value",
        );
    }
    let hours = match rust_decimal::Decimal::try_from(body.hours) {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "hours must be a valid decimal value",
            );
        }
    };
    let quarter_hour = rust_decimal::Decimal::new(25, 2);
    if hours < quarter_hour
        || hours > rust_decimal::Decimal::from(24)
        || hours % quarter_hour != rust_decimal::Decimal::ZERO
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "hours must be between 0.25 and 24 in quarter-hour increments",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "submit report: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let appointment = match sqlx::query(
        "SELECT patient_id, interpreter_id, interpreter_response, status, COALESCE(end_date, date) AS date FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load assigned interpreter for report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let Ok(patient_id) = appointment.try_get::<Uuid, _>("patient_id") else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    };
    let assigned_interpreter: Option<Uuid> =
        appointment.try_get("interpreter_id").unwrap_or_default();
    if assigned_interpreter != Some(auth.user_id) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the assigned interpreter can submit a report",
        );
    }
    let interpreter_response: Option<String> = appointment
        .try_get("interpreter_response")
        .unwrap_or_default();
    if interpreter_response.as_deref() == Some("declined") {
        return err(
            StatusCode::CONFLICT,
            "Cannot submit a report for a declined booking",
        );
    }
    let appointment_status: String = appointment.try_get("status").unwrap_or_default();
    if !matches!(
        appointment_status.as_str(),
        "confirmed" | "in_progress" | "completed"
    ) {
        return report_status_not_open(
            apt_id,
            &appointment_status,
            "Interpreter reports are only available for confirmed, in-progress or completed appointments",
        );
    }
    let appointment_date: chrono::NaiveDate = match appointment.try_get("date") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    if let Err(resp) = ensure_report_not_before_appointment_date(
        apt_id,
        appointment_date,
        "Interpreter reports cannot be submitted before the appointment date",
    ) {
        return resp;
    }

    let existing_active = match sqlx::query(
        r#"SELECT id, interpreter_id, approval_status, hours, report_text
           FROM interpreter_reports
           WHERE appointment_id = $1
             AND approval_status IN ('pending', 'approved')
             AND billing_reversed_at IS NULL
           ORDER BY created_at DESC, id DESC
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load active interpreter report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Some(existing_row) = existing_active {
        let existing_id: Uuid = match existing_row.try_get("id") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
        let existing_interpreter_id: Uuid = match existing_row.try_get("interpreter_id") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
        let existing_status: String = existing_row.try_get("approval_status").unwrap_or_default();
        let previous_hours: Option<rust_decimal::Decimal> = existing_row.try_get("hours").ok();
        let previous_text: Option<String> = existing_row.try_get("report_text").unwrap_or_default();
        let report_text_changed = previous_text.as_deref() != body.report_text.as_deref();

        if existing_status != "pending" || existing_interpreter_id != auth.user_id {
            return err(
                StatusCode::CONFLICT,
                "An active interpreter report already exists for this appointment",
            );
        }

        if let Err(e) = sqlx::query(
            r#"UPDATE interpreter_reports
               SET hours = $2,
                   report_text = $3,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(existing_id)
        .bind(hours)
        .bind(body.report_text)
        .execute(&mut *tx)
        .await
        {
            if let sqlx::Error::Database(db_error) = &e
                && db_error.code().as_deref() == Some("23514")
                && db_error.constraint() == Some("interpreter_reports_hours_check")
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "hours must be between 0.25 and 24 in quarter-hour increments",
                );
            }
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %existing_id, "update pending interpreter report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }

        if let Err(e) = tx.commit().await {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %existing_id, "update report: commit");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        state.audit_sender.try_send(audit::domain_event(
            "update_interpreter_report",
            Some(auth.user_id),
            "appointment",
            Some(apt_id),
            serde_json::json!({
                "report_id": existing_id,
                "status": "pending",
                "hours": hours.to_string(),
                "previous_hours": previous_hours.map(|value| value.to_string()),
                "report_text_changed": report_text_changed,
            }),
        ));
        gmed_server_core::realtime::publish_appointment_event(
            &state,
            Some(auth.user_id),
            "appointment.updated",
            apt_id,
            serde_json::json!({
                "action": "update_interpreter_report",
                "report_id": existing_id,
            }),
        )
        .await;

        tracing::info!(by = %auth.user_id, apt = %apt_id, report_id = %existing_id, hours = %hours, "Pending interpreter report updated");
        return (StatusCode::OK, Json(serde_json::json!({"id": existing_id}))).into_response();
    }

    let report_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO interpreter_reports (
                appointment_id, interpreter_id, hours, report_text
           ) VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(apt_id)
    .bind(auth.user_id)
    .bind(hours)
    .bind(body.report_text)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(sqlx::Error::Database(db_error))
            if db_error.code().as_deref() == Some("23505")
                && db_error.constraint()
                    == Some("uniq_interpreter_report_active_per_appointment") =>
        {
            return err(
                StatusCode::CONFLICT,
                "An active interpreter report already exists for this appointment",
            );
        }
        Err(sqlx::Error::Database(db_error))
            if db_error.code().as_deref() == Some("23514")
                && db_error.constraint() == Some("interpreter_reports_hours_check") =>
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "hours must be between 0.25 and 24 in quarter-hour increments",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "submit report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE appointments
           SET interpreter_response = 'accepted',
               interpreter_response_comment = NULL,
               updated_at = now()
           WHERE id = $1
             AND interpreter_id = $2
             AND interpreter_response IS DISTINCT FROM 'accepted'"#,
    )
    .bind(apt_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        if let Some(resp) = appointment_write_error_response(&e) {
            return resp;
        }
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "accept interpreter assignment on report submission");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = booking_links::grant_in_tx(
        &mut tx,
        &[(patient_id, auth.user_id)],
        auth.user_id,
        "submit_report",
    )
    .await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "link interpreter to patient on report submission");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let notifications = match insert_interpreter_work_notifications(
        &mut tx,
        InterpreterWorkNotice::ReportSubmitted,
        apt_id,
        Some(report_id),
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "notify report approvers");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "submit report: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "submit_interpreter_report",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "report_id": report_id,
            "to": "pending",
            "hours": hours.to_string(),
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    gmed_server_core::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "submit_interpreter_report",
            "report_id": report_id,
        }),
    )
    .await;

    tracing::info!(by = %auth.user_id, apt = %apt_id, hours = %hours, "Interpreter report submitted");
    (
        StatusCode::CREATED,
        Json(serde_json::json!({"id": report_id})),
    )
        .into_response()
}

pub(super) fn own_interpreter_report_json(
    row: &sqlx::postgres::PgRow,
    appointment_access: bool,
) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "appointment_id": row.try_get::<Uuid, _>("appointment_id").unwrap_or_default(),
        "interpreter_id": row.try_get::<Uuid, _>("interpreter_id").unwrap_or_default(),
        "hours": row.try_get::<rust_decimal::Decimal, _>("hours").map(|value| value.to_string()).unwrap_or_default(),
        "report_text": row.try_get::<Option<String>, _>("report_text").unwrap_or_default(),
        "approval_status": row.try_get::<String, _>("approval_status").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "approved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "appointment_date": row.try_get::<chrono::NaiveDate, _>("appointment_date").map(|value| value.to_string()).unwrap_or_default(),
        "appointment_time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "appointment_time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "appointment_end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
        "appointment_access": appointment_access,
        "read_only": !appointment_access,
    })
}

pub(super) async fn list_my_reports(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::InterpretersHoursSubmit) {
        return e;
    }

    let rows = match sqlx::query(
        r#"SELECT ir.id, ir.appointment_id, ir.interpreter_id, ir.hours, ir.report_text,
                  ir.approval_status, ir.notes, ir.approved_at, ir.created_at,
                  a.date AS appointment_date, a.end_date, a.time_start, a.time_end,
                  a.interpreter_id AS appointment_interpreter_id, a.owner_user_id
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           WHERE ir.interpreter_id = $1
           ORDER BY a.date DESC, a.time_start DESC NULLS LAST, ir.created_at DESC
           LIMIT 500"#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list own interpreter reports");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let scope = access::AppointmentScope::for_role(auth.role);
    let items = rows
        .iter()
        .map(|row| {
            let appointment_access = scope.interpreter_team
                || scope.admits_directly(
                    auth.user_id,
                    row.try_get::<Option<Uuid>, _>("appointment_interpreter_id")
                        .unwrap_or_default(),
                    row.try_get::<Option<Uuid>, _>("owner_user_id")
                        .unwrap_or_default(),
                ) == Some(true);
            own_interpreter_report_json(row, appointment_access)
        })
        .collect::<Vec<_>>();
    Json(items).into_response()
}

pub(super) async fn own_report_without_appointment_access(
    state: &AppState,
    auth: &AuthUser,
    apt_id: Uuid,
) -> axum::response::Response {
    match sqlx::query(
        r#"SELECT ir.id, ir.appointment_id, ir.interpreter_id, ir.hours, ir.report_text,
                  ir.approval_status, ir.notes, ir.approved_at, ir.created_at,
                  a.date AS appointment_date, a.end_date, a.time_start, a.time_end
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           WHERE ir.appointment_id = $1
             AND ir.interpreter_id = $2
           ORDER BY ir.created_at DESC, ir.id DESC
           LIMIT 1"#,
    )
    .bind(apt_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Json(own_interpreter_report_json(&row, false)).into_response(),
        Ok(None) => err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, user_id = %auth.user_id, "load own interpreter report");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn get_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalView) {
        return e;
    }
    match can_access_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return own_report_without_appointment_access(&state, &auth, apt_id).await,
        Err(resp) => return resp,
    }

    let only_own_reports = auth.role == Role::Interpreter;
    match sqlx::query(
        r#"SELECT ir.id, ir.interpreter_id, ir.hours, ir.report_text, ir.approval_status,
                  ir.notes,
                  ir.approved_at, ir.billing_reversed_at, ir.created_at,
                  u.name AS interpreter_name,
                  approver.name AS approved_by_name
           FROM interpreter_reports ir
           JOIN users u ON u.id = ir.interpreter_id
           LEFT JOIN users approver ON approver.id = ir.approved_by
           WHERE ir.appointment_id = $1
             AND (NOT $2::boolean OR ir.interpreter_id = $3)
           ORDER BY ir.created_at DESC
           LIMIT 1"#,
    )
    .bind(apt_id)
    .bind(only_own_reports)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => {
            let report_id = row.try_get::<Uuid, _>("id").unwrap_or(apt_id);
            let approval_status = row
                .try_get::<String, _>("approval_status")
                .unwrap_or_default();
            let billing_reversed_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("billing_reversed_at")
                .unwrap_or_default();
            let appointment_meta = sqlx::query(
                r#"SELECT order_id, date
                   FROM appointments
                   WHERE id = $1"#,
            )
            .bind(apt_id)
            .fetch_optional(&state.db)
            .await;

            let (order_id, appointment_date) = match appointment_meta {
                Ok(Some(meta)) => (
                    meta.try_get::<Option<Uuid>, _>("order_id")
                        .unwrap_or_default(),
                    meta.try_get::<chrono::NaiveDate, _>("date")
                        .unwrap_or_else(|_| berlin_today()),
                ),
                Ok(None) => (None, berlin_today()),
                Err(error) => {
                    tracing::error!(error = %error, appointment_id = %apt_id, "load appointment billing projection");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };

            let (billing_leistung_id, billing_sync_status, billing_service_key) =
                match load_interpreter_report_billing_projection(
                    &state,
                    report_id,
                    order_id,
                    appointment_date,
                    &approval_status,
                    billing_reversed_at.is_some(),
                )
                .await
                {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::error!(error = %error, appointment_id = %apt_id, report_id = %report_id, "load interpreter billing projection");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                };

            Json(serde_json::json!({
                "id": report_id,
                "billing_reversed_at": billing_reversed_at.map(|value| value.to_rfc3339()),
                "interpreter_id": row.try_get::<Uuid, _>("interpreter_id").unwrap_or(auth.user_id),
                "interpreter_name": row.try_get::<String, _>("interpreter_name").unwrap_or_default(),
                "hours": row.try_get::<rust_decimal::Decimal, _>("hours").map(|value| value.to_string()).unwrap_or_default(),
                "report_text": row.try_get::<Option<String>, _>("report_text").unwrap_or_default(),
                "approval_status": approval_status,
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                "approved_by_name": row.try_get::<Option<String>, _>("approved_by_name").unwrap_or_default(),
                "approved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "billing_leistung_id": billing_leistung_id.map(|value| value.to_string()),
                "billing_sync_status": billing_sync_status,
                "billing_service_key": billing_service_key,
            }))
            .into_response()
        }
        Ok(None) => Json(serde_json::Value::Null).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "get report");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn approve_report<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    body: axum::body::Bytes,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsReportApprove) {
        return e;
    }
    let review_note = match approve_report_note(&body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let expected_hours = match approve_report_expected_hours(&body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let in_scope = if auth.role == Role::PatientManager {
        can_change_appointment(&state, &auth, apt_id, None, None, None).await
    } else {
        can_access_appointment(&state, &auth, apt_id, None, None, None).await
    };
    match in_scope {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "approve report: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let (appointment_status, appointment_date) = match sqlx::query_as::<
        _,
        (String, chrono::NaiveDate),
    >(
        "SELECT status, COALESCE(end_date, date) FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for report approval");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if !matches!(
        appointment_status.as_str(),
        "confirmed" | "in_progress" | "completed"
    ) {
        return report_status_not_open(
            apt_id,
            &appointment_status,
            "Reports can only be approved for confirmed, in-progress or completed appointments",
        );
    }
    if let Err(resp) = ensure_report_not_before_appointment_date(
        apt_id,
        appointment_date,
        "Interpreter reports cannot be approved before the appointment date",
    ) {
        return resp;
    }
    let report_id = match sqlx::query_as::<_, (Uuid, Uuid, rust_decimal::Decimal)>(
        r#"SELECT id, interpreter_id, hours
           FROM interpreter_reports
           WHERE appointment_id = $1
             AND approval_status = 'pending'
           ORDER BY created_at DESC, id DESC
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some((report_id, interpreter_id, hours))) => {
            if let Err(resp) = ensure_not_own_report(apt_id, report_id, interpreter_id, &auth) {
                return resp;
            }
            if expected_hours.is_some_and(|expected| expected != hours) {
                return err_with_details(
                    StatusCode::CONFLICT,
                    "The report was changed after it was opened; check the hours again",
                    serde_json::json!({
                        "code": INTERPRETER_REPORT_CHANGED_CODE,
                        "appointment_id": apt_id,
                        "report_id": report_id,
                        "hours": hours.normalize().to_string(),
                    }),
                );
            }
            report_id
        }
        Ok(None) => return err(StatusCode::NOT_FOUND, "No pending report"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock pending report for approval");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let result = sqlx::query(
        r#"UPDATE interpreter_reports
           SET approval_status = 'approved',
               approved_by = $2,
               approved_at = now(),
               notes = COALESCE($3, notes)
           WHERE id = $1
             AND approval_status = 'pending'"#,
    )
    .bind(report_id)
    .bind(auth.user_id)
    .bind(review_note)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::CONFLICT, "Report is no longer pending"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "approve report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let notifications = match insert_interpreter_work_notifications(
        &mut tx,
        InterpreterWorkNotice::ReportApproved,
        apt_id,
        Some(report_id),
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "notify interpreter about approval");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "approve report: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "approve_interpreter_report",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "report_id": report_id,
            "from": "pending",
            "to": "approved",
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    gmed_server_core::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "approve_interpreter_report",
            "report_id": report_id,
        }),
    )
    .await;

    let sync_summary =
        match sync_interpreter_report_billing_candidates(&state, Some(apt_id), &deps).await {
            Ok(summary) => Some(summary),
            Err(error) => {
                tracing::error!(
                    error = %error,
                    appointment_id = %apt_id,
                    report_id = %report_id,
                    "post-approval interpreter billing sync failed; scheduler will retry"
                );
                None
            }
        };
    tracing::info!(
        by = %auth.user_id,
        apt = %apt_id,
        report_id = %report_id,
        leistungen_created = sync_summary
            .map(|summary| summary.leistungen_created)
            .unwrap_or_default(),
        planned_lines_consumed = sync_summary
            .map(|summary| summary.planned_lines_consumed)
            .unwrap_or_default(),
        "Report approved"
    );
    Json(serde_json::json!({
        "ok": true,
        "report_id": report_id,
        "billing_sync_deferred": sync_summary.is_none(),
    }))
    .into_response()
}

pub(super) async fn reject_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<RejectReport>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsReportApprove) {
        return e;
    }
    let in_scope = if auth.role == Role::PatientManager {
        can_change_appointment(&state, &auth, apt_id, None, None, None).await
    } else {
        can_access_appointment(&state, &auth, apt_id, None, None, None).await
    };
    match in_scope {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let Some(reason) = body
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
    else {
        return err_with_details(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A reason is required to return an interpreter report for revision",
            serde_json::json!({ "code": INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE }),
        );
    };
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "reject report: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let report_id = match sqlx::query_as::<_, (Uuid, Uuid)>(
        r#"SELECT id, interpreter_id
           FROM interpreter_reports
           WHERE appointment_id = $1
             AND approval_status = 'pending'
           ORDER BY created_at DESC, id DESC
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some((report_id, interpreter_id))) => {
            if let Err(resp) = ensure_not_own_report(apt_id, report_id, interpreter_id, &auth) {
                return resp;
            }
            report_id
        }
        Ok(None) => return err(StatusCode::NOT_FOUND, "No pending report"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock pending report for rejection");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let result = sqlx::query(
        r#"UPDATE interpreter_reports
           SET approval_status = 'rejected',
               approved_by = $2,
               approved_at = now(),
               notes = $3
           WHERE id = $1
             AND approval_status = 'pending'"#,
    )
    .bind(report_id)
    .bind(auth.user_id)
    .bind(&reason)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::CONFLICT, "Report is no longer pending"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "reject report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let notifications = match insert_interpreter_work_notifications(
        &mut tx,
        InterpreterWorkNotice::ReportRejected,
        apt_id,
        Some(report_id),
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "notify interpreter about rejection");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "reject report: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "reject_interpreter_report",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "report_id": report_id,
            "from": "pending",
            "to": "rejected",
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    gmed_server_core::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "reject_interpreter_report",
            "report_id": report_id,
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true, "report_id": report_id})).into_response()
}
