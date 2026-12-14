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

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::routes::me::resolve_self_patient_id;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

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
pub(crate) use account_statement::staff_balance_summary;
#[allow(unused_imports)]
pub(crate) use models_helpers::{
    INVOICE_RECIPIENT_VALUE, THIRD_PARTY_PAYER, ensure_patient_access,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/patients/{patient_id}/financial-summary",
            get(get_patient_financial_summary),
        )
        .route(
            "/patients/{patient_id}/financial-ledger",
            get(get_patient_financial_ledger),
        )
        .route(
            "/patients/{patient_id}/financial-ledger/export",
            get(export_patient_financial_ledger),
        )
        .route(
            "/patients/{patient_id}/account-statement",
            get(get_patient_account_statement),
        )
        .route(
            "/patients/{patient_id}/balance-adjustments",
            get(list_patient_balance_adjustments).post(create_patient_balance_adjustment),
        )
        .route(
            "/patients/{patient_id}/balance-adjustments/{adjustment_id}/reversal",
            post(reverse_patient_balance_adjustment),
        )
        .route("/me/account-statement", get(get_my_account_statement))
}
