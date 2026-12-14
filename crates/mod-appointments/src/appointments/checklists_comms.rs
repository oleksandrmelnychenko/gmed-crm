use super::*;

pub(super) fn is_valid_communication_target(value: &str) -> bool {
    matches!(value, "clinic" | "doctor" | "service_provider")
}

pub(super) fn is_valid_communication_direction(value: &str) -> bool {
    matches!(value, "outbound" | "inbound")
}

pub(super) fn is_valid_communication_channel(value: &str) -> bool {
    matches!(
        value,
        "phone" | "email" | "portal" | "fax" | "whatsapp" | "other"
    )
}

pub(super) fn is_valid_communication_status(value: &str) -> bool {
    matches!(
        value,
        "planned" | "sent" | "answered" | "closed" | "cancelled"
    )
}

pub(super) async fn list_checklist(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Concierge,
    ]) {
        return e;
    }
    if let Err(resp) = ensure_checklist_access(&state, &auth, apt_id).await {
        return resp;
    }
    match can_access_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    match sqlx::query(
        r#"SELECT id, phase, item_text, is_completed, completed_at, closed_reason
           FROM appointment_checklists
           WHERE appointment_id = $1
           ORDER BY phase, sort_order"#,
    )
    .bind(apt_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let items: Vec<serde_json::Value> = rows
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "phase": row.try_get::<String, _>("phase").unwrap_or_default(),
                        "item_text": row.try_get::<String, _>("item_text").unwrap_or_default(),
                        "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or(false),
                        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default(),
                        "closed_reason": row.try_get::<Option<String>, _>("closed_reason").unwrap_or_default(),
                    })
                })
                .collect();
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list checklist");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn add_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<ChecklistItem>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
        return e;
    }
    if let Err(resp) = ensure_checklist_access(&state, &auth, apt_id).await {
        return resp;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    match body.phase.as_str() {
        "preparation" => {}
        "execution" => {}
        "followup" => {}
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid phase"),
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "add checklist: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let status = match sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for checklist write");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Checklist items cannot be added to completed or cancelled appointments",
        );
    }
    let order = match sqlx::query_scalar::<_, i32>(
        r#"SELECT COALESCE(MAX(sort_order), 0) + 1
           FROM appointment_checklists
           WHERE appointment_id = $1
             AND phase = $2"#,
    )
    .bind(apt_id)
    .bind(&body.phase)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load checklist sort order");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let item_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO appointment_checklists (
                appointment_id, phase, item_text, sort_order
           ) VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(apt_id)
    .bind(&body.phase)
    .bind(&body.item_text)
    .bind(order)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "add checklist");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, item_id = %item_id, "add checklist: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    gmed_server_core::realtime::publish_appointment_checklist_event(
        &state,
        Some(auth.user_id),
        "appointment_checklist.created",
        item_id,
        serde_json::json!({
            "appointment_id": apt_id,
            "phase": body.phase,
        }),
    )
    .await;
    (
        StatusCode::CREATED,
        Json(serde_json::json!({"id": item_id})),
    )
        .into_response()
}

pub(super) async fn complete_checklist(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((apt_id, item_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
        return e;
    }
    if let Err(resp) = ensure_checklist_access(&state, &auth, apt_id).await {
        return resp;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "complete checklist: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let status = match sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for checklist completion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Checklist cannot be changed after appointment completion or cancellation",
        );
    }
    let result = sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               completed_by = $3,
               completed_at = now()
           WHERE id = $2
             AND appointment_id = $1
             AND NOT is_completed"#,
    )
    .bind(apt_id)
    .bind(item_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, item_id = %item_id, "complete checklist");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, item_id = %item_id, "complete checklist: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "complete_appointment_checklist_item",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({ "checklist_item_id": item_id }),
    ));

    gmed_server_core::realtime::publish_appointment_checklist_event(
        &state,
        Some(auth.user_id),
        "appointment_checklist.completed",
        item_id,
        serde_json::json!({
            "appointment_id": apt_id,
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn list_reminders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }
    match can_access_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let only_own_reminders = if auth.role == Role::Concierge {
        match sqlx::query_scalar::<_, String>(
            "SELECT appointment_type FROM appointments WHERE id = $1",
        )
        .bind(apt_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(appointment_type)) => is_blocked_slot(&auth, &appointment_type),
            Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "load appointment type for reminders");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        false
    };

    match sqlx::query(
        r#"SELECT r.id, r.user_id, r.remind_at, r.title, r.description, r.is_completed,
                  r.completed_at, r.closed_reason, r.sent_at, u.name AS user_name
           FROM reminders r
           JOIN users u ON u.id = r.user_id
           WHERE r.appointment_id = $1
             AND ($2::bool = false OR r.user_id = $3)
           ORDER BY r.is_completed, r.remind_at, r.created_at"#,
    )
    .bind(apt_id)
    .bind(only_own_reminders)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "user_id": row.try_get::<Uuid, _>("user_id").unwrap_or_else(|_| Uuid::nil()),
                    "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
                    "remind_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("remind_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "title": row.try_get::<String, _>("title").unwrap_or_default(),
                    "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                    "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or(false),
                    "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "closed_reason": row.try_get::<Option<String>, _>("closed_reason").unwrap_or_default(),
                    "sent_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("sent_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                }));
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "list reminders");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn add_reminder(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<CreateReminder>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsStatus) {
        return e;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    if body.title.trim().is_empty() || body.title.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reminder title is required (max 255)",
        );
    }

    let remind_at = match chrono::DateTime::parse_from_rfc3339(&body.remind_at) {
        Ok(value) => value.with_timezone(&chrono::Utc),
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid remind_at (RFC3339)",
            );
        }
    };

    let target_role = match load_active_user_role(&state, body.user_id).await {
        Ok(Some(role)) => role,
        Ok(None) => {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "reminder_target_inactive",
                "Reminder target must be an active staff member",
            );
        }
        Err(resp) => return resp,
    };
    let row = match sqlx::query(
        r#"SELECT patient_id, status, interpreter_id, interpreter_response, owner_user_id
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(apt_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load appointment for reminder");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let Ok(patient_id) = row.try_get::<Uuid, _>("patient_id") else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    };
    let appointment = ReminderAppointment {
        status: row.try_get("status").unwrap_or_default(),
        interpreter_id: row.try_get("interpreter_id").unwrap_or_default(),
        interpreter_response: row.try_get("interpreter_response").unwrap_or_default(),
        owner_user_id: row.try_get("owner_user_id").unwrap_or_default(),
    };
    if appointment.status == "cancelled" {
        return err(
            StatusCode::CONFLICT,
            "Reminders cannot be added to a cancelled appointment",
        );
    }
    let assigned_to_patient = match access::has_active_patient_assignment(
        &state.db,
        patient_id,
        body.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load reminder recipient patient assignment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(message) = reminder_recipient_refusal(
        &target_role,
        body.user_id,
        &appointment,
        assigned_to_patient,
    ) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            reminder_refusal_code(message),
            message,
        );
    }

    match create_reminder_record(
        &state,
        apt_id,
        body.user_id,
        remind_at,
        body.title,
        body.description,
    )
    .await
    {
        Ok(reminder_id) => (
            {
                gmed_server_core::realtime::publish_reminder_event(
                    &state,
                    Some(auth.user_id),
                    "reminder.created",
                    reminder_id,
                    serde_json::json!({
                        "appointment_id": apt_id,
                        "user_id": body.user_id,
                    }),
                )
                .await;
                StatusCode::CREATED
            },
            Json(serde_json::json!({ "id": reminder_id })),
        )
            .into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn complete_reminder(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((apt_id, reminder_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return e;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let result = sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true, completed_at = now()
           WHERE id = $1
             AND appointment_id = $2
             AND is_completed = false
             AND ($3::bool = true OR user_id = $4)"#,
    )
    .bind(reminder_id)
    .bind(apt_id)
    .bind(auth.role.has_full_access() || auth.role == Role::PatientManager)
    .bind(auth.user_id)
    .execute(&state.db)
    .await;

    match result {
        Ok(r) if r.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "complete_reminder",
                Some(auth.user_id),
                "appointment",
                Some(apt_id),
                serde_json::json!({ "reminder_id": reminder_id }),
            ));
            gmed_server_core::realtime::publish_reminder_event(
                &state,
                Some(auth.user_id),
                "reminder.completed",
                reminder_id,
                serde_json::json!({
                    "appointment_id": apt_id,
                }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Reminder not found"),
        Err(e) => {
            tracing::error!(error = %e, reminder_id = %reminder_id, appointment_id = %apt_id, "complete reminder");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn list_communications(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    let context = match ensure_appointment_communication_access(&state, &auth, apt_id, false).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT ac.id, ac.target_type, ac.direction, ac.channel, ac.status, ac.subject,
                  ac.message, ac.contact_name, ac.due_at, ac.responded_at, ac.closed_at,
                  ac.created_at, ac.updated_at, ac.provider_id, ac.doctor_id,
                  p.name AS provider_name, d.name AS doctor_name,
                  u.name AS created_by_name, u.role AS created_by_role
           FROM appointment_communications ac
           LEFT JOIN providers p ON p.id = ac.provider_id
           LEFT JOIN provider_doctors d ON d.id = ac.doctor_id
           JOIN users u ON u.id = ac.created_by
           WHERE ac.appointment_id = $1
           ORDER BY ac.updated_at DESC, ac.created_at DESC"#,
    )
    .bind(apt_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "appointment_id": context.appointment_id,
                        "patient_id": context.patient_id,
                        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                        "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
                        "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
                        "target_type": row.try_get::<String, _>("target_type").unwrap_or_default(),
                        "direction": row.try_get::<String, _>("direction").unwrap_or_default(),
                        "channel": row.try_get::<String, _>("channel").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "subject": row.try_get::<String, _>("subject").unwrap_or_default(),
                        "message": row.try_get::<Option<String>, _>("message").unwrap_or_default(),
                        "contact_name": row.try_get::<Option<String>, _>("contact_name").unwrap_or_default(),
                        "due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "responded_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("responded_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "closed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("closed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
                        "created_by_role": row.try_get::<String, _>("created_by_role").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "list communications");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list appointment communications",
            )
        }
    }
}

pub(super) async fn create_communication(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<CreateCommunication>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsEdit) {
        return e;
    }

    let context = match ensure_appointment_communication_access(&state, &auth, apt_id, true).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if !is_valid_communication_target(&body.target_type) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication target",
        );
    }
    if !is_valid_communication_direction(&body.direction) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication direction",
        );
    }
    if !is_valid_communication_channel(&body.channel) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication channel",
        );
    }
    if !is_valid_communication_status(&body.status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication status",
        );
    }

    let subject = body.subject.trim();
    if subject.is_empty() || subject.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Communication subject is required (max 255)",
        );
    }

    let due_at = match parse_optional_rfc3339(body.due_at.as_deref(), "due_at") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let (provider_id, doctor_id) = match body.target_type.as_str() {
        "doctor" => match context.doctor_id {
            Some(doctor_id) => (context.provider_id, Some(doctor_id)),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor communication requires an appointment doctor",
                );
            }
        },
        "clinic" | "service_provider" => match context.provider_id {
            Some(provider_id) => (Some(provider_id), None),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Provider communication requires an appointment provider",
                );
            }
        },
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid communication target",
            );
        }
    };

    let responded_at = if body.status == "answered" {
        Some(chrono::Utc::now())
    } else {
        None
    };
    let closed_at = if matches!(body.status.as_str(), "closed" | "cancelled") {
        Some(chrono::Utc::now())
    } else {
        None
    };

    match sqlx::query(
        r#"INSERT INTO appointment_communications (
                appointment_id, patient_id, provider_id, doctor_id, target_type, direction,
                channel, status, subject, message, contact_name, due_at, responded_at, closed_at,
                created_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $12, $13, $14,
                $15
           ) RETURNING id"#,
    )
    .bind(apt_id)
    .bind(context.patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(body.target_type.clone())
    .bind(body.direction.clone())
    .bind(body.channel.clone())
    .bind(body.status.clone())
    .bind(subject)
    .bind(normalize_optional_text(body.message))
    .bind(normalize_optional_text(body.contact_name))
    .bind(due_at)
    .bind(responded_at)
    .bind(closed_at)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let communication_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "create_appointment_communication",
                Some(auth.user_id),
                "appointment",
                Some(apt_id),
                serde_json::json!({
                    "communication_id": communication_id,
                    "target_type": body.target_type,
                    "direction": body.direction,
                    "channel": body.channel,
                    "status": body.status,
                    "provider_id": provider_id,
                    "doctor_id": doctor_id,
                }),
            ));

            (
                StatusCode::CREATED,
                Json(serde_json::json!({ "id": communication_id })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "create communication");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment communication",
            )
        }
    }
}

pub(super) async fn update_communication_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((apt_id, communication_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateCommunicationStatus>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsEdit) {
        return e;
    }

    let _context = match ensure_appointment_communication_access(&state, &auth, apt_id, true).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if !is_valid_communication_status(&body.status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication status",
        );
    }

    let responded_at = if body.status == "answered" {
        Some(chrono::Utc::now())
    } else {
        None
    };
    let closed_at = if matches!(body.status.as_str(), "closed" | "cancelled") {
        Some(chrono::Utc::now())
    } else {
        None
    };

    match sqlx::query(
        r#"UPDATE appointment_communications
           SET status = $3,
               responded_at = CASE
                   WHEN $4::timestamptz IS NULL THEN responded_at
                   ELSE COALESCE(responded_at, $4)
               END,
               closed_at = CASE
                   WHEN $5::timestamptz IS NULL THEN NULL
                   ELSE COALESCE(closed_at, $5)
               END,
               updated_at = now()
           WHERE id = $1
             AND appointment_id = $2"#,
    )
    .bind(communication_id)
    .bind(apt_id)
    .bind(body.status.clone())
    .bind(responded_at)
    .bind(closed_at)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "update_appointment_communication_status",
                Some(auth.user_id),
                "appointment",
                Some(apt_id),
                serde_json::json!({
                    "communication_id": communication_id,
                    "status": body.status,
                }),
            ));

            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Communication not found"),
        Err(e) => {
            tracing::error!(
                error = %e,
                appointment_id = %apt_id,
                communication_id = %communication_id,
                "update communication status"
            );
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update appointment communication",
            )
        }
    }
}

pub(super) const APPOINTMENT_REMINDER_DELIVERY_INTERVAL_SECS: u64 = 60;

pub async fn run_appointment_reminder_delivery_once(state: &AppState) -> i64 {
    let candidates = match sqlx::query(
        r#"SELECT r.id, r.appointment_id, r.user_id, recipient.role AS recipient_role,
                  a.patient_id,
                  a.status, a.interpreter_id, a.interpreter_response, a.owner_user_id,
                  EXISTS (
                      SELECT 1 FROM patient_assignments assignment
                      WHERE assignment.patient_id = a.patient_id
                        AND assignment.user_id = r.user_id
                        AND assignment.revoked_at IS NULL
                  ) AS assigned_to_patient
           FROM reminders r
           JOIN appointments a ON a.id = r.appointment_id
           JOIN users recipient ON recipient.id = r.user_id
           WHERE NOT r.is_completed
             AND r.sent_at IS NULL
             AND r.remind_at <= now()
             AND a.status <> 'cancelled'
             AND recipient.is_active
             AND recipient.role NOT IN ('billing', 'it_admin', 'ceo_assistant', 'patient', 'sales')
           ORDER BY r.remind_at, r.id
           LIMIT 200"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "scan due appointment reminders");
            return 0;
        }
    };

    let mut delivered = 0_i64;
    for row in candidates {
        let reminder_id: Uuid = row.try_get("id").unwrap_or_default();
        let appointment_id: Uuid = row.try_get("appointment_id").unwrap_or_default();
        let user_id: Uuid = row.try_get("user_id").unwrap_or_default();
        let role: String = row.try_get("recipient_role").unwrap_or_default();
        let appointment = ReminderAppointment {
            status: row.try_get("status").unwrap_or_default(),
            interpreter_id: row.try_get("interpreter_id").unwrap_or_default(),
            interpreter_response: row.try_get("interpreter_response").unwrap_or_default(),
            owner_user_id: row.try_get("owner_user_id").unwrap_or_default(),
        };
        let assigned_to_patient: bool = row.try_get("assigned_to_patient").unwrap_or(false);
        if reminder_recipient_refusal(&role, user_id, &appointment, assigned_to_patient).is_some() {
            continue;
        }
        let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
        if let Some(patient_id) = patient_id {
            match gmed_ops_core::access::retain_notification_recipients(
                &state.db,
                &[user_id],
                patient_id,
                None,
            )
            .await
            {
                Ok(allowed) if !allowed.is_empty() => {}
                Ok(_) => continue,
                Err(error) => {
                    tracing::error!(error = %error, %reminder_id, "check reminder recipient access");
                    continue;
                }
            }
        }
        match deliver_appointment_reminder(state, reminder_id).await {
            Ok(Some(notification)) => {
                delivered += 1;
                publish_appointment_notifications(state, &[notification]).await;
                gmed_server_core::realtime::publish_reminder_event(
                    state,
                    None,
                    "reminder.sent",
                    reminder_id,
                    serde_json::json!({
                        "reminder_id": reminder_id,
                        "appointment_id": appointment_id,
                    }),
                )
                .await;
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, %reminder_id, "deliver appointment reminder");
            }
        }
    }
    delivered
}

pub(super) async fn deliver_appointment_reminder(
    state: &AppState,
    reminder_id: Uuid,
) -> Result<Option<PendingAppointmentNotification>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let claimed = sqlx::query(
        r#"UPDATE reminders r
           SET sent_at = now()
           FROM appointments a, users recipient
           WHERE r.id = $1
             AND a.id = r.appointment_id
             AND recipient.id = r.user_id
             AND NOT r.is_completed
             AND r.sent_at IS NULL
             AND r.remind_at <= now()
             AND a.status <> 'cancelled'
           RETURNING r.user_id, r.appointment_id, a.patient_id, r.remind_at,
                     jsonb_build_object(
                         'reminder_id', r.id,
                         'reminder_title', r.title,
                         'description', r.description,
                         'remind_at', r.remind_at,
                         'appointment_title',
                             CASE
                                 WHEN recipient.role = 'concierge' AND a.appointment_type = 'medical'
                                 THEN 'Blocked medical slot'
                                 ELSE a.title
                             END,
                         'appointment_date', a.date,
                         'time_start', left(a.time_start::text, 5),
                         'time_end', left(a.time_end::text, 5),
                         'end_date', a.end_date,
                         'location',
                             CASE
                                 WHEN recipient.role = 'concierge' AND a.appointment_type = 'medical'
                                 THEN NULL
                                 ELSE a.location
                             END
                     )::text AS body"#,
    )
    .bind(reminder_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(claimed) = claimed else {
        return Ok(None);
    };
    let user_id: Uuid = claimed.try_get("user_id")?;
    let appointment_id: Uuid = claimed.try_get("appointment_id")?;
    let patient_id: Option<Uuid> = claimed.try_get("patient_id").unwrap_or_default();
    let remind_at: chrono::DateTime<chrono::Utc> = claimed.try_get("remind_at")?;
    let body: String = claimed.try_get("body")?;
    let notification_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id)
           VALUES ($1, 'appointment_reminder', 'Appointment reminder', $2, 'appointment', $3, $4)
           RETURNING id"#,
    )
    .bind(user_id)
    .bind(body)
    .bind(appointment_id)
    .bind(patient_id)
    .fetch_one(&mut *tx)
    .await?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "deliver_appointment_reminder",
            None,
            "appointment",
            Some(appointment_id),
            serde_json::json!({
                "reminder_id": reminder_id,
                "recipient_id": user_id,
                "remind_at": remind_at,
                "notification_id": notification_id,
            }),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(PendingAppointmentNotification {
        id: notification_id,
        user_id,
        appointment_id: Some(appointment_id),
    }))
}

pub fn spawn_appointment_reminder_delivery_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            APPOINTMENT_REMINDER_DELIVERY_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let delivered = run_appointment_reminder_delivery_once(&state).await;
            if delivered > 0 {
                tracing::info!(delivered, "Appointment reminders delivered");
            }
        }
    });
}

pub(super) async fn ensure_checklist_access(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
) -> Result<(), axum::response::Response> {
    if auth.role.has_full_access() || matches!(auth.role, Role::PatientManager | Role::CeoAssistant)
    {
        return Ok(());
    }

    if auth.role != Role::Concierge {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let row = sqlx::query("SELECT appointment_type FROM appointments WHERE id = $1")
        .bind(appointment_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to validate checklist access");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate checklist access",
            )
        })?;

    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Appointment not found"));
    };

    let appointment_type: String = row.try_get("appointment_type").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate checklist access",
        )
    })?;

    if appointment_type == "non_medical" {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "Checklist is only available for non-medical concierge appointments",
        ))
    }
}

pub(super) async fn load_appointment_communication_context(
    state: &AppState,
    appointment_id: Uuid,
) -> Result<Option<AppointmentCommunicationContext>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT id, patient_id, provider_id, doctor_id, appointment_type, interpreter_id,
                  owner_user_id
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load appointment communication context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment communication access",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(AppointmentCommunicationContext {
        appointment_id: row.try_get::<Uuid, _>("id").unwrap_or(appointment_id),
        patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        provider_id: row
            .try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default(),
        doctor_id: row
            .try_get::<Option<Uuid>, _>("doctor_id")
            .unwrap_or_default(),
        appointment_type: row
            .try_get::<String, _>("appointment_type")
            .unwrap_or_default(),
        interpreter_id: row
            .try_get::<Option<Uuid>, _>("interpreter_id")
            .unwrap_or_default(),
        owner_user_id: row
            .try_get::<Option<Uuid>, _>("owner_user_id")
            .unwrap_or_default(),
    }))
}

pub(super) async fn ensure_appointment_communication_access(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    manage: bool,
) -> Result<AppointmentCommunicationContext, axum::response::Response> {
    let Some(context) = load_appointment_communication_context(state, appointment_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Appointment not found"));
    };

    match appointment_in_scope(
        state,
        auth,
        appointment_id,
        Some(context.patient_id),
        context.interpreter_id,
        context.owner_user_id,
        if manage {
            access::AppointmentAccess::Change
        } else {
            access::AppointmentAccess::Read
        },
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => return Err(resp),
    }

    if is_blocked_slot(auth, &context.appointment_type) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Blocked medical slots do not expose communication details",
        ));
    }

    if manage
        && !matches!(
            auth.role,
            Role::Ceo | Role::PatientManager | Role::TeamleadInterpreter | Role::Concierge
        )
    {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    Ok(context)
}

pub(super) async fn load_active_patient_role_users(
    state: &AppState,
    patient_id: Uuid,
    role: &str,
) -> Result<Vec<Uuid>, axum::response::Response> {
    sqlx::query(
        r#"SELECT u.id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = $2
           ORDER BY u.name"#,
    )
    .bind(patient_id)
    .bind(role)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
            .collect::<Vec<_>>()
    })
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, role = role, "Failed to load patient role users");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient role users",
        )
    })
}
