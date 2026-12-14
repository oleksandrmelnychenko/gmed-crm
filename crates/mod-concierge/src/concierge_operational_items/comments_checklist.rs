use super::*;

pub(super) async fn add_comment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<AddCommentRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let comment_body = body.body.trim();
    if comment_body.is_empty() || comment_body.chars().count() > 4_000 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Comment is required (max 4000)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task comment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (assigned_by, task_title) = match sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT assigned_by, title
           FROM tasks
           WHERE id = $1 AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL AND archived_at IS NULL"#,
    )
    .bind(item_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task comment notification context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let inserted_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_operational_task_comments (
               task_id, body, created_by, request_id
           ) VALUES ($1, $2, $3, $4)
           ON CONFLICT (task_id, request_id) DO NOTHING
           RETURNING id"#,
    )
    .bind(item_id)
    .bind(comment_body)
    .bind(auth.user_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "insert concierge task comment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let inserted = inserted_id.is_some();
    let comment_id = if let Some(value) = inserted_id {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, request_id, payload
               ) VALUES ($1, 'comment_added', $2, $3, $4)"#,
        )
        .bind(item_id)
        .bind(auth.user_id)
        .bind(body.request_id)
        .bind(serde_json::json!({ "comment_id": value }))
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, item_id = %item_id, "record concierge task comment history");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        value
    } else {
        let existing = match sqlx::query(
            r#"SELECT id, body, created_by
               FROM concierge_operational_task_comments
               WHERE task_id = $1 AND request_id = $2"#,
        )
        .bind(item_id)
        .bind(body.request_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::CONFLICT, "Request replay could not be resolved"),
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "load replayed concierge task comment");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if existing.try_get::<String, _>("body").ok().as_deref() != Some(comment_body)
            || existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        existing
            .try_get::<Uuid, _>("id")
            .unwrap_or_else(|_| Uuid::nil())
    };
    let comment = match load_comment_in_transaction(&mut tx, comment_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(response) => return response,
    };
    let mut comment_notifications = Vec::new();
    if inserted {
        let mut recipient_ids = Vec::new();
        for recipient_id in [assigned_by, assigned_to] {
            if recipient_id != auth.user_id
                && recipient_id != Uuid::nil()
                && !recipient_ids.contains(&recipient_id)
            {
                recipient_ids.push(recipient_id);
            }
        }
        for recipient_id in recipient_ids {
            match insert_task_notification(
                &mut tx,
                recipient_id,
                "operational_task_comment_added",
                "New task comment",
                &task_title,
                item_id,
            )
            .await
            {
                Ok(value) => comment_notifications.push(value),
                Err(response) => return response,
            }
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task comment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if inserted {
        publish_operational_child_event(
            &state,
            &auth,
            "concierge_operational_item.comment_added",
            item_id,
            assigned_to,
            serde_json::json!({ "comment_id": comment_id }),
        )
        .await;
    }
    for notification in comment_notifications {
        publish_pending_notification(&state, notification, item_id).await;
    }
    Json(comment).into_response()
}

pub(super) async fn update_comment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, comment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateCommentRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let comment_body = body.body.trim();
    if comment_body.is_empty() || comment_body.chars().count() > 4_000 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Comment is required (max 4000)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge comment update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge comment update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let comment_id_text = comment_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "comment_edited"
            || payload.get("comment_id").and_then(|value| value.as_str())
                != Some(comment_id_text.as_str())
            || payload.get("body").and_then(|value| value.as_str()) != Some(comment_body)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let comment = match load_comment_in_transaction(&mut tx, comment_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
            Err(response) => return response,
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge comment update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return Json(comment).into_response();
    }
    let existing = match sqlx::query(
        r#"SELECT body, created_by
           FROM concierge_operational_task_comments
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "load concierge comment for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id) {
        return err(StatusCode::FORBIDDEN, "Only the comment author can edit it");
    }
    let previous_body = existing.try_get::<String, _>("body").unwrap_or_default();
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_comments
           SET body = $3, updated_at = now(), edited_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .bind(comment_body)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "update concierge comment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'comment_edited', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "comment_id": comment_id,
        "previous_body": previous_body,
        "body": comment_body,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "record concierge comment update history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let comment = match load_comment_in_transaction(&mut tx, comment_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge comment update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.comment_edited",
        item_id,
        assigned_to,
        serde_json::json!({ "comment_id": comment_id }),
    )
    .await;
    Json(comment).into_response()
}

pub(super) async fn delete_comment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, comment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ChildDeleteRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge comment deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge comment deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let comment_id_text = comment_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "comment_deleted"
            || payload.get("comment_id").and_then(|value| value.as_str())
                != Some(comment_id_text.as_str())
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge comment deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return StatusCode::NO_CONTENT.into_response();
    }
    let existing = match sqlx::query(
        r#"SELECT body, created_by
           FROM concierge_operational_task_comments
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "load concierge comment for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the comment author can delete it",
        );
    }
    let previous_body = existing.try_get::<String, _>("body").unwrap_or_default();
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_comments
           SET deleted_at = now(), deleted_by = $3, updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "delete concierge comment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'comment_deleted', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({ "comment_id": comment_id, "previous_body": previous_body }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "record concierge comment deletion history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge comment deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.comment_deleted",
        item_id,
        assigned_to,
        serde_json::json!({ "comment_id": comment_id }),
    )
    .await;
    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn add_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<AddChecklistItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 500 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Checklist label is required (max 500)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let inserted_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_operational_task_checklist_items (
               task_id, label, position, created_by, request_id
           ) VALUES (
               $1, $2,
               COALESCE((SELECT MAX(position) + 1 FROM concierge_operational_task_checklist_items WHERE task_id = $1), 0),
               $3, $4
           )
           ON CONFLICT (task_id, request_id) DO NOTHING
           RETURNING id"#,
    )
    .bind(item_id)
    .bind(label)
    .bind(auth.user_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "insert concierge checklist item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let inserted = inserted_id.is_some();
    let checklist_id = if let Some(value) = inserted_id {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, request_id, payload
               ) VALUES ($1, 'checklist_item_added', $2, $3, $4)"#,
        )
        .bind(item_id)
        .bind(auth.user_id)
        .bind(body.request_id)
        .bind(serde_json::json!({ "checklist_id": value, "label": label }))
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, item_id = %item_id, "record concierge checklist history");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        value
    } else {
        let existing = match sqlx::query(
            r#"SELECT id, label, created_by
               FROM concierge_operational_task_checklist_items
               WHERE task_id = $1 AND request_id = $2"#,
        )
        .bind(item_id)
        .bind(body.request_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::CONFLICT, "Request replay could not be resolved"),
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "load replayed concierge checklist item");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if existing.try_get::<String, _>("label").ok().as_deref() != Some(label)
            || existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        existing
            .try_get::<Uuid, _>("id")
            .unwrap_or_else(|_| Uuid::nil())
    };
    let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if inserted {
        publish_operational_child_event(
            &state,
            &auth,
            "concierge_operational_item.checklist_item_added",
            item_id,
            assigned_to,
            serde_json::json!({ "checklist_id": checklist_id }),
        )
        .await;
    }
    Json(checklist_item).into_response()
}

pub(super) async fn update_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, checklist_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateChecklistItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 500 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Checklist label is required (max 500)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge checklist update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let checklist_id_text = checklist_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "checklist_item_edited"
            || payload.get("checklist_id").and_then(|value| value.as_str())
                != Some(checklist_id_text.as_str())
            || payload.get("label").and_then(|value| value.as_str()) != Some(label)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
            Err(response) => return response,
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return Json(checklist_item).into_response();
    }
    let (previous_label, step_author) = match sqlx::query_as::<_, (String, Uuid)>(
        r#"SELECT label, created_by
           FROM concierge_operational_task_checklist_items
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "load concierge checklist item for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if step_author != auth.user_id {
        let manages_task = match actor_manages_task(&mut tx, &auth, item_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_edit_checklist_step(auth.user_id, step_author, manages_task) {
            return err(StatusCode::FORBIDDEN, CHECKLIST_STEP_AUTHOR_ONLY);
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_checklist_items
           SET label = $3, updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .bind(label)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "update concierge checklist item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'checklist_item_edited', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "checklist_id": checklist_id,
        "previous_label": previous_label,
        "label": label,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "record concierge checklist update history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.checklist_item_edited",
        item_id,
        assigned_to,
        serde_json::json!({ "checklist_id": checklist_id }),
    )
    .await;
    Json(checklist_item).into_response()
}

pub(super) async fn delete_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, checklist_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ChildDeleteRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge checklist deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let checklist_id_text = checklist_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "checklist_item_deleted"
            || payload.get("checklist_id").and_then(|value| value.as_str())
                != Some(checklist_id_text.as_str())
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return StatusCode::NO_CONTENT.into_response();
    }
    let (previous_label, step_author) = match sqlx::query_as::<_, (String, Uuid)>(
        r#"SELECT label, created_by
           FROM concierge_operational_task_checklist_items
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "load concierge checklist item for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if step_author != auth.user_id {
        let manages_task = match actor_manages_task(&mut tx, &auth, item_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_edit_checklist_step(auth.user_id, step_author, manages_task) {
            return err(StatusCode::FORBIDDEN, CHECKLIST_STEP_AUTHOR_ONLY);
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_checklist_items
           SET deleted_at = now(), deleted_by = $3, updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "delete concierge checklist item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'checklist_item_deleted', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "checklist_id": checklist_id,
        "previous_label": previous_label,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "record concierge checklist deletion history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.checklist_item_deleted",
        item_id,
        assigned_to,
        serde_json::json!({ "checklist_id": checklist_id }),
    )
    .await;
    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn toggle_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, checklist_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ToggleChecklistItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist toggle");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge checklist replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let event_type = replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default();
        let checklist_id_text = checklist_id.to_string();
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        if event_type != "checklist_item_toggled"
            || payload.get("checklist_id").and_then(|value| value.as_str())
                != Some(checklist_id_text.as_str())
            || payload.get("completed").and_then(|value| value.as_bool()) != Some(body.completed)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
            Err(response) => return response,
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist toggle replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return Json(checklist_item).into_response();
    }
    let (updated, toggled_label) = match sqlx::query_as::<_, (Uuid, String)>(
        r#"UPDATE concierge_operational_task_checklist_items
           SET is_completed = $3,
               completed_by = CASE WHEN $3 THEN $4 ELSE NULL END,
               completed_at = CASE WHEN $3 THEN now() ELSE NULL END,
               updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           RETURNING id, label"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .bind(body.completed)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "toggle concierge checklist item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'checklist_item_toggled', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "checklist_id": checklist_id,
        "completed": body.completed,
        "label": toggled_label,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge checklist toggle history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_item = match load_checklist_item_in_transaction(&mut tx, updated).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist toggle");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.checklist_item_toggled",
        item_id,
        assigned_to,
        serde_json::json!({
            "checklist_id": checklist_id,
            "completed": body.completed,
        }),
    )
    .await;
    Json(checklist_item).into_response()
}

pub(super) async fn load_comment_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    comment_id: Uuid,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let row = sqlx::query(COMMENT_RESPONSE_QUERY)
        .bind(comment_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, comment_id = %comment_id, "load concierge task comment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(row.as_ref().and_then(build_comment_json))
}

pub(super) async fn load_checklist_item_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    checklist_id: Uuid,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let row = sqlx::query(CHECKLIST_ITEM_RESPONSE_QUERY)
        .bind(checklist_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, checklist_id = %checklist_id, "load concierge checklist item");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(row.as_ref().and_then(build_checklist_json))
}

pub(super) fn build_checklist_json(row: &sqlx::postgres::PgRow) -> Option<serde_json::Value> {
    Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "label": row.try_get::<String, _>("label").ok()?,
        "position": row.try_get::<i32, _>("position").unwrap_or_default(),
        "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or_default(),
        "completed_by": row.try_get::<Option<Uuid>, _>("completed_by").unwrap_or_default(),
        "completed_by_name": row.try_get::<Option<String>, _>("completed_by_name").unwrap_or_default(),
        "completed_at": format_datetime(row, "completed_at"),
        "created_by": row.try_get::<Uuid, _>("created_by").ok()?,
        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
        "created_at": format_datetime(row, "created_at"),
        "updated_at": format_datetime(row, "updated_at"),
    }))
}

pub(super) fn build_comment_json(row: &sqlx::postgres::PgRow) -> Option<serde_json::Value> {
    Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "body": row.try_get::<String, _>("body").ok()?,
        "created_by": row.try_get::<Uuid, _>("created_by").ok()?,
        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
        "created_at": format_datetime(row, "created_at"),
        "updated_at": format_datetime(row, "updated_at"),
        "edited_at": format_datetime(row, "edited_at"),
    }))
}
