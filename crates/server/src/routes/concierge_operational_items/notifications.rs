use super::*;

pub(super) async fn publish_operational_child_event(
    state: &AppState,
    auth: &AuthUser,
    event_type: &str,
    item_id: Uuid,
    assigned_to: Uuid,
    mut payload: serde_json::Value,
) {
    if let Some(object) = payload.as_object_mut() {
        object.insert(
            "assigned_to".to_owned(),
            serde_json::Value::String(assigned_to.to_string()),
        );
    }
    crate::realtime::publish_concierge_operational_task_event(
        state,
        Some(auth.user_id),
        event_type,
        item_id,
        assigned_to,
        payload,
    )
    .await;
}

pub(super) async fn publish_operational_event(
    state: &AppState,
    auth: &AuthUser,
    event_type: &str,
    item_id: Uuid,
    assigned_to: Uuid,
    fields: &ValidatedItemFields,
    status: &str,
) {
    publish_operational_event_with_previous_assignee(
        state,
        auth,
        event_type,
        item_id,
        assigned_to,
        None,
        fields,
        status,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn publish_operational_event_with_previous_assignee(
    state: &AppState,
    auth: &AuthUser,
    event_type: &str,
    item_id: Uuid,
    assigned_to: Uuid,
    previous_assigned_to: Option<Uuid>,
    fields: &ValidatedItemFields,
    status: &str,
) {
    let mut payload = serde_json::json!({
        "assigned_to": assigned_to,
        "kind": fields.kind.as_str(),
        "status": status,
        "concierge_service_id": fields.concierge_service_id,
        "due_at": fields.due_at.as_ref().map(|value| value.to_rfc3339()),
        "starts_at": fields.starts_at.as_ref().map(|value| value.to_rfc3339()),
        "ends_at": fields.ends_at.as_ref().map(|value| value.to_rfc3339()),
        "task_audience": fields.task_audience.as_str(),
        "patient_id": fields.patient_id,
        "provider_id": fields.provider_id,
        "project_id": fields.project_id,
    });
    if let Some(prev) = previous_assigned_to {
        payload["previous_assigned_to"] = serde_json::json!(prev);
    }
    crate::realtime::publish_concierge_operational_task_event(
        state,
        Some(auth.user_id),
        event_type,
        item_id,
        assigned_to,
        payload,
    )
    .await;
}

pub(super) async fn insert_task_notification(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    item_id: Uuid,
) -> Result<PendingNotification, axum::response::Response> {
    insert_task_notification_with_params(tx, user_id, kind, title, body, item_id, None).await
}

pub(super) fn status_notification_params(previous_status: &str, status: &str) -> serde_json::Value {
    serde_json::json!({ "previous_status": previous_status, "status": status })
}

pub(super) async fn insert_task_notification_with_params(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    item_id: Uuid,
    params: Option<serde_json::Value>,
) -> Result<PendingNotification, axum::response::Response> {
    let row = sqlx::query(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id, params
           ) VALUES ($1, $2, $3, $4, 'concierge_task', $5, $6)
           RETURNING id, user_id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(item_id)
    .bind(params)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, user_id = %user_id, "create concierge task notification");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(PendingNotification {
        id: row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        user_id: row
            .try_get::<Uuid, _>("user_id")
            .unwrap_or_else(|_| Uuid::nil()),
    })
}

pub(super) async fn publish_pending_notification(
    state: &AppState,
    notification: PendingNotification,
    item_id: Uuid,
) {
    if notification.id == Uuid::nil() || notification.user_id == Uuid::nil() {
        return;
    }
    crate::realtime::publish_notification_event(
        state,
        notification.user_id,
        "notification.created",
        Some(notification.id),
        serde_json::json!({
            "entity_type": "concierge_task",
            "entity_id": item_id,
        }),
    )
    .await;
}

pub(super) const CONCIERGE_TASK_REMINDER_INTERVAL_SECS: u64 = 60;

pub async fn run_concierge_task_reminder_scheduler_once(state: &AppState) -> i64 {
    let candidates = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT task.id
           FROM tasks task
           JOIN users assignee ON assignee.id = task.assigned_to
           WHERE task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND task.status IN ('open', 'in_progress')
             AND task.reminder_at IS NOT NULL
             AND task.reminder_at <= now()
             AND task.reminder_sent_at IS NULL
             AND assignee.is_active = true
             AND assignee.role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')
           ORDER BY task.reminder_at, task.id
           LIMIT 100"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "scan due concierge task reminders");
            return 0;
        }
    };

    let mut delivered = 0_i64;
    for task_id in candidates {
        let rows = match sqlx::query(
            r#"WITH claimed AS (
                   UPDATE tasks task
                   SET reminder_sent_at = now(), updated_at = now()
                   WHERE task.id = $1
                     AND task.task_scope IN ('general', 'concierge_operational')
                     AND task.deleted_at IS NULL
                     AND task.status IN ('open', 'in_progress')
                     AND task.reminder_at IS NOT NULL
                     AND task.reminder_at <= now()
                     AND task.reminder_sent_at IS NULL
                     AND EXISTS (
                         SELECT 1 FROM users assignee
                         WHERE assignee.id = task.assigned_to
                           AND assignee.is_active = true
                           AND assignee.role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')
                     )
                   RETURNING task.id, task.assigned_to, task.title, task.reminder_at
               ), history AS (
                   INSERT INTO concierge_operational_task_events (
                       task_id, event_type, actor_id, payload
                   )
                   SELECT id, 'reminder_sent', NULL,
                          jsonb_build_object('reminder_at', reminder_at)
                   FROM claimed
                   RETURNING task_id
               )
               INSERT INTO user_notifications (
                   user_id, kind, title, body, entity_type, entity_id
               )
               SELECT claimed.assigned_to,
                      'concierge_task_reminder',
                      'Task reminder',
                      claimed.title,
                      'concierge_task',
                      claimed.id
               FROM claimed
               JOIN history ON history.task_id = claimed.id
               RETURNING id, user_id"#,
        )
        .bind(task_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, task_id = %task_id, "deliver concierge task reminder");
                continue;
            }
        };
        for row in rows {
            let notification_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            let user_id = row
                .try_get::<Uuid, _>("user_id")
                .unwrap_or_else(|_| Uuid::nil());
            if notification_id == Uuid::nil() || user_id == Uuid::nil() {
                continue;
            }
            delivered += 1;
            crate::realtime::publish_notification_event(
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
            crate::realtime::publish_concierge_operational_task_event(
                state,
                None,
                "concierge_operational_item.reminder_sent",
                task_id,
                user_id,
                serde_json::json!({
                    "assigned_to": user_id,
                }),
            )
            .await;
        }
    }
    delivered
}

pub fn spawn_concierge_task_reminder_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            CONCIERGE_TASK_REMINDER_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let delivered = run_concierge_task_reminder_scheduler_once(&state).await;
            if delivered > 0 {
                tracing::info!(delivered, "Concierge task reminders delivered");
            }
        }
    });
}
