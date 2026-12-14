use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::{audit, auth::middleware::AuthUser, realtime, state::AppState};

use crate::PatientViewRuleLookup;
use crate::concierge_operational_items::UpdateItemStatusRequest;

pub trait TasksDeps: Clone + Send + Sync + 'static {
    type PatientViewRules: PatientViewRuleLookup;

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Self::PatientViewRules, axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn update_item_status(
        &self,
        state: AppState,
        auth: AuthUser,
        item_id: Uuid,
        body: UpdateItemStatusRequest,
    ) -> impl std::future::Future<Output = axum::response::Response> + Send;
}

pub fn router_with_deps<D: TasksDeps>(deps: D) -> Router<AppState> {
    let d_list = deps.clone();
    let d_create = deps.clone();
    let d_get = deps.clone();
    let d_status = deps;
    Router::new()
        .route(
            "/tasks",
            get(move |state, auth, query| list_tasks(state, auth, query, d_list.clone()))
                .post(move |state, auth, body| create_task(state, auth, body, d_create.clone())),
        )
        .route(
            "/tasks/{task_id}",
            get(move |state, auth, path| get_task(state, auth, path, d_get.clone())),
        )
        .route(
            "/tasks/{task_id}/status",
            post(
                move |State(state): State<AppState>,
                      Extension(auth): Extension<AuthUser>,
                      Path(task_id): Path<Uuid>,
                      Json(body): Json<UpdateItemStatusRequest>| {
                    let deps = d_status.clone();
                    async move { deps.update_item_status(state, auth, task_id, body).await }
                },
            ),
        )
}

#[derive(Deserialize)]
struct ListTasksQuery {
    search: Option<String>,
    status: Option<String>,
    assigned_to: Option<Uuid>,
    patient_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
    order_id: Option<Uuid>,
    mine_only: Option<bool>,
    source: Option<String>,
}

#[derive(Deserialize)]
struct CreateTaskRequest {
    title: String,
    description: Option<String>,
    assigned_to: Uuid,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
    due_date: Option<String>,
    priority: Option<String>,
}

async fn list_tasks<D: TasksDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListTasksQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::TasksUse) {
        return e;
    }

    if let Some(ref status) = query.status
        && !is_valid_task_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let recommendation_tasks_only = match query.source.as_deref().map(str::trim) {
        None | Some("") => false,
        Some("recommendation") => true,
        Some(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid source"),
    };

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let mine_only = query.mine_only.unwrap_or(false);

    match sqlx::query(
        r#"SELECT t.id, t.title, t.description, t.assigned_to, t.assigned_by, t.patient_id,
                  t.order_id, t.appointment_id, t.due_date, t.priority, t.status,
                  t.completed_at, t.archived_at, t.created_at, t.updated_at,
                  t.source_recommendation_id,
                  assignee.name AS assigned_to_name, assignee.role AS assigned_to_role,
                  assigner.name AS assigned_by_name, assigner.role AS assigned_by_role
           FROM tasks t
           JOIN users assignee ON assignee.id = t.assigned_to
           JOIN users assigner ON assigner.id = t.assigned_by
           WHERE t.task_scope = 'general'
             AND t.deleted_at IS NULL
             AND ($1::text = '%%' OR t.title ILIKE $1 OR COALESCE(t.description, '') ILIKE $1)
             AND ($2::text IS NULL OR t.status = $2)
             AND ($3::uuid IS NULL OR t.assigned_to = $3)
             AND ($4::uuid IS NULL OR t.patient_id = $4)
             AND ($5::uuid IS NULL OR t.appointment_id = $5)
             AND ($6::uuid IS NULL OR t.order_id = $6)
             AND ($7::bool = false OR t.assigned_to = $8)
             AND ($9::bool = false OR t.source_recommendation_id IS NOT NULL)
             AND (t.source_recommendation_id IS NULL OR $10::bool)
           ORDER BY
               CASE t.priority
                   WHEN 'urgent' THEN 0
                   WHEN 'high' THEN 1
                   WHEN 'normal' THEN 2
                   ELSE 3
               END,
               t.due_date NULLS LAST,
               t.created_at DESC"#,
    )
    .bind(search_pattern)
    .bind(query.status)
    .bind(query.assigned_to)
    .bind(query.patient_id)
    .bind(query.appointment_id)
    .bind(query.order_id)
    .bind(mine_only)
    .bind(auth.user_id)
    .bind(recommendation_tasks_only)
    .bind(may_read_recommendation_tasks(auth.role))
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let rules = match deps.load_patient_view_rule_scope(&state, &auth).await {
                Ok(rules) => rules,
                Err(response) => return response,
            };
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let task_id: Uuid = match row.try_get("id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                if !can_view_task(&state, &auth, &rules, &row, &deps).await {
                    continue;
                }
                items.push(build_task_json(task_id, &row));
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list tasks");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn get_task<D: TasksDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::TasksUse) {
        return e;
    }

    match sqlx::query(
        r#"SELECT t.id, t.title, t.description, t.assigned_to, t.assigned_by, t.patient_id,
                  t.order_id, t.appointment_id, t.due_date, t.priority, t.status,
                  t.completed_at, t.archived_at, t.created_at, t.updated_at,
                  t.source_recommendation_id,
                  assignee.name AS assigned_to_name, assignee.role AS assigned_to_role,
                  assigner.name AS assigned_by_name, assigner.role AS assigned_by_role
           FROM tasks t
           JOIN users assignee ON assignee.id = t.assigned_to
           JOIN users assigner ON assigner.id = t.assigned_by
           WHERE t.id = $1
             AND t.task_scope = 'general'
             AND t.deleted_at IS NULL"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => {
            let rules = match deps.load_patient_view_rule_scope(&state, &auth).await {
                Ok(rules) => rules,
                Err(response) => return response,
            };
            if !can_view_task(&state, &auth, &rules, &row, &deps).await {
                return err(StatusCode::FORBIDDEN, "Insufficient permissions");
            }
            Json(build_task_json(task_id, &row)).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Task not found"),
        Err(e) => {
            tracing::error!(error = %e, task_id = %task_id, "get task");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn create_task<D: TasksDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateTaskRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager]) {
        return e;
    }

    if body.title.trim().is_empty() || body.title.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Task title is required (max 255)",
        );
    }

    let priority = body.priority.unwrap_or_else(|| "normal".to_string());
    if !is_valid_task_priority(&priority) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid priority");
    }
    let title = body.title.clone();
    let description = body.description.clone();

    let due_date = match body.due_date.as_deref() {
        Some(value) if !value.trim().is_empty() => {
            match chrono::DateTime::parse_from_rfc3339(value) {
                Ok(value) => Some(value.with_timezone(&chrono::Utc)),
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
    let due_date_payload = due_date.as_ref().map(|value| value.to_rfc3339());

    let target_role = match load_active_assignable_role(&state, &auth, body.assigned_to).await {
        Ok(Some(role)) => role,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Assigned user must be an active PM/teamlead/interpreter/concierge",
            );
        }
        Err(resp) => return resp,
    };

    let (patient_id, order_id, appointment_id) =
        match resolve_task_context(&state, body.patient_id, body.order_id, body.appointment_id)
            .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    if let Some(patient_id) = patient_id {
        if !can_access_patient_task_scope(&state, &auth, patient_id, &deps).await {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
        if let Err(resp) = ensure_assignee_has_patient_scope(
            &state,
            auth.role,
            patient_id,
            body.assigned_to,
            &target_role,
        )
        .await
        {
            return resp;
        }
    }

    match sqlx::query(
        r#"INSERT INTO tasks (
                title, description, assigned_to, assigned_by, patient_id, order_id, appointment_id,
                due_date, priority
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9
           )
           RETURNING id, created_at"#,
    )
    .bind(body.title.as_str())
    .bind(body.description.as_deref())
    .bind(body.assigned_to)
    .bind(auth.user_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(appointment_id)
    .bind(due_date)
    .bind(priority.as_str())
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let task_id: Uuid = match row.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            state.audit_sender.try_send(audit::domain_event(
                "create_task",
                Some(auth.user_id),
                "task",
                Some(task_id),
                serde_json::json!({
                    "assigned_to": body.assigned_to,
                    "patient_id": patient_id,
                    "appointment_id": appointment_id,
                    "order_id": order_id,
                }),
            ));

            realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.created",
                task_id,
                serde_json::json!({
                    "assigned_to": body.assigned_to,
                    "patient_id": patient_id,
                    "appointment_id": appointment_id,
                    "order_id": order_id,
                    "title": title,
                    "description": description,
                    "priority": priority,
                    "due_date": due_date_payload,
                }),
            )
            .await;
            if body.assigned_to != auth.user_id {
                notify_new_task_assignee(&state, body.assigned_to, &title, task_id).await;
            }

            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "id": task_id,
                    "created_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                        .map(|value| value.to_rfc3339())
                        .unwrap_or_default()
                })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "create task");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub async fn notify_new_task_assignee(
    state: &AppState,
    assignee: Uuid,
    title: &str,
    task_id: Uuid,
) {
    let notification_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
           VALUES ($1, 'operational_task_assigned', 'New task', $2, 'concierge_task', $3)
           RETURNING id"#,
    )
    .bind(assignee)
    .bind(title)
    .bind(task_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, task_id = %task_id, "notify new task assignee");
            return;
        }
    };
    realtime::publish_notification_event(
        state,
        assignee,
        "notification.created",
        Some(notification_id),
        serde_json::json!({
            "entity_type": "concierge_task",
            "entity_id": task_id,
        }),
    )
    .await;
}

fn build_task_json(task_id: Uuid, row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": task_id,
        "title": row.try_get::<String, _>("title").unwrap_or_default(),
        "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
        "assigned_to": row.try_get::<Uuid, _>("assigned_to").unwrap_or_else(|_| Uuid::nil()),
        "assigned_to_name": row.try_get::<String, _>("assigned_to_name").unwrap_or_default(),
        "assigned_to_role": row.try_get::<String, _>("assigned_to_role").unwrap_or_default(),
        "assigned_by": row.try_get::<Uuid, _>("assigned_by").unwrap_or_else(|_| Uuid::nil()),
        "assigned_by_name": row.try_get::<String, _>("assigned_by_name").unwrap_or_default(),
        "assigned_by_role": row.try_get::<String, _>("assigned_by_role").unwrap_or_default(),
        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        "source_recommendation_id": row.try_get::<Option<Uuid>, _>("source_recommendation_id").unwrap_or_default(),
        "due_date": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_date").unwrap_or_default().map(|value| value.to_rfc3339()),
        "priority": row.try_get::<String, _>("priority").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "archived_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("archived_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

fn is_valid_task_status(value: &str) -> bool {
    matches!(
        value,
        "open" | "in_progress" | "on_hold" | "review" | "completed" | "cancelled"
    )
}

fn is_valid_task_priority(value: &str) -> bool {
    matches!(value, "low" | "normal" | "high" | "urgent")
}

async fn load_active_assignable_role(
    state: &AppState,
    auth: &AuthUser,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    let row = sqlx::query("SELECT role FROM users WHERE id = $1 AND is_active = true")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "load assignable role");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate assignee",
            )
        })?;

    let Some(row) = row else {
        return Ok(None);
    };
    let role: String = row.try_get("role").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate assignee",
        )
    })?;
    if (role == "ceo" && auth.role == Role::Ceo)
        || matches!(
            role.as_str(),
            "patient_manager" | "teamlead_interpreter" | "interpreter" | "concierge" | "billing"
        )
    {
        Ok(Some(role))
    } else {
        Ok(None)
    }
}

async fn resolve_task_context(
    state: &AppState,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
) -> Result<(Option<Uuid>, Option<Uuid>, Option<Uuid>), axum::response::Response> {
    if let Some(appointment_id) = appointment_id {
        let row = sqlx::query("SELECT patient_id, order_id FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, appointment_id = %appointment_id, "resolve appointment task context");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate appointment")
            })?;
        let Some(row) = row else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Appointment not found",
            ));
        };
        let derived_patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate appointment",
            )
        })?;
        let derived_order_id: Option<Uuid> = row.try_get("order_id").unwrap_or_default();

        if let Some(patient_id) = patient_id
            && patient_id != derived_patient_id
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "patient_id does not match appointment",
            ));
        }
        if let Some(order_id) = order_id
            && Some(order_id) != derived_order_id
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_id does not match appointment",
            ));
        }
        return Ok((
            Some(derived_patient_id),
            derived_order_id,
            Some(appointment_id),
        ));
    }

    if let Some(order_id) = order_id {
        let row = sqlx::query("SELECT patient_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, order_id = %order_id, "resolve order task context");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate order",
                )
            })?;
        let Some(row) = row else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"));
        };
        let derived_patient_id: Option<Uuid> = row.try_get("patient_id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate order",
            )
        })?;
        let Some(derived_patient_id) = derived_patient_id else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order has no linked patient",
            ));
        };
        if let Some(patient_id) = patient_id
            && patient_id != derived_patient_id
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "patient_id does not match order",
            ));
        }
        return Ok((Some(derived_patient_id), Some(order_id), None));
    }

    Ok((patient_id, None, None))
}

async fn can_access_patient_task_scope<D: TasksDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> bool {
    if auth.role == Role::Ceo {
        return true;
    }
    if auth.role != Role::PatientManager {
        return false;
    }
    let assigned = access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
        .await
        .unwrap_or(false);
    assigned
        && !deps
            .patient_denied_by_explicit_rule(state, auth, patient_id, true)
            .await
            .unwrap_or(true)
}

async fn ensure_assignee_has_patient_scope(
    state: &AppState,
    assigner_role: Role,
    patient_id: Uuid,
    assignee_id: Uuid,
    assignee_role: &str,
) -> Result<(), axum::response::Response> {
    if matches!(
        assignee_role,
        "interpreter" | "concierge" | "teamlead_interpreter"
    ) && assigner_role == Role::PatientManager
    {
        let has_assignment = access::has_active_patient_assignment(&state.db, patient_id, assignee_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, assignee_id = %assignee_id, "validate assignee patient scope");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate assignee scope")
            })?;
        if !has_assignment {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Assignee must be linked to patient before task assignment",
            ));
        }
    }
    Ok(())
}

fn may_read_recommendation_tasks(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::CeoAssistant | Role::PatientManager)
}

async fn can_view_task<D: TasksDeps>(
    state: &AppState,
    auth: &AuthUser,
    rules: &D::PatientViewRules,
    row: &sqlx::postgres::PgRow,
    deps: &D,
) -> bool {
    let from_recommendation = row
        .try_get::<Option<Uuid>, _>("source_recommendation_id")
        .unwrap_or_default()
        .is_some();
    if from_recommendation && !may_read_recommendation_tasks(auth.role) {
        return false;
    }

    if let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        && rules.decision(patient_id) == Some(false)
    {
        return false;
    }

    if matches!(auth.role, Role::Ceo | Role::CeoAssistant) {
        return true;
    }

    let assigned_to: Uuid = match row.try_get("assigned_to") {
        Ok(value) => value,
        Err(_) => return false,
    };
    if assigned_to == auth.user_id {
        return true;
    }

    if auth.role == Role::PatientManager {
        let assigned_by: Uuid = match row.try_get("assigned_by") {
            Ok(value) => value,
            Err(_) => return false,
        };
        if assigned_by == auth.user_id {
            return true;
        }
        let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
        if let Some(patient_id) = patient_id {
            let assigned =
                access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
                    .await
                    .unwrap_or(false);
            return assigned
                && deps
                    .has_patient_access(state, auth, patient_id)
                    .await
                    .unwrap_or(false);
        }
    }

    false
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}
