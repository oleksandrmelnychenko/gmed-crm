use super::*;

pub(super) async fn ensure_no_open_translation_request_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Uuid,
) -> Result<(), axum::response::Response> {
    let open_translation_request: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM tasks t
               JOIN document_translation_requests dtr
                 ON dtr.id = t.source_translation_request_id
               WHERE t.id = $1
                 AND dtr.status IN ('pending', 'in_progress')
           )"#,
    )
    .bind(item_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "check linked translation request status");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if open_translation_request {
        return Err(err_with_code(
            StatusCode::CONFLICT,
            "translation_request_open",
            "Complete or cancel the linked translation request under /documents/translation-requests instead of closing this task directly",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn ensure_service_assignment_in_transaction(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    service_id: Uuid,
    assigned_to: Uuid,
    requested_patient_id: Option<Uuid>,
    allow_reassignment: bool,
) -> Result<(), axum::response::Response> {
    if !can_link_concierge_service(auth.role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Your role cannot link tasks to concierge services",
        ));
    }
    let service = sqlx::query(
        r#"SELECT cs.patient_id,
                  cs.assigned_concierge_id,
                  (cs.provider_id IS NULL OR p.provider_type = 'non_medical')
                  AND (cs.appointment_id IS NULL OR a.appointment_type = 'non_medical')
                      AS is_non_medical
           FROM concierge_services cs
           LEFT JOIN providers p ON p.id = cs.provider_id
           LEFT JOIN appointments a ON a.id = cs.appointment_id
           WHERE cs.id = $1
           FOR UPDATE OF cs"#,
    )
    .bind(service_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "validate operational service link");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(service) = service else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id must reference an assigned non-medical service",
        ));
    };
    let service_patient_id = service
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    if requested_patient_id.is_some_and(|patient_id| patient_id != service_patient_id) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id does not belong to the selected patient",
        ));
    }
    if is_patient_explicitly_denied(&mut **tx, auth, Some(service_patient_id)).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "A task can only link a concierge service for a patient you have access to",
        ));
    }
    if !service
        .try_get::<bool, _>("is_non_medical")
        .unwrap_or(false)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id must reference an assigned non-medical service",
        ));
    }
    let current_assignee = service
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    if current_assignee != Some(auth.user_id) {
        ensure_task_patient_access(state, auth, service_patient_id).await?;
    }
    if current_assignee == Some(assigned_to) {
        return Ok(());
    }
    if current_assignee.is_some() && !allow_reassignment {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id must reference an assigned non-medical service",
        ));
    }
    let assignee_is_concierge = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND is_active = true AND role = 'concierge')",
    )
    .bind(assigned_to)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, assigned_to = %assigned_to, "check concierge role for linked service task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if !assignee_is_concierge {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A task linked to a concierge service must be assigned to an active concierge",
        ));
    }
    sqlx::query(
        r#"UPDATE concierge_services
           SET assigned_concierge_id = $2,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(service_id)
    .bind(assigned_to)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, assigned_to = %assigned_to, "synchronize operational service assignee");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(())
}

pub(super) async fn ensure_service_not_converted_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
    current_task_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let already_converted = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM tasks task
               WHERE task.concierge_service_id = $1
                 AND task.task_scope IN ('general', 'concierge_operational')
                 AND task.deleted_at IS NULL
                 AND ($2::uuid IS NULL OR task.id <> $2)
           )"#,
    )
    .bind(service_id)
    .bind(current_task_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "check concierge service task conversion");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if already_converted {
        return Err(err(
            StatusCode::CONFLICT,
            "Concierge service request already converted to a task",
        ));
    }
    let closed = sqlx::query_scalar::<_, bool>(
        r#"SELECT service.status IN ('completed', 'cancelled')
           FROM concierge_services service
           WHERE service.id = $1
             AND NOT EXISTS (
                 SELECT 1 FROM tasks task
                 WHERE task.id = $2 AND task.concierge_service_id = service.id
             )"#,
    )
    .bind(service_id)
    .bind(current_task_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "check closed concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if closed == Some(true) {
        return Err(err(
            StatusCode::CONFLICT,
            "The concierge service is already closed; reopen it before linking a task",
        ));
    }
    Ok(())
}

pub(super) fn recommendation_task_conflict_response(
    error: &sqlx::Error,
) -> Option<axum::response::Response> {
    if let sqlx::Error::Database(db_err) = error
        && db_err.code().as_deref() == Some("23505")
        && db_err.constraint() == Some("uq_tasks_live_source_recommendation")
    {
        return Some(err_with_code(
            StatusCode::CONFLICT,
            "recommendation_active_task_exists",
            "Another active task already exists for this clinical recommendation",
        ));
    }
    None
}

pub(super) async fn sync_linked_checklist_items(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Uuid,
    previous_status: &str,
    status: &str,
    actor_id: Uuid,
) -> Result<Vec<crate::routes::workflow_checklists::ChecklistItemSync>, axum::response::Response> {
    if previous_status != status
        && matches!(previous_status, "completed" | "cancelled")
        && !matches!(status, "completed" | "cancelled")
    {
        match crate::routes::workflow_checklists::task_reopen_blocked_by_closed_order(tx, item_id)
            .await
        {
            Ok(false) => {}
            Ok(true) => return Err(crate::routes::workflow_checklists::order_checklist_closed()),
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "check checklist items of a reopened task");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        }
    }
    crate::routes::workflow_checklists::sync_checklist_items_for_task_status(
        tx,
        item_id,
        previous_status,
        status,
        actor_id,
    )
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "sync workflow checklist items with task status");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })
}

pub(super) async fn load_linked_service_row<'e, E>(
    executor: E,
    task_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"SELECT service.id, service.patient_id, service.title, service.status,
                  service.starts_at, service.ends_at
           FROM tasks task
           JOIN concierge_services service ON service.id = task.concierge_service_id
           WHERE task.id = $1"#,
    )
    .bind(task_id)
    .fetch_optional(executor)
    .await
}

pub(super) async fn notify_patient_after_service_task_move(
    state: &AppState,
    before: Option<sqlx::postgres::PgRow>,
    task_id: Uuid,
    actor_id: Uuid,
) {
    let Some(before) = before else {
        return;
    };
    match load_linked_service_row(&state.db, task_id).await {
        Ok(Some(after))
            if before.try_get::<Uuid, _>("id").ok() == after.try_get::<Uuid, _>("id").ok() =>
        {
            crate::routes::concierge_services::notify_patient_of_service_change(
                state, &before, &after, actor_id,
            )
            .await;
        }
        Ok(_) => {}
        Err(error) => {
            tracing::warn!(error = %error, task_id = %task_id, "load concierge service for the patient notice");
        }
    }
}

pub(super) async fn cancel_slot_of_task_service_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    task_id: Uuid,
    actor_id: Uuid,
) -> Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response> {
    let service_id = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT concierge_service_id FROM tasks WHERE id = $1",
    )
    .bind(task_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, task_id = %task_id, "load the concierge service of a cancelled task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .flatten();
    match service_id {
        Some(service_id) => {
            crate::routes::appointments::cancel_slot_of_cancelled_service_in_tx(
                tx, service_id, actor_id,
            )
            .await
        }
        None => Ok(None),
    }
}

pub(super) const SERVICE_BILLED_REOPEN_CODE: &str = "concierge_service_billed_reopen";

pub(super) const SERVICE_BILLED_REOPEN_MESSAGE: &str = "This service is already billed and cannot go back to work; reverse the invoice or issue a credit note first";

pub(super) fn reopens_completed_work(previous_status: &str, next_status: &str) -> bool {
    previous_status == "completed" && !matches!(next_status, "completed" | "cancelled")
}

pub(super) async fn ensure_billed_service_stays_completed(
    conn: &mut sqlx::PgConnection,
    task_id: Uuid,
    previous_status: &str,
    next_status: &str,
) -> Result<(), axum::response::Response> {
    if !reopens_completed_work(previous_status, next_status) {
        return Ok(());
    }
    let billing = sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT COALESCE(service.billing_status, task.billing_status)
           FROM tasks task
           LEFT JOIN concierge_services service ON service.id = task.concierge_service_id
           WHERE task.id = $1
             AND (task.concierge_service_id IS NOT NULL OR task.service_status IS NOT NULL)"#,
    )
    .bind(task_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, task_id = %task_id, "load service billing before reopening a task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .flatten();
    if billing
        .as_deref()
        .is_some_and(crate::services::concierge_service_tasks::is_financially_locked)
    {
        return Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Conflict",
                "code": SERVICE_BILLED_REOPEN_CODE,
                "message": SERVICE_BILLED_REOPEN_MESSAGE,
            })),
        )
            .into_response());
    }
    Ok(())
}
