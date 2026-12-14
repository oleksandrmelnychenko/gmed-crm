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

use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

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

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/stats/overview", get(overview))
        .route("/stats/ceo/dashboard", get(ceo_dashboard))
        .route("/stats/my-kpis", get(my_kpis))
        .route("/stats/reports/workspace", get(reports_workspace))
        .route("/stats/reports/export", get(reports_export))
        .route("/stats/forecasting", get(forecasting_workspace))
        .route("/stats/risk-analysis", get(risk_analysis))
        .route("/stats/leads", get(leads_stats))
        .route("/stats/leads/monthly", get(leads_monthly))
        .route("/stats/leads/by-status", get(leads_by_status))
        .route("/stats/orders/by-phase", get(orders_by_phase))
        .route("/stats/appointments/upcoming", get(upcoming_appointments))
        .route("/stats/dashboard/demographics", get(dashboard_demographics))
        .route("/stats/dashboard/clinical", get(dashboard_clinical))
        .route("/stats/dashboard/operations", get(dashboard_operations))
}
