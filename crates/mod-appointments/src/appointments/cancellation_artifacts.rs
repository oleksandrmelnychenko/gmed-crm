use super::*;

pub(super) fn is_valid_appointment_type(value: &str) -> bool {
    matches!(value, "medical" | "non_medical" | "internal")
}

pub(super) fn is_valid_care_path_kind(value: &str) -> bool {
    matches!(value, "regular" | "preventive" | "control" | "followup")
}

pub(super) fn normalize_care_path_kind_input(value: Option<String>) -> String {
    value
        .map(|raw| raw.trim().to_lowercase().replace('-', "_"))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "regular".to_string())
}

pub(super) fn validate_care_path_kind_for_appointment_type(
    appointment_type: &str,
    care_path_kind: &str,
) -> Result<(), &'static str> {
    if !is_valid_care_path_kind(care_path_kind) {
        return Err("care_path_kind must be regular, preventive, control or followup");
    }
    if appointment_type != "medical" && care_path_kind != "regular" {
        return Err("Only medical appointments can use preventive, control or followup care paths");
    }
    Ok(())
}

pub(super) fn is_valid_appointment_status(value: &str) -> bool {
    matches!(
        value,
        "planned" | "confirmed" | "in_progress" | "completed" | "cancelled"
    )
}

pub(super) fn is_allowed_appointment_status_transition(current: &str, target: &str) -> bool {
    if current == target {
        return true;
    }
    if matches!(current, "completed" | "cancelled") {
        return false;
    }
    if target == "cancelled" {
        return true;
    }

    let rank = |status: &str| match status {
        "planned" => Some(0),
        "confirmed" => Some(1),
        "in_progress" => Some(2),
        "completed" => Some(3),
        _ => None,
    };
    matches!((rank(current), rank(target)), (Some(current), Some(target)) if target >= current)
}

pub(super) const APPOINTMENT_COMPLETION_BEFORE_DATE_CODE: &str =
    "appointment_completion_before_date";

pub(super) const APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE: &str =
    "appointment_completion_open_checklist";

pub(super) const CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE: &str =
    "concierge_appointment_type_forbidden";

pub(super) const APPOINTMENT_REPORT_BEFORE_DATE_CODE: &str = "appointment_report_before_date";

pub(super) const APPOINTMENT_REPORTED_FUTURE_DATE_CODE: &str = "appointment_reported_future_date";

pub(super) const APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE: &str =
    "appointment_report_status_not_open";

pub(super) fn report_status_not_open(
    appointment_id: Uuid,
    appointment_status: &str,
    message: &str,
) -> axum::response::Response {
    err_with_details(
        StatusCode::CONFLICT,
        message,
        serde_json::json!({
            "code": APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE,
            "appointment_id": appointment_id,
            "appointment_status": appointment_status,
        }),
    )
}

pub(super) const APPOINTMENT_CANCEL_BILLED_REPORT_CODE: &str = "appointment_cancel_billed_report";

pub(super) const APPROVED_REPORT_BILLING_ACTIVE_SQL: &str = r#"EXISTS (
    SELECT 1
    FROM interpreter_reports billed_report
    LEFT JOIN order_leistungen billed_line
           ON billed_line.source_interpreter_report_id = billed_report.id
    WHERE billed_report.appointment_id = a.id
      AND billed_report.approval_status = 'approved'
      AND billed_report.billing_reversed_at IS NULL
      AND billed_line.status IS DISTINCT FROM 'cancelled'
)"#;

pub(super) async fn ensure_no_billed_reports_before_cancel_in_tx<D: AppointmentsDeps>(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    deps: &D,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT report.id AS report_id,
                  report.appointment_id,
                  report.hours::text AS hours,
                  interpreter.name AS interpreter_name,
                  a.title AS appointment_title,
                  a.date AS appointment_date,
                  line.id AS order_leistung_id,
                  line.status AS order_leistung_status,
                  line.description AS order_leistung_description,
                  o.id AS order_id,
                  o.order_number
           FROM interpreter_reports report
           JOIN appointments a ON a.id = report.appointment_id
           LEFT JOIN users interpreter ON interpreter.id = report.interpreter_id
           LEFT JOIN order_leistungen line
                  ON line.source_interpreter_report_id = report.id
                 AND NOT EXISTS (
                     SELECT 1
                     FROM interpreter_report_invoiced_line_consumptions c
                     WHERE c.report_id = report.id
                       AND c.order_leistung_id = line.id
                 )
                 AND NOT (
                     line.status = 'invoiced'
                     AND line.delivered_at IS NULL
                     AND line.approved_at IS NULL
                 )
           LEFT JOIN orders o ON o.id = COALESCE(line.order_id, a.order_id)
           WHERE report.appointment_id = ANY($1)
             AND report.approval_status = 'approved'
             AND report.billing_reversed_at IS NULL
             AND line.status IS DISTINCT FROM 'cancelled'
           ORDER BY a.date, report.created_at, report.id
           LIMIT 1"#,
    )
    .bind(appointment_ids)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "check billed interpreter reports before cancelling");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(row) = row else {
        return Ok(());
    };
    let report_id: Uuid = row.try_get("report_id").unwrap_or_default();
    let hours: String = row.try_get("hours").unwrap_or_default();
    let order_leistung_id: Option<Uuid> = row.try_get("order_leistung_id").unwrap_or_default();
    let reversal_preview = match order_leistung_id {
        Some(line_id) => deps
            .preview_order_service_reversal_json(tx, line_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "preview billed report reversal");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            })?,
        None => None,
    };
    let order_number: Option<String> = row.try_get("order_number").unwrap_or_default();
    let message = match order_leistung_id {
        Some(line_id) => format!(
            "The appointment has an approved interpreter report ({report_id}, {hours} h) billed on order line {line_id}{}; reverse that billing before cancelling the appointment, or cancel it with reverse_billing (the line is cancelled, with a credit note when it is invoiced)",
            order_number
                .as_deref()
                .map(|number| format!(" of order {number}"))
                .unwrap_or_default()
        ),
        None => format!(
            "The appointment has an approved interpreter report ({report_id}, {hours} h) whose hours are billable; reverse that billing before cancelling the appointment, or cancel it with reverse_billing"
        ),
    };
    Err(err_with_details(
        StatusCode::CONFLICT,
        &message,
        serde_json::json!({
            "code": APPOINTMENT_CANCEL_BILLED_REPORT_CODE,
            "appointment_id": row.try_get::<Uuid, _>("appointment_id").unwrap_or_default(),
            "appointment_title": row.try_get::<String, _>("appointment_title").unwrap_or_default(),
            "appointment_date": row.try_get::<chrono::NaiveDate, _>("appointment_date").ok(),
            "report_id": report_id,
            "hours": hours,
            "interpreter_name": row.try_get::<Option<String>, _>("interpreter_name").unwrap_or_default(),
            "order_leistung_id": order_leistung_id,
            "order_leistung_status": row.try_get::<Option<String>, _>("order_leistung_status").unwrap_or_default(),
            "order_leistung_description": row.try_get::<Option<String>, _>("order_leistung_description").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": order_number,
            "reverse_billing_available": true,
            "reversal": reversal_preview,
        }),
    ))
}

pub(super) async fn reverse_billed_reports_in_tx<D: AppointmentsDeps>(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    auth: &AuthUser,
    reason: &str,
    deps: &D,
) -> Result<Vec<D::ServiceReversal>, axum::response::Response> {
    let reports = sqlx::query(
        r#"SELECT report.id AS report_id,
                  report.appointment_id,
                  report.hours::text AS hours,
                  line.id AS order_leistung_id,
                  line.status AS order_leistung_status,
                  (line.status = 'invoiced'
                   AND line.delivered_at IS NULL
                   AND line.approved_at IS NULL) AS is_prepaid_pool_line
           FROM interpreter_reports report
           LEFT JOIN order_leistungen line ON line.source_interpreter_report_id = report.id
           WHERE report.appointment_id = ANY($1)
             AND report.approval_status = 'approved'
             AND report.billing_reversed_at IS NULL
           ORDER BY report.appointment_id, report.created_at, report.id
           FOR UPDATE OF report"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load approved reports to reverse");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let mut reversals: Vec<D::ServiceReversal> = Vec::new();
    let discard_all = |mut done: Vec<D::ServiceReversal>| async move {
        for reversal in &mut done {
            deps.discard_reversal_documents(reversal).await;
        }
    };
    for report in reports {
        let report_id: Uuid = report.try_get("report_id").unwrap_or_default();
        let appointment_id: Uuid = report.try_get("appointment_id").unwrap_or_default();
        let line_id: Option<Uuid> = report.try_get("order_leistung_id").unwrap_or_default();
        let line_status: Option<String> =
            report.try_get("order_leistung_status").unwrap_or_default();
        let is_prepaid_pool_line: bool = report
            .try_get::<Option<bool>, _>("is_prepaid_pool_line")
            .unwrap_or_default()
            .unwrap_or(false);
        let consumed_pool_line_ids: std::collections::HashSet<Uuid> = match sqlx::query_scalar::<
            _,
            Uuid,
        >(
            "DELETE FROM interpreter_report_invoiced_line_consumptions WHERE report_id = $1 RETURNING order_leistung_id",
        )
        .bind(report_id)
        .fetch_all(&mut **tx)
        .await
        {
            Ok(ids) => ids.into_iter().collect(),
            Err(error) => {
                tracing::error!(%error, %report_id, "clear invoiced line consumptions on report reversal");
                discard_all(reversals).await;
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        };
        let mut reversed_line = None;
        let mut credit_notes = Vec::new();
        if let Some(line_id) = line_id
            && line_status.as_deref() != Some("cancelled")
        {
            let is_pool_line = is_prepaid_pool_line || consumed_pool_line_ids.contains(&line_id);
            let shared_with_other_reports = if is_pool_line {
                false
            } else {
                sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM interpreter_report_invoiced_line_consumptions WHERE order_leistung_id = $1)",
                )
                .bind(line_id)
                .fetch_one(&mut **tx)
                .await
                .unwrap_or(false)
            };
            if is_pool_line || shared_with_other_reports {
                let replacement_report: Option<Uuid> = if is_prepaid_pool_line {
                    None
                } else {
                    sqlx::query_scalar(
                        r#"SELECT c.report_id
                           FROM interpreter_report_invoiced_line_consumptions c
                           WHERE c.order_leistung_id = $1
                             AND NOT EXISTS (
                                 SELECT 1 FROM order_leistungen ol
                                 WHERE ol.source_interpreter_report_id = c.report_id
                             )
                           ORDER BY c.created_at, c.id
                           LIMIT 1"#,
                    )
                    .bind(line_id)
                    .fetch_optional(&mut **tx)
                    .await
                    .unwrap_or_default()
                };
                if let Err(error) = sqlx::query(
                    "UPDATE order_leistungen SET source_interpreter_report_id = $2 WHERE id = $1",
                )
                .bind(line_id)
                .bind(replacement_report)
                .execute(&mut **tx)
                .await
                {
                    tracing::error!(%error, %line_id, "reassign shared invoiced interpreter line report link");
                    discard_all(reversals).await;
                    return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
                }
            } else {
                match deps
                    .reverse_order_service_in_tx(
                        tx,
                        ReverseServiceInput {
                            leistung_id: line_id,
                            reason,
                            allow_credit_note: true,
                            actor: auth,
                            origin: "appointment_cancellation",
                            origin_id: Some(appointment_id),
                        },
                    )
                    .await
                {
                    Ok(reversal) => {
                        reversed_line = Some(line_id);
                        credit_notes = deps.reversal_credit_notes_json(&reversal);
                        reversals.push(reversal);
                    }
                    Err(response) => {
                        discard_all(reversals).await;
                        return Err(response);
                    }
                }
            }
        }
        let marked = sqlx::query(
            r#"UPDATE interpreter_reports
               SET billing_reversed_at = now(),
                   billing_reversed_by = $2,
                   billing_reversal_reason = $3
               WHERE id = $1 AND billing_reversed_at IS NULL"#,
        )
        .bind(report_id)
        .bind(auth.user_id)
        .bind(reason)
        .execute(&mut **tx)
        .await;
        let audited = match marked {
            Ok(_) => {
                audit::write_in_transaction(
                    tx,
                    &audit::domain_event(
                        "reverse_interpreter_report_billing",
                        Some(auth.user_id),
                        "interpreter_report",
                        Some(report_id),
                        serde_json::json!({
                            "appointment_id": appointment_id,
                            "hours": report.try_get::<String, _>("hours").unwrap_or_default(),
                            "order_leistung_id": line_id,
                            "previous_order_leistung_status": line_status,
                            "cancelled_order_leistung_id": reversed_line,
                            "credit_notes": credit_notes,
                            "reason": reason,
                        }),
                    ),
                )
                .await
            }
            Err(error) => Err(error),
        };
        if let Err(e) = audited {
            tracing::error!(error = %e, %report_id, "mark interpreter report billing reversed");
            discard_all(reversals).await;
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    }
    Ok(reversals)
}

pub(super) const INTERPRETER_REPORT_SELF_REVIEW_CODE: &str = "interpreter_report_self_review";

pub(super) const INTERPRETER_REPORT_CHANGED_CODE: &str = "interpreter_report_changed";

pub(super) const INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE: &str =
    "interpreter_report_rejection_reason_required";

pub(super) fn ensure_not_own_report(
    appointment_id: Uuid,
    report_id: Uuid,
    report_interpreter_id: Uuid,
    auth: &AuthUser,
) -> Result<(), axum::response::Response> {
    if report_interpreter_id != auth.user_id || auth.role == Role::Ceo {
        return Ok(());
    }
    Err(err_with_details(
        StatusCode::FORBIDDEN,
        "An interpreter report cannot be reviewed by its own interpreter",
        serde_json::json!({
            "code": INTERPRETER_REPORT_SELF_REVIEW_CODE,
            "appointment_id": appointment_id,
            "report_id": report_id,
        }),
    ))
}

pub(super) fn completion_precedes_appointment_date(
    appointment_date: chrono::NaiveDate,
    today: chrono::NaiveDate,
) -> bool {
    appointment_date > today
}

pub(super) fn ensure_report_not_before_appointment_date(
    appointment_id: Uuid,
    appointment_date: chrono::NaiveDate,
    message: &str,
) -> Result<(), axum::response::Response> {
    let today = berlin_today();
    if !completion_precedes_appointment_date(appointment_date, today) {
        return Ok(());
    }
    Err(err_with_details(
        StatusCode::UNPROCESSABLE_ENTITY,
        message,
        serde_json::json!({
            "code": APPOINTMENT_REPORT_BEFORE_DATE_CODE,
            "appointment_id": appointment_id,
            "appointment_date": appointment_date,
            "today": today,
        }),
    ))
}

#[derive(Default)]
pub(super) struct ClosedAppointmentArtifacts {
    pub(super) checklist_changes: Vec<gmed_mod_concierge::workflow_checklists::ChecklistItemSync>,
    pub(super) cancelled_tasks: Vec<(Uuid, Uuid, String, Option<Uuid>)>,
    pub(super) task_notifications: Vec<(Uuid, Uuid, Uuid)>,
    pub(super) booking_decision_notifications:
        Vec<gmed_mod_concierge::concierge_service_tasks::PendingBookingDecisionNotification>,
}

impl ClosedAppointmentArtifacts {
    pub(super) fn extend(&mut self, other: Self) {
        self.checklist_changes.extend(other.checklist_changes);
        self.cancelled_tasks.extend(other.cancelled_tasks);
        self.task_notifications.extend(other.task_notifications);
        self.booking_decision_notifications
            .extend(other.booking_decision_notifications);
    }

    pub(super) async fn publish(self, state: &AppState, actor_id: Uuid, reason: &str) {
        gmed_mod_concierge::workflow_checklists::publish_checklist_item_changes(
            state,
            actor_id,
            &self.checklist_changes,
        )
        .await;
        for (task_id, assigned_to, previous_status, appointment_id) in self.cancelled_tasks {
            gmed_server_core::realtime::publish_task_event(
                state,
                Some(actor_id),
                "task.status_changed",
                task_id,
                serde_json::json!({
                    "assigned_to": assigned_to,
                    "status": "cancelled",
                    "previous_status": previous_status,
                    "reason": reason,
                    "appointment_id": appointment_id,
                }),
            )
            .await;
            gmed_server_core::realtime::publish_concierge_operational_task_event(
                state,
                Some(actor_id),
                "concierge_operational_item.updated",
                task_id,
                assigned_to,
                serde_json::json!({
                    "assigned_to": assigned_to,
                    "status": "cancelled",
                    "previous_status": previous_status,
                    "reason": reason,
                    "appointment_id": appointment_id,
                }),
            )
            .await;
        }
        for (notification_id, user_id, task_id) in self.task_notifications {
            if notification_id == Uuid::nil() || user_id == Uuid::nil() {
                continue;
            }
            gmed_server_core::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                serde_json::json!({
                    "entity_type": "concierge_task",
                    "entity_id": task_id,
                }),
            )
            .await;
        }
        gmed_mod_concierge::concierge_service_tasks::publish_booking_decision_notifications(
            state,
            &self.booking_decision_notifications,
        )
        .await;
    }
}

pub(super) async fn cancel_open_appointment_tasks_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    title_prefixes: Option<&[&str]>,
    actor_id: Uuid,
    reason: &str,
) -> Result<ClosedAppointmentArtifacts, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, reason, "cancel open tasks of closed appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let prefixes: Option<Vec<String>> =
        title_prefixes.map(|values| values.iter().map(|value| format!("{value}%")).collect());
    let open_tasks = sqlx::query_as::<_, (Uuid, String, Uuid, Option<Uuid>, String)>(
        r#"WITH RECURSIVE branch AS (
               SELECT id, ARRAY[id] AS path
               FROM tasks
               WHERE appointment_id = ANY($1)
                 AND deleted_at IS NULL
                 AND status NOT IN ('completed', 'cancelled')
                 -- A concierge service task follows its service's rules (Q4:
                 -- close_auto_concierge_artifacts_in_tx), not the appointment.
                 AND concierge_service_id IS NULL
                 AND ($2::text[] IS NULL OR title LIKE ANY($2))
               UNION ALL
               SELECT child.id, branch.path || child.id
               FROM tasks child
               JOIN branch ON child.parent_task_id = branch.id
               WHERE child.deleted_at IS NULL
                 AND child.concierge_service_id IS NULL
                 AND NOT child.id = ANY(branch.path)
           )
           SELECT task.id, task.status, task.assigned_to, task.appointment_id, task.title
           FROM tasks task
           WHERE task.id IN (SELECT id FROM branch)
             AND task.status NOT IN ('completed', 'cancelled')
             AND task.archived_at IS NULL
           ORDER BY task.created_at, task.id
           FOR UPDATE"#,
    )
    .bind(appointment_ids)
    .bind(prefixes)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;

    let mut artifacts = ClosedAppointmentArtifacts::default();
    for (task_id, previous_status, assigned_to, appointment_id, title) in open_tasks {
        sqlx::query(
            r#"UPDATE tasks
               SET status = 'cancelled',
                   completed_at = NULL,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(task_id)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(actor_id)
        .bind(serde_json::json!({
            "assigned_to": assigned_to,
            "status": "cancelled",
            "previous_status": previous_status,
            "reason": reason,
            "appointment_id": appointment_id,
        }))
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
        if assigned_to != actor_id {
            let notification_id = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
                   VALUES ($1, 'operational_task_updated', 'Task cancelled', $2, 'concierge_task', $3, $4)
                   RETURNING id"#,
            )
            .bind(assigned_to)
            .bind(&title)
            .bind(task_id)
            .bind(serde_json::json!({
                "previous_status": previous_status,
                "status": "cancelled",
            }))
            .fetch_one(&mut **tx)
            .await
            .map_err(failed)?;
            artifacts
                .task_notifications
                .push((notification_id, assigned_to, task_id));
        }
        artifacts.checklist_changes.extend(
            gmed_mod_concierge::workflow_checklists::sync_checklist_items_for_task_status(
                tx,
                task_id,
                &previous_status,
                "cancelled",
                actor_id,
            )
            .await
            .map_err(failed)?,
        );
        artifacts
            .cancelled_tasks
            .push((task_id, assigned_to, previous_status, appointment_id));
    }
    Ok(artifacts)
}

pub(super) async fn close_terminal_appointment_artifacts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    completed_by: Uuid,
) -> Result<ClosedAppointmentArtifacts, axum::response::Response> {
    sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               closed_reason = 'appointment_cancelled',
               completed_by = COALESCE(completed_by, $2),
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND NOT is_completed"#,
    )
    .bind(appointment_ids)
    .bind(completed_by)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close terminal appointment checklists");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let artifacts = cancel_open_appointment_tasks_in_tx(
        tx,
        appointment_ids,
        None,
        completed_by,
        "appointment_cancelled",
    )
    .await?;

    sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true,
               closed_reason = 'appointment_cancelled',
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND NOT is_completed"#,
    )
    .bind(appointment_ids)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close terminal appointment reminders");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    Ok(artifacts)
}

pub(super) async fn reject_pending_reports_for_cancelled_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    rejected_by: Uuid,
) -> Result<Vec<PendingAppointmentNotification>, axum::response::Response> {
    reject_pending_reports_in_tx(
        tx,
        appointment_ids,
        rejected_by,
        ReportAutoRejection::AppointmentCancelled,
    )
    .await
}

pub(super) async fn close_unbooked_interpreter_reminders_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    interpreter_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true,
               closed_reason = 'interpreter_unbooked',
               completed_at = now()
           WHERE appointment_id = $1
             AND user_id = $2
             AND NOT is_completed
             AND EXISTS (
                 SELECT 1 FROM users recipient
                 WHERE recipient.id = $2 AND recipient.role = 'interpreter'
             )"#,
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %appointment_id, "close reminders of an unbooked interpreter");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReportAutoRejection {
    AppointmentCancelled,
    InterpreterChanged,
}

impl ReportAutoRejection {
    pub(super) fn reason(self) -> &'static str {
        match self {
            ReportAutoRejection::AppointmentCancelled => "appointment_cancelled",
            ReportAutoRejection::InterpreterChanged => "interpreter_changed",
        }
    }

    pub(super) fn note(self) -> &'static str {
        match self {
            ReportAutoRejection::AppointmentCancelled => {
                "Rejected automatically because the appointment was cancelled by user %s"
            }
            ReportAutoRejection::InterpreterChanged => {
                "Rejected automatically because the assigned interpreter changed (user %s)"
            }
        }
    }
}

pub(super) async fn reject_pending_reports_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    rejected_by: Uuid,
    cause: ReportAutoRejection,
) -> Result<Vec<PendingAppointmentNotification>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, reason = cause.reason(), "reject pending interpreter reports");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let rejected = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
        r#"UPDATE interpreter_reports
           SET approval_status = 'rejected',
               approved_by = $2,
               approved_at = now(),
               notes = concat_ws(E'\n', NULLIF(notes, ''), format($3, $2::text)),
               updated_at = now()
           WHERE appointment_id = ANY($1)
             AND approval_status = 'pending'
           RETURNING id, appointment_id, interpreter_id"#,
    )
    .bind(appointment_ids)
    .bind(rejected_by)
    .bind(cause.note())
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;
    let targets: Vec<BookingNoticeTarget> = rejected
        .iter()
        .map(
            |(report_id, appointment_id, interpreter_id)| BookingNoticeTarget {
                appointment_id: *appointment_id,
                interpreter_id: *interpreter_id,
                extra: serde_json::json!({
                    "report_id": report_id,
                    "reason": cause.reason(),
                }),
            },
        )
        .collect();
    for (report_id, appointment_id, interpreter_id) in rejected {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "reject_interpreter_report",
                Some(rejected_by),
                "appointment",
                Some(appointment_id),
                serde_json::json!({
                    "report_id": report_id,
                    "interpreter_id": interpreter_id,
                    "from": "pending",
                    "to": "rejected",
                    "reason": cause.reason(),
                }),
            ),
        )
        .await
        .map_err(failed)?;
    }
    insert_interpreter_booking_notifications(
        tx,
        InterpreterBookingNotice::ReportAutoRejected,
        &targets,
        rejected_by,
    )
    .await
    .map_err(failed)
}

pub(super) async fn notify_interpreters_of_cancellation_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
) -> Result<Vec<PendingAppointmentNotification>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, "notify interpreters of cancelled appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let targets = load_booked_interpreter_targets_in_tx(tx, appointment_ids)
        .await
        .map_err(failed)?;
    insert_interpreter_booking_notifications(
        tx,
        InterpreterBookingNotice::AppointmentCancelled,
        &one_notice_per_interpreter(targets),
        cancelled_by,
    )
    .await
    .map_err(failed)
}

pub(super) const PAST_APPOINTMENT_NOT_TAKEN_PLACE_SQL: &str = r#"(
    a.status IN ('planned', 'confirmed')
    AND (a.interpreter_id IS NULL
         OR a.interpreter_response IS NOT DISTINCT FROM 'declined')
    AND NOT EXISTS (
        SELECT 1
        FROM interpreter_reports report
        WHERE report.appointment_id = a.id
          AND report.approval_status <> 'rejected'
    )
)"#;

pub async fn order_appointments_to_cancel_preview(
    connection: &mut sqlx::PgConnection,
    order_id: Uuid,
) -> Result<Vec<(Uuid, chrono::NaiveDate, Option<chrono::NaiveTime>)>, sqlx::Error> {
    sqlx::query_as::<_, (Uuid, chrono::NaiveDate, Option<chrono::NaiveTime>)>(sqlx::AssertSqlSafe(
        format!(
            r#"SELECT a.id, a.date, a.time_start
           FROM appointments a
           WHERE a.order_id = $1
             AND (
                 (a.status IN ('planned', 'confirmed')
                  AND COALESCE(a.end_date, a.date) >= $2
                  AND NOT {APPROVED_REPORT_BILLING_ACTIVE_SQL})
                 OR (COALESCE(a.end_date, a.date) < $2
                     AND {PAST_APPOINTMENT_NOT_TAKEN_PLACE_SQL})
             )
           ORDER BY a.date, a.time_start NULLS LAST, a.id"#
        ),
    ))
    .bind(order_id)
    .bind(berlin_today())
    .fetch_all(connection)
    .await
}

pub struct OrderAppointmentCancellation {
    pub cancelled: Vec<Uuid>,
    pub cancelled_past: Vec<Uuid>,
    pub kept_past: Vec<Uuid>,
}

pub async fn cancel_open_order_appointments_in_tx_with_deps<D: AppointmentsDeps>(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    cancelled_by: Uuid,
    deps: &D,
) -> Result<OrderAppointmentCancellation, axum::response::Response> {
    let rows = sqlx::query_as::<_, (Uuid, bool, bool)>(sqlx::AssertSqlSafe(format!(
        r#"SELECT a.id,
                  COALESCE(a.end_date, a.date) < $2 AS past,
                  COALESCE(a.end_date, a.date) >= $2
                  OR {PAST_APPOINTMENT_NOT_TAKEN_PLACE_SQL} AS cancel
           FROM appointments a
           WHERE a.order_id = $1
             AND (
                 (a.status IN ('planned', 'confirmed')
                  AND COALESCE(a.end_date, a.date) >= $2
                  AND NOT {APPROVED_REPORT_BILLING_ACTIVE_SQL})
                 OR (a.status IN ('planned', 'confirmed', 'in_progress')
                     AND COALESCE(a.end_date, a.date) < $2)
             )
           ORDER BY a.date, a.id
           FOR UPDATE OF a"#
    )))
    .bind(order_id)
    .bind(berlin_today())
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %order_id, "load open appointments of a cancelled order");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let to_cancel: Vec<Uuid> = rows
        .iter()
        .filter(|(_, _, cancel)| *cancel)
        .map(|(id, _, _)| *id)
        .collect();
    let cancelled =
        cancel_open_appointments_in_tx_with_deps(tx, &to_cancel, cancelled_by, deps).await?;
    let past = |id: &Uuid| rows.iter().any(|(row_id, past, _)| row_id == id && *past);
    let cancelled_past = cancelled.iter().copied().filter(past).collect();
    let kept_past = rows
        .iter()
        .filter(|(id, past, _)| *past && !cancelled.contains(id))
        .map(|(id, _, _)| *id)
        .collect();
    Ok(OrderAppointmentCancellation {
        cancelled,
        cancelled_past,
        kept_past,
    })
}

pub async fn cancel_open_appointments_in_tx_with_deps<D: AppointmentsDeps>(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
    deps: &D,
) -> Result<Vec<Uuid>, axum::response::Response> {
    if appointment_ids.is_empty() {
        return Ok(Vec::new());
    }

    let returned_ids = match sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE appointments
           SET status = 'cancelled', updated_at = now()
           WHERE id = ANY($1)
             AND status IN ('planned', 'confirmed', 'in_progress')
           RETURNING id"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return Err(resp);
            }
            tracing::error!(error = %e, "cancel open appointments");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };
    let cancelled_ids: Vec<Uuid> = appointment_ids
        .iter()
        .copied()
        .filter(|id| returned_ids.contains(id))
        .collect();
    if cancelled_ids.is_empty() {
        return Ok(cancelled_ids);
    }
    reject_pending_reports_for_cancelled_appointments_in_tx(tx, &cancelled_ids, cancelled_by)
        .await?;
    notify_interpreters_of_cancellation_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    close_terminal_appointment_artifacts_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    close_auto_concierge_artifacts_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    end_interpreter_links_of_cancelled_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
        tx,
        &cancelled_ids,
        cancelled_by,
        deps,
    )
    .await?;
    let _closed_video_calls = deps
        .close_appointment_video_calls_in_tx(tx, &cancelled_ids, Some(cancelled_by))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "close video calls of cancelled appointments");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(cancelled_ids)
}

pub(super) async fn cancel_planned_medical_lines_for_cancelled_appointments_in_tx<
    D: AppointmentsDeps,
>(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    if appointment_ids.is_empty() {
        return Ok(());
    }
    let mut affected_orders: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE order_leistungen
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = 'Termin storniert'
           WHERE source_medical_appointment_id = ANY($1)
             AND status = 'planned'
             AND delivered_at IS NULL
           RETURNING order_id"#,
    )
    .bind(appointment_ids)
    .bind(cancelled_by)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "cancel planned medical order lines for cancelled appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    affected_orders.sort();
    affected_orders.dedup();
    for order_id in affected_orders {
        if let Err(e) = deps.sync_order_total_estimated(tx, order_id).await {
            tracing::error!(error = %e, %order_id, "sync order total after cancelling visit line");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    }
    Ok(())
}

pub(super) async fn end_interpreter_links_of_cancelled_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
) -> Result<(), axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, "end interpreter patient links of cancelled appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let pairs = booking_links::booked_pairs_in_tx(tx, appointment_ids)
        .await
        .map_err(failed)?;
    booking_links::end_unbooked_in_tx(tx, &pairs, Some(cancelled_by), "cancel_appointment")
        .await
        .map_err(failed)?;
    Ok(())
}

pub async fn cancel_slot_of_cancelled_service_in_tx_with_deps<D: AppointmentsDeps>(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    service_id: Uuid,
    cancelled_by: Uuid,
    deps: &D,
) -> Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response> {
    let slot = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        r#"SELECT appointment.id, appointment.order_id
           FROM concierge_services service
           JOIN appointments appointment ON appointment.id = service.appointment_id
           WHERE service.id = $1
             AND service.status = 'cancelled'
             AND service.request_source <> 'appointment_bootstrap'
             AND appointment.appointment_type = 'non_medical'
             AND appointment.status IN ('planned', 'confirmed')
             AND NOT EXISTS (
                 SELECT 1 FROM concierge_services other
                 WHERE other.appointment_id = appointment.id
                   AND other.id <> service.id
                   AND (other.request_source = 'appointment_bootstrap'
                        OR other.status <> 'cancelled')
             )
           FOR UPDATE OF appointment"#,
    )
    .bind(service_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %service_id, "load the calendar slot of a cancelled concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some((appointment_id, order_id)) = slot else {
        return Ok(None);
    };
    let cancelled =
        cancel_open_appointments_in_tx_with_deps(tx, &[appointment_id], cancelled_by, deps).await?;
    Ok((!cancelled.is_empty()).then_some((appointment_id, order_id)))
}

pub async fn publish_cancelled_service_slot_with_deps<D: AppointmentsDeps>(
    state: &AppState,
    actor_user_id: Uuid,
    slot: Option<(Uuid, Option<Uuid>)>,
    deps: &D,
) {
    if let Some((appointment_id, order_id)) = slot {
        publish_cancelled_appointments_with_deps(
            state,
            actor_user_id,
            order_id,
            &[appointment_id],
            "concierge_service_cancelled",
            deps,
        )
        .await;
    }
}

pub async fn publish_cancelled_order_appointments_with_deps<D: AppointmentsDeps>(
    state: &AppState,
    actor_user_id: Uuid,
    order_id: Uuid,
    appointment_ids: &[Uuid],
    reason: &'static str,
    deps: &D,
) {
    publish_cancelled_appointments_with_deps(
        state,
        actor_user_id,
        Some(order_id),
        appointment_ids,
        reason,
        deps,
    )
    .await;
}

pub(super) async fn publish_cancelled_appointments_with_deps<D: AppointmentsDeps>(
    state: &AppState,
    actor_user_id: Uuid,
    order_id: Option<Uuid>,
    appointment_ids: &[Uuid],
    reason: &'static str,
    deps: &D,
) {
    if !appointment_ids.is_empty() {
        match sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>(
            r#"SELECT id, user_id, entity_id
               FROM user_notifications
               WHERE entity_type = 'appointment'
                 AND entity_id = ANY($1)
                 AND kind = ANY($2)
                 AND NOT is_read
                 AND created_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .bind(vec![
            InterpreterBookingNotice::AppointmentCancelled.kind(),
            InterpreterBookingNotice::ReportAutoRejected.kind(),
        ])
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => {
                let notifications: Vec<PendingAppointmentNotification> = rows
                    .into_iter()
                    .map(
                        |(id, user_id, appointment_id)| PendingAppointmentNotification {
                            id,
                            user_id,
                            appointment_id,
                        },
                    )
                    .collect();
                publish_appointment_notifications(state, &notifications).await;
            }
            Err(error) => {
                tracing::error!(error = %error, ?order_id, "load interpreter notifications of cancelled appointments");
            }
        }
        if let Ok(decision_rows) = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
            r#"SELECT n.id, n.user_id, n.entity_id
               FROM user_notifications n
               JOIN concierge_services cs ON cs.id = n.entity_id
               WHERE n.entity_type = 'concierge_service'
                 AND n.kind = 'concierge_booking_decision'
                 AND cs.appointment_id = ANY($1)
                 AND NOT n.is_read
                 AND n.created_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .fetch_all(&state.db)
        .await
        {
            let decision_notices: Vec<_> = decision_rows
                .into_iter()
                .map(|(id, user_id, service_id)| {
                    gmed_mod_concierge::concierge_service_tasks::PendingBookingDecisionNotification {
                        id,
                        user_id,
                        service_id,
                    }
                })
                .collect();
            gmed_mod_concierge::concierge_service_tasks::publish_booking_decision_notifications(
                state,
                &decision_notices,
            )
            .await;
        }
        if let Ok(task_rows) = sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>(
            r#"SELECT t.id, t.assigned_to, t.appointment_id
               FROM tasks t
               WHERE t.appointment_id = ANY($1)
                 AND t.status = 'cancelled'
                 AND t.deleted_at IS NULL
                 AND t.updated_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .fetch_all(&state.db)
        .await
        {
            for (task_id, assigned_to, appointment_id) in task_rows {
                gmed_server_core::realtime::publish_task_event(
                    state,
                    Some(actor_user_id),
                    "task.status_changed",
                    task_id,
                    serde_json::json!({
                        "assigned_to": assigned_to,
                        "status": "cancelled",
                        "reason": reason,
                        "appointment_id": appointment_id,
                    }),
                )
                .await;
                gmed_server_core::realtime::publish_concierge_operational_task_event(
                    state,
                    Some(actor_user_id),
                    "concierge_operational_item.updated",
                    task_id,
                    assigned_to,
                    serde_json::json!({
                        "assigned_to": assigned_to,
                        "status": "cancelled",
                        "reason": reason,
                        "appointment_id": appointment_id,
                    }),
                )
                .await;
            }
        }
        if let Ok(task_notice_rows) = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
            r#"SELECT n.id, n.user_id, n.entity_id
               FROM user_notifications n
               JOIN tasks t ON t.id = n.entity_id
               WHERE n.entity_type = 'concierge_task'
                 AND n.kind = 'operational_task_updated'
                 AND t.appointment_id = ANY($1)
                 AND NOT n.is_read
                 AND n.created_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .fetch_all(&state.db)
        .await
        {
            for (notification_id, user_id, task_id) in task_notice_rows {
                gmed_server_core::realtime::publish_notification_event(
                    state,
                    user_id,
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
        deps.publish_recently_closed_appointment_video_calls(state, appointment_ids)
            .await;
    }
    for appointment_id in appointment_ids {
        state.audit_sender.try_send(audit::domain_event(
            "update_appointment_status",
            Some(actor_user_id),
            "appointment",
            Some(*appointment_id),
            serde_json::json!({
                "to": "cancelled",
                "reason": reason,
                "order_id": order_id,
            }),
        ));
        gmed_server_core::realtime::publish_appointment_event(
            state,
            Some(actor_user_id),
            "appointment.status_changed",
            *appointment_id,
            serde_json::json!({
                "status": "cancelled",
                "recurrence_scope": "single",
                "affected_count": 1,
                "reason": reason,
                "order_id": order_id,
            }),
        )
        .await;
    }
}
