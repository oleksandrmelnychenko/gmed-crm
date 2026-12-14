use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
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

mod handlers;
mod persistence;
mod projection;
mod summary;
#[cfg(test)]
mod tests;

use handlers::*;
use persistence::*;
use projection::*;
use summary::*;

#[allow(unused_imports)]
pub(crate) use projection::{
    feedback_role_redacts_clinical, role_can_see_feedback_row, role_can_see_feedback_scores,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/me/feedback",
            get(list_my_feedback).post(create_my_feedback),
        )
        .route("/feedback", get(list_feedback).post(create_staff_feedback))
        .route("/feedback/summary", get(get_feedback_summary))
        .route("/feedback/{feedback_id}/review", post(review_feedback))
}

#[derive(Deserialize)]
struct CreateFeedbackRequest {
    patient_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    overall_score: i32,
    patient_manager_score: Option<i32>,
    interpreter_score: Option<i32>,
    concierge_score: Option<i32>,
    treatment_score: Option<i32>,
    doctor_score: Option<i32>,
    organization_score: Option<i32>,
    service_score: Option<i32>,
    infrastructure_score: Option<i32>,
    price_value_score: Option<i32>,
    treatment_success: Option<String>,
    complication_reported: Option<bool>,
    nps_score: i32,
    comments: Option<String>,
    improvement_notes: Option<String>,
    internal_note: Option<String>,
}

#[derive(Deserialize)]
struct FeedbackListQuery {
    search: Option<String>,
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    status: Option<String>,
    source: Option<String>,
}

#[derive(Deserialize)]
struct ReviewFeedbackRequest {
    status: String,
    review_note: Option<String>,
}

struct ResolvedFeedbackContext {
    appointment_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    patient_manager_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    concierge_id: Option<Uuid>,
}
