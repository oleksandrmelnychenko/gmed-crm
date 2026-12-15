use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State, rejection::JsonRejection},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::CommercialRounding;

mod account_statement;
mod balance_adjustments;
mod models_helpers;
mod settlement_ledger;
mod summary_ledger;

use account_statement::*;
use balance_adjustments::*;
use models_helpers::*;
use settlement_ledger::*;
use summary_ledger::*;

#[allow(unused_imports)]
pub use account_statement::{staff_balance_summaries, staff_balance_summary};
#[allow(unused_imports)]
pub use models_helpers::{
    INVOICE_RECIPIENT_VALUE, THIRD_PARTY_PAYER, ensure_patient_access_with_deps,
};

pub trait PatientFinancialsDeps: Clone + Send + Sync + 'static {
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

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;
}

pub fn router_with_deps<D: PatientFinancialsDeps>(deps: D) -> Router<AppState> {
    let d_summary = deps.clone();
    let d_ledger = deps.clone();
    let d_export = deps.clone();
    let d_stmt = deps.clone();
    let d_adj_list = deps.clone();
    let d_adj_create = deps.clone();
    let d_adj_rev = deps.clone();
    let d_my_stmt = deps;
    Router::new()
        .route(
            "/patients/{patient_id}/financial-summary",
            get(move |state, auth, path, query| {
                get_patient_financial_summary(state, auth, path, query, d_summary.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/financial-ledger",
            get(move |state, auth, path, query| {
                get_patient_financial_ledger(state, auth, path, query, d_ledger.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/financial-ledger/export",
            get(move |state, auth, path, query| {
                export_patient_financial_ledger(state, auth, path, query, d_export.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/account-statement",
            get(move |state, auth, path, query| {
                get_patient_account_statement(state, auth, path, query, d_stmt.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/balance-adjustments",
            get(move |state, auth, path, query| {
                list_patient_balance_adjustments(state, auth, path, query, d_adj_list.clone())
            })
            .post(move |state, auth, path, body| {
                create_patient_balance_adjustment(state, auth, path, body, d_adj_create.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/balance-adjustments/{adjustment_id}/reversal",
            post(move |state, auth, path, body| {
                reverse_patient_balance_adjustment(state, auth, path, body, d_adj_rev.clone())
            }),
        )
        .route(
            "/me/account-statement",
            get(move |state, auth, query| {
                get_my_account_statement(state, auth, query, d_my_stmt.clone())
            }),
        )
}
