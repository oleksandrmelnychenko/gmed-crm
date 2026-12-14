use super::*;

pub(super) async fn list_patient_workflow_checklist<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_read_role(&auth) {
        return resp;
    }
    if let Err(resp) = ensure_patient_scope_visible(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    list_workflow_scope(&state, WorkflowScope::Patient, patient_id).await
}

pub(super) async fn add_patient_workflow_item<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<AddWorkflowChecklistItemRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_manage_role(&auth) {
        return resp;
    }
    if let Err(resp) = ensure_patient_scope_changeable(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    let context = match load_patient_scope_context(&state, patient_id).await {
        Ok(context) => context,
        Err(resp) => return resp,
    };
    create_custom_workflow_item(
        &state,
        &auth,
        WorkflowScope::Patient,
        patient_id,
        context,
        body,
    )
    .await
}

pub(super) async fn complete_patient_workflow_item<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, item_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_view_role(&auth) {
        return resp;
    }
    if let Err(resp) = ensure_patient_scope_changeable(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    complete_workflow_item(&state, &auth, WorkflowScope::Patient, patient_id, item_id).await
}

pub(super) async fn list_order_workflow_checklist<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_read_role(&auth) {
        return resp;
    }
    if let Err(resp) = require_order_workflow_access(&auth, &deps) {
        return resp;
    }
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        r#"SELECT COALESCE(o.patient_id, l.converted_patient_id)
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "Failed to load order workflow subject");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load workflow context",
            );
        }
    };
    if patient_id.is_none() {
        match deps
            .can_access_order_preparation(&state, &auth, order_id, None)
            .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(resp) => return resp,
        }
        return Json(json!({
            "scope_type": WorkflowScope::Order.as_str(),
            "scope_id": order_id,
            "open_count": 0,
            "completed_count": 0,
            "not_required_count": 0,
            "blocked_reason": "patient_required",
            "items": [],
        }))
        .into_response();
    }
    let context = match load_order_scope_context(&state, order_id).await {
        Ok(context) => context,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_patient_scope_visible(&state, &auth, context.patient_id, &deps).await
    {
        return resp;
    }
    if let Err(resp) = ensure_default_order_workflow(&state, order_id, Some(auth.user_id)).await {
        return resp;
    }
    list_workflow_scope(&state, WorkflowScope::Order, order_id).await
}

pub(super) async fn add_order_workflow_item<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<AddWorkflowChecklistItemRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_manage_role(&auth) {
        return resp;
    }
    if let Err(resp) = require_order_workflow_access(&auth, &deps) {
        return resp;
    }
    let context = match load_order_scope_context(&state, order_id).await {
        Ok(context) => context,
        Err(resp) => return resp,
    };
    if let Err(resp) =
        ensure_patient_scope_changeable(&state, &auth, context.patient_id, &deps).await
    {
        return resp;
    }
    match order_is_closed(&state.db, order_id).await {
        Ok(false) => {}
        Ok(true) => return order_checklist_closed(),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order status for checklist item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order");
        }
    }
    create_custom_workflow_item(&state, &auth, WorkflowScope::Order, order_id, context, body).await
}

pub const ORDER_CHECKLIST_CLOSED_CODE: &str = "order_checklist_closed";

pub fn order_checklist_closed() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": ORDER_CHECKLIST_CLOSED_CODE,
            "message": "The checklist of a cancelled or completed order cannot get new or reopened items",
        })),
    )
        .into_response()
}

pub(super) async fn order_is_closed(
    db: &sqlx::PgPool,
    order_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE id=$1 AND status IN ('cancelled','completed'))",
    )
    .bind(order_id)
    .fetch_one(db)
    .await
}

pub async fn task_reopen_blocked_by_closed_order(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    task_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT EXISTS(
               SELECT 1
               FROM workflow_checklist_items w
               LEFT JOIN orders o ON o.id = w.order_id
               WHERE w.linked_task_id = $1
                 AND w.is_completed
                 AND (w.not_required_reason = 'order_cancelled'
                      OR o.status IN ('cancelled','completed')))"#,
    )
    .bind(task_id)
    .fetch_one(&mut **tx)
    .await
}

pub(super) async fn complete_order_workflow_item<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, item_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_view_role(&auth) {
        return resp;
    }
    if let Err(resp) = require_order_workflow_access(&auth, &deps) {
        return resp;
    }
    let context = match load_order_scope_context(&state, order_id).await {
        Ok(context) => context,
        Err(resp) => return resp,
    };
    if let Err(resp) =
        ensure_patient_scope_changeable(&state, &auth, context.patient_id, &deps).await
    {
        return resp;
    }
    complete_workflow_item(&state, &auth, WorkflowScope::Order, order_id, item_id).await
}

pub(super) async fn mark_patient_workflow_item_not_required<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, item_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_manage_role(&auth) {
        return resp;
    }
    if let Err(resp) = ensure_patient_scope_changeable(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    change_workflow_item_resolution(
        &state,
        &auth,
        WorkflowScope::Patient,
        patient_id,
        item_id,
        ResolutionChange::NotRequired,
    )
    .await
}

pub(super) async fn reopen_patient_workflow_item<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, item_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_manage_role(&auth) {
        return resp;
    }
    if let Err(resp) = ensure_patient_scope_changeable(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    change_workflow_item_resolution(
        &state,
        &auth,
        WorkflowScope::Patient,
        patient_id,
        item_id,
        ResolutionChange::Reopen,
    )
    .await
}

pub(super) async fn mark_order_workflow_item_not_required<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, item_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    order_workflow_item_resolution(
        state,
        auth,
        order_id,
        item_id,
        ResolutionChange::NotRequired,
        &deps,
    )
    .await
}

pub(super) async fn reopen_order_workflow_item<D: WorkflowChecklistsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, item_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    order_workflow_item_resolution(
        state,
        auth,
        order_id,
        item_id,
        ResolutionChange::Reopen,
        &deps,
    )
    .await
}

pub(super) async fn order_workflow_item_resolution<D: WorkflowChecklistsDeps>(
    state: AppState,
    auth: AuthUser,
    order_id: Uuid,
    item_id: Uuid,
    change: ResolutionChange,
    deps: &D,
) -> axum::response::Response {
    if let Err(resp) = require_workflow_manage_role(&auth) {
        return resp;
    }
    if let Err(resp) = require_order_workflow_access(&auth, deps) {
        return resp;
    }
    let context = match load_order_scope_context(&state, order_id).await {
        Ok(context) => context,
        Err(resp) => return resp,
    };
    if let Err(resp) =
        ensure_patient_scope_changeable(&state, &auth, context.patient_id, deps).await
    {
        return resp;
    }
    change_workflow_item_resolution(
        &state,
        &auth,
        WorkflowScope::Order,
        order_id,
        item_id,
        change,
    )
    .await
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ResolutionChange {
    NotRequired,
    Reopen,
}

pub(super) async fn change_workflow_item_resolution(
    state: &AppState,
    auth: &AuthUser,
    scope: WorkflowScope,
    scope_id: Uuid,
    item_id: Uuid,
    change: ResolutionChange,
) -> axum::response::Response {
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, item_id = %item_id, "change workflow checklist item resolution");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update checklist item",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error),
    };
    let row = match sqlx::query(
        r#"SELECT owner_user_id, owner_role, is_completed, not_required, not_required_reason,
                  COALESCE((SELECT o.status IN ('cancelled','completed')
                            FROM orders o
                            WHERE o.id = workflow_checklist_items.order_id), false) AS order_closed
           FROM workflow_checklist_items
           WHERE id = $1
             AND scope_type = $2
             AND scope_id = $3
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(scope.as_str())
    .bind(scope_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(error) => return failed(error),
    };
    let owner_user_id: Option<Uuid> = row.try_get("owner_user_id").unwrap_or_default();
    let owner_role: String = row.try_get("owner_role").unwrap_or_default();
    if !can_complete_workflow_item(auth, owner_user_id, owner_role.as_str()) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let is_completed: bool = row.try_get("is_completed").unwrap_or(false);
    let not_required: bool = row.try_get("not_required").unwrap_or(false);

    let updated = match change {
        ResolutionChange::NotRequired => {
            if not_required {
                None
            } else if is_completed {
                return err(
                    StatusCode::CONFLICT,
                    "A completed checklist item cannot be marked as not required",
                );
            } else {
                let row = sqlx::query(
                    r#"UPDATE workflow_checklist_items
                       SET is_completed = true,
                           not_required = true,
                           not_required_reason = 'manual',
                           completed_by = $2,
                           completed_at = now(),
                           updated_at = now()
                       WHERE id = $1
                       RETURNING id, patient_id, order_id, scope_type, scope_id, item_text, linked_task_id"#,
                )
                .bind(item_id)
                .bind(auth.user_id)
                .fetch_one(&mut *tx)
                .await;
                let row = match row {
                    Ok(row) => row,
                    Err(error) => return failed(error),
                };
                let item = match checklist_sync_from_row(
                    &row,
                    ChecklistItemChange::NotRequired(NotRequiredReason::Manual),
                ) {
                    Ok(item) => item,
                    Err(error) => return failed(error),
                };
                if let Some(task_id) = item.task_id
                    && let Err(error) = cancel_linked_task(
                        &mut tx,
                        task_id,
                        auth.user_id,
                        NotRequiredReason::Manual,
                    )
                    .await
                {
                    return failed(error);
                }
                Some(item)
            }
        }
        ResolutionChange::Reopen => {
            let reason: Option<String> = row.try_get("not_required_reason").unwrap_or_default();
            let order_closed: bool = row.try_get("order_closed").unwrap_or(false);
            if !is_completed {
                None
            } else if reason.as_deref() == Some("order_cancelled") || order_closed {
                return order_checklist_closed();
            } else if !not_required {
                return err(
                    StatusCode::CONFLICT,
                    "Only a checklist item marked as not required can be reopened",
                );
            } else {
                let row = sqlx::query(
                    r#"UPDATE workflow_checklist_items
                       SET is_completed = false,
                           not_required = false,
                           not_required_reason = NULL,
                           completed_by = NULL,
                           completed_at = NULL,
                           updated_at = now()
                       WHERE id = $1
                       RETURNING id, patient_id, order_id, scope_type, scope_id, item_text, linked_task_id"#,
                )
                .bind(item_id)
                .fetch_one(&mut *tx)
                .await;
                let row = match row {
                    Ok(row) => row,
                    Err(error) => return failed(error),
                };
                let item = match checklist_sync_from_row(&row, ChecklistItemChange::Reopened) {
                    Ok(item) => item,
                    Err(error) => return failed(error),
                };
                if let Some(task_id) = item.task_id
                    && let Err(error) = reopen_linked_task(&mut tx, task_id, auth.user_id).await
                {
                    return failed(error);
                }
                Some(item)
            }
        }
    };
    if let Err(error) = tx.commit().await {
        return failed(error);
    }
    if let Some(item) = updated {
        publish_checklist_item_changes(state, auth.user_id, std::slice::from_ref(&item)).await;
    }
    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn cancel_linked_task(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    task_id: Uuid,
    actor_id: Uuid,
    reason: NotRequiredReason,
) -> Result<(), sqlx::Error> {
    let previous_status: Option<String> = sqlx::query_scalar(
        r#"WITH previous AS (
               SELECT id, status FROM tasks
               WHERE id = $1
                 AND deleted_at IS NULL
                 AND status NOT IN ('completed', 'cancelled')
               FOR UPDATE
           )
           UPDATE tasks task
           SET status = 'cancelled', completed_at = NULL, updated_at = now()
           FROM previous
           WHERE task.id = previous.id
           RETURNING previous.status"#,
    )
    .bind(task_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(previous_status) = previous_status {
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(actor_id)
        .bind(json!({
            "status": "cancelled",
            "previous_status": previous_status,
            "reason": "checklist_item_not_required",
            "not_required_reason": reason.as_str(),
        }))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub(super) async fn reopen_linked_task(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    task_id: Uuid,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    let was_archived: Option<bool> = sqlx::query_scalar(
        r#"WITH previous AS (
               SELECT id, archived_at IS NOT NULL AS was_archived FROM tasks
               WHERE id = $1
                 AND deleted_at IS NULL
                 AND status = 'cancelled'
               FOR UPDATE
           )
           UPDATE tasks task
           SET status = 'open', completed_at = NULL, archived_at = NULL, archived_by = NULL,
               updated_at = now()
           FROM previous
           WHERE task.id = previous.id
           RETURNING previous.was_archived"#,
    )
    .bind(task_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(was_archived) = was_archived {
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(actor_id)
        .bind(json!({
            "status": "open",
            "previous_status": "cancelled",
            "reason": "checklist_item_reopened",
            "restored_from_archive": was_archived,
        }))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
