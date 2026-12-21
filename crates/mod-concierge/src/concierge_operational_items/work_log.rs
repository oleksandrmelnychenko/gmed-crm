use super::*;

/// The concierge's own record on a task. Sent whole by his form: a missing
/// value clears the field.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WorkLogRequest {
    pub(super) service_type: Option<String>,
    #[serde(default)]
    pub(super) details: Option<serde_json::Map<String, serde_json::Value>>,
    pub(super) work_summary: Option<String>,
    pub(super) spent_minutes: Option<i32>,
    pub(super) mileage_km: Option<i32>,
}

const SERVICE_TYPES: [&str; 5] = ["transfer", "purchase", "escort", "booking", "other"];
const DETAIL_KEYS: [&str; 4] = [
    "pickup_place",
    "dropoff_place",
    "flight_number",
    "purchased_items",
];

#[allow(clippy::result_large_err)]
fn validated_details(
    details: Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let mut clean = serde_json::Map::new();
    for (key, value) in details.unwrap_or_default() {
        if !DETAIL_KEYS.contains(&key.as_str()) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unknown service detail",
            ));
        }
        let text = match value {
            serde_json::Value::Null => None,
            serde_json::Value::String(text) => {
                normalize_text(Some(&text), 500, "Service detail is too long")?
            }
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Service details must be text",
                ));
            }
        };
        if let Some(text) = text {
            clean.insert(key, serde_json::Value::String(text));
        }
    }
    Ok((!clean.is_empty()).then_some(serde_json::Value::Object(clean)))
}

/// Only the concierge writes it, and only on a task he does or created:
/// nobody else's form knows these fields, and the server does not take them
/// from another role.
pub(super) async fn update_work_log<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    deps: D,
    Json(body): Json<WorkLogRequest>,
) -> axum::response::Response {
    if auth.role != Role::Concierge {
        return err(
            StatusCode::FORBIDDEN,
            "Only the concierge records the work on a task",
        );
    }
    let service_type =
        match normalize_text(body.service_type.as_deref(), 30, "Unknown service type") {
            Ok(Some(value)) if SERVICE_TYPES.contains(&value.as_str()) => Some(value),
            Ok(None) => None,
            Ok(Some(_)) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown service type"),
            Err(response) => return response,
        };
    let details = match validated_details(body.details) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let work_summary = match normalize_text(
        body.work_summary.as_deref(),
        300,
        "Work summary is too long",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    for (value, message) in [
        (body.spent_minutes, "Spent time is out of range"),
        (body.mileage_km, "Mileage is out of range"),
    ] {
        if value.is_some_and(|value| !(0..=100_000).contains(&value)) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task work log");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.archived_at IS NOT NULL AS archived
           FROM tasks task
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND task.source_recommendation_id IS NULL
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task work log context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = task
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = task
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    if auth.user_id != assigned_to && auth.user_id != assigned_by {
        // A task of somebody else is answered like a missing one.
        return err(StatusCode::NOT_FOUND, "Operational item not found");
    }
    if task.try_get::<bool, _>("archived").unwrap_or(false) {
        return err(StatusCode::CONFLICT, "An archived task cannot be changed");
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE tasks
           SET concierge_service_type = $2, concierge_details = $3, work_summary = $4,
               spent_minutes = $5, mileage_km = $6, updated_at = now()
           WHERE id = $1"#,
    )
    .bind(item_id)
    .bind(service_type.as_deref())
    .bind(details.as_ref())
    .bind(work_summary.as_deref())
    .bind(body.spent_minutes)
    .bind(body.mileage_km)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "save concierge task work log");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, 'work_log_updated', $2, $3)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "service_type": service_type,
        "spent_minutes": body.spent_minutes,
        "mileage_km": body.mileage_km,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task work log history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task work log");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "update_concierge_task_work_log",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({ "service_type": service_type }),
    ));
    realtime::publish_concierge_operational_task_event(
        &state,
        Some(auth.user_id),
        "concierge_operational_item.updated",
        item_id,
        assigned_to,
        serde_json::json!({ "assigned_to": assigned_to }),
    )
    .await;
    match load_item(&state, &auth, item_id, &deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}
