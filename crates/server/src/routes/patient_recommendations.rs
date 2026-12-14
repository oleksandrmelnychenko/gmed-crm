#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::me::resolve_self_patient_id;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

#[cfg(test)]
mod due_date_tests;
#[cfg(test)]
mod lifecycle_tests;
mod models;
mod notifications;
mod portal;
mod reminders;
#[cfg(test)]
mod request_text_tests;
mod staff;
mod tasks_sync;
mod validation;

use models::*;
use notifications::*;
use portal::*;
#[cfg(test)]
use reminders::{DueReminder, due_reminder_for};
use staff::*;
use tasks_sync::*;
use validation::*;

pub use reminders::{
    run_recommendation_reminder_scheduler_once, spawn_recommendation_reminder_scheduler,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/recommendations", get(list_my_recommendations))
        .route(
            "/me/recommendations/{recommendation_id}/decision",
            post(create_my_recommendation_decision),
        )
        .route(
            "/me/recommendations/{recommendation_id}/appointment-request",
            post(create_my_recommendation_appointment_request),
        )
        .route(
            "/patients/{patient_id}/recommendations",
            get(list_patient_recommendations).post(create_patient_recommendation),
        )
        .route(
            "/patients/{patient_id}/recommendations/{recommendation_id}/update",
            post(update_patient_recommendation),
        )
        .route(
            "/patients/{patient_id}/recommendations/{recommendation_id}/delete",
            post(delete_patient_recommendation),
        )
}
