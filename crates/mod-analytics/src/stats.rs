use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_DISPOSITION, CONTENT_TYPE},
    },
    response::IntoResponse,
    routing::get,
};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;

use gmed_doc_engine::content_disposition;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_mod_ops::{admin_settings, users};
use gmed_ops_core::access;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};

pub trait StatsDeps: Clone + Send + Sync + 'static {
    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, axum::response::Response>> + Send;

    fn is_blocked_slot(&self, auth: &AuthUser, appointment_type: &str) -> bool;

    fn open_patient_receivables(
        &self,
        db: &sqlx::PgPool,
        currency: &str,
    ) -> impl std::future::Future<Output = Result<Decimal, sqlx::Error>> + Send;

    fn open_advance_requests(
        &self,
        db: &sqlx::PgPool,
        currency: &str,
    ) -> impl std::future::Future<Output = Result<Decimal, sqlx::Error>> + Send;

    fn is_country_code(&self, code: &str) -> bool;

    fn sanctions_country_code(&self, value: &str) -> Option<String>;
}

mod ceo_kpis;
mod dashboard;
mod forecasting;
mod models;
mod overview_pipeline;
mod reports;
mod reports_csv;
mod reports_providers;
mod risk_reports;
mod role_kpis;
#[cfg(test)]
mod tests;

use ceo_kpis::*;
use dashboard::*;
use forecasting::*;
use models::*;
use overview_pipeline::*;
use reports::*;
use reports_csv::*;
use reports_providers::*;
use risk_reports::*;
use role_kpis::*;

pub fn router_with_deps<D: StatsDeps>(deps: D) -> Router<AppState> {
    let d1 = deps.clone();
    let d2 = deps.clone();
    let d3 = deps.clone();
    let d4 = deps.clone();
    let d5 = deps.clone();
    let d6 = deps.clone();
    let d7 = deps.clone();
    Router::new()
        .route("/stats/overview", get(overview))
        .route(
            "/stats/ceo/dashboard",
            get(move |state, auth| ceo_dashboard(state, auth, d1.clone())),
        )
        .route(
            "/stats/my-kpis",
            get(move |state, auth| my_kpis(state, auth, d2.clone())),
        )
        .route(
            "/stats/reports/workspace",
            get(move |state, auth, query| reports_workspace(state, auth, query, d3.clone())),
        )
        .route("/stats/reports/export", get(reports_export))
        .route("/stats/forecasting", get(forecasting_workspace))
        .route(
            "/stats/risk-analysis",
            get(move |state, auth| risk_analysis(state, auth, d4.clone())),
        )
        .route("/stats/leads", get(leads_stats))
        .route("/stats/leads/monthly", get(leads_monthly))
        .route("/stats/leads/by-status", get(leads_by_status))
        .route("/stats/orders/by-phase", get(orders_by_phase))
        .route(
            "/stats/appointments/upcoming",
            get(move |state, auth| upcoming_appointments(state, auth, d5.clone())),
        )
        .route(
            "/stats/dashboard/demographics",
            get(move |state, auth, query| dashboard_demographics(state, auth, query, d6.clone())),
        )
        .route(
            "/stats/dashboard/clinical",
            get(move |state, auth, query| dashboard_clinical(state, auth, query, d7.clone())),
        )
        .route(
            "/stats/dashboard/operations",
            get(move |state, auth, query| dashboard_operations(state, auth, query, deps.clone())),
        )
}
