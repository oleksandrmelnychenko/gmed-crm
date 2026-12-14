use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::routes::invoices::termination_settlements;
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post, put},
};
use chrono::{DateTime, NaiveDate, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

mod agency_services;
mod framework_contracts;
mod models;
mod quote_lines;
mod quotes_read;
mod quotes_write;
#[cfg(test)]
mod tests;

use agency_services::*;
use framework_contracts::*;
use models::*;
use quote_lines::*;
use quotes_read::*;
use quotes_write::*;

#[allow(unused_imports)]
pub(crate) use agency_services::{priceless_agency_service, reads_agency_catalog_without_prices};
#[allow(unused_imports)]
pub(crate) use framework_contracts::{
    effective_patient_contract_status, mark_signed_needs_proof, signature_proof_required_response,
    sync_patient_contract_status_tx,
};
#[allow(unused_imports)]
pub(crate) use models::{ClosedOrderQuote, coded_err, future_signed_at_refusal};
pub use quote_lines::{QuoteExpiryRunSummary, run_quote_expiry_once, spawn_quote_expiry_scheduler};
#[allow(unused_imports)]
pub(crate) use quote_lines::{
    accept_quote_of_signed_estimate_tx, close_open_order_quotes_for_cancelled_order_tx,
    lock_open_order_quotes_tx, signed_estimate_quote_blocker_tx,
};
#[allow(unused_imports)]
pub(crate) use quotes_write::refresh_order_quote_for_document;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/agency-services",
            get(list_agency_services).post(create_agency_service),
        )
        .route("/agency-services/order", put(reorder_agency_services))
        .route(
            "/agency-services/{service_id}/update",
            post(update_agency_service),
        )
        .route(
            "/agency-services/{service_id}/price-versions",
            post(create_agency_service_price_version),
        )
        .route(
            "/agency-services/{service_id}/price-versions/{price_version_id}",
            post(update_agency_service_price_version).delete(delete_agency_service_price_version),
        )
        .route(
            "/agency-services/{service_id}",
            delete(delete_agency_service),
        )
        .route(
            "/framework-contracts",
            get(list_framework_contracts).post(create_framework_contract),
        )
        .route(
            "/framework-contracts/{contract_id}",
            get(get_framework_contract).delete(delete_framework_contract),
        )
        .route(
            "/framework-contracts/{contract_id}/status",
            post(update_framework_contract_status),
        )
        .route(
            "/framework-contracts/{contract_id}/contracting-party",
            post(set_framework_contract_party),
        )
        .route(
            "/framework-contracts/{contract_id}/terminate",
            post(terminate_framework_contract),
        )
        .route(
            "/framework-contracts/{contract_id}/termination-preview",
            get(preview_framework_contract_termination),
        )
        .route("/quotes", get(list_quotes))
        .route(
            "/orders/{order_id}/quotes",
            get(list_order_quotes).post(create_quote),
        )
        .route("/quotes/{quote_id}", get(get_quote).delete(delete_quote))
        .route("/quotes/{quote_id}/versions", get(list_quote_versions))
        .route("/quotes/{quote_id}/status", post(update_quote_status))
        .route(
            "/quotes/{quote_id}/internal-note",
            post(update_quote_internal_note),
        )
        .route(
            "/documents/{id}/extend-quote-validity",
            post(extend_estimate_quote_validity),
        )
}
