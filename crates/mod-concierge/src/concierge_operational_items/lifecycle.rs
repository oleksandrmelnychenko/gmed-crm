use super::*;

pub async fn update_item_status_with_deps<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<UpdateItemStatusRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if !is_valid_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    let expected_updated_at = match parse_datetime(
        Some(&body.expected_updated_at),
        "Invalid expected_updated_at (RFC3339)",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expected_updated_at is required",
            );
        }
        Err(response) => return response,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task status update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let existing = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.title, task.status,
                  task.archived_at, task.updated_at, creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task status context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = existing
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = existing
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = existing
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let scope = match load_task_scope(&mut *tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let can_review = can_mutate_operational_item(&auth, assigned_by, &assigned_by_role, scope);
    if auth.user_id != assigned_to && !can_review {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task assignee, creator, or a higher role can change task status",
        );
    }
    if existing
        .try_get::<Option<DateTime<Utc>>, _>("archived_at")
        .unwrap_or_default()
        .is_some()
    {
        return err(
            StatusCode::CONFLICT,
            "Restore the archived task before changing its status",
        );
    }
    if existing.try_get::<DateTime<Utc>, _>("updated_at").ok() != Some(expected_updated_at) {
        return err(
            StatusCode::CONFLICT,
            "Operational item was changed by another user",
        );
    }
    let previous_status = existing.try_get::<String, _>("status").unwrap_or_default();
    let title = existing.try_get::<String, _>("title").unwrap_or_default();
    if !is_allowed_status_transition(&previous_status, &body.status, can_review) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid task status transition",
        );
    }
    if previous_status == body.status {
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit idempotent concierge task status update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_item(&state, &auth, item_id, &deps).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
            Err(response) => response,
        };
    }
    if matches!(body.status.as_str(), "completed" | "cancelled")
        && let Err(response) = ensure_no_open_translation_request_in_tx(&mut tx, item_id).await
    {
        return response;
    }
    if let Err(response) =
        ensure_billed_service_stays_completed(&mut tx, item_id, &previous_status, &body.status)
            .await
    {
        return response;
    }
    if let Err(response) = crate::concierge_service_tasks::prepare_task_status_change(
        &mut tx,
        item_id,
        &body.status,
        auth.user_id,
        auth.role,
    )
    .await
    {
        return response;
    }
    let service_before = match load_linked_service_row(&mut *tx, item_id).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load linked concierge service");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(error) = sqlx::query(
        r#"UPDATE tasks
           SET status = $2,
               completed_at = CASE
                   WHEN $2 = 'completed' THEN COALESCE(completed_at, now())
                   ELSE NULL
               END,
               updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(&body.status)
    .execute(&mut *tx)
    .await
    {
        if let Some(response) = recommendation_task_conflict_response(&error) {
            return response;
        }
        if let Some(response) = crate::concierge_service_tasks::service_state_error_response(&error)
        {
            return response;
        }
        tracing::error!(error = %error, item_id = %item_id, "update concierge task status");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, payload
           ) VALUES ($1, 'status_changed', $2, $3)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "status": body.status.as_str(),
        "previous_status": previous_status,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task status history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_changes = match sync_linked_checklist_items(
        &mut tx,
        item_id,
        &previous_status,
        &body.status,
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let creator_notification = if auth.user_id != assigned_by {
        match insert_task_notification_with_params(
            &mut tx,
            assigned_by,
            "operational_task_updated",
            "Task status changed",
            &title,
            item_id,
            Some(status_notification_params(&previous_status, &body.status)),
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    let assignee_notification = match assignee_notice(&previous_status, &body.status) {
        Some((kind, decision))
            if auth.user_id != assigned_to && assigned_to != assigned_by && can_review =>
        {
            match insert_task_notification_with_params(
                &mut tx,
                assigned_to,
                kind,
                decision,
                &title,
                item_id,
                Some(status_notification_params(&previous_status, &body.status)),
            )
            .await
            {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        }
        _ => None,
    };
    let cancelled_slot = if body.status == "cancelled" {
        match cancel_slot_of_task_service_in_tx(&mut tx, item_id, auth.user_id, &deps).await {
            Ok(value) => value,
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task status update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    notify_patient_after_service_task_move(&state, service_before, item_id, auth.user_id).await;
    crate::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    deps.publish_cancelled_service_slot(&state, auth.user_id, cancelled_slot)
        .await;
    state.audit_sender.try_send(audit::domain_event(
        "update_concierge_operational_item_status",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "status": body.status.as_str(),
            "previous_status": previous_status,
        }),
    ));
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.updated",
        item_id,
        assigned_to,
        serde_json::json!({
            "status": body.status.as_str(),
            "previous_status": previous_status,
        }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    if let Some(notification) = assignee_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }

    match load_item(&state, &auth, item_id, &deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}

pub(super) async fn close_children<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<CloseChildrenRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if !matches!(body.status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Sub-tasks can only be closed as completed or cancelled",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin closing sub-tasks");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let parent = match sqlx::query(
        r#"SELECT task.assigned_by, creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load parent for closing sub-tasks");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let parent_assigned_by = parent
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let parent_creator_role = parent
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let parent_scope = match load_task_scope(&mut *tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_mutate_operational_item(
        &auth,
        parent_assigned_by,
        &parent_creator_role,
        parent_scope,
    ) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can close its sub-tasks",
        );
    }
    let children = match sqlx::query(
        r#"WITH RECURSIVE branch AS (
               SELECT id, ARRAY[id] AS path FROM tasks
               WHERE parent_task_id = $1 AND deleted_at IS NULL
               UNION ALL
               SELECT child.id, branch.path || child.id
               FROM tasks child
               JOIN branch ON child.parent_task_id = branch.id
               WHERE child.deleted_at IS NULL
                 AND NOT child.id = ANY(branch.path)
           )
           SELECT task.id, task.title, task.status, task.assigned_to, task.assigned_by,
                  creator.role AS assigned_by_role
           FROM tasks task
           JOIN branch ON branch.id = task.id
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id <> $1
             AND task.archived_at IS NULL
             AND task.status NOT IN ('completed', 'cancelled')
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           ORDER BY task.created_at, task.id
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_all(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load open sub-tasks");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    struct OpenChild {
        id: Uuid,
        title: String,
        status: String,
        assigned_to: Uuid,
        assigned_by: Uuid,
    }
    let mut open_children = Vec::with_capacity(children.len());
    let mut skipped_ids = Vec::new();
    for row in &children {
        let child = OpenChild {
            id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
            title: row.try_get("title").unwrap_or_default(),
            status: row.try_get("status").unwrap_or_default(),
            assigned_to: row.try_get("assigned_to").unwrap_or_else(|_| Uuid::nil()),
            assigned_by: row.try_get("assigned_by").unwrap_or_else(|_| Uuid::nil()),
        };
        let creator_role = row
            .try_get::<String, _>("assigned_by_role")
            .unwrap_or_default();
        let child_scope = match load_task_scope(&mut *tx, &auth, child.id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_mutate_operational_item(&auth, child.assigned_by, &creator_role, child_scope) {
            skipped_ids.push(child.id);
            continue;
        }
        open_children.push(child);
    }

    let mut checklist_changes = Vec::new();
    let mut notifications = Vec::new();
    let mut services_before = Vec::new();
    let mut cancelled_slots = Vec::new();
    for child in &open_children {
        if let Err(response) = ensure_no_open_translation_request_in_tx(&mut tx, child.id).await {
            return response;
        }
        if let Err(response) = crate::concierge_service_tasks::prepare_task_status_change(
            &mut tx,
            child.id,
            &body.status,
            auth.user_id,
            auth.role,
        )
        .await
        {
            return response;
        }
        match load_linked_service_row(&mut *tx, child.id).await {
            Ok(value) => services_before.push((value, child.id)),
            Err(error) => {
                tracing::error!(error = %error, item_id = %child.id, "load linked concierge service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
        if let Err(error) = sqlx::query(
            r#"UPDATE tasks
               SET status = $2,
                   completed_at = CASE
                       WHEN $2 = 'completed' THEN COALESCE(completed_at, now())
                       ELSE NULL
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(child.id)
        .bind(&body.status)
        .execute(&mut *tx)
        .await
        {
            if let Some(response) = recommendation_task_conflict_response(&error) {
                return response;
            }
            if let Some(response) =
                crate::concierge_service_tasks::service_state_error_response(&error)
            {
                return response;
            }
            tracing::error!(error = %error, item_id = %child.id, "close sub-task");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(child.id)
        .bind(auth.user_id)
        .bind(serde_json::json!({
            "assigned_to": child.assigned_to,
            "status": body.status.as_str(),
            "previous_status": child.status,
            "reason": "parent_closed",
            "parent_task_id": item_id,
        }))
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, item_id = %child.id, "record sub-task closing");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        match sync_linked_checklist_items(
            &mut tx,
            child.id,
            &child.status,
            &body.status,
            auth.user_id,
        )
        .await
        {
            Ok(changes) => checklist_changes.extend(changes),
            Err(response) => return response,
        }
        if auth.user_id != child.assigned_by {
            match insert_task_notification_with_params(
                &mut tx,
                child.assigned_by,
                "operational_task_updated",
                "Task status changed",
                &child.title,
                child.id,
                Some(status_notification_params(&child.status, &body.status)),
            )
            .await
            {
                Ok(value) => notifications.push((value, child.id)),
                Err(response) => return response,
            }
        }
        if let Some((kind, title)) = assignee_notice(&child.status, &body.status)
            && auth.user_id != child.assigned_to
            && child.assigned_to != child.assigned_by
        {
            match insert_task_notification_with_params(
                &mut tx,
                child.assigned_to,
                kind,
                title,
                &child.title,
                child.id,
                Some(status_notification_params(&child.status, &body.status)),
            )
            .await
            {
                Ok(value) => notifications.push((value, child.id)),
                Err(response) => return response,
            }
        }
        if body.status == "cancelled" {
            match cancel_slot_of_task_service_in_tx(&mut tx, child.id, auth.user_id, &deps).await {
                Ok(value) => cancelled_slots.push(value),
                Err(response) => return response,
            }
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit closing sub-tasks");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    crate::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    for slot in cancelled_slots {
        deps.publish_cancelled_service_slot(&state, auth.user_id, slot)
            .await;
    }
    for child in &open_children {
        state.audit_sender.try_send(audit::domain_event(
            "update_concierge_operational_item_status",
            Some(auth.user_id),
            "task",
            Some(child.id),
            serde_json::json!({
                "assigned_to": child.assigned_to,
                "status": body.status.as_str(),
                "previous_status": child.status,
                "reason": "parent_closed",
                "parent_task_id": item_id,
            }),
        ));
        publish_operational_child_event(
            &state,
            &auth,
            "concierge_operational_item.updated",
            child.id,
            child.assigned_to,
            serde_json::json!({
                "status": body.status.as_str(),
                "previous_status": child.status,
            }),
        )
        .await;
    }
    for (notification, child_id) in notifications {
        publish_pending_notification(&state, notification, child_id).await;
    }
    for (service_before, child_id) in services_before {
        notify_patient_after_service_task_move(&state, service_before, child_id, auth.user_id)
            .await;
    }

    Json(serde_json::json!({
        "closed_count": open_children.len(),
        "closed_ids": open_children.iter().map(|child| child.id).collect::<Vec<_>>(),
        "skipped_count": skipped_ids.len(),
        "skipped_ids": skipped_ids,
    }))
    .into_response()
}

pub(super) fn review_decision_title(previous_status: &str, status: &str) -> Option<&'static str> {
    if previous_status != "review" {
        return None;
    }
    match status {
        "completed" => Some("Task accepted"),
        "in_progress" | "open" => Some("Task returned for rework"),
        "cancelled" => Some("Task cancelled after review"),
        _ => None,
    }
}

pub(super) fn assignee_notice(
    previous_status: &str,
    status: &str,
) -> Option<(&'static str, &'static str)> {
    if let Some(title) = review_decision_title(previous_status, status) {
        return Some(("operational_task_review_decision", title));
    }
    match (previous_status, status) {
        (_, "cancelled") => Some(("operational_task_cancelled", "Task cancelled")),
        ("completed" | "cancelled", "in_progress" | "open") => {
            Some(("operational_task_reopened", "Task reopened"))
        }
        (_, "on_hold") => Some(("operational_task_paused", "Task paused")),
        _ => None,
    }
}

pub(super) async fn archive_item<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    change_item_archive_state(&state, &auth, item_id, true, &deps).await
}

pub(super) async fn restore_item<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    change_item_archive_state(&state, &auth, item_id, false, &deps).await
}

pub(super) async fn change_item_archive_state<D: ConciergeOperationalItemsDeps>(
    state: &AppState,
    auth: &AuthUser,
    item_id: Uuid,
    archive: bool,
    deps: &D,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task archive mutation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.title, task.status,
                  task.archived_at, creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task archive context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = task
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = task
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = task
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let title = task.try_get::<String, _>("title").unwrap_or_default();
    let status = task.try_get::<String, _>("status").unwrap_or_default();
    let archived_at = task
        .try_get::<Option<DateTime<Utc>>, _>("archived_at")
        .unwrap_or_default();
    let scope = match load_task_scope(&mut *tx, auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_mutate_operational_item(auth, assigned_by, &assigned_by_role, scope) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can archive this task",
        );
    }
    if archive && !matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only completed or cancelled tasks can be archived",
        );
    }
    if archive == archived_at.is_some() {
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit idempotent concierge task archive mutation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_item(state, auth, item_id, deps).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
            Err(response) => response,
        };
    }

    let result = sqlx::query(
        r#"UPDATE tasks
           SET archived_at = CASE WHEN $2 THEN now() ELSE NULL END,
               archived_by = CASE WHEN $2 THEN $3 ELSE NULL END,
               updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(archive)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, archive, "change concierge task archive state");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let event_type = if archive { "archived" } else { "restored" };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(event_type)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "status": status,
        "assigned_to": assigned_to,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task archive history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let creator_notification = if auth.user_id != assigned_by {
        let (kind, notification_title) = if archive {
            ("operational_task_archived", "Task archived")
        } else {
            ("operational_task_restored", "Task restored from archive")
        };
        match insert_task_notification(
            &mut tx,
            assigned_by,
            kind,
            notification_title,
            &title,
            item_id,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task archive mutation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let audit_action = if archive {
        "archive_concierge_operational_item"
    } else {
        "restore_concierge_operational_item"
    };
    state.audit_sender.try_send(audit::domain_event(
        audit_action,
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "status": status,
        }),
    ));
    let realtime_event = if archive {
        "concierge_operational_item.archived"
    } else {
        "concierge_operational_item.restored"
    };
    realtime::publish_concierge_operational_task_event(
        state,
        Some(auth.user_id),
        realtime_event,
        item_id,
        assigned_to,
        serde_json::json!({
            "assigned_to": assigned_to,
            "status": status,
            "archived": archive,
        }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(state, notification, item_id).await;
    }
    match load_item(state, auth, item_id, deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}

pub(super) async fn delete_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.title, task.status,
                  task.archived_at,
                  EXISTS(SELECT 1 FROM concierge_operational_task_comments comment WHERE comment.task_id = task.id AND comment.deleted_at IS NULL) AS has_comments,
                  EXISTS(SELECT 1 FROM concierge_operational_task_checklist_items checklist WHERE checklist.task_id = task.id AND checklist.deleted_at IS NULL) AS has_checklist,
                  EXISTS(SELECT 1 FROM concierge_operational_task_attachments attachment WHERE attachment.task_id = task.id AND attachment.deleted_at IS NULL) AS has_attachments,
                  EXISTS(SELECT 1 FROM tasks child WHERE child.parent_task_id = task.id AND child.deleted_at IS NULL) AS has_children,
                  EXISTS(SELECT 1 FROM workflow_checklist_items checklist_link WHERE checklist_link.linked_task_id = task.id) AS workflow_checklist_task,
                  EXISTS(SELECT 1 FROM concierge_expense_submissions exp WHERE exp.task_id = task.id) AS has_expenses,
                  EXISTS(SELECT 1 FROM concierge_service_partner_interactions pi WHERE pi.task_id = task.id)
                      OR EXISTS(SELECT 1 FROM concierge_service_key_events ke WHERE ke.task_id = task.id) AS has_service_history,
                  EXISTS(
                      SELECT 1 FROM concierge_services cs
                      WHERE cs.id = task.concierge_service_id
                        AND cs.billing_status IN ('billed', 'settled')
                  ) AS has_billed_service,
                  creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if task.try_get::<bool, _>("has_expenses").unwrap_or(false) {
        return crate::coded_err(
            StatusCode::CONFLICT,
            "task_has_submitted_expenses",
            "Tasks with submitted concierge expenses cannot be deleted; cancel or archive instead",
        );
    }
    if task
        .try_get::<bool, _>("has_service_history")
        .unwrap_or(false)
    {
        return crate::coded_err(
            StatusCode::CONFLICT,
            "task_has_service_history",
            "Tasks with partner interaction or key custody history cannot be deleted; cancel or archive instead",
        );
    }
    if task
        .try_get::<bool, _>("has_billed_service")
        .unwrap_or(false)
    {
        return crate::coded_err(
            StatusCode::CONFLICT,
            "task_has_billed_service",
            "Tasks linked to a billed or settled concierge service cannot be deleted",
        );
    }
    let assigned_to = task
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = task
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = task
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let title = task.try_get::<String, _>("title").unwrap_or_default();
    let status = task.try_get::<String, _>("status").unwrap_or_default();
    let scope = match load_task_scope(&mut *tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let deletion = OperationalItemDeletion {
        assigned_by,
        assigned_by_role: &assigned_by_role,
        scope,
        status: &status,
        archived: task
            .try_get::<Option<DateTime<Utc>>, _>("archived_at")
            .unwrap_or_default()
            .is_some(),
        has_work: task.try_get::<bool, _>("has_comments").unwrap_or(true)
            || task.try_get::<bool, _>("has_checklist").unwrap_or(true)
            || task.try_get::<bool, _>("has_attachments").unwrap_or(true),
        has_children: task.try_get::<bool, _>("has_children").unwrap_or(true),
        workflow_checklist_task: task
            .try_get::<bool, _>("workflow_checklist_task")
            .unwrap_or(true),
    };
    if let Err((status, message)) = validate_operational_item_deletion(&auth, &deletion) {
        if message == WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE {
            return (
                status,
                Json(serde_json::json!({
                    "error": status.canonical_reason().unwrap_or("error"),
                    "code": WORKFLOW_CHECKLIST_TASK_DELETE_CODE,
                    "message": message,
                })),
            )
                .into_response();
        }
        return err(status, message);
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, 'deleted', $2, $3)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "assigned_by": assigned_by,
        "previous_status": status,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let result = sqlx::query(
        r#"UPDATE tasks
           SET deleted_at = now(), deleted_by = $2, status = 'cancelled', updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "soft delete concierge task");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let creator_notification = if auth.user_id != assigned_by {
        match insert_task_notification(
            &mut tx,
            assigned_by,
            "operational_task_deleted",
            "Task deleted",
            &title,
            item_id,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "delete_concierge_operational_item",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({ "assigned_to": assigned_to }),
    ));
    realtime::publish_concierge_operational_task_event(
        &state,
        Some(auth.user_id),
        "concierge_operational_item.deleted",
        item_id,
        assigned_to,
        serde_json::json!({ "assigned_to": assigned_to }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    StatusCode::NO_CONTENT.into_response()
}
