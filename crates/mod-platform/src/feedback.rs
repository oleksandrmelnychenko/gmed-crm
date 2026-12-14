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

use gmed_doc_engine::app_time;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::realtime;
use gmed_server_core::state::AppState;

pub trait FeedbackDeps: Clone + Send + Sync + 'static {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;
}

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
pub use projection::{
    feedback_role_redacts_clinical, role_can_see_feedback_row, role_can_see_feedback_scores,
};

pub fn router_with_deps<D: FeedbackDeps>(deps: D) -> Router<AppState> {
    let d1 = deps.clone();
    let d2 = deps.clone();
    let d3 = deps.clone();
    let d4 = deps.clone();
    let d5 = deps.clone();
    let d6 = deps;
    Router::new()
        .route(
            "/me/feedback",
            get(move |state, auth| list_my_feedback(state, auth, d1.clone()))
                .post(move |state, auth, body| create_my_feedback(state, auth, body, d2.clone())),
        )
        .route(
            "/feedback",
            get(move |state, auth, query| list_feedback(state, auth, query, d3.clone())).post(
                move |state, auth, body| create_staff_feedback(state, auth, body, d4.clone()),
            ),
        )
        .route(
            "/feedback/summary",
            get(move |state, auth, query| get_feedback_summary(state, auth, query, d5.clone())),
        )
        .route(
            "/feedback/{feedback_id}/review",
            post(move |state, auth, path, body| {
                review_feedback(state, auth, path, body, d6.clone())
            }),
        )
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
