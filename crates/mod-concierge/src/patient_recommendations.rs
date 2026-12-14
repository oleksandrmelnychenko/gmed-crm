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

use gmed_doc_engine::{app_time, patient_notice_language};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::{audit, auth::middleware::AuthUser, realtime, state::AppState};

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

pub trait PatientRecommendationsDeps: Clone + Send + Sync + 'static {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;

    fn cancel_open_appointment_request(
        &self,
        state: &AppState,
        auth: &AuthUser,
        id: Uuid,
        own_patient_id: Option<Uuid>,
        reason: Option<String>,
        by_patient: bool,
    ) -> impl std::future::Future<Output = axum::response::Response> + Send;

    fn ensure_patient_processing_allows(
        &self,
        state: &AppState,
        patient_id: Uuid,
        blocked_message: &str,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn ensure_assigned_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;
}

pub fn router_with_deps<D: PatientRecommendationsDeps>(deps: D) -> Router<AppState> {
    let d_my_list = deps.clone();
    let d_my_decision = deps.clone();
    let d_my_appt = deps.clone();
    let d_list = deps.clone();
    let d_create = deps.clone();
    let d_update = deps.clone();
    let d_delete = deps;
    Router::new()
        .route(
            "/me/recommendations",
            get(move |state, auth| list_my_recommendations(state, auth, d_my_list.clone())),
        )
        .route(
            "/me/recommendations/{recommendation_id}/decision",
            post(move |state, auth, path, body| {
                create_my_recommendation_decision(state, auth, path, body, d_my_decision.clone())
            }),
        )
        .route(
            "/me/recommendations/{recommendation_id}/appointment-request",
            post(move |state, auth, path, body| {
                create_my_recommendation_appointment_request(
                    state,
                    auth,
                    path,
                    body,
                    d_my_appt.clone(),
                )
            }),
        )
        .route(
            "/patients/{patient_id}/recommendations",
            get(move |state, auth, path| {
                list_patient_recommendations(state, auth, path, d_list.clone())
            })
            .post(move |state, auth, path, body| {
                create_patient_recommendation(state, auth, path, body, d_create.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/recommendations/{recommendation_id}/update",
            post(move |state, auth, path, body| {
                update_patient_recommendation(state, auth, path, body, d_update.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/recommendations/{recommendation_id}/delete",
            post(move |state, auth, path| {
                delete_patient_recommendation(state, auth, path, d_delete.clone())
            }),
        )
}
