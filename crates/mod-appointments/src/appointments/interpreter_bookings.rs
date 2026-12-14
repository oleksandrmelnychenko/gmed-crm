use super::*;

pub(super) async fn assign_interpreter(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<AssignInterpreter>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsAssignInterpreter) {
        return e;
    }
    let in_scope = if auth.role == Role::TeamleadInterpreter {
        can_access_appointment(&state, &auth, apt_id, None, None, None).await
    } else {
        can_change_appointment(&state, &auth, apt_id, None, None, None).await
    };
    match in_scope {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let mut kept_ceo_interpreter = false;
    if let Some(target_interpreter_id) = body.interpreter_id {
        match load_active_interpreter_role(&state, &auth, target_interpreter_id).await {
            Ok(Some(_)) => {}
            Ok(None) => match is_active_ceo(&state, target_interpreter_id).await {
                Ok(true) => kept_ceo_interpreter = true,
                Ok(false) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Interpreter must be an active interpreter or teamlead interpreter",
                    );
                }
                Err(resp) => return resp,
            },
            Err(resp) => return resp,
        }
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let appointment_ctx = match sqlx::query(
        r#"SELECT patient_id, order_id, doctor_id, title, date, end_date, time_start, time_end,
                  all_day, interpreter_id, interpreter_needed, interpreter_response, status
           FROM appointments
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for interpreter assignment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let status: String = appointment_ctx.try_get("status").unwrap_or_default();
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Interpreter cannot be assigned to a completed or cancelled appointment",
        );
    }
    let patient_id: Uuid = match appointment_ctx.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let order_id: Option<Uuid> = appointment_ctx.try_get("order_id").unwrap_or_default();
    let doctor_id: Option<Uuid> = appointment_ctx.try_get("doctor_id").unwrap_or_default();
    let title: String = appointment_ctx.try_get("title").unwrap_or_default();
    let date: chrono::NaiveDate = match appointment_ctx.try_get("date") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let time_start: Option<chrono::NaiveTime> =
        appointment_ctx.try_get("time_start").unwrap_or_default();
    let time_end: Option<chrono::NaiveTime> =
        appointment_ctx.try_get("time_end").unwrap_or_default();
    let end_date: Option<chrono::NaiveDate> =
        appointment_ctx.try_get("end_date").unwrap_or_default();
    let previous_interpreter_id: Option<Uuid> = appointment_ctx
        .try_get("interpreter_id")
        .unwrap_or_default();
    let interpreter_needed: Option<bool> = appointment_ctx
        .try_get("interpreter_needed")
        .unwrap_or_default();
    let previous_response: Option<String> = appointment_ctx
        .try_get("interpreter_response")
        .unwrap_or_default();
    if kept_ceo_interpreter && previous_interpreter_id != body.interpreter_id {
        return err_with_details(
            StatusCode::UNPROCESSABLE_ENTITY,
            CEO_INTERPRETER_SELF_ONLY_MESSAGE,
            serde_json::json!({ "code": CEO_INTERPRETER_SELF_ONLY_CODE }),
        );
    }

    if previous_interpreter_id.is_some() && previous_interpreter_id != body.interpreter_id {
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM interpreter_reports r
                   WHERE r.appointment_id = $1
                     AND r.approval_status = 'approved'
                     AND r.billing_reversed_at IS NULL
               )"#,
        )
        .bind(apt_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return err(
                    StatusCode::CONFLICT,
                    "An approved interpreter report already exists for this appointment; reverse its billing before changing the interpreter",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "check approved interpreter reports before reassigning interpreter");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    if body.interpreter_id.is_some() {
        let existing_additional =
            match load_appointments_additional_doctors_in_tx(&mut tx, &[apt_id]).await {
                Ok(mut map) => map.remove(&apt_id).unwrap_or_default(),
                Err(resp) => return resp,
            };
        let all_doctor_ids = collect_appointment_doctor_ids(doctor_id, &existing_additional);
        if let Err(resp) = acquire_appointment_schedule_locks(
            &mut tx,
            patient_id,
            body.interpreter_id,
            &all_doctor_ids,
            date,
            end_date,
        )
        .await
        {
            return resp;
        }
        if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
            &mut tx,
            &auth,
            patient_id,
            body.interpreter_id,
            &all_doctor_ids,
            date,
            end_date,
            time_start,
            time_end,
            &[apt_id],
            appointment_ctx
                .try_get::<bool, _>("all_day")
                .unwrap_or(false),
        )
        .await
        {
            return resp;
        }
    }

    let target_response = initial_interpreter_response(&auth, body.interpreter_id);
    let result = sqlx::query(
        "UPDATE appointments
            SET interpreter_id = $2,
                interpreter_needed = CASE
                    WHEN $2::uuid IS NOT NULL THEN true
                    ELSE interpreter_needed
                END,
                interpreter_response = CASE
                    WHEN $2::uuid IS NULL THEN NULL
                    WHEN interpreter_id IS DISTINCT FROM $2
                      OR interpreter_response IS NULL
                      OR interpreter_response = 'declined' THEN $3
                    WHEN $3 = 'accepted' AND interpreter_response IS DISTINCT FROM 'accepted' THEN 'accepted'
                    ELSE interpreter_response
                END,
                interpreter_response_comment = CASE
                    WHEN $2::uuid IS NULL THEN NULL
                    WHEN interpreter_id IS DISTINCT FROM $2
                      OR interpreter_response = 'declined'
                      OR $3 = 'accepted' THEN NULL
                    ELSE interpreter_response_comment
                END,
                updated_at = now()
          WHERE id = $1",
    )
    .bind(apt_id)
    .bind(body.interpreter_id)
    .bind(target_response)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let mut notifications = Vec::new();
    if let Some(previous_interpreter_id) = previous_interpreter_id
        && Some(previous_interpreter_id) != body.interpreter_id
    {
        match reject_pending_reports_in_tx(
            &mut tx,
            &[apt_id],
            auth.user_id,
            ReportAutoRejection::InterpreterChanged,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        if let Err(resp) =
            close_unbooked_interpreter_reminders_in_tx(&mut tx, apt_id, previous_interpreter_id)
                .await
        {
            return resp;
        }
        if previous_response.as_deref() != Some("declined") {
            match insert_interpreter_booking_notifications(
                &mut tx,
                InterpreterBookingNotice::Unbooked,
                &[BookingNoticeTarget::new(apt_id, previous_interpreter_id)],
                auth.user_id,
            )
            .await
            {
                Ok(value) => notifications.extend(value),
                Err(e) => {
                    tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: notify unbooked interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
    }
    if let Some(target_interpreter_id) = body.interpreter_id {
        let newly_booked = previous_interpreter_id != Some(target_interpreter_id)
            || matches!(previous_response.as_deref(), None | Some("declined"));
        if newly_booked {
            match insert_interpreter_booking_notifications(
                &mut tx,
                InterpreterBookingNotice::Booked,
                &[BookingNoticeTarget::new(apt_id, target_interpreter_id)],
                auth.user_id,
            )
            .await
            {
                Ok(value) => notifications.extend(value),
                Err(e) => {
                    tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: notify booked interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        if let Err(e) = booking_links::grant_in_tx(
            &mut tx,
            &[(patient_id, target_interpreter_id)],
            auth.user_id,
            "assign_interpreter",
        )
        .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, interpreter_id = %target_interpreter_id, "assign interpreter: link interpreter to patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Some(previous_interpreter_id) = previous_interpreter_id
        && Some(previous_interpreter_id) != body.interpreter_id
        && let Err(e) = booking_links::end_unbooked_in_tx(
            &mut tx,
            &[(patient_id, previous_interpreter_id)],
            Some(auth.user_id),
            "assign_interpreter",
        )
        .await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: end previous interpreter patient link");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if body.interpreter_id.is_some()
        && let Err(e) = complete_interpreter_assignment_tasks_in_tx(&mut tx, &[apt_id]).await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: complete interpreter assignment tasks");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if body.interpreter_id.is_none() {
        sync_interpreter_assignment_task(
            &state,
            apt_id,
            patient_id,
            order_id,
            &title,
            date,
            interpreter_needed.unwrap_or(false),
            None,
            auth.user_id,
        )
        .await;
    }
    publish_appointment_notifications(&state, &notifications).await;
    gmed_server_core::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "assign_interpreter",
            "interpreter_id": body.interpreter_id,
            "previous_interpreter_id": previous_interpreter_id,
        }),
    )
    .await;

    state.audit_sender.try_send(audit::domain_event(
        "assign_interpreter",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "interpreter_id": body.interpreter_id,
            "previous_interpreter_id": previous_interpreter_id,
        }),
    ));
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn interpreter_response(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<InterpreterResponseReq>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_exact_role(&[Role::Interpreter, Role::TeamleadInterpreter, Role::Ceo])
    {
        return e;
    }
    if !matches!(
        body.response.as_str(),
        "accepted" | "declined" | "discussion_requested"
    ) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Use: accepted, declined, discussion_requested",
        );
    }
    let comment = if body.response == "accepted" {
        None
    } else {
        body.comment
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    if comment
        .as_deref()
        .is_some_and(|value| value.chars().count() > INTERPRETER_RESPONSE_COMMENT_MAX_CHARS)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The comment must not exceed 1000 characters",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let appointment = match sqlx::query(
        "SELECT patient_id, order_id, title, date, interpreter_id, interpreter_response, status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for interpreter response");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_interpreter: Option<Uuid> =
        appointment.try_get("interpreter_id").unwrap_or_default();
    let on_behalf = auth.role == Role::Ceo && assigned_interpreter != Some(auth.user_id);
    if on_behalf && body.response == "discussion_requested" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Use: accepted, declined, discussion_requested",
        );
    }
    let interpreter_id = match assigned_interpreter {
        Some(id) if on_behalf || id == auth.user_id => id,
        Some(_) => return err(StatusCode::FORBIDDEN, "Not assigned to you"),
        None if on_behalf => {
            return err(StatusCode::CONFLICT, "No interpreter is booked");
        }
        None => return err(StatusCode::FORBIDDEN, "Not assigned to you"),
    };
    let status: String = appointment.try_get("status").unwrap_or_default();
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Interpreter response cannot change after appointment completion or cancellation",
        );
    }
    if body.response == "declined" {
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1 FROM interpreter_reports
                   WHERE appointment_id = $1
                     AND interpreter_id = $2
                     AND approval_status IN ('pending', 'approved')
               )"#,
        )
        .bind(apt_id)
        .bind(interpreter_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return err(
                    StatusCode::CONFLICT,
                    "The booking cannot be declined after a report was submitted",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "check reports before declining a booking");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let result = sqlx::query(
        r#"UPDATE appointments
           SET interpreter_response = $2,
               interpreter_response_comment = CASE
                   WHEN $2 = 'accepted' THEN NULL
                   WHEN $5::boolean AND $4::text IS NULL THEN interpreter_response_comment
                   ELSE $4
               END,
               updated_at = now()
           WHERE id = $1
             AND interpreter_id = $3"#,
    )
    .bind(apt_id)
    .bind(&body.response)
    .bind(interpreter_id)
    .bind(comment.as_deref())
    .bind(on_behalf)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Not assigned to you"),
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let Ok(patient_id) = appointment.try_get::<Uuid, _>("patient_id") else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    };
    let pair = [(patient_id, interpreter_id)];
    let link_change = if body.response == "declined" {
        if let Err(resp) =
            close_unbooked_interpreter_reminders_in_tx(&mut tx, apt_id, interpreter_id).await
        {
            return resp;
        }
        booking_links::end_unbooked_in_tx(
            &mut tx,
            &pair,
            Some(auth.user_id),
            "interpreter_declined",
        )
        .await
        .map(|_| ())
    } else {
        booking_links::grant_in_tx(&mut tx, &pair, auth.user_id, "interpreter_response").await
    };
    if let Err(e) = link_change {
        tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: update patient link");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let previous_response: Option<String> = appointment
        .try_get("interpreter_response")
        .unwrap_or_default();
    let notice = match body.response.as_str() {
        "discussion_requested" => Some(InterpreterWorkNotice::ClarificationRequested),
        "declined" if previous_response.as_deref() != Some("declined") => {
            Some(InterpreterWorkNotice::BookingDeclined)
        }
        _ => None,
    };
    let notifications = if let Some(notice) = notice {
        match insert_interpreter_work_notifications(&mut tx, notice, apt_id, None, auth.user_id)
            .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "notify about interpreter response");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        Vec::new()
    };
    let interpreter_notifications = if on_behalf
        && previous_response.as_deref() != Some(body.response.as_str())
    {
        let notice = if body.response == "declined" {
            InterpreterBookingNotice::DeclinedByStaff
        } else {
            InterpreterBookingNotice::AcceptedByStaff
        };
        match insert_interpreter_booking_notifications(
            &mut tx,
            notice,
            &[BookingNoticeTarget::new(apt_id, interpreter_id)],
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "notify the interpreter about an answer given for them");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        Vec::new()
    };
    if body.response == "accepted"
        && let Err(e) = complete_interpreter_assignment_tasks_in_tx(&mut tx, &[apt_id]).await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: complete interpreter assignment tasks");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if body.response == "declined" {
        let order_id: Option<Uuid> = appointment.try_get("order_id").unwrap_or_default();
        let title: String = appointment.try_get("title").unwrap_or_default();
        if let Ok(date) = appointment.try_get::<chrono::NaiveDate, _>("date") {
            sync_interpreter_assignment_task(
                &state,
                apt_id,
                patient_id,
                order_id,
                &title,
                date,
                true,
                None,
                auth.user_id,
            )
            .await;
        }
    }
    state.audit_sender.try_send(audit::domain_event(
        "interpreter_response",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "from": previous_response,
            "to": body.response,
            "interpreter_id": interpreter_id,
            "answered_for_interpreter": on_behalf,
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    publish_appointment_notifications(&state, &interpreter_notifications).await;
    gmed_server_core::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "interpreter_response",
            "interpreter_id": interpreter_id,
            "interpreter_response": body.response,
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InterpreterWorkNotice {
    ReportSubmitted,
    ReportApproved,
    ReportRejected,
    ClarificationRequested,
    BookingDeclined,
}

impl InterpreterWorkNotice {
    pub(super) fn kind(self) -> &'static str {
        match self {
            InterpreterWorkNotice::ReportSubmitted => "interpreter_report_submitted",
            InterpreterWorkNotice::ReportApproved => "interpreter_report_approved",
            InterpreterWorkNotice::ReportRejected => "interpreter_report_rejected",
            InterpreterWorkNotice::ClarificationRequested => "interpreter_clarification_requested",
            InterpreterWorkNotice::BookingDeclined => "interpreter_booking_declined",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            InterpreterWorkNotice::ReportSubmitted => "Interpreter report submitted",
            InterpreterWorkNotice::ReportApproved => "Interpreter report approved",
            InterpreterWorkNotice::ReportRejected => "Interpreter report returned for revision",
            InterpreterWorkNotice::ClarificationRequested => "Interpreter needs clarification",
            InterpreterWorkNotice::BookingDeclined => "Interpreter declined the booking",
        }
    }
}

pub(super) async fn insert_interpreter_work_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    notice: InterpreterWorkNotice,
    appointment_id: Uuid,
    report_id: Option<Uuid>,
    actor_id: Uuid,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let body: serde_json::Value = sqlx::query_scalar(
        r#"SELECT jsonb_build_object(
                   'appointment_title', a.title,
                   'appointment_date', a.date,
                   'time_start', left(a.time_start::text, 5),
                   'interpreter_name', interpreter.name,
                   'hours', report.hours::text,
                   'reviewer_name', reviewer.name,
                   'notes', CASE WHEN report.approval_status = 'rejected' THEN report.notes END,
                   'comment', CASE WHEN $2::uuid IS NULL THEN a.interpreter_response_comment END,
                   'report_id', report.id
               )
           FROM appointments a
           LEFT JOIN interpreter_reports report ON report.id = $2
           LEFT JOIN users interpreter ON interpreter.id = COALESCE(report.interpreter_id, a.interpreter_id)
           LEFT JOIN users reviewer ON reviewer.id = report.approved_by
           WHERE a.id = $1"#,
    )
    .bind(appointment_id)
    .bind(report_id)
    .fetch_one(&mut **tx)
    .await?;
    let body = body.to_string();
    let rows = match notice {
        InterpreterWorkNotice::ReportSubmitted
        | InterpreterWorkNotice::ClarificationRequested
        | InterpreterWorkNotice::BookingDeclined => {
            let rows = sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   SELECT recipient.id, $2, $3, $4, 'appointment', a.id
                   FROM appointments a
                   JOIN users recipient
                     ON recipient.is_active
                    AND recipient.role IN ('patient_manager', 'teamlead_interpreter')
                    AND recipient.id <> $5
                    AND (
                        recipient.id = a.owner_user_id
                        OR EXISTS (
                            SELECT 1 FROM patient_assignments assignment
                            WHERE assignment.patient_id = a.patient_id
                              AND assignment.user_id = recipient.id
                              AND assignment.revoked_at IS NULL
                        )
                        -- A declined booking is the interpreter team lead's
                        -- work too: every team lead may book another
                        -- interpreter (owner decision 2026-11-10).
                        OR ($6::boolean AND recipient.role = 'teamlead_interpreter')
                    )
                   WHERE a.id = $1
                   RETURNING id, user_id"#,
            )
            .bind(appointment_id)
            .bind(notice.kind())
            .bind(notice.title())
            .bind(&body)
            .bind(actor_id)
            .bind(notice == InterpreterWorkNotice::BookingDeclined)
            .fetch_all(&mut **tx)
            .await?;
            if rows.is_empty() {
                sqlx::query(
                    r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                       SELECT recipient.id, $2, $3, $4, 'appointment', $1
                       FROM users recipient
                       WHERE recipient.is_active
                         AND recipient.role = 'ceo'
                         AND recipient.id <> $5
                       RETURNING id, user_id"#,
                )
                .bind(appointment_id)
                .bind(notice.kind())
                .bind(notice.title())
                .bind(&body)
                .bind(actor_id)
                .fetch_all(&mut **tx)
                .await?
            } else {
                rows
            }
        }
        InterpreterWorkNotice::ReportApproved | InterpreterWorkNotice::ReportRejected => {
            sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   SELECT interpreter.id, $2, $3, $4, 'appointment', $1
                   FROM interpreter_reports report
                   JOIN users interpreter ON interpreter.id = report.interpreter_id
                   WHERE report.id = $6
                     AND interpreter.is_active
                     AND interpreter.id <> $5
                   RETURNING id, user_id"#,
            )
            .bind(appointment_id)
            .bind(notice.kind())
            .bind(notice.title())
            .bind(&body)
            .bind(actor_id)
            .bind(report_id)
            .fetch_all(&mut **tx)
            .await?
        }
    };
    rows.iter()
        .map(|row| Ok((row.try_get("id")?, row.try_get("user_id")?)))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InterpreterBookingNotice {
    Booked,
    Unbooked,
    AppointmentCancelled,
    Rescheduled,
    ReportAutoRejected,
    AcceptedByStaff,
    DeclinedByStaff,
}

impl InterpreterBookingNotice {
    pub(super) fn kind(self) -> &'static str {
        match self {
            InterpreterBookingNotice::Booked => "interpreter_booking_assigned",
            InterpreterBookingNotice::Unbooked => "interpreter_booking_removed",
            InterpreterBookingNotice::AppointmentCancelled => "interpreter_appointment_cancelled",
            InterpreterBookingNotice::Rescheduled => "interpreter_appointment_rescheduled",
            InterpreterBookingNotice::ReportAutoRejected => "interpreter_report_auto_rejected",
            InterpreterBookingNotice::AcceptedByStaff => "interpreter_booking_accepted_by_staff",
            InterpreterBookingNotice::DeclinedByStaff => "interpreter_booking_declined_by_staff",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            InterpreterBookingNotice::Booked => "You were booked as interpreter",
            InterpreterBookingNotice::Unbooked => "Your interpreter booking was removed",
            InterpreterBookingNotice::AppointmentCancelled => "Booked appointment cancelled",
            InterpreterBookingNotice::Rescheduled => "Booked appointment rescheduled",
            InterpreterBookingNotice::ReportAutoRejected => {
                "Interpreter report rejected automatically"
            }
            InterpreterBookingNotice::AcceptedByStaff => "Your booking was accepted for you",
            InterpreterBookingNotice::DeclinedByStaff => "Your booking was declined for you",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct BookingNoticeTarget {
    pub(super) appointment_id: Uuid,
    pub(super) interpreter_id: Uuid,
    pub(super) extra: serde_json::Value,
}

impl BookingNoticeTarget {
    pub(super) fn new(appointment_id: Uuid, interpreter_id: Uuid) -> Self {
        Self {
            appointment_id,
            interpreter_id,
            extra: serde_json::json!({}),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PendingAppointmentNotification {
    pub(super) id: Uuid,
    pub(super) user_id: Uuid,
    pub(super) appointment_id: Option<Uuid>,
}

pub(super) async fn insert_interpreter_booking_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    notice: InterpreterBookingNotice,
    targets: &[BookingNoticeTarget],
    actor_id: Uuid,
) -> Result<Vec<PendingAppointmentNotification>, sqlx::Error> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let appointment_ids: Vec<Uuid> = targets.iter().map(|target| target.appointment_id).collect();
    let interpreter_ids: Vec<Uuid> = targets.iter().map(|target| target.interpreter_id).collect();
    let extras =
        serde_json::Value::Array(targets.iter().map(|target| target.extra.clone()).collect());
    let rows = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
           SELECT interpreter.id, $4, $5,
                  (jsonb_build_object(
                       'appointment_title', a.title,
                       'appointment_date', a.date,
                       'time_start', left(a.time_start::text, 5),
                       'time_end', left(a.time_end::text, 5),
                       'end_date', a.end_date,
                       'location', a.location
                   ) || facts.extra)::text,
                  CASE WHEN a.interpreter_id = interpreter.id AND NOT (facts.extra ? 'deleted')
                       THEN 'appointment' END,
                  CASE WHEN a.interpreter_id = interpreter.id AND NOT (facts.extra ? 'deleted')
                       THEN a.id END
           FROM unnest($1::uuid[], $2::uuid[]) WITH ORDINALITY
                AS target(appointment_id, interpreter_id, position)
           CROSS JOIN LATERAL (
               SELECT COALESCE($3::jsonb -> (target.position::int - 1), '{}'::jsonb) AS extra
           ) facts
           JOIN appointments a ON a.id = target.appointment_id
           JOIN users interpreter ON interpreter.id = target.interpreter_id
           WHERE interpreter.is_active
             AND interpreter.role IN ('interpreter', 'teamlead_interpreter', 'ceo')
             AND interpreter.id <> $6
           ORDER BY target.position
           RETURNING id, user_id, entity_id"#,
    )
    .bind(&appointment_ids)
    .bind(&interpreter_ids)
    .bind(extras)
    .bind(notice.kind())
    .bind(notice.title())
    .bind(actor_id)
    .fetch_all(&mut **tx)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(PendingAppointmentNotification {
                id: row.try_get("id")?,
                user_id: row.try_get("user_id")?,
                appointment_id: row.try_get("entity_id")?,
            })
        })
        .collect()
}

pub(super) async fn load_booked_interpreter_targets_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
) -> Result<Vec<BookingNoticeTarget>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Uuid, Uuid)>(
        r#"SELECT id, interpreter_id
           FROM appointments
           WHERE id = ANY($1)
             AND interpreter_id IS NOT NULL
             AND interpreter_response IS DISTINCT FROM 'declined'
           ORDER BY date, time_start NULLS FIRST, id"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(appointment_id, interpreter_id)| {
            BookingNoticeTarget::new(appointment_id, interpreter_id)
        })
        .collect())
}

pub(super) fn one_notice_per_interpreter(
    targets: Vec<BookingNoticeTarget>,
) -> Vec<BookingNoticeTarget> {
    let mut grouped: Vec<(BookingNoticeTarget, usize)> = Vec::new();
    for target in targets {
        match grouped
            .iter_mut()
            .find(|(existing, _)| existing.interpreter_id == target.interpreter_id)
        {
            Some((_, count)) => *count += 1,
            None => grouped.push((target, 1)),
        }
    }
    grouped
        .into_iter()
        .map(|(mut target, count)| {
            if count > 1
                && let Some(extra) = target.extra.as_object_mut()
            {
                extra.insert("occurrence_count".to_string(), serde_json::json!(count));
            }
            target
        })
        .collect()
}

pub(super) async fn publish_appointment_notifications(
    state: &AppState,
    notifications: &[PendingAppointmentNotification],
) {
    for notification in notifications {
        gmed_server_core::realtime::publish_notification_event(
            state,
            notification.user_id,
            "notification.created",
            Some(notification.id),
            match notification.appointment_id {
                Some(appointment_id) => serde_json::json!({
                    "entity_type": "appointment",
                    "entity_id": appointment_id,
                }),
                None => serde_json::json!({}),
            },
        )
        .await;
    }
}

pub(super) async fn publish_interpreter_work_notifications(
    state: &AppState,
    appointment_id: Uuid,
    notifications: &[(Uuid, Uuid)],
) {
    for (notification_id, user_id) in notifications {
        gmed_server_core::realtime::publish_notification_event(
            state,
            *user_id,
            "notification.created",
            Some(*notification_id),
            serde_json::json!({
                "entity_type": "appointment",
                "entity_id": appointment_id,
            }),
        )
        .await;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PatientAppointmentNotice {
    Added,
    Confirmed,
    Rescheduled,
    Cancelled,
}

impl PatientAppointmentNotice {
    pub(super) fn kind(self) -> &'static str {
        match self {
            PatientAppointmentNotice::Added => "patient_appointment_added",
            PatientAppointmentNotice::Confirmed => "patient_appointment_confirmed",
            PatientAppointmentNotice::Rescheduled => "patient_appointment_rescheduled",
            PatientAppointmentNotice::Cancelled => "patient_appointment_cancelled",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct PatientAppointmentChange {
    pub(super) appointment_id: Uuid,
    pub(super) previous: Option<(chrono::NaiveDate, Option<chrono::NaiveTime>)>,
}

impl PatientAppointmentChange {
    pub(super) fn new(appointment_id: Uuid) -> Self {
        Self {
            appointment_id,
            previous: None,
        }
    }
}

pub(super) fn patient_notice_slot(
    date: chrono::NaiveDate,
    time_start: Option<chrono::NaiveTime>,
) -> String {
    match time_start {
        Some(time) => format!("{} {}", date.format("%d.%m.%Y"), time.format("%H:%M")),
        None => date.format("%d.%m.%Y").to_string(),
    }
}

pub(super) fn patient_appointment_notice_texts(
    notice: PatientAppointmentNotice,
    title: &str,
    slot: &str,
    previous_slot: Option<&str>,
    occurrence_count: usize,
) -> (PatientNoticeTexts, PatientNoticeTexts) {
    let notice_title = match notice {
        PatientAppointmentNotice::Added => PatientNoticeTexts::new(
            "Neuer Termin in Ihrem Terminplan",
            "Новый приём в вашем расписании",
            "Новий візит у вашому розкладі",
            "New visit in your schedule",
        ),
        PatientAppointmentNotice::Confirmed => PatientNoticeTexts::new(
            "Termin bestätigt",
            "Приём подтверждён",
            "Візит підтверджено",
            "Visit confirmed",
        ),
        PatientAppointmentNotice::Rescheduled => PatientNoticeTexts::new(
            "Termin verschoben",
            "Приём перенесён",
            "Візит перенесено",
            "Visit rescheduled",
        ),
        PatientAppointmentNotice::Cancelled => PatientNoticeTexts::new(
            "Termin abgesagt",
            "Приём отменён",
            "Візит скасовано",
            "Visit cancelled",
        ),
    };
    let when = match previous_slot {
        Some(previous) if previous != slot => format!("{title}: {previous} → {slot}"),
        _ => format!("{title} · {slot}"),
    };
    let body = if occurrence_count > 1 {
        let more = occurrence_count - 1;
        PatientNoticeTexts::new(
            format!("{when} (und weitere Termine der Serie: {more})"),
            format!("{when} (и ещё приёмов серии: {more})"),
            format!("{when} (і ще візитів серії: {more})"),
            format!("{when} (and further visits of the series: {more})"),
        )
    } else {
        PatientNoticeTexts::new(when.clone(), when.clone(), when.clone(), when)
    };
    (notice_title, body)
}

pub(super) async fn insert_patient_appointment_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    notice: PatientAppointmentNotice,
    changes: &[PatientAppointmentChange],
    actor_id: Uuid,
    link_appointment: bool,
) -> Result<Vec<PendingAppointmentNotification>, sqlx::Error> {
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let appointment_ids: Vec<Uuid> = changes.iter().map(|change| change.appointment_id).collect();
    let visits = sqlx::query_as::<
        _,
        (
            Uuid,
            Uuid,
            String,
            chrono::NaiveDate,
            Option<chrono::NaiveTime>,
        ),
    >(
        r#"SELECT a.id, a.patient_id, a.title, a.date, a.time_start
           FROM appointments a
           WHERE a.id = ANY($1)
             AND a.appointment_type <> 'internal'
             AND a.portal_released_at IS NOT NULL
             AND ($2::date IS NULL OR COALESCE(a.end_date, a.date) >= $2::date)
           ORDER BY a.date, a.time_start NULLS FIRST, a.id"#,
    )
    .bind(&appointment_ids)
    .bind((notice == PatientAppointmentNotice::Added).then(gmed_doc_engine::app_time::today))
    .fetch_all(&mut **tx)
    .await?;

    let mut notifications = Vec::new();
    let mut notified_patients: Vec<Uuid> = Vec::new();
    for (appointment_id, patient_id, title, date, time_start) in &visits {
        if notified_patients.contains(patient_id) {
            continue;
        }
        notified_patients.push(*patient_id);
        let occurrence_count = visits
            .iter()
            .filter(|(_, other_patient_id, _, _, _)| other_patient_id == patient_id)
            .count();
        let previous = changes
            .iter()
            .find(|change| change.appointment_id == *appointment_id)
            .and_then(|change| change.previous);
        let slot = patient_notice_slot(*date, *time_start);
        let previous_slot = previous.map(|(date, time)| patient_notice_slot(date, time));
        let (notice_title, notice_body) = patient_appointment_notice_texts(
            notice,
            title,
            &slot,
            previous_slot.as_deref(),
            occurrence_count,
        );
        let params = serde_json::json!({
            "appointment_title": title,
            "appointment_date": date,
            "time_start": time_start.map(|value| value.format("%H:%M").to_string()),
            "previous_date": previous.map(|(date, _)| date),
            "previous_time_start": previous
                .and_then(|(_, time)| time)
                .map(|value| value.format("%H:%M").to_string()),
            "occurrence_count": occurrence_count,
            "deleted": !link_appointment,
        });
        let linked_appointment_id = link_appointment.then_some(*appointment_id);
        let insert_sql = format!(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
               SELECT DISTINCT u.id, $2::text,
                      {title_sql},
                      {body_sql},
                      CASE WHEN $5::uuid IS NOT NULL THEN 'appointment' END,
                      $5::uuid, $1::uuid, $6::jsonb
               FROM users u
               JOIN patient_assignments pa ON pa.user_id = u.id
               WHERE pa.patient_id = $1
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role = 'patient'
                 AND u.id <> $7
               RETURNING id, user_id"#,
            title_sql = gmed_doc_engine::patient_notice_language::text_sql("$3", "u", "$1::uuid"),
            body_sql = gmed_doc_engine::patient_notice_language::text_sql("$4", "u", "$1::uuid"),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
            .bind(patient_id)
            .bind(notice.kind())
            .bind(notice_title.to_json())
            .bind(notice_body.to_json())
            .bind(linked_appointment_id)
            .bind(params)
            .bind(actor_id)
            .fetch_all(&mut **tx)
            .await?;
        for row in &rows {
            notifications.push(PendingAppointmentNotification {
                id: row.try_get("id")?,
                user_id: row.try_get("user_id")?,
                appointment_id: linked_appointment_id,
            });
        }
    }
    Ok(notifications)
}
