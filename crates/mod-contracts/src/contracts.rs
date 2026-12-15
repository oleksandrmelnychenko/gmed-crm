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
use gmed_mod_invoices::invoices::termination_settlements;
use gmed_ops_core::access;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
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
pub use agency_services::{priceless_agency_service, reads_agency_catalog_without_prices};
#[allow(unused_imports)]
pub use framework_contracts::{
    effective_patient_contract_status, mark_signed_needs_proof, signature_proof_required_response,
    sync_patient_contract_status_tx,
};
#[allow(unused_imports)]
pub use models::{ClosedOrderQuote, coded_err, future_signed_at_refusal};
pub use quote_lines::{QuoteExpiryRunSummary, run_quote_expiry_once, spawn_quote_expiry_scheduler};
#[allow(unused_imports)]
pub use quote_lines::{
    accept_quote_of_signed_estimate_tx, close_open_order_quotes_for_cancelled_order_tx,
    lock_open_order_quotes_tx, signed_estimate_quote_blocker_tx,
};
#[allow(unused_imports)]
pub use quotes_write::refresh_order_quote_for_document;

pub trait ContractsDeps: Clone + Send + Sync + 'static {
    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn ensure_patient_processing_not_restricted(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn check_contract_agency_signature(
        &self,
        conn: &mut PgConnection,
        contract_id: Option<Uuid>,
        lead_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn contract_subject_details_missing(
        &self,
        conn: &mut PgConnection,
        lead_id: Option<Uuid>,
        patient_id: Option<Uuid>,
        order_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<Vec<String>, sqlx::Error>> + Send;

    fn contract_details_incomplete(&self, missing: &[String]) -> axum::response::Response;

    fn cancel_open_order_appointments_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        order_id: Uuid,
        cancelled_by: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<Uuid>, axum::response::Response>> + Send;

    fn preview_open_orders(
        &self,
        state: &AppState,
        contract_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<Value>, sqlx::Error>> + Send;

    fn publish_terminated_orders(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        contract_id: Uuid,
        orders: &[termination_settlements::TerminatedOrder],
    ) -> impl std::future::Future<Output = ()> + Send;
}

pub fn router_with_deps<D: ContractsDeps>(deps: D) -> Router<AppState> {
    let d_list_fc = deps.clone();
    let d_create_fc = deps.clone();
    let d_get_fc = deps.clone();
    let d_delete_fc = deps.clone();
    let d_status_fc = deps.clone();
    let d_party_fc = deps.clone();
    let d_term_fc = deps.clone();
    let d_preview_fc = deps.clone();
    let d_list_q = deps.clone();
    let d_list_oq = deps.clone();
    let d_create_q = deps.clone();
    let d_get_q = deps.clone();
    let d_delete_q = deps.clone();
    let d_versions_q = deps.clone();
    let d_status_q = deps.clone();
    let d_note_q = deps.clone();
    let d_extend_q = deps;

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
            get(move |state, auth, query| {
                list_framework_contracts(state, auth, query, d_list_fc.clone())
            })
            .post(move |state, auth, body| {
                create_framework_contract(state, auth, body, d_create_fc.clone())
            }),
        )
        .route(
            "/framework-contracts/{contract_id}",
            get(move |state, auth, path| {
                get_framework_contract(state, auth, path, d_get_fc.clone())
            })
            .delete(move |state, auth, path| {
                delete_framework_contract(state, auth, path, d_delete_fc.clone())
            }),
        )
        .route(
            "/framework-contracts/{contract_id}/status",
            post(move |state, auth, path, body| {
                update_framework_contract_status(state, auth, path, body, d_status_fc.clone())
            }),
        )
        .route(
            "/framework-contracts/{contract_id}/contracting-party",
            post(move |state, auth, path, body| {
                set_framework_contract_party(state, auth, path, body, d_party_fc.clone())
            }),
        )
        .route(
            "/framework-contracts/{contract_id}/terminate",
            post(move |state, auth, path, body| {
                terminate_framework_contract(state, auth, path, body, d_term_fc.clone())
            }),
        )
        .route(
            "/framework-contracts/{contract_id}/termination-preview",
            get(move |state, auth, path| {
                preview_framework_contract_termination(state, auth, path, d_preview_fc.clone())
            }),
        )
        .route(
            "/quotes",
            get(move |state, auth, query| list_quotes(state, auth, query, d_list_q.clone())),
        )
        .route(
            "/orders/{order_id}/quotes",
            get(move |state, auth, path| list_order_quotes(state, auth, path, d_list_oq.clone()))
                .post(move |state, auth, path, body| {
                    create_quote(state, auth, path, body, d_create_q.clone())
                }),
        )
        .route(
            "/quotes/{quote_id}",
            get(move |state, auth, path| get_quote(state, auth, path, d_get_q.clone())).delete(
                move |state, auth, path| delete_quote(state, auth, path, d_delete_q.clone()),
            ),
        )
        .route(
            "/quotes/{quote_id}/versions",
            get(move |state, auth, path| {
                list_quote_versions(state, auth, path, d_versions_q.clone())
            }),
        )
        .route(
            "/quotes/{quote_id}/status",
            post(move |state, auth, path, body| {
                update_quote_status(state, auth, path, body, d_status_q.clone())
            }),
        )
        .route(
            "/quotes/{quote_id}/internal-note",
            post(move |state, auth, path, body| {
                update_quote_internal_note(state, auth, path, body, d_note_q.clone())
            }),
        )
        .route(
            "/documents/{id}/extend-quote-validity",
            post(move |state, auth, path, body| {
                extend_estimate_quote_validity(state, auth, path, body, d_extend_q.clone())
            }),
        )
}
