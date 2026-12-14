use super::*;

pub(crate) async fn ensure_default_order_workflow(
    state: &AppState,
    order_id: Uuid,
    fallback_user_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let skip: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE id=$1 \
         AND (intake_state='draft' OR status IN ('cancelled','completed')))",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order preparation",
        )
    })?;
    if skip {
        return Ok(());
    }
    let context = load_order_scope_context(state, order_id).await?;
    let non_medical_required: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT non_medical_required FROM order_planning_preparation WHERE order_id = $1), false)",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    let current_rank = order_phase_rank(context.phase.as_deref().unwrap_or("discovery"));
    for item in ORDER_WORKFLOW_TEMPLATE {
        let Some(phase) = item.phase else {
            continue;
        };
        if item.item_key == "concierge_handoff" && !non_medical_required {
            continue;
        }
        let rank = order_phase_rank(phase);
        if rank > current_rank {
            continue;
        }
        ensure_template_item(
            state,
            WorkflowScope::Order,
            order_id,
            &context,
            item,
            fallback_user_id,
            rank < current_rank,
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn resolve_passed_phase_items(
    state: &AppState,
    order_id: Uuid,
    phase: &str,
    actor_id: Uuid,
) -> Result<(), axum::response::Response> {
    let current_rank = order_phase_rank(phase);
    let passed_keys = ORDER_WORKFLOW_TEMPLATE
        .iter()
        .filter(|item| {
            item.phase
                .is_some_and(|item_phase| order_phase_rank(item_phase) < current_rank)
        })
        .map(|item| item.checklist_key.to_string())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if passed_keys.is_empty() {
        return Ok(());
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, order_id = %order_id, "resolve passed-stage checklist items");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update the order checklist",
        )
    };
    let mut tx = state.db.begin().await.map_err(failed)?;
    let rows = sqlx::query(
        r#"UPDATE workflow_checklist_items
           SET is_completed = true,
               not_required = true,
               not_required_reason = 'phase_passed',
               completed_by = $3,
               completed_at = now(),
               updated_at = now()
           WHERE scope_type = 'order'
             AND order_id = $1
             AND checklist_key = ANY($2)
             AND metadata @> '{"template": true}'::jsonb
             AND NOT is_completed
           RETURNING id, patient_id, order_id, scope_type, scope_id, item_text, linked_task_id"#,
    )
    .bind(order_id)
    .bind(&passed_keys)
    .bind(actor_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(failed)?;
    let mut changed = Vec::with_capacity(rows.len());
    for row in &rows {
        let item = checklist_sync_from_row(
            row,
            ChecklistItemChange::NotRequired(NotRequiredReason::PhasePassed),
        )
        .map_err(failed)?;
        if let Some(task_id) = item.task_id {
            cancel_linked_task(&mut tx, task_id, actor_id, NotRequiredReason::PhasePassed)
                .await
                .map_err(failed)?;
        }
        changed.push(item);
    }
    tx.commit().await.map_err(failed)?;
    publish_checklist_item_changes(state, actor_id, &changed).await;
    Ok(())
}

pub(crate) async fn resolve_items_of_cancelled_order_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<ChecklistItemSync>, sqlx::Error> {
    let rows = sqlx::query(
        r#"UPDATE workflow_checklist_items
           SET is_completed = true,
               not_required = true,
               not_required_reason = 'order_cancelled',
               completed_by = $2,
               completed_at = now(),
               updated_at = now()
           WHERE scope_type = 'order'
             AND order_id = $1
             AND NOT is_completed
           RETURNING id, patient_id, order_id, scope_type, scope_id, item_text, linked_task_id"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut changed = Vec::with_capacity(rows.len());
    for row in &rows {
        let item = checklist_sync_from_row(
            row,
            ChecklistItemChange::NotRequired(NotRequiredReason::OrderCancelled),
        )?;
        if let Some(task_id) = item.task_id {
            cancel_linked_task(tx, task_id, actor_id, NotRequiredReason::OrderCancelled).await?;
        }
        changed.push(item);
    }
    Ok(changed)
}

pub(crate) struct ChecklistItemSync {
    pub(super) id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) order_id: Option<Uuid>,
    pub(super) scope_type: String,
    pub(super) scope_id: Uuid,
    pub(super) item_text: String,
    pub(super) task_id: Option<Uuid>,
    pub(super) change: ChecklistItemChange,
}

pub(crate) type TaskCompletedChecklistItem = ChecklistItemSync;

pub(super) fn checklist_sync_from_row(
    row: &sqlx::postgres::PgRow,
    change: ChecklistItemChange,
) -> Result<ChecklistItemSync, sqlx::Error> {
    Ok(ChecklistItemSync {
        id: row.try_get("id")?,
        patient_id: row.try_get("patient_id")?,
        order_id: row.try_get("order_id")?,
        scope_type: row.try_get("scope_type")?,
        scope_id: row.try_get("scope_id")?,
        item_text: row.try_get("item_text")?,
        task_id: row.try_get("linked_task_id")?,
        change,
    })
}

pub(crate) async fn complete_checklist_items_for_task<'e, E>(
    executor: E,
    task_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<TaskCompletedChecklistItem>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query(
        r#"UPDATE workflow_checklist_items
           SET is_completed = true,
               completed_by = $2,
               completed_at = COALESCE(completed_at, now()),
               updated_at = now()
           WHERE linked_task_id = $1
             AND is_completed = false
           RETURNING id, patient_id, order_id, scope_type, scope_id, item_text, linked_task_id"#,
    )
    .bind(task_id)
    .bind(actor_id)
    .fetch_all(executor)
    .await?;
    rows.iter()
        .map(|row| checklist_sync_from_row(row, ChecklistItemChange::Completed))
        .collect()
}

pub(crate) async fn sync_checklist_items_for_task_status(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    task_id: Uuid,
    previous_status: &str,
    status: &str,
    actor_id: Uuid,
) -> Result<Vec<ChecklistItemSync>, sqlx::Error> {
    if previous_status == status {
        return Ok(Vec::new());
    }
    match status {
        "completed" => complete_checklist_items_for_task(&mut **tx, task_id, actor_id).await,
        "cancelled" => {
            let rows = sqlx::query(
                r#"UPDATE workflow_checklist_items
                   SET is_completed = true,
                       not_required = true,
                       not_required_reason = 'task_cancelled',
                       completed_by = $2,
                       completed_at = now(),
                       updated_at = now()
                   WHERE linked_task_id = $1
                     AND NOT is_completed
                   RETURNING id, patient_id, order_id, scope_type, scope_id, item_text, linked_task_id"#,
            )
            .bind(task_id)
            .bind(actor_id)
            .fetch_all(&mut **tx)
            .await?;
            rows.iter()
                .map(|row| {
                    checklist_sync_from_row(
                        row,
                        ChecklistItemChange::NotRequired(NotRequiredReason::TaskCancelled),
                    )
                })
                .collect()
        }
        _ if matches!(previous_status, "completed" | "cancelled") => {
            let rows = sqlx::query(
                r#"UPDATE workflow_checklist_items
                   SET is_completed = false,
                       not_required = false,
                       not_required_reason = NULL,
                       completed_by = NULL,
                       completed_at = NULL,
                       updated_at = now()
                   WHERE linked_task_id = $1
                     AND is_completed
                   RETURNING id, patient_id, order_id, scope_type, scope_id, item_text, linked_task_id"#,
            )
            .bind(task_id)
            .fetch_all(&mut **tx)
            .await?;
            rows.iter()
                .map(|row| checklist_sync_from_row(row, ChecklistItemChange::Reopened))
                .collect()
        }
        _ => Ok(Vec::new()),
    }
}

pub(crate) async fn publish_checklist_item_changes(
    state: &AppState,
    actor_id: Uuid,
    items: &[ChecklistItemSync],
) {
    for item in items {
        let mut payload = json!({
            "scope_type": item.scope_type,
            "scope_id": item.scope_id,
            "order_id": item.order_id,
            "checklist_item_id": item.id,
            "task_id": item.task_id,
            "item_text": item.item_text,
        });
        match item.change {
            ChecklistItemChange::Completed => {
                payload["completed_via"] = json!("task");
            }
            ChecklistItemChange::NotRequired(reason) => {
                payload["change"] = json!("not_required");
                payload["not_required_reason"] = json!(reason.as_str());
            }
            ChecklistItemChange::Reopened => {
                payload["change"] = json!("reopened");
            }
        }
        state.audit_sender.try_send(audit::domain_event(
            item.change.audit_action(),
            Some(actor_id),
            "patient",
            Some(item.patient_id),
            payload.clone(),
        ));
        crate::realtime::publish_workflow_checklist_event(
            state,
            Some(actor_id),
            item.change.realtime_event(),
            item.id,
            payload,
        )
        .await;
        if let Some(task_id) = item.task_id
            && item.change != ChecklistItemChange::Completed
        {
            crate::realtime::publish_task_event(
                state,
                Some(actor_id),
                "task.status_changed",
                task_id,
                json!({
                    "source": "workflow_checklist",
                    "scope_type": item.scope_type,
                    "scope_id": item.scope_id,
                    "order_id": item.order_id,
                    "checklist_item_id": item.id,
                }),
            )
            .await;
        }
    }
}

pub(super) fn can_complete_workflow_item(
    auth: &AuthUser,
    owner_user_id: Option<Uuid>,
    owner_role: &str,
) -> bool {
    if auth.role == Role::Ceo {
        return true;
    }
    if owner_user_id == Some(auth.user_id) {
        return true;
    }
    if auth.role == Role::PatientManager {
        return true;
    }
    auth.role == Role::Concierge && owner_role == "concierge"
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}
