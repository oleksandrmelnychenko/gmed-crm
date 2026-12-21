use super::*;

pub(super) async fn create_item<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateItemRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let assigned_to = match requested_assignee(&auth, body.assigned_to) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let fields = match validate_item_fields(
        &body.kind,
        &body.title,
        body.note.as_deref(),
        body.concierge_service_id,
        body.due_at.as_deref(),
        body.starts_at.as_deref(),
        body.ends_at.as_deref(),
        body.location.as_deref(),
        body.priority.as_deref().unwrap_or("normal"),
        body.reminder_at.as_deref(),
        body.task_audience.as_deref().unwrap_or("internal"),
        body.patient_id,
        body.provider_id,
        body.project_id,
        body.external_assignee_type.as_deref(),
        body.external_assignee_name.as_deref(),
        body.external_assignee_phone.as_deref(),
        body.external_assignee_email.as_deref(),
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Some(patient_id) = fields.patient_id
        && let Err(response) = ensure_task_patient_access(&state, &auth, patient_id, &deps).await
    {
        return response;
    }
    let purchase_limit = match parse_purchase_limit(body.purchase_limit.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut payload_fingerprint = create_item_payload_fingerprint(assigned_to, &fields);
    if let Some(limit) = purchase_limit {
        payload_fingerprint.push_str(&format!(":limit:{limit}"));
    }
    if let Some(parent_id) = body.parent_task_id {
        payload_fingerprint.push_str(&format!(":parent:{parent_id}"));
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge operational item transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(body.request_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %error, request_id = %body.request_id, "lock concierge operational create request");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let replay = match sqlx::query(
        r#"SELECT create_request.actor_id, create_request.task_id,
                  create_request.payload_fingerprint, task.assigned_to
           FROM concierge_operational_item_create_requests create_request
           JOIN tasks task ON task.id = create_request.task_id
           WHERE create_request.request_id = $1
           FOR SHARE OF task"#,
    )
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, request_id = %body.request_id, "load concierge operational create replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        if replay.try_get::<Uuid, _>("actor_id").ok() != Some(auth.user_id)
            || replay
                .try_get::<String, _>("payload_fingerprint")
                .ok()
                .as_deref()
                != Some(payload_fingerprint.as_str())
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let replayed_item_id = replay
            .try_get::<Uuid, _>("task_id")
            .unwrap_or_else(|_| Uuid::nil());
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, request_id = %body.request_id, "commit concierge operational create replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_item(&state, &auth, replayed_item_id, &deps).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
            Err(response) => response,
        };
    }
    if let Err(response) =
        validate_active_operational_assignee_in_transaction(&mut tx, auth.role, assigned_to).await
    {
        return response;
    }
    if let Some(service_id) = fields.concierge_service_id {
        if let Err(response) = ensure_service_assignment_in_transaction(
            &state,
            &mut tx,
            &auth,
            service_id,
            assigned_to,
            fields.patient_id,
            auth.role == Role::Ceo,
            &deps,
        )
        .await
        {
            return response;
        }
        if let Err(response) =
            ensure_service_not_converted_in_transaction(&mut tx, service_id, None).await
        {
            return response;
        }
    }
    if let Some(provider_id) = fields.provider_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
                .bind(provider_id)
                .fetch_one(&mut *tx)
                .await
                .unwrap_or(false);
        if !exists {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_id must reference a provider",
            );
        }
    }
    if let Some(project_id) = fields.project_id
        && let Err(response) = ensure_project_access_in_transaction(
            &mut tx,
            project_id,
            auth.user_id,
            auth.role == Role::Ceo,
            auth.role == Role::Concierge,
        )
        .await
    {
        return response;
    }
    if let Some(parent_id) = body.parent_task_id {
        let parent = match sqlx::query(
            "SELECT t.assigned_to, t.assigned_by, u.role AS creator_role, t.task_kind, t.status, t.archived_at FROM tasks t JOIN users u ON u.id = t.assigned_by WHERE t.id = $1 AND t.deleted_at IS NULL FOR UPDATE OF t",
        ).bind(parent_id).fetch_optional(&mut *tx).await {
            Ok(Some(parent)) => parent,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Parent task not found"),
            Err(error) => {
                tracing::error!(%error, "load parent task");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let parent_scope = match load_task_scope(&mut *tx, &auth, parent_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_collaborate_on_operational_item(
            &auth,
            parent.get("assigned_to"),
            parent.get("assigned_by"),
            parent.get::<String, _>("creator_role").as_str(),
            parent_scope,
        ) {
            return err(StatusCode::FORBIDDEN, "No access to parent task");
        }
        if parent.get::<String, _>("task_kind") != "task"
            || parent
                .get::<Option<DateTime<Utc>>, _>("archived_at")
                .is_some()
            || matches!(
                parent.get::<String, _>("status").as_str(),
                "completed" | "cancelled"
            )
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Parent must be an active task",
            );
        }
    }
    let validated_order_id = if let Some(order_id) = body.order_id {
        let order_row = sqlx::query("SELECT patient_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, %order_id, "validate task order_id");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            });
        let order_row = match order_row {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"),
            Err(resp) => return resp,
        };
        let order_patient_id: Option<Uuid> = order_row.try_get("patient_id").unwrap_or_default();
        if let (Some(task_pid), Some(ord_pid)) = (fields.patient_id, order_patient_id)
            && task_pid != ord_pid
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_id does not belong to patient_id",
            );
        }
        Some(order_id)
    } else if let Some(patient_id) = fields.patient_id {
        // No order named: a subtask follows its parent, and a task of a
        // patient with exactly one open order belongs to that order, so its
        // receipts land there without anybody choosing it again.
        match sqlx::query_scalar::<_, Uuid>(
            r#"WITH parent AS (
                   SELECT linked.id FROM tasks task
                   JOIN orders linked ON linked.id = task.order_id
                   WHERE task.id = $2 AND linked.patient_id = $1
               ), open_orders AS (
                   SELECT id FROM orders
                   WHERE patient_id = $1 AND status NOT IN ('cancelled', 'completed')
               )
               SELECT id FROM parent
               UNION ALL
               SELECT id FROM open_orders
               WHERE NOT EXISTS (SELECT 1 FROM parent)
                 AND (SELECT count(*) FROM open_orders) = 1
               LIMIT 1"#,
        )
        .bind(patient_id)
        .bind(body.parent_task_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, %patient_id, "derive the order of a patient task");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        None
    };

    let (validated_lead_id, effective_patient_id) = if let Some(lead_id) = body.lead_id {
        let lead_row = sqlx::query("SELECT converted_patient_id FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, %lead_id, "validate task lead_id");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            });
        let lead_row = match lead_row {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Lead not found"),
            Err(resp) => return resp,
        };
        let converted_patient_id: Option<Uuid> =
            lead_row.try_get("converted_patient_id").unwrap_or_default();
        (Some(lead_id), fields.patient_id.or(converted_patient_id))
    } else {
        (None, fields.patient_id)
    };

    let item_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO tasks (
               title, description, assigned_to, assigned_by, due_date, priority,
               task_scope, task_kind, concierge_service_id, starts_at, ends_at, location,
               reminder_at, task_audience, patient_id, provider_id, external_assignee_type,
               external_assignee_name, external_assignee_phone, external_assignee_email, project_id, parent_task_id, order_id, lead_id, purchase_limit
           ) VALUES ($1, $2, $3, $4, $5, $6, 'general', $7, $8, $9, $10, $11, $12,
                     $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24)
           RETURNING id"#,
    )
    .bind(&fields.title)
    .bind(fields.note.as_deref())
    .bind(assigned_to)
    .bind(auth.user_id)
    .bind(fields.due_at.as_ref())
    .bind(&fields.priority)
    .bind(&fields.kind)
    .bind(fields.concierge_service_id)
    .bind(fields.starts_at.as_ref())
    .bind(fields.ends_at.as_ref())
    .bind(fields.location.as_deref())
    .bind(fields.reminder_at.as_ref())
    .bind(&fields.task_audience)
    .bind(effective_patient_id)
    .bind(fields.provider_id)
    .bind(fields.external_assignee_type.as_deref())
    .bind(fields.external_assignee_name.as_deref())
    .bind(fields.external_assignee_phone.as_deref())
    .bind(fields.external_assignee_email.as_deref())
    .bind(fields.project_id)
    .bind(body.parent_task_id)
    .bind(validated_order_id)
    .bind(validated_lead_id)
    .bind(purchase_limit)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "create concierge operational item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'created', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "kind": fields.kind.as_str(),
        "status": "open",
        "parent_task_id": body.parent_task_id,
        "concierge_service_id": fields.concierge_service_id,
        "reminder_at": fields.reminder_at.as_ref().map(|value| value.to_rfc3339()),
        "task_audience": fields.task_audience.as_str(),
        "patient_id": fields.patient_id,
        "provider_id": fields.provider_id,
        "project_id": fields.project_id,
        "purchase_limit": purchase_limit.map(|value| value.to_string()),
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task creation history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_item_create_requests (
               request_id, actor_id, task_id, payload_fingerprint
           ) VALUES ($1, $2, $3, $4)"#,
    )
    .bind(body.request_id)
    .bind(auth.user_id)
    .bind(item_id)
    .bind(&payload_fingerprint)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, request_id = %body.request_id, item_id = %item_id, "persist concierge operational create request");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let assignment_notification = if assigned_to != auth.user_id {
        match insert_task_notification(
            &mut tx,
            assigned_to,
            "operational_task_assigned",
            "New task",
            &fields.title,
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
        tracing::error!(error = %error, item_id = %item_id, "commit concierge operational item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "create_concierge_operational_item",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "kind": fields.kind.as_str(),
            "concierge_service_id": fields.concierge_service_id,
        }),
    ));
    publish_operational_event(
        &state,
        &auth,
        "concierge_operational_item.created",
        item_id,
        assigned_to,
        &fields,
        "open",
    )
    .await;
    if let Some(notification) = assignment_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }

    match load_item(&state, &auth, item_id, &deps).await {
        Ok(Some(value)) => (StatusCode::CREATED, Json(value)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}

pub(super) async fn update_item<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<UpdateItemRequest>,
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
    let requested_patient_access = match body.patient_id {
        Some(patient_id) => {
            Some(ensure_task_patient_access(&state, &auth, patient_id, &deps).await)
        }
        None => None,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let existing = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.status, task.reminder_at,
                  task.concierge_service_id, task.patient_id,
                  task.title, task.due_date, task.starts_at, task.ends_at,
                  task.archived_at, task.purchase_limit,
                  task.updated_at, creator.role AS assigned_by_role,
                  EXISTS(SELECT 1 FROM tasks child WHERE child.parent_task_id = task.id AND child.deleted_at IS NULL) AS has_children
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge operational item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let existing_assignee = existing
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let existing_status = existing.try_get::<String, _>("status").unwrap_or_default();
    let existing_reminder_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("reminder_at")
        .unwrap_or_default();
    let existing_service_id = existing
        .try_get::<Option<Uuid>, _>("concierge_service_id")
        .unwrap_or_default();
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
    if !can_mutate_operational_item(&auth, assigned_by, &assigned_by_role, scope) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can change this task",
        );
    }
    if body.kind == "event" && existing.get::<bool, _>("has_children") {
        return err(
            StatusCode::CONFLICT,
            "Task with children cannot be converted to an event",
        );
    }
    if existing
        .try_get::<Option<DateTime<Utc>>, _>("archived_at")
        .unwrap_or_default()
        .is_some()
    {
        return err(
            StatusCode::CONFLICT,
            "Restore the archived task before editing it",
        );
    }
    if existing.try_get::<DateTime<Utc>, _>("updated_at").ok() != Some(expected_updated_at) {
        return err(
            StatusCode::CONFLICT,
            "Operational item was changed by another user",
        );
    }
    if existing_status != body.status
        && !is_allowed_status_transition(&existing_status, &body.status, true)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid task status transition",
        );
    }
    let requested_assignee = body.assigned_to.or(Some(existing_assignee));
    let assigned_to = match resolve_assignee(&state, &auth, requested_assignee).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let fields = match validate_item_fields(
        &body.kind,
        &body.title,
        body.note.as_deref(),
        body.concierge_service_id,
        body.due_at.as_deref(),
        body.starts_at.as_deref(),
        body.ends_at.as_deref(),
        body.location.as_deref(),
        &body.priority,
        body.reminder_at.as_deref(),
        body.task_audience.as_deref().unwrap_or("internal"),
        body.patient_id,
        body.provider_id,
        body.project_id,
        body.external_assignee_type.as_deref(),
        body.external_assignee_name.as_deref(),
        body.external_assignee_phone.as_deref(),
        body.external_assignee_email.as_deref(),
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Some(service_id) = fields.concierge_service_id {
        if let Err(response) = ensure_service_assignment_in_transaction(
            &state,
            &mut tx,
            &auth,
            service_id,
            assigned_to,
            fields.patient_id,
            existing_service_id == Some(service_id),
            &deps,
        )
        .await
        {
            return response;
        }
        if let Err(response) =
            ensure_service_not_converted_in_transaction(&mut tx, service_id, Some(item_id)).await
        {
            return response;
        }
    }
    let existing_patient_id = existing
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if fields.patient_id != existing_patient_id
        && let Some(Err(response)) = requested_patient_access
    {
        return response;
    }
    if let Some(provider_id) = fields.provider_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
                .bind(provider_id)
                .fetch_one(&mut *tx)
                .await
                .unwrap_or(false);
        if !exists {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_id must reference a provider",
            );
        }
    }

    if let Some(project_id) = fields.project_id
        && let Err(response) = ensure_project_access_in_transaction(
            &mut tx,
            project_id,
            auth.user_id,
            auth.role == Role::Ceo,
            auth.role == Role::Concierge,
        )
        .await
    {
        return response;
    }

    if existing_status != body.status
        && matches!(body.status.as_str(), "completed" | "cancelled")
        && let Err(response) = ensure_no_open_translation_request_in_tx(&mut tx, item_id).await
    {
        return response;
    }
    if let Err(response) =
        ensure_billed_service_stays_completed(&mut tx, item_id, &existing_status, &body.status)
            .await
    {
        return response;
    }
    if existing_status != body.status
        && let Err(response) = crate::concierge_service_tasks::prepare_task_status_change(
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
    let service_before = if existing_status != body.status {
        match load_linked_service_row(&mut *tx, item_id).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "load linked concierge service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        None
    };
    let previous_purchase_limit = existing
        .try_get::<Option<Decimal>, _>("purchase_limit")
        .unwrap_or_default();
    let purchase_limit = match &body.purchase_limit {
        Some(value) => match parse_purchase_limit(value.as_deref()) {
            Ok(value) => value,
            Err(response) => return response,
        },
        None => previous_purchase_limit,
    };
    let previous_title = existing.try_get::<String, _>("title").unwrap_or_default();
    let previous_due_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("due_date")
        .unwrap_or_default();
    let previous_starts_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("starts_at")
        .unwrap_or_default();
    let previous_ends_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("ends_at")
        .unwrap_or_default();
    let result = sqlx::query(
        r#"UPDATE tasks
           SET title = $2,
               description = $3,
               assigned_to = $4,
               due_date = $5,
               priority = $6,
               status = $7,
               completed_at = CASE WHEN $7 = 'completed' THEN COALESCE(completed_at, now()) ELSE NULL END,
               task_kind = $8,
               concierge_service_id = $9,
               starts_at = $10,
               ends_at = $11,
               location = $12,
               reminder_sent_at = CASE
                   WHEN reminder_at IS DISTINCT FROM $13 THEN NULL
                   ELSE reminder_sent_at
               END,
               reminder_at = $13,
               task_audience = $14,
               patient_id = $15,
               provider_id = $16,
               external_assignee_type = $17,
               external_assignee_name = $18,
               external_assignee_phone = $19,
               external_assignee_email = $20,
               project_id = $21,
               purchase_limit = $22,
               updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(&fields.title)
    .bind(fields.note.as_deref())
    .bind(assigned_to)
    .bind(fields.due_at.as_ref())
    .bind(&fields.priority)
    .bind(&body.status)
    .bind(&fields.kind)
    .bind(fields.concierge_service_id)
    .bind(fields.starts_at.as_ref())
    .bind(fields.ends_at.as_ref())
    .bind(fields.location.as_deref())
    .bind(fields.reminder_at.as_ref())
    .bind(&fields.task_audience)
    .bind(fields.patient_id)
    .bind(fields.provider_id)
    .bind(fields.external_assignee_type.as_deref())
    .bind(fields.external_assignee_name.as_deref())
    .bind(fields.external_assignee_phone.as_deref())
    .bind(fields.external_assignee_email.as_deref())
    .bind(fields.project_id)
    .bind(purchase_limit)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            if let Some(response) = recommendation_task_conflict_response(&error) {
                return response;
            }
            if let Some(response) =
                crate::concierge_service_tasks::service_state_error_response(&error)
            {
                return response;
            }
            tracing::error!(error = %error, item_id = %item_id, "update concierge operational item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let event_type = if existing_assignee != assigned_to {
        "reassigned"
    } else if existing_status != body.status {
        "status_changed"
    } else if existing_reminder_at != fields.reminder_at {
        "reminder_changed"
    } else {
        "updated"
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, payload
           ) VALUES ($1, $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(event_type)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "previous_assigned_to": existing_assignee,
        "kind": fields.kind.as_str(),
        "status": body.status.as_str(),
        "previous_status": existing_status,
        "concierge_service_id": fields.concierge_service_id,
        "reminder_at": fields.reminder_at.as_ref().map(|value| value.to_rfc3339()),
        "previous_reminder_at": existing_reminder_at.map(|value| value.to_rfc3339()),
        "title": fields.title.as_str(),
        "previous_title": previous_title,
        "purchase_limit": purchase_limit.map(|value| value.to_string()),
        "previous_purchase_limit": previous_purchase_limit.map(|value| value.to_string()),
        "due_at": fields.due_at.map(|value| value.to_rfc3339()),
        "previous_due_at": previous_due_at.map(|value| value.to_rfc3339()),
        "starts_at": fields.starts_at.map(|value| value.to_rfc3339()),
        "previous_starts_at": previous_starts_at.map(|value| value.to_rfc3339()),
        "ends_at": fields.ends_at.map(|value| value.to_rfc3339()),
        "previous_ends_at": previous_ends_at.map(|value| value.to_rfc3339()),
        "task_audience": fields.task_audience.as_str(),
        "patient_id": fields.patient_id,
        "provider_id": fields.provider_id,
        "project_id": fields.project_id,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task update history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_changes = match sync_linked_checklist_items(
        &mut tx,
        item_id,
        &existing_status,
        &body.status,
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reassignment_notification =
        if existing_assignee != assigned_to && assigned_to != auth.user_id {
            match insert_task_notification(
                &mut tx,
                assigned_to,
                "operational_task_assigned",
                "New task",
                &fields.title,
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
    let creator_notified_as_assignee =
        reassignment_notification.is_some() && assigned_to == assigned_by;
    let creator_notification = if auth.user_id != assigned_by && !creator_notified_as_assignee {
        let (title, params) = if existing_status != body.status {
            (
                "Task status changed",
                Some(status_notification_params(&existing_status, &body.status)),
            )
        } else {
            ("Task updated", None)
        };
        match insert_task_notification_with_params(
            &mut tx,
            assigned_by,
            "operational_task_updated",
            title,
            &fields.title,
            item_id,
            params,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    let assignee_status_notification = match assignee_notice(&existing_status, &body.status) {
        Some((kind, notice))
            if existing_status != body.status
                && existing_assignee == assigned_to
                && auth.user_id != assigned_to
                && assigned_to != assigned_by =>
        {
            match insert_task_notification_with_params(
                &mut tx,
                assigned_to,
                kind,
                notice,
                &fields.title,
                item_id,
                Some(status_notification_params(&existing_status, &body.status)),
            )
            .await
            {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        }
        _ => None,
    };
    let cancelled_slot = if existing_status != body.status && body.status == "cancelled" {
        match cancel_slot_of_task_service_in_tx(&mut tx, item_id, auth.user_id, &deps).await {
            Ok(value) => value,
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    crate::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    deps.publish_cancelled_service_slot(&state, auth.user_id, cancelled_slot)
        .await;
    state.audit_sender.try_send(audit::domain_event(
        "update_concierge_operational_item",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "kind": fields.kind.as_str(),
            "status": body.status.as_str(),
            "concierge_service_id": fields.concierge_service_id,
        }),
    ));
    publish_operational_event_with_previous_assignee(
        &state,
        &auth,
        "concierge_operational_item.updated",
        item_id,
        assigned_to,
        (existing_assignee != assigned_to).then_some(existing_assignee),
        &fields,
        &body.status,
    )
    .await;
    if let Some(notification) = reassignment_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    if let Some(notification) = assignee_status_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    notify_patient_after_service_task_move(&state, service_before, item_id, auth.user_id).await;

    match load_item(&state, &auth, item_id, &deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}
