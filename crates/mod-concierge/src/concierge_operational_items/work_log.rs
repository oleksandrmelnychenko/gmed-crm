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
    /// The day of the work, and its start and end («HH:MM») when he knows them.
    pub(super) work_date: Option<chrono::NaiveDate>,
    pub(super) work_from: Option<String>,
    pub(super) work_to: Option<String>,
    /// The task as his form loaded it: the record is sent whole, so an older
    /// form would wipe what was written since.
    pub(super) expected_updated_at: String,
}

const WORK_SUMMARY_BILLED_CODE: &str = "work_summary_billed";

/// The text names the receipt's line on the patient invoice: once a receipt
/// of the task is on one, the task keeps the text the patient was billed with.
async fn summary_is_billed(
    conn: &mut sqlx::PgConnection,
    task_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM concierge_expense_submissions receipt
               JOIN external_invoices external
                 ON external.source_concierge_expense_id = receipt.id
               JOIN external_invoice_patient_invoice_allocations allocation
                 ON allocation.external_invoice_id = external.id
                AND allocation.reversed_at IS NULL
               JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
               WHERE receipt.task_id = $1 AND invoice.status <> 'cancelled'
           )"#,
    )
    .bind(task_id)
    .fetch_one(conn)
    .await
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

type WorkClock = (chrono::NaiveTime, chrono::NaiveTime);

/// Start and end come together and with their day; an end before the start is
/// on the next day.
fn validated_work_clock(body: &WorkLogRequest) -> Result<Option<WorkClock>, &'static str> {
    if body
        .work_date
        .is_some_and(|date| date > gmed_doc_engine::app_time::today())
    {
        return Err("work_date cannot be in the future");
    }
    let parse = |value: &str| {
        chrono::NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| "Invalid work time (HH:MM)")
    };
    match (body.work_from.as_deref(), body.work_to.as_deref()) {
        (None, None) => Ok(None),
        (Some(from), Some(to)) => {
            let clock = (parse(from)?, parse(to)?);
            if body.work_date.is_none() {
                return Err("work_from and work_to require work_date");
            }
            if clock.0 == clock.1 {
                return Err("work_to must differ from work_from");
            }
            Ok(Some(clock))
        }
        _ => Err("work_from and work_to come together"),
    }
}

fn clock_minutes((from, to): WorkClock) -> i32 {
    let minutes = (to - from).num_minutes().rem_euclid(24 * 60);
    i32::try_from(minutes).unwrap_or_default()
}

fn clock_text(value: Option<chrono::NaiveTime>) -> Option<String> {
    value.map(|value| value.format("%H:%M").to_string())
}

/// Only the concierge writes it, and only on a task he does himself or gave
/// to somebody who is not a concierge: the record of a colleague is his own,
/// and the time report credits him. Nobody else's form knows these fields.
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
    let clock = match validated_work_clock(&body) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    // The clock says how long it took; a typed duration never contradicts it.
    let spent_minutes = clock.map(clock_minutes).or(body.spent_minutes);
    let (work_from, work_to) = clock.unzip();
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
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task work log");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.archived_at IS NOT NULL AS archived,
                  task.updated_at, assignee.role AS assigned_to_role,
                  task.concierge_service_type, task.work_summary,
                  task.spent_minutes, task.mileage_km,
                  task.work_date, task.work_from, task.work_to
           FROM tasks task
           JOIN users assignee ON assignee.id = task.assigned_to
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
    let colleague_does_it = assigned_to != auth.user_id
        && task
            .try_get::<String, _>("assigned_to_role")
            .is_ok_and(|role| role == "concierge");
    if auth.user_id != assigned_to && auth.user_id != assigned_by {
        // A task of somebody else is answered like a missing one.
        return err(StatusCode::NOT_FOUND, "Operational item not found");
    }
    if colleague_does_it {
        return err(
            StatusCode::FORBIDDEN,
            "The concierge who does the task records the work",
        );
    }
    if task.try_get::<bool, _>("archived").unwrap_or(false) {
        return err(StatusCode::CONFLICT, "An archived task cannot be changed");
    }
    if task.try_get::<DateTime<Utc>, _>("updated_at").ok() != Some(expected_updated_at) {
        return err(
            StatusCode::CONFLICT,
            "Operational item was changed by another user",
        );
    }
    let previous_service_type = task
        .try_get::<Option<String>, _>("concierge_service_type")
        .unwrap_or_default();
    let previous_summary = task
        .try_get::<Option<String>, _>("work_summary")
        .unwrap_or_default();
    let previous_minutes = task
        .try_get::<Option<i32>, _>("spent_minutes")
        .unwrap_or_default();
    let previous_km = task
        .try_get::<Option<i32>, _>("mileage_km")
        .unwrap_or_default();
    let previous_date = task
        .try_get::<Option<chrono::NaiveDate>, _>("work_date")
        .unwrap_or_default();
    let previous_from = task
        .try_get::<Option<chrono::NaiveTime>, _>("work_from")
        .unwrap_or_default();
    let previous_to = task
        .try_get::<Option<chrono::NaiveTime>, _>("work_to")
        .unwrap_or_default();
    if work_summary != previous_summary {
        match summary_is_billed(&mut tx, item_id).await {
            Ok(false) => {}
            Ok(true) => {
                return (
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({
                        "error": "Conflict",
                        "code": WORK_SUMMARY_BILLED_CODE,
                        "message": "The work is on a patient invoice; its description cannot change",
                    })),
                )
                    .into_response();
            }
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "check billed concierge work");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE tasks
           SET concierge_service_type = $2, concierge_details = $3, work_summary = $4,
               spent_minutes = $5, mileage_km = $6,
               work_date = $8, work_from = $9, work_to = $10,
               work_logged_by = CASE
                   WHEN $5::integer IS NULL AND $6::integer IS NULL THEN NULL
                   WHEN $5 IS DISTINCT FROM spent_minutes OR $6 IS DISTINCT FROM mileage_km THEN $7
                   ELSE work_logged_by
               END,
               work_logged_at = CASE
                   WHEN $5::integer IS NULL AND $6::integer IS NULL THEN NULL
                   ELSE COALESCE(work_logged_at, now())
               END,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(item_id)
    .bind(service_type.as_deref())
    .bind(details.as_ref())
    .bind(work_summary.as_deref())
    .bind(spent_minutes)
    .bind(body.mileage_km)
    .bind(auth.user_id)
    .bind(body.work_date)
    .bind(work_from)
    .bind(work_to)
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
        "previous_service_type": previous_service_type,
        "work_summary": work_summary,
        "previous_work_summary": previous_summary,
        "spent_minutes": spent_minutes,
        "previous_spent_minutes": previous_minutes,
        "work_date": body.work_date,
        "previous_work_date": previous_date,
        "work_from": clock_text(work_from),
        "previous_work_from": clock_text(previous_from),
        "work_to": clock_text(work_to),
        "previous_work_to": clock_text(previous_to),
        "mileage_km": body.mileage_km,
        "previous_mileage_km": previous_km,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task work log history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    // The text itself is in the task history, which an erasure can clean;
    // the audit log cannot be cleaned and only says that it changed.
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "update_concierge_task_work_log",
            Some(auth.user_id),
            "task",
            Some(item_id),
            serde_json::json!({
                "service_type": service_type,
                "previous_service_type": previous_service_type,
                "work_summary_changed": work_summary != previous_summary,
                "spent_minutes": spent_minutes,
                "previous_spent_minutes": previous_minutes,
                "work_date": body.work_date,
                "previous_work_date": previous_date,
                "work_from": clock_text(work_from),
                "previous_work_from": clock_text(previous_from),
                "work_to": clock_text(work_to),
                "previous_work_to": clock_text(previous_to),
                "mileage_km": body.mileage_km,
                "previous_mileage_km": previous_km,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "audit concierge task work log");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task work log");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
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
