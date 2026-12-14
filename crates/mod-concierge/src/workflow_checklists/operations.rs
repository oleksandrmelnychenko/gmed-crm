use super::*;

pub(super) fn require_workflow_view_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ])
}

pub(super) fn require_workflow_read_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if auth.role == Role::CeoAssistant {
        return Ok(());
    }
    require_workflow_view_role(auth)
}

pub(super) fn require_workflow_manage_role(
    auth: &AuthUser,
) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::ServicesEdit)
}

pub(super) fn require_order_workflow_access<D: WorkflowChecklistsDeps>(
    auth: &AuthUser,
    deps: &D,
) -> Result<(), axum::response::Response> {
    if deps.reads_full_orders(auth) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn ensure_patient_scope_visible<D: WorkflowChecklistsDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(());
    }
    if access::requires_patient_assignment(auth.role) {
        let assigned = access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate workflow patient assignment");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate workflow access",
                )
            })?;
        if !assigned {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }

    if deps.has_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn ensure_patient_scope_changeable<D: WorkflowChecklistsDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    ensure_patient_scope_visible(state, auth, patient_id, deps).await?;
    if deps
        .patient_denied_by_explicit_rule(state, auth, patient_id, true)
        .await?
    {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

pub(super) async fn load_patient_scope_context(
    state: &AppState,
    patient_id: Uuid,
) -> Result<ScopeContext, axum::response::Response> {
    let row = sqlx::query("SELECT created_by FROM patients WHERE id = $1")
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to load patient workflow context");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load workflow context",
            )
        })?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    };

    let created_by: Uuid = row.try_get("created_by").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode workflow context",
        )
    })?;

    Ok(ScopeContext {
        patient_id,
        order_id: None,
        created_by,
        phase: None,
    })
}

pub(super) async fn load_order_scope_context(
    state: &AppState,
    order_id: Uuid,
) -> Result<ScopeContext, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                  o.created_by, o.phase
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "Failed to load order workflow context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load workflow context",
        )
    })?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode workflow context",
            )
        })?
        .ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be linked to a patient before using its workflow checklist",
            )
        })?;

    Ok(ScopeContext {
        patient_id,
        order_id: Some(order_id),
        created_by: row.try_get("created_by").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode workflow context",
            )
        })?,
        phase: Some(row.try_get::<String, _>("phase").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode workflow context",
            )
        })?),
    })
}

pub(super) fn order_phase_rank(phase: &str) -> i32 {
    match phase {
        "discovery" => 1,
        "intake" => 2,
        "execution" => 3,
        "closure" => 4,
        "followup" => 5,
        _ => 0,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn ensure_template_item(
    state: &AppState,
    scope: WorkflowScope,
    scope_id: Uuid,
    context: &ScopeContext,
    template: WorkflowTemplateItem,
    fallback_user_id: Option<Uuid>,
    stage_passed: bool,
) -> Result<(), axum::response::Response> {
    let preferred_owner = fallback_user_id.or(Some(context.created_by));
    let owner_user_id = resolve_default_assignee(
        state,
        context.patient_id,
        template.owner_role,
        preferred_owner,
    )
    .await?;
    let due_date = Utc::now() + Duration::days(template.due_days);

    let row = sqlx::query(
        r#"INSERT INTO workflow_checklist_items (
                scope_type, scope_id, patient_id, order_id, checklist_key, item_key, item_text,
                owner_role, owner_user_id, created_by, priority, due_date, sort_order, metadata,
                is_completed, not_required, not_required_reason, completed_at
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11, $12, $13, $14::jsonb,
                $15, $15, CASE WHEN $15 THEN 'phase_passed' END, CASE WHEN $15 THEN now() END
           )
           ON CONFLICT (scope_type, scope_id, checklist_key, item_key)
           DO UPDATE SET updated_at = workflow_checklist_items.updated_at
           RETURNING id, linked_task_id, is_completed, owner_user_id"#,
    )
    .bind(scope.as_str())
    .bind(scope_id)
    .bind(context.patient_id)
    .bind(context.order_id)
    .bind(template.checklist_key)
    .bind(template.item_key)
    .bind(template.item_text)
    .bind(template.owner_role)
    .bind(owner_user_id)
    .bind(context.created_by)
    .bind(template.priority)
    .bind(due_date)
    .bind(template.sort_order)
    .bind(json!({
        "template": true,
        "phase": template.phase,
    }))
    .bind(stage_passed)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, scope = scope.as_str(), scope_id = %scope_id, "Failed to upsert workflow template item");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to seed workflow checklist",
        )
    })?;

    let checklist_item_id: Uuid = row.try_get("id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to seed workflow checklist",
        )
    })?;
    let linked_task_id: Option<Uuid> = row.try_get("linked_task_id").unwrap_or_default();
    let is_completed: bool = row.try_get("is_completed").unwrap_or(false);

    if linked_task_id.is_none() && !is_completed {
        let assignee = row
            .try_get::<Option<Uuid>, _>("owner_user_id")
            .unwrap_or_default()
            .or(owner_user_id)
            .unwrap_or(context.created_by);
        let task_id = insert_workflow_task(
            state,
            scope,
            context,
            WorkflowTaskDraft {
                item_text: template.item_text,
                assigned_to: assignee,
                assigned_by: context.created_by,
                priority: template.priority,
                due_date: Some(due_date),
            },
        )
        .await?;

        sqlx::query("UPDATE workflow_checklist_items SET linked_task_id = $2 WHERE id = $1")
            .bind(checklist_item_id)
            .bind(task_id)
            .execute(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, checklist_item_id = %checklist_item_id, "Failed to link workflow task");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to seed workflow checklist",
                )
            })?;
    }

    Ok(())
}

pub(super) async fn create_custom_workflow_item(
    state: &AppState,
    auth: &AuthUser,
    scope: WorkflowScope,
    scope_id: Uuid,
    context: ScopeContext,
    body: AddWorkflowChecklistItemRequest,
) -> axum::response::Response {
    let item_text = body.item_text.trim();
    if item_text.is_empty() || item_text.chars().count() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Checklist item text is required (max 255)",
        );
    }

    let priority = body.priority.unwrap_or_else(|| "normal".to_string());
    if !matches!(priority.as_str(), "low" | "normal" | "high" | "urgent") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid priority");
    }

    let due_date = match body.due_date.as_deref() {
        Some(value) if !value.trim().is_empty() => {
            match chrono::DateTime::parse_from_rfc3339(value) {
                Ok(value) => Some(value.with_timezone(&Utc)),
                Err(_) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid due_date (RFC3339)",
                    );
                }
            }
        }
        _ => None,
    };

    let owner_user_id =
        match resolve_requested_assignee(state, auth, context.patient_id, body.owner_user_id).await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let owner_role = match owner_user_role(state, owner_user_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let checklist_key = match scope {
        WorkflowScope::Patient => "patient_custom",
        WorkflowScope::Order => "order_custom",
    };
    let sort_order = match next_sort_order(state, scope, scope_id, checklist_key).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let item_key = format!("custom-{}", Uuid::new_v4().simple());

    let row = match sqlx::query(
        r#"INSERT INTO workflow_checklist_items (
                scope_type, scope_id, patient_id, order_id, checklist_key, item_key, item_text,
                owner_role, owner_user_id, created_by, priority, due_date, sort_order, metadata
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11, $12, $13, $14::jsonb
           )
           RETURNING id"#,
    )
    .bind(scope.as_str())
    .bind(scope_id)
    .bind(context.patient_id)
    .bind(context.order_id)
    .bind(checklist_key)
    .bind(item_key)
    .bind(item_text)
    .bind(owner_role)
    .bind(owner_user_id)
    .bind(auth.user_id)
    .bind(priority.as_str())
    .bind(due_date)
    .bind(sort_order)
    .bind(json!({
        "custom": true,
    }))
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, scope = scope.as_str(), scope_id = %scope_id, "Failed to create custom workflow item");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create checklist item",
            );
        }
    };

    let checklist_item_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create checklist item",
            );
        }
    };
    let task_id = match insert_workflow_task(
        state,
        scope,
        &context,
        WorkflowTaskDraft {
            item_text,
            assigned_to: owner_user_id,
            assigned_by: auth.user_id,
            priority: &priority,
            due_date,
        },
    )
    .await
    {
        Ok(task_id) => task_id,
        Err(resp) => return resp,
    };

    if let Err(e) =
        sqlx::query("UPDATE workflow_checklist_items SET linked_task_id = $2 WHERE id = $1")
            .bind(checklist_item_id)
            .bind(task_id)
            .execute(&state.db)
            .await
    {
        tracing::error!(error = %e, checklist_item_id = %checklist_item_id, "Failed to link custom workflow task");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create checklist item",
        );
    }

    let assigned_notification_id = if owner_user_id != auth.user_id {
        match sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               VALUES ($1, 'operational_task_assigned', 'New task', $2, 'concierge_task', $3)
               RETURNING id"#,
        )
        .bind(owner_user_id)
        .bind(item_text)
        .bind(task_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::error!(error = %e, checklist_item_id = %checklist_item_id, task_id = %task_id, "Failed to notify assignee of custom workflow checklist item");
                None
            }
        }
    } else {
        None
    };

    state.audit_sender.try_send(audit::domain_event(
        "workflow_checklist_item_created",
        Some(auth.user_id),
        "patient",
        Some(context.patient_id),
        json!({
            "scope_type": scope.as_str(),
            "scope_id": scope_id,
            "order_id": context.order_id,
            "checklist_item_id": checklist_item_id,
            "task_id": task_id,
            "item_text": item_text,
        }),
    ));

    realtime::publish_workflow_checklist_event(
        state,
        Some(auth.user_id),
        "workflow_checklist_item.created",
        checklist_item_id,
        json!({
            "scope_type": scope.as_str(),
            "scope_id": scope_id,
            "order_id": context.order_id,
            "checklist_item_id": checklist_item_id,
            "task_id": task_id,
            "item_text": item_text,
        }),
    )
    .await;
    realtime::publish_task_event(
        state,
        Some(auth.user_id),
        "task.created",
        task_id,
        json!({
            "source": "workflow_checklist",
            "scope_type": scope.as_str(),
            "scope_id": scope_id,
            "order_id": context.order_id,
            "checklist_item_id": checklist_item_id,
            "item_text": item_text,
        }),
    )
    .await;
    if let Some(notification_id) = assigned_notification_id {
        realtime::publish_notification_event(
            state,
            owner_user_id,
            "notification.created",
            Some(notification_id),
            json!({ "entity_type": "concierge_task", "entity_id": task_id }),
        )
        .await;
    }

    (
        StatusCode::CREATED,
        Json(json!({
            "id": checklist_item_id,
            "task_id": task_id,
        })),
    )
        .into_response()
}

pub(super) async fn complete_workflow_item(
    state: &AppState,
    auth: &AuthUser,
    scope: WorkflowScope,
    scope_id: Uuid,
    item_id: Uuid,
) -> axum::response::Response {
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, item_id = %item_id, "Failed to begin checklist completion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update checklist item",
            );
        }
    };
    let row = match sqlx::query(
        r#"SELECT patient_id, order_id, owner_user_id, owner_role, linked_task_id, is_completed,
                  not_required, item_text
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
        Err(e) => {
            tracing::error!(error = %e, item_id = %item_id, "Failed to load workflow checklist item");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update checklist item",
            );
        }
    };

    let owner_user_id: Option<Uuid> = row.try_get("owner_user_id").unwrap_or_default();
    let owner_role: String = row.try_get("owner_role").unwrap_or_default();
    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update checklist item",
            );
        }
    };
    let order_id: Option<Uuid> = row.try_get("order_id").unwrap_or_default();
    let is_completed: bool = row.try_get("is_completed").unwrap_or(false);

    if !can_complete_workflow_item(auth, owner_user_id, owner_role.as_str()) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if row.try_get::<bool, _>("not_required").unwrap_or(false) {
        return err(
            StatusCode::CONFLICT,
            "The checklist item is marked as not required; reopen it first",
        );
    }
    if is_completed {
        return Json(json!({ "ok": true })).into_response();
    }

    let linked_task_id: Option<Uuid> = row.try_get("linked_task_id").unwrap_or_default();
    let locked_task = if let Some(linked_task_id) = linked_task_id {
        match sqlx::query_as::<_, (String, Uuid, Uuid, String, String)>(
            r#"SELECT task.status, task.assigned_to, task.assigned_by, task.title,
                      creator.role AS assigned_by_role
               FROM tasks task
               JOIN users creator ON creator.id = task.assigned_by
               WHERE task.id = $1
                 AND task.deleted_at IS NULL
                 AND task.archived_at IS NULL
               FOR UPDATE OF task"#,
        )
        .bind(linked_task_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, item_id = %item_id, task_id = %linked_task_id, "Failed to lock checklist task");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update checklist item",
                );
            }
        }
    } else {
        None
    };

    if let (
        Some(linked_task_id),
        Some((previous_status, assigned_to, assigned_by, title, assigned_by_role)),
    ) = (linked_task_id, locked_task.as_ref())
        && !matches!(previous_status.as_str(), "completed" | "cancelled")
    {
        let can_review_task = auth.user_id == *assigned_by
            || crate::concierge_operational_items::can_manage_operational_role(
                auth.role,
                assigned_by_role,
            );
        if !can_review_task {
            let mut review_notification_id: Option<Uuid> = None;
            let moved_to_review = previous_status != "review";
            if moved_to_review {
                let failed = |e: sqlx::Error| {
                    tracing::error!(error = %e, item_id = %item_id, task_id = %linked_task_id, "Failed to submit checklist task for review");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update checklist item",
                    )
                };
                if let Err(e) = sqlx::query(
                    r#"UPDATE tasks
                       SET status = 'review',
                           completed_at = NULL,
                           updated_at = now()
                       WHERE id = $1"#,
                )
                .bind(linked_task_id)
                .execute(&mut *tx)
                .await
                {
                    return failed(e);
                }
                if let Err(e) = sqlx::query(
                    r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
                       VALUES ($1, 'status_changed', $2, $3)"#,
                )
                .bind(linked_task_id)
                .bind(auth.user_id)
                .bind(json!({
                    "assigned_to": assigned_to,
                    "status": "review",
                    "previous_status": previous_status,
                    "reason": "checklist_item_submitted_for_review",
                    "checklist_item_id": item_id,
                }))
                .execute(&mut *tx)
                .await
                {
                    return failed(e);
                }
                if *assigned_by != auth.user_id {
                    match sqlx::query_scalar::<_, Uuid>(
                        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
                           VALUES ($1, 'operational_task_updated', 'Task status changed', $2, 'concierge_task', $3, $4)
                           RETURNING id"#,
                    )
                    .bind(*assigned_by)
                    .bind(title)
                    .bind(linked_task_id)
                    .bind(json!({
                        "previous_status": previous_status,
                        "status": "review",
                    }))
                    .fetch_one(&mut *tx)
                    .await
                    {
                        Ok(id) => review_notification_id = Some(id),
                        Err(e) => return failed(e),
                    }
                }
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, item_id = %item_id, "Failed to commit checklist review submission");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update checklist item",
                );
            }
            if let Some(notification_id) = review_notification_id {
                realtime::publish_notification_event(
                    state,
                    *assigned_by,
                    "notification.created",
                    Some(notification_id),
                    json!({ "entity_type": "concierge_task", "entity_id": linked_task_id }),
                )
                .await;
            }
            if moved_to_review {
                realtime::publish_task_event(
                    state,
                    Some(auth.user_id),
                    "task.status_changed",
                    linked_task_id,
                    json!({
                        "status": "review",
                        "source": "workflow_checklist",
                        "scope_type": scope.as_str(),
                        "scope_id": scope_id,
                        "order_id": order_id,
                        "checklist_item_id": item_id,
                    }),
                )
                .await;
                realtime::publish_concierge_operational_task_event(
                    state,
                    Some(auth.user_id),
                    "concierge_operational_item.updated",
                    linked_task_id,
                    *assigned_to,
                    json!({
                        "assigned_to": assigned_to,
                        "status": "review",
                        "previous_status": previous_status,
                        "checklist_item_id": item_id,
                    }),
                )
                .await;
            }
            return Json(json!({
                "ok": true,
                "status": "review",
                "submitted_for_review": true,
            }))
            .into_response();
        }
    }

    if let Err(e) = sqlx::query(
        r#"UPDATE workflow_checklist_items
           SET is_completed = true, completed_by = $2, completed_at = now(), updated_at = now()
           WHERE id = $1"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, item_id = %item_id, "Failed to complete workflow checklist item");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update checklist item",
        );
    }

    let mut completed_task: Option<(Uuid, Option<Uuid>)> = None;
    if let (Some(linked_task_id), Some((previous_status, assigned_to, assigned_by, title, _))) =
        (linked_task_id, locked_task)
        && !matches!(previous_status.as_str(), "completed" | "cancelled")
    {
        let failed = |e: sqlx::Error| {
            tracing::error!(error = %e, item_id = %item_id, task_id = %linked_task_id, "Failed to complete checklist task");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update checklist item",
            )
        };
        if let Err(e) = sqlx::query(
            r#"UPDATE tasks
               SET status = 'completed',
                   completed_at = COALESCE(completed_at, now()),
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(linked_task_id)
        .execute(&mut *tx)
        .await
        {
            return failed(e);
        }
        if let Err(e) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(linked_task_id)
        .bind(auth.user_id)
        .bind(json!({
            "assigned_to": assigned_to,
            "status": "completed",
            "previous_status": previous_status,
            "reason": "checklist_item_completed",
            "checklist_item_id": item_id,
        }))
        .execute(&mut *tx)
        .await
        {
            return failed(e);
        }
        let notification_id = if assigned_by != auth.user_id {
            match sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, 'operational_task_updated', 'Task status changed', $2, 'concierge_task', $3)
                   RETURNING id"#,
            )
            .bind(assigned_by)
            .bind(&title)
            .bind(linked_task_id)
            .fetch_one(&mut *tx)
            .await
            {
                Ok(id) => Some(id),
                Err(e) => return failed(e),
            }
        } else {
            None
        };
        completed_task = Some((assigned_by, notification_id));
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, item_id = %item_id, "Failed to commit checklist completion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update checklist item",
        );
    }
    if let (Some(task_id), Some((author_id, Some(notification_id)))) =
        (linked_task_id, completed_task)
    {
        realtime::publish_notification_event(
            state,
            author_id,
            "notification.created",
            Some(notification_id),
            json!({ "entity_type": "concierge_task", "entity_id": task_id }),
        )
        .await;
    }

    state.audit_sender.try_send(audit::domain_event(
        "workflow_checklist_item_completed",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "scope_type": scope.as_str(),
            "scope_id": scope_id,
            "order_id": order_id,
            "checklist_item_id": item_id,
            "task_id": linked_task_id,
            "item_text": row.try_get::<String, _>("item_text").unwrap_or_default(),
        }),
    ));

    realtime::publish_workflow_checklist_event(
        state,
        Some(auth.user_id),
        "workflow_checklist_item.completed",
        item_id,
        json!({
            "scope_type": scope.as_str(),
            "scope_id": scope_id,
            "order_id": order_id,
            "checklist_item_id": item_id,
            "task_id": linked_task_id,
            "item_text": row.try_get::<String, _>("item_text").unwrap_or_default(),
        }),
    )
    .await;
    if let (Some(linked_task_id), Some(_)) = (linked_task_id, completed_task) {
        realtime::publish_task_event(
            state,
            Some(auth.user_id),
            "task.status_changed",
            linked_task_id,
            json!({
                "status": "completed",
                "source": "workflow_checklist",
                "scope_type": scope.as_str(),
                "scope_id": scope_id,
                "order_id": order_id,
                "checklist_item_id": item_id,
            }),
        )
        .await;
    }

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn list_workflow_scope(
    state: &AppState,
    scope: WorkflowScope,
    scope_id: Uuid,
) -> axum::response::Response {
    let rows = match sqlx::query(
        r#"SELECT w.id, w.checklist_key, w.item_key, w.item_text, w.owner_role, w.owner_user_id,
                  owner.name AS owner_name, owner.role AS owner_user_role,
                  w.priority, w.due_date, w.linked_task_id, t.status AS linked_task_status,
                  (t.deleted_at IS NOT NULL) AS linked_task_deleted,
                  w.is_completed, w.not_required, w.not_required_reason, w.completed_at,
                  completer.name AS completed_by_name,
                  w.sort_order, w.metadata, w.created_at
           FROM workflow_checklist_items w
           LEFT JOIN users owner ON owner.id = w.owner_user_id
           LEFT JOIN users completer ON completer.id = w.completed_by
           LEFT JOIN tasks t ON t.id = w.linked_task_id
           WHERE w.scope_type = $1
             AND w.scope_id = $2
           ORDER BY
             CASE w.checklist_key
               WHEN 'patient_intake' THEN 1
               WHEN 'patient_custom' THEN 2
               WHEN 'order_discovery' THEN 10
               WHEN 'order_intake' THEN 20
               WHEN 'order_execution' THEN 30
               WHEN 'order_closure' THEN 40
               WHEN 'order_followup' THEN 50
               WHEN 'order_custom' THEN 60
               ELSE 99
             END,
             w.sort_order,
             w.created_at"#,
    )
    .bind(scope.as_str())
    .bind(scope_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, scope = scope.as_str(), scope_id = %scope_id, "Failed to list workflow checklist");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load workflow checklist",
            );
        }
    };

    let open_count = rows
        .iter()
        .filter(|row| !row.try_get::<bool, _>("is_completed").unwrap_or(false))
        .count();
    let not_required_count = rows
        .iter()
        .filter(|row| row.try_get::<bool, _>("not_required").unwrap_or(false))
        .count();
    let completed_count = rows
        .len()
        .saturating_sub(open_count)
        .saturating_sub(not_required_count);
    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "checklist_key": row.try_get::<String, _>("checklist_key").unwrap_or_default(),
                "item_key": row.try_get::<String, _>("item_key").unwrap_or_default(),
                "item_text": row.try_get::<String, _>("item_text").unwrap_or_default(),
                "owner_role": row.try_get::<String, _>("owner_role").unwrap_or_default(),
                "owner_user_id": row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default(),
                "owner_name": row.try_get::<Option<String>, _>("owner_name").unwrap_or_default(),
                "owner_user_role": row.try_get::<Option<String>, _>("owner_user_role").unwrap_or_default(),
                "priority": row.try_get::<String, _>("priority").unwrap_or_else(|_| "normal".to_string()),
                "due_date": row.try_get::<Option<chrono::DateTime<Utc>>, _>("due_date").unwrap_or_default().map(|value| value.to_rfc3339()),
                "linked_task_id": row.try_get::<Option<Uuid>, _>("linked_task_id").unwrap_or_default(),
                "linked_task_status": row.try_get::<Option<String>, _>("linked_task_status").unwrap_or_default(),
                "linked_task_deleted": row.try_get::<Option<bool>, _>("linked_task_deleted").unwrap_or_default().unwrap_or(false),
                "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or(false),
                "not_required": row.try_get::<bool, _>("not_required").unwrap_or(false),
                "not_required_reason": row.try_get::<Option<String>, _>("not_required_reason").unwrap_or_default(),
                "completed_at": row.try_get::<Option<chrono::DateTime<Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "completed_by_name": row.try_get::<Option<String>, _>("completed_by_name").unwrap_or_default(),
                "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
                "metadata": row.try_get::<Value, _>("metadata").unwrap_or_else(|_| json!({})),
                "created_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    Json(json!({
        "scope_type": scope.as_str(),
        "scope_id": scope_id,
        "open_count": open_count,
        "completed_count": completed_count,
        "not_required_count": not_required_count,
        "items": items,
    }))
    .into_response()
}

pub(super) async fn resolve_default_assignee(
    state: &AppState,
    patient_id: Uuid,
    owner_role: &str,
    fallback_user_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT pa.user_id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = $2
           ORDER BY pa.assigned_at
           LIMIT 1"#,
    )
    .bind(patient_id)
    .bind(owner_role)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, owner_role = owner_role, "Failed to resolve workflow assignee");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve workflow assignee",
        )
    })?;

    if let Some(row) = row {
        let user_id: Uuid = row.try_get("user_id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve workflow assignee",
            )
        })?;
        return Ok(Some(user_id));
    }

    Ok(fallback_user_id)
}

pub(super) fn can_assign_workflow_checklist_role(actor_role: Role, target_role: &str) -> bool {
    match actor_role {
        Role::Ceo => target_role != "patient",
        Role::PatientManager => !matches!(target_role, "patient" | "ceo" | "ceo_assistant"),
        Role::Concierge => target_role == "concierge",
        _ => false,
    }
}

pub(super) async fn resolve_requested_assignee(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    requested_user_id: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    let Some(requested_user_id) = requested_user_id else {
        return Ok(auth.user_id);
    };

    let row = sqlx::query(
        r#"SELECT u.id, u.role::text AS role
           FROM users u
           WHERE u.id = $2
             AND u.is_active = true
             AND u.role::text <> 'patient'
             AND (u.role::text = 'billing'
                  OR EXISTS (
                      SELECT 1 FROM patient_assignments pa
                      WHERE pa.patient_id = $1
                        AND pa.user_id = u.id
                        AND pa.revoked_at IS NULL))"#,
    )
    .bind(patient_id)
    .bind(requested_user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, requested_user_id = %requested_user_id, "Failed to validate workflow assignee");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate workflow assignee",
        )
    })?;

    if let Some(row) = row {
        let target_role: String = row.try_get("role").unwrap_or_default();
        if requested_user_id != auth.user_id
            && !can_assign_workflow_checklist_role(auth.role, &target_role)
        {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Workflow checklist items cannot be assigned to a higher role",
            ));
        }
        Ok(requested_user_id)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Workflow assignee must be a member of staff actively linked to the patient, or billing",
        ))
    }
}

pub(super) async fn owner_user_role(
    state: &AppState,
    user_id: Uuid,
) -> Result<String, axum::response::Response> {
    let row = sqlx::query("SELECT role FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "Failed to resolve workflow owner role");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve workflow assignee",
            )
        })?;

    Ok(row
        .and_then(|row| row.try_get::<String, _>("role").ok())
        .unwrap_or_else(|| "patient_manager".to_string()))
}

pub(super) async fn next_sort_order(
    state: &AppState,
    scope: WorkflowScope,
    scope_id: Uuid,
    checklist_key: &str,
) -> Result<i32, axum::response::Response> {
    let value = sqlx::query_scalar::<_, Option<i32>>(
        r#"SELECT MAX(sort_order)
           FROM workflow_checklist_items
           WHERE scope_type = $1
             AND scope_id = $2
             AND checklist_key = $3"#,
    )
    .bind(scope.as_str())
    .bind(scope_id)
    .bind(checklist_key)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, scope = scope.as_str(), scope_id = %scope_id, "Failed to load next workflow sort order");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create checklist item",
        )
    })?;

    Ok(value.unwrap_or(0) + 1)
}

pub(super) async fn insert_workflow_task(
    state: &AppState,
    scope: WorkflowScope,
    context: &ScopeContext,
    draft: WorkflowTaskDraft<'_>,
) -> Result<Uuid, axum::response::Response> {
    let title = match scope {
        WorkflowScope::Patient => format!("Patient checklist: {}", draft.item_text),
        WorkflowScope::Order => format!("Order checklist: {}", draft.item_text),
    };
    let description = match scope {
        WorkflowScope::Patient => {
            Some("Auto-generated from patient workflow checklist".to_string())
        }
        WorkflowScope::Order => Some("Auto-generated from order workflow checklist".to_string()),
    };

    sqlx::query_scalar(
        r#"INSERT INTO tasks (
                title, description, assigned_to, assigned_by, patient_id, order_id, due_date, priority
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8
           ) RETURNING id"#,
    )
    .bind(title)
    .bind(description)
    .bind(draft.assigned_to)
    .bind(draft.assigned_by)
    .bind(context.patient_id)
    .bind(context.order_id)
    .bind(draft.due_date)
    .bind(draft.priority)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %context.patient_id, order_id = ?context.order_id, "Failed to create linked workflow task");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create linked workflow task",
        )
    })
}
