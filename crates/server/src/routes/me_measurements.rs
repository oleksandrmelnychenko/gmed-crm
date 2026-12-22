//! What the patient measures at home (`/me/measurements`, owner 2026-12-22):
//! the patient enters, corrects and deletes own values and picks which
//! measurements the overview shows. Values of the medical record are read
//! through `/me/clinical` and cannot be changed here.

use std::collections::HashSet;

use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use gmed_domain::role::Role;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;

/// `bmi` is only shown: the clinic's value, never entered.
const WIDGETS: &[&str] = &[
    "weight",
    "blood_pressure",
    "heart_rate",
    "glucose",
    "temperature",
    "bmi",
    "oxygen_saturation",
    "steps",
    "sleep",
    "waist",
];
const DEFAULT_WIDGETS: usize = 6;
const ENTRIES_LIMIT: i64 = 2000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/measurements", get(overview).post(create))
        .route("/me/measurements/widgets", put(save_widgets))
        .route("/me/measurements/{entry_id}", post(update))
        .route("/me/measurements/{entry_id}/delete", post(delete))
}

fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message })),
    )
        .into_response()
}

fn failed(error: &sqlx::Error, step: &str) -> Response {
    tracing::error!(%error, step, "patient self measurement");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
}

async fn own_patient(state: &AppState, auth: &AuthUser) -> Result<Uuid, Response> {
    auth.require_exact_role(&[Role::Patient])?;
    super::me::resolve_self_patient_id(state, auth).await
}

async fn writable_patient(state: &AppState, auth: &AuthUser) -> Result<Uuid, Response> {
    let patient_id = own_patient(state, auth).await?;
    super::patients::ensure_patient_processing_not_restricted(state, patient_id).await?;
    Ok(patient_id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryRequest {
    metric: String,
    value: f64,
    value_secondary: Option<f64>,
    measured_at: DateTime<Utc>,
}

/// The same limits the staff form has, so a slip of the finger is caught.
fn check(entry: &EntryRequest) -> Result<(), Response> {
    let refused = |message| Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    let (low, high) = match entry.metric.as_str() {
        "weight" => (1.0, 500.0),
        "blood_pressure" => (40.0, 300.0),
        "heart_rate" => (20.0, 300.0),
        // mmol/l
        "glucose" => (1.0, 60.0),
        "temperature" => (25.0, 45.0),
        "oxygen_saturation" => (20.0, 100.0),
        "steps" => (0.0, 200_000.0),
        "sleep" => (0.0, 24.0),
        "waist" => (20.0, 300.0),
        _ => return refused("Unknown measurement"),
    };
    if !entry.value.is_finite() || entry.value < low || entry.value > high {
        return refused("The value is out of range");
    }
    match (entry.metric.as_str(), entry.value_secondary) {
        ("blood_pressure", Some(lower)) => {
            if !lower.is_finite() || !(20.0..=200.0).contains(&lower) || lower >= entry.value {
                return refused("The value is out of range");
            }
        }
        ("blood_pressure", None) => return refused("Both blood pressure values are required"),
        (_, Some(_)) => return refused("This measurement has one value"),
        (_, None) => {}
    }
    let now = Utc::now();
    if entry.measured_at > now + Duration::minutes(5)
        || entry.measured_at < now - Duration::days(365 * 120)
    {
        return refused("measured_at must not be in the future");
    }
    Ok(())
}

async fn overview(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, Response> {
    let patient_id = own_patient(&state, &auth).await?;
    let widgets = sqlx::query_scalar::<_, Vec<String>>(
        "SELECT metrics FROM patient_measurement_widgets WHERE patient_id = $1",
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(&error, "load widgets"))?
    .unwrap_or_else(|| {
        WIDGETS[..DEFAULT_WIDGETS]
            .iter()
            .map(|metric| (*metric).to_string())
            .collect()
    });
    let entries = own_entries(&state.db, patient_id, ENTRIES_LIMIT)
        .await
        .map_err(|error| failed(&error, "load entries"))?;
    Ok(Json(json!({ "widgets": widgets, "entries": entries })))
}

/// The patient's own values, newest first.
async fn own_entries(
    db: &sqlx::PgPool,
    patient_id: Uuid,
    limit: i64,
) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar::<_, Value>(
        r#"SELECT COALESCE(jsonb_agg(jsonb_build_object(
                      'id', entry.id, 'metric', entry.metric, 'value', entry.value,
                      'value_secondary', entry.value_secondary,
                      'measured_at', entry.measured_at)
                  ORDER BY entry.measured_at DESC, entry.id), '[]'::jsonb)
           FROM (SELECT * FROM patient_self_measurements
                 WHERE patient_id = $1
                 ORDER BY measured_at DESC, id LIMIT $2) entry"#,
    )
    .bind(patient_id)
    .bind(limit)
    .fetch_one(db)
    .await
}

/// Every own value of the patient, for the data export.
pub(crate) async fn export_self_measurements(
    db: &sqlx::PgPool,
    patient_id: Uuid,
) -> Result<Value, sqlx::Error> {
    own_entries(db, patient_id, i64::MAX).await
}

/// Erasure takes the patient's own values and choice of widgets away whole.
pub(crate) async fn delete_self_measurements_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
) -> Result<(), sqlx::Error> {
    for statement in [
        "DELETE FROM patient_self_measurements WHERE patient_id = $1",
        "DELETE FROM patient_measurement_widgets WHERE patient_id = $1",
    ] {
        sqlx::query(statement)
            .bind(patient_id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Names what happened to which measurement, never the value.
async fn record(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    action: &str,
    patient_id: Uuid,
    entry_id: Option<Uuid>,
    metric: Value,
) -> Result<(), Response> {
    audit::write_in_transaction(
        &mut *tx,
        &audit::domain_event(
            action.to_string(),
            Some(auth.user_id),
            "patient_self_measurement",
            entry_id.or(Some(patient_id)),
            json!({ "patient_id": patient_id, "metric": metric }),
        ),
    )
    .await
    .map_err(|error| failed(&error, "audit"))
}

async fn create(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<EntryRequest>,
) -> Result<Response, Response> {
    let patient_id = writable_patient(&state, &auth).await?;
    check(&body)?;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(&error, "begin"))?;
    let entry_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_self_measurements
               (patient_id, metric, value, value_secondary, measured_at, created_by)
           VALUES ($1, $2, $3, $4, $5, $6) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(&body.metric)
    .bind(body.value)
    .bind(body.value_secondary)
    .bind(body.measured_at)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(&error, "insert"))?;
    record(
        &mut tx,
        &auth,
        "patient_self_measurement.create",
        patient_id,
        Some(entry_id),
        json!(body.metric),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| failed(&error, "commit"))?;
    Ok((StatusCode::CREATED, Json(json!({ "id": entry_id }))).into_response())
}

async fn update(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(entry_id): Path<Uuid>,
    Json(body): Json<EntryRequest>,
) -> Result<Json<Value>, Response> {
    let patient_id = writable_patient(&state, &auth).await?;
    check(&body)?;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(&error, "begin"))?;
    let changed = sqlx::query(
        r#"UPDATE patient_self_measurements
           SET value = $4, value_secondary = $5, measured_at = $6, updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND metric = $3"#,
    )
    .bind(entry_id)
    .bind(patient_id)
    .bind(&body.metric)
    .bind(body.value)
    .bind(body.value_secondary)
    .bind(body.measured_at)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(&error, "update"))?
    .rows_affected();
    if changed == 0 {
        return Err(err(StatusCode::NOT_FOUND, "Measurement not found"));
    }
    record(
        &mut tx,
        &auth,
        "patient_self_measurement.update",
        patient_id,
        Some(entry_id),
        json!(body.metric),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| failed(&error, "commit"))?;
    Ok(Json(json!({ "id": entry_id })))
}

async fn delete(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(entry_id): Path<Uuid>,
) -> Result<StatusCode, Response> {
    let patient_id = writable_patient(&state, &auth).await?;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(&error, "begin"))?;
    let metric = sqlx::query_scalar::<_, String>(
        "DELETE FROM patient_self_measurements WHERE id = $1 AND patient_id = $2 RETURNING metric",
    )
    .bind(entry_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| failed(&error, "delete"))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Measurement not found"))?;
    record(
        &mut tx,
        &auth,
        "patient_self_measurement.delete",
        patient_id,
        Some(entry_id),
        json!(metric),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| failed(&error, "commit"))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WidgetsRequest {
    widgets: Vec<String>,
}

async fn save_widgets(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<WidgetsRequest>,
) -> Result<Json<Value>, Response> {
    let patient_id = writable_patient(&state, &auth).await?;
    let mut seen = HashSet::new();
    if body
        .widgets
        .iter()
        .any(|metric| !WIDGETS.contains(&metric.as_str()) || !seen.insert(metric.as_str()))
    {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown measurement"));
    }
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(&error, "begin"))?;
    sqlx::query(
        r#"INSERT INTO patient_measurement_widgets (patient_id, metrics) VALUES ($1, $2)
           ON CONFLICT (patient_id) DO UPDATE SET metrics = EXCLUDED.metrics, updated_at = now()"#,
    )
    .bind(patient_id)
    .bind(&body.widgets)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(&error, "save widgets"))?;
    record(
        &mut tx,
        &auth,
        "patient_self_measurement.widgets",
        patient_id,
        None,
        json!(body.widgets),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| failed(&error, "commit"))?;
    Ok(Json(json!({ "widgets": body.widgets })))
}
