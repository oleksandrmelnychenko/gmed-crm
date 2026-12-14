use super::*;

pub(super) async fn insert_checklist_item(
    state: &AppState,
    appointment_id: Uuid,
    phase: &str,
    item_text: &str,
    sort_order: i32,
) -> Result<(), axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap checklist: begin tx");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })?;
    let status = sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "lock appointment for checklist bootstrap");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })?;
    let Some(status) = status else {
        return Ok(());
    };
    if matches!(status.as_str(), "completed" | "cancelled") {
        return Ok(());
    }

    let existing = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM appointment_checklists
           WHERE appointment_id = $1
             AND phase = $2
             AND item_text = $3
             AND NOT is_completed
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(phase)
    .bind(item_text)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, phase = phase, "check existing appointment checklist item");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })?;
    if existing.is_none() {
        sqlx::query(
            r#"INSERT INTO appointment_checklists (
                    appointment_id, phase, item_text, sort_order
               ) VALUES ($1, $2, $3, $4)"#,
        )
        .bind(appointment_id)
        .bind(phase)
        .bind(item_text)
        .bind(sort_order)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, phase = phase, "create appointment checklist item");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment checklist item",
            )
        })?;
    }
    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap checklist: commit");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_task_record(
    state: &AppState,
    title: &str,
    description: Option<String>,
    assigned_to: Uuid,
    assigned_by: Uuid,
    patient_id: Uuid,
    appointment_id: Uuid,
    due_date: Option<chrono::DateTime<chrono::Utc>>,
    priority: &str,
    allow_terminal_appointment: bool,
) -> Result<(), axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap task: begin tx");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })?;
    let status = sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "lock appointment for task bootstrap");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })?;
    let Some(status) = status else {
        return Ok(());
    };
    if !allow_terminal_appointment && matches!(status.as_str(), "completed" | "cancelled") {
        return Ok(());
    }

    let updated = sqlx::query(
        r#"UPDATE tasks
           SET description = $4,
               due_date = $5,
               priority = $6,
               assigned_by = $7,
               order_id = COALESCE(
                   order_id,
                   (SELECT appointment.order_id FROM appointments appointment WHERE appointment.id = $1)
               ),
               updated_at = now()
           WHERE appointment_id = $1
             AND assigned_to = $2
             AND title = $3
             AND status NOT IN ('completed', 'cancelled')"#,
    )
    .bind(appointment_id)
    .bind(assigned_to)
    .bind(title)
    .bind(&description)
    .bind(due_date)
    .bind(priority)
    .bind(assigned_by)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, assigned_to = %assigned_to, "reuse appointment task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })?;
    if updated.rows_affected() == 0 {
        sqlx::query(
            r#"INSERT INTO tasks (
                    title, description, assigned_to, assigned_by, patient_id, appointment_id,
                    order_id, due_date, priority
               ) VALUES (
                    $1, $2, $3, $4, $5, $6,
                    (SELECT appointment.order_id FROM appointments appointment WHERE appointment.id = $6),
                    $7, $8
               )"#,
        )
        .bind(title)
        .bind(description)
        .bind(assigned_to)
        .bind(assigned_by)
        .bind(patient_id)
        .bind(appointment_id)
        .bind(due_date)
        .bind(priority)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, assigned_to = %assigned_to, "create appointment task");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
        })?;
    }
    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap task: commit");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })
}

pub(super) const INTERPRETER_ASSIGNMENT_TASK_PREFIX: &str = "Подобрать переводчика:";

#[allow(clippy::too_many_arguments)]
pub async fn sync_interpreter_assignment_task(
    state: &AppState,
    appointment_id: Uuid,
    patient_id: Uuid,
    order_id: Option<Uuid>,
    title: &str,
    date: chrono::NaiveDate,
    interpreter_needed: bool,
    interpreter_id: Option<Uuid>,
    actor_id: Uuid,
) {
    let appointment_is_terminal = if interpreter_needed && interpreter_id.is_none() {
        sqlx::query_scalar::<_, String>("SELECT status FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .is_some_and(|status| matches!(status.as_str(), "completed" | "cancelled"))
    } else {
        false
    };
    if !interpreter_needed || interpreter_id.is_some() || appointment_is_terminal {
        let target_status = if interpreter_id.is_some() {
            "completed"
        } else {
            "cancelled"
        };
        let _ = sqlx::query(
            r#"UPDATE tasks
               SET status = $2,
                   completed_at = CASE WHEN $2 = 'completed' THEN COALESCE(completed_at, now()) ELSE completed_at END,
                   updated_at = now()
               WHERE appointment_id = $1
                 AND title LIKE $3
                 AND status NOT IN ('completed', 'cancelled')
                 AND deleted_at IS NULL"#,
        )
        .bind(appointment_id)
        .bind(target_status)
        .bind(format!("{INTERPRETER_ASSIGNMENT_TASK_PREFIX}%"))
        .execute(&state.db)
        .await;
        return;
    }

    let assignee_id: Uuid = sqlx::query_scalar(
        r#"SELECT teamlead.id
           FROM users teamlead
           WHERE teamlead.role = 'teamlead_interpreter'
             AND teamlead.is_active = true
           ORDER BY EXISTS (
                        SELECT 1
                        FROM patient_assignments assignment
                        WHERE assignment.patient_id = $1
                          AND assignment.user_id = teamlead.id
                          AND assignment.revoked_at IS NULL
                    ) DESC,
                    teamlead.id = $2 DESC,
                    teamlead.created_at ASC,
                    teamlead.id ASC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .bind(actor_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .unwrap_or(actor_id);

    let trimmed = title.trim();
    let task_title = format!(
        "{INTERPRETER_ASSIGNMENT_TASK_PREFIX} {} ({})",
        if trimmed.is_empty() {
            "Визит"
        } else {
            trimmed
        },
        date.format("%d.%m.%Y")
    );
    let due_date =
        gmed_doc_engine::app_time::from_local(date.and_hms_opt(9, 0, 0).unwrap_or_default());

    let updated = sqlx::query(
        r#"UPDATE tasks
           SET title = $2,
               due_date = $3,
               order_id = COALESCE(order_id, $4, (SELECT order_id FROM appointments WHERE id = $1)),
               updated_at = now()
           WHERE appointment_id = $1
             AND title LIKE $5
             AND status NOT IN ('completed', 'cancelled')
             AND deleted_at IS NULL"#,
    )
    .bind(appointment_id)
    .bind(&task_title)
    .bind(due_date)
    .bind(order_id)
    .bind(format!("{INTERPRETER_ASSIGNMENT_TASK_PREFIX}%"))
    .execute(&state.db)
    .await;

    if matches!(updated, Ok(res) if res.rows_affected() > 0) {
        return;
    }

    let inserted_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO tasks (
               title, assigned_to, assigned_by, patient_id, appointment_id, order_id,
               due_date, priority, task_scope, task_kind, task_audience
           ) VALUES (
               $1, $2, $3, $4, $5,
               COALESCE($6, (SELECT order_id FROM appointments WHERE id = $5)),
               $7, 'high', 'general', 'task', 'internal'
           )
           RETURNING id"#,
    )
    .bind(&task_title)
    .bind(assignee_id)
    .bind(actor_id)
    .bind(patient_id)
    .bind(appointment_id)
    .bind(order_id)
    .bind(due_date)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    if let Some(task_id) = inserted_id {
        gmed_server_core::realtime::publish_concierge_operational_task_event(
            state,
            Some(actor_id),
            "concierge_operational_item.created",
            task_id,
            assignee_id,
            serde_json::json!({
                "assigned_to": assignee_id,
                "patient_id": patient_id,
                "order_id": order_id,
                "appointment_id": appointment_id,
            }),
        )
        .await;
        if assignee_id != actor_id
            && let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, 'operational_task_assigned', 'New task', $2, 'concierge_task', $3)
                   RETURNING id"#,
            )
            .bind(assignee_id)
            .bind(&task_title)
            .bind(task_id)
            .fetch_one(&state.db)
            .await
        {
            gmed_server_core::realtime::publish_notification_event(
                state,
                assignee_id,
                "notification.created",
                Some(notification_id),
                serde_json::json!({
                    "entity_type": "concierge_task",
                    "entity_id": task_id,
                }),
            )
            .await;
        }
    }
}

pub async fn complete_interpreter_assignment_tasks_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    if appointment_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        r#"UPDATE tasks
           SET status = 'completed',
               completed_at = COALESCE(completed_at, now()),
               updated_at = now()
           WHERE appointment_id = ANY($1)
             AND title LIKE $2
             AND status NOT IN ('completed', 'cancelled')
             AND deleted_at IS NULL"#,
    )
    .bind(appointment_ids)
    .bind(format!("{INTERPRETER_ASSIGNMENT_TASK_PREFIX}%"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) fn berlin_today() -> chrono::NaiveDate {
    gmed_doc_engine::app_time::today()
}

pub(super) const DEFAULT_CONCIERGE_REMINDER_LEAD_HOURS: i64 = 24;

pub(super) const DEFAULT_CONCIERGE_PREP_LEAD_HOURS: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ConciergeLeadTimes {
    pub(super) reminder_hours: i64,
    pub(super) prep_hours: i64,
}

impl Default for ConciergeLeadTimes {
    fn default() -> Self {
        Self {
            reminder_hours: DEFAULT_CONCIERGE_REMINDER_LEAD_HOURS,
            prep_hours: DEFAULT_CONCIERGE_PREP_LEAD_HOURS,
        }
    }
}

pub(super) async fn load_concierge_lead_times<'e, E>(executor: E) -> ConciergeLeadTimes
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT key, value::text
           FROM system_settings
           WHERE key IN ('concierge_reminder_lead_hours', 'concierge_prep_lead_hours')"#,
    )
    .fetch_all(executor)
    .await
    .unwrap_or_else(|error| {
        tracing::warn!(error = %error, "load concierge lead times; using defaults");
        Vec::new()
    });
    let mut leads = ConciergeLeadTimes::default();
    for (key, value) in rows {
        let Some(hours) = value
            .trim_matches('"')
            .parse::<i64>()
            .ok()
            .filter(|hours| (0..=336).contains(hours))
        else {
            continue;
        };
        match key.as_str() {
            "concierge_reminder_lead_hours" => leads.reminder_hours = hours,
            "concierge_prep_lead_hours" => leads.prep_hours = hours,
            _ => {}
        }
    }
    leads
}

pub(super) fn concierge_preparation_due(
    date: chrono::NaiveDate,
    time_start: Option<chrono::NaiveTime>,
    leads: ConciergeLeadTimes,
    now: chrono::DateTime<chrono::Utc>,
) -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    let start = appointment_due_at(date, time_start, 9);
    let earliest = now.min(start);
    let reminder_at = (start - chrono::Duration::hours(leads.reminder_hours)).max(earliest);
    let prep_due = (start - chrono::Duration::hours(leads.prep_hours)).max(earliest);
    (reminder_at, prep_due)
}

pub(super) fn concierge_receipts_due_at(
    date: chrono::NaiveDate,
    time_end: Option<chrono::NaiveTime>,
) -> chrono::DateTime<chrono::Utc> {
    let evening = chrono::NaiveTime::from_hms_opt(18, 0, 0).unwrap_or_default();
    let due_time = time_end.filter(|end| *end > evening).unwrap_or(evening);
    appointment_due_at(date, Some(due_time), 18)
}

pub(super) fn appointment_due_at(
    date: chrono::NaiveDate,
    time_start: Option<chrono::NaiveTime>,
    fallback_hour: u32,
) -> chrono::DateTime<chrono::Utc> {
    let default_hour = if fallback_hour < 24 { fallback_hour } else { 9 };
    let default_time = chrono::NaiveTime::from_hms_opt(default_hour, 0, 0).unwrap_or_default();
    gmed_doc_engine::app_time::from_local(date.and_time(time_start.unwrap_or(default_time)))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn bootstrap_concierge_workflow(
    state: &AppState,
    assigned_by: Uuid,
    appointment_id: Uuid,
    patient_id: Uuid,
    title: &str,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
) -> Result<(), axum::response::Response> {
    let concierges = load_active_patient_role_users(state, patient_id, "concierge").await?;
    if concierges.is_empty() {
        return Ok(());
    }

    for (index, (phase, item_text)) in CONCIERGE_CHECKLIST_ITEMS.into_iter().enumerate() {
        insert_checklist_item(state, appointment_id, phase, item_text, index as i32 + 1).await?;
    }

    let leads = load_concierge_lead_times(&state.db).await;
    let (reminder_at, prep_due) =
        concierge_preparation_due(date, time_start, leads, chrono::Utc::now());
    let followup_due = concierge_receipts_due_at(appointment_last_day(date, end_date), time_end);

    for concierge_id in concierges {
        create_reminder_record(
            state,
            appointment_id,
            concierge_id,
            reminder_at,
            format!("Upcoming concierge service: {title}"),
            Some(format!(
                "Prepare non-medical support for appointment on {date}"
            )),
        )
        .await?;

        insert_task_record(
            state,
            &format!("Coordinate concierge service: {title}"),
            Some(
                "Confirm provider details, logistics and patient-facing service delivery"
                    .to_string(),
            ),
            concierge_id,
            assigned_by,
            patient_id,
            appointment_id,
            Some(prep_due),
            "high",
            false,
        )
        .await?;

        insert_task_record(
            state,
            &format!("Collect concierge receipts: {title}"),
            Some("Gather confirmations and receipts after the non-medical service".to_string()),
            concierge_id,
            assigned_by,
            patient_id,
            appointment_id,
            Some(followup_due),
            "normal",
            false,
        )
        .await?;
    }

    Ok(())
}

pub(super) async fn close_auto_concierge_artifacts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    completed_by: Uuid,
) -> Result<ClosedAppointmentArtifacts, axum::response::Response> {
    let checklist_texts: Vec<String> = CONCIERGE_CHECKLIST_ITEMS
        .iter()
        .map(|(_, text)| (*text).to_string())
        .collect();
    sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               closed_reason = 'concierge_workflow_closed',
               completed_by = COALESCE(completed_by, $3),
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND item_text = ANY($2)
             AND NOT is_completed"#,
    )
    .bind(appointment_ids)
    .bind(&checklist_texts)
    .bind(completed_by)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close autogenerated concierge checklists");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let mut artifacts = cancel_open_appointment_tasks_in_tx(
        tx,
        appointment_ids,
        Some(&[
            CONCIERGE_COORDINATE_TASK_PREFIX,
            CONCIERGE_RECEIPTS_TASK_PREFIX,
        ]),
        completed_by,
        "concierge_workflow_closed",
    )
    .await?;

    sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true,
               closed_reason = 'concierge_workflow_closed',
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND NOT is_completed
             AND title LIKE ($2 || '%')"#,
    )
    .bind(appointment_ids)
    .bind(CONCIERGE_REMINDER_PREFIX)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close autogenerated concierge reminders");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let closed_services =
        gmed_mod_concierge::concierge_service_tasks::close_services_of_closed_appointments_in_tx(
            tx,
            appointment_ids,
            completed_by,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "close autogenerated concierge services");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    artifacts
        .checklist_changes
        .extend(closed_services.checklist_changes);
    artifacts
        .booking_decision_notifications
        .extend(closed_services.decision_notifications);

    Ok(artifacts)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn reconcile_auto_concierge_schedule_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    provider_id: Option<Uuid>,
    title: &str,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    reactivate_service: bool,
    actor_id: Uuid,
) -> Result<(), axum::response::Response> {
    let leads = load_concierge_lead_times(&mut **tx).await;
    let (reminder_at, prep_due) =
        concierge_preparation_due(date, time_start, leads, chrono::Utc::now());
    let followup_due = concierge_receipts_due_at(appointment_last_day(date, end_date), time_end);
    let starts_at = time_start.map(|value| appointment_due_at(date, Some(value), 9));
    let ends_at = time_end
        .map(|value| appointment_due_at(appointment_last_day(date, end_date), Some(value), 18));

    sqlx::query(
        r#"UPDATE tasks
           SET title = CASE
                   WHEN title LIKE ($2 || '%') THEN $4
                   ELSE $5
               END,
               due_date = CASE
                   WHEN title LIKE ($2 || '%') THEN $6
                   ELSE $7
               END,
               starts_at = CASE
                   WHEN starts_at IS NOT NULL
                    AND CASE WHEN title LIKE ($2 || '%') THEN $6 ELSE $7 END IS NOT NULL
                    AND starts_at >= CASE WHEN title LIKE ($2 || '%') THEN $6 ELSE $7 END
                   THEN NULL
                   ELSE starts_at
               END,
               updated_at = now()
           WHERE appointment_id = $1
             AND task_kind = 'task'
             AND status NOT IN ('completed', 'cancelled')
             AND (
                    title LIKE ($2 || '%')
                 OR title LIKE ($3 || '%')
             )"#,
    )
    .bind(appointment_id)
    .bind(CONCIERGE_COORDINATE_TASK_PREFIX)
    .bind(CONCIERGE_RECEIPTS_TASK_PREFIX)
    .bind(format!("{CONCIERGE_COORDINATE_TASK_PREFIX} {title}"))
    .bind(format!("{CONCIERGE_RECEIPTS_TASK_PREFIX} {title}"))
    .bind(prep_due)
    .bind(followup_due)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "reschedule autogenerated concierge tasks");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    sqlx::query(
        r#"UPDATE reminders
           SET title = $3,
               remind_at = $4,
               sent_at = CASE WHEN $4 > now() THEN NULL ELSE sent_at END,
               description = $5
           WHERE appointment_id = $1
             AND NOT is_completed
             AND title LIKE ($2 || '%')"#,
    )
    .bind(appointment_id)
    .bind(CONCIERGE_REMINDER_PREFIX)
    .bind(format!("{CONCIERGE_REMINDER_PREFIX} {title}"))
    .bind(reminder_at)
    .bind(format!(
        "Prepare non-medical support for appointment on {date}"
    ))
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "reschedule autogenerated concierge reminders");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    if reactivate_service {
        gmed_mod_concierge::concierge_service_tasks::reactivate_automatic_services_in_tx(
            tx,
            appointment_id,
            actor_id,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, "reactivate autogenerated concierge service");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    }
    sqlx::query(
        r#"UPDATE concierge_services
           SET provider_id = $2,
               title = $3,
               starts_at = $4,
               ends_at = $5,
               updated_at = now()
           WHERE appointment_id = $1
             AND request_source = 'appointment_bootstrap'
             AND status <> 'completed'"#,
    )
    .bind(appointment_id)
    .bind(provider_id)
    .bind(title)
    .bind(starts_at)
    .bind(ends_at)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "reschedule autogenerated concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn bootstrap_non_medical_artifacts(
    state: &AppState,
    assigned_by: Uuid,
    appointment_id: Uuid,
    patient_id: Uuid,
    provider_id: Option<Uuid>,
    title: &str,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    reactivate_service: bool,
) -> Result<(), axum::response::Response> {
    let _artifact_lock = state
        .keyed_locks
        .lock(format!("appointment-artifact:{appointment_id}"))
        .await;

    let mut bootstrap_error = bootstrap_concierge_workflow(
        state,
        assigned_by,
        appointment_id,
        patient_id,
        title,
        date,
        end_date,
        time_start,
        time_end,
    )
    .await
    .err();
    if let Err(resp) = gmed_mod_concierge::concierge_services::bootstrap_default_service(
        state,
        assigned_by,
        appointment_id,
    )
    .await
        && bootstrap_error.is_none()
    {
        bootstrap_error = Some(resp);
    }

    let mut guard = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap concierge artifacts: begin guard");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(appointment_artifact_lock_key(appointment_id))
        .execute(&mut *guard)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, "lock concierge artifact bootstrap");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    if let Err(resp) = reconcile_auto_concierge_schedule_in_tx(
        &mut guard,
        appointment_id,
        provider_id,
        title,
        date,
        end_date,
        time_start,
        time_end,
        reactivate_service,
        assigned_by,
    )
    .await
        && bootstrap_error.is_none()
    {
        bootstrap_error = Some(resp);
    }

    guard.commit().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap concierge artifacts: commit guard");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if let Some(resp) = bootstrap_error {
        Err(resp)
    } else {
        Ok(())
    }
}

pub(super) async fn bootstrap_billing_handoff(
    state: &AppState,
    assigned_by: Uuid,
    appointment_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT patient_id, appointment_type, title
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load appointment for billing handoff");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load appointment for billing handoff",
        )
    })?;

    let Some(row) = row else {
        return Ok(());
    };

    let appointment_type: String = row.try_get("appointment_type").unwrap_or_default();
    if appointment_type != "non_medical" {
        return Ok(());
    }

    let patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode billing handoff appointment",
        )
    })?;
    let title: String = row
        .try_get("title")
        .unwrap_or_else(|_| "Concierge service".to_string());

    let billing_user = sqlx::query(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role = 'billing'
           ORDER BY created_at
           LIMIT 1"#,
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load billing user");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load billing user")
    })?;

    let Some(billing_user) = billing_user else {
        return Ok(());
    };

    let billing_user_id: Uuid = billing_user.try_get("id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load billing user",
        )
    })?;

    let already_exists = sqlx::query(
        r#"SELECT 1
           FROM tasks
           WHERE appointment_id = $1
             AND assigned_to = $2
             AND title = $3
           LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(billing_user_id)
    .bind(format!("Billing handoff: {title}"))
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to check billing handoff task");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate billing handoff task",
        )
    })?;

    if already_exists.is_some() {
        return Ok(());
    }

    insert_task_record(
        state,
        &format!("Billing handoff: {title}"),
        Some(
            "Review concierge costs, confirmations and receipts after service completion"
                .to_string(),
        ),
        billing_user_id,
        assigned_by,
        patient_id,
        appointment_id,
        Some(chrono::Utc::now()),
        "normal",
        true,
    )
    .await
}

pub(super) struct ReminderAppointment {
    pub(super) status: String,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) interpreter_response: Option<String>,
    pub(super) owner_user_id: Option<Uuid>,
}

pub(super) const REMINDER_ROLE_REFUSED: &str =
    "This role does not take part in this appointment's preparation";

pub(super) const REMINDER_INTERPRETER_NOT_BOOKED: &str =
    "An interpreter can only be reminded of an appointment they are booked on";

pub(super) const REMINDER_NO_APPOINTMENT_ACCESS: &str =
    "The selected user has no access to this appointment or its patient";

pub(super) fn reminder_refusal_code(message: &str) -> &'static str {
    match message {
        REMINDER_INTERPRETER_NOT_BOOKED => "reminder_interpreter_not_booked",
        REMINDER_NO_APPOINTMENT_ACCESS => "reminder_no_appointment_access",
        _ => "reminder_role_not_involved",
    }
}

pub(super) fn reminder_recipient_refusal(
    role: &str,
    user_id: Uuid,
    appointment: &ReminderAppointment,
    assigned_to_patient: bool,
) -> Option<&'static str> {
    let Some(role) = gmed_server_core::auth::middleware::parse_role(role) else {
        return Some(REMINDER_ROLE_REFUSED);
    };
    match role {
        role if !role.can(Capability::AppointmentsView) => Some(REMINDER_ROLE_REFUSED),
        Role::CeoAssistant => Some(REMINDER_ROLE_REFUSED),
        Role::Interpreter => {
            let booked = appointment.interpreter_id == Some(user_id)
                && appointment.status != "cancelled"
                && appointment.interpreter_response.as_deref() != Some("declined");
            (!booked).then_some(REMINDER_INTERPRETER_NOT_BOOKED)
        }
        role => {
            let scope = access::AppointmentScope::for_role(role).for_change();
            let admitted = scope
                .admits_directly(
                    user_id,
                    appointment.interpreter_id,
                    appointment.owner_user_id,
                )
                .unwrap_or(scope.via_patient_assignment && assigned_to_patient);
            (!admitted).then_some(REMINDER_NO_APPOINTMENT_ACCESS)
        }
    }
}

pub(super) async fn create_reminder_record(
    state: &AppState,
    appointment_id: Uuid,
    user_id: Uuid,
    remind_at: chrono::DateTime<chrono::Utc>,
    title: String,
    description: Option<String>,
) -> Result<Uuid, axum::response::Response> {
    if let Some(existing_id) = sqlx::query(
        r#"WITH open_duplicates AS (
               SELECT id,
                      row_number() OVER (ORDER BY created_at DESC, id DESC) AS duplicate_rank
               FROM reminders
               WHERE appointment_id = $1
                 AND user_id = $2
                 AND title = $4
                 AND is_completed = false
           ),
           updated AS (
               UPDATE reminders r
               SET remind_at = $3,
                   description = $5,
                   sent_at = CASE WHEN $3 > now() THEN NULL ELSE r.sent_at END
               FROM open_duplicates d
               WHERE r.id = d.id
                 AND d.duplicate_rank = 1
               RETURNING r.id
           ),
           closed_duplicates AS (
               UPDATE reminders r
               SET is_completed = true,
                   completed_at = now()
               FROM open_duplicates d
               WHERE r.id = d.id
                 AND d.duplicate_rank > 1
               RETURNING r.id
           )
           SELECT id FROM updated LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(user_id)
    .bind(remind_at)
    .bind(&title)
    .bind(&description)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, user_id = %user_id, "Failed to reuse reminder");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create reminder")
    })?
    .and_then(|row| row.try_get("id").ok())
    {
        return Ok(existing_id);
    }

    sqlx::query(
        "INSERT INTO reminders (appointment_id, user_id, remind_at, title, description)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (appointment_id, user_id, title) WHERE is_completed = false
         DO UPDATE SET remind_at = EXCLUDED.remind_at,
                       description = EXCLUDED.description,
                       sent_at = CASE WHEN EXCLUDED.remind_at > now() THEN NULL ELSE reminders.sent_at END
         RETURNING id",
    )
    .bind(appointment_id)
    .bind(user_id)
    .bind(remind_at)
    .bind(title)
    .bind(description)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, user_id = %user_id, "Failed to create reminder");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create reminder")
    })?
    .try_get("id")
    .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create reminder"))
}
