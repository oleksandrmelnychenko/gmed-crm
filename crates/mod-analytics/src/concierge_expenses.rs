use std::str::FromStr;

use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, Extension, Multipart, Path, Query, State, rejection::JsonRejection,
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use gmed_doc_engine::{
    app_time, content_disposition,
    file_scan::{FileScanOutcome, scan_upload_bytes},
    file_sniff::{self, validate_upload_magic_bytes},
};
use gmed_domain::role::Role;
use gmed_mod_finance_ops::company_financial_accounts;
use gmed_ops_core::access;
use gmed_server_core::{audit, auth::middleware::AuthUser, realtime, state::AppState};
use gmed_shared::money::CommercialRounding;

pub trait ConciergeExpensesDeps: Clone + Send + Sync + 'static {
    fn max_file_size(&self) -> usize;

    fn external_invoice_service_required(&self) -> &'static str;

    fn coded_err(&self, status: StatusCode, code: &str, message: &str) -> Response;

    /// The rule of the order pages: what a role does not open there, it is
    /// not offered for a receipt either.
    fn can_access_order(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send;

    fn ensure_task_for_service(
        &self,
        state: &AppState,
        service_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send;

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send;

    fn store_document_blob(
        &self,
        data: &[u8],
        original_filename: &str,
    ) -> impl std::future::Future<Output = Result<(i64, String, String), Response>> + Send;

    fn remove_document_blob(
        &self,
        storage_key: &str,
    ) -> impl std::future::Future<Output = ()> + Send;
}

mod advances;
mod context_access;
mod listing_receipts;
mod models_helpers;
mod payouts;
mod posting;
mod reject_reverse;
mod submission;
#[cfg(test)]
mod tests;

use advances::*;
use context_access::*;
use listing_receipts::*;
use models_helpers::*;
use payouts::*;
use posting::*;
use reject_reverse::*;
use submission::*;

pub fn router_with_deps<D: ConciergeExpensesDeps>(deps: D) -> Router<AppState> {
    let max_body = deps.max_file_size() + 1024 * 1024;
    let d1 = deps.clone();
    let d2 = deps.clone();
    let d3 = deps.clone();
    let d4 = deps.clone();
    let d5 = deps.clone();
    let d6 = deps.clone();
    let d7 = deps.clone();
    let d8 = deps.clone();
    Router::new()
        .route("/concierge-expenses", get(list_expense_review_queue))
        .route("/concierge-expenses/mine", get(list_my_expenses))
        .route(
            "/concierge-expense-payouts",
            get(list_expense_payouts).post(create_expense_payout),
        )
        .route(
            "/concierge-expense-payouts/{payout_id}/reversal",
            post(reverse_expense_payout),
        )
        .route(
            "/concierge-advances",
            get(list_advances).post(create_advance),
        )
        .route(
            "/concierge-advances/{advance_id}/reversal",
            post(reverse_advance),
        )
        .route(
            "/tasks/{task_id}/expense-context",
            get(move |state, auth, path| get_task_expense_context(state, auth, path, d7.clone())),
        )
        .route(
            "/tasks/{task_id}/expenses",
            get(list_task_expenses).post(move |state, auth, path, multipart| {
                submit_task_expense(state, auth, path, multipart, d1.clone())
            }),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/receipt",
            get(move |state, auth, path| download_task_receipt(state, auth, path, d2.clone())),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/correct",
            post(move |state, auth, path, multipart| {
                correct_task_expense(state, auth, path, multipart, d8.clone())
            }),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/post",
            post(move |state, auth, path, body| {
                post_task_expense(state, auth, path, body, d3.clone())
            }),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/reject",
            post(reject_task_expense),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/reverse",
            post(reverse_task_expense),
        )
        .route(
            "/concierge-services/{service_id}/expense-context",
            get(move |state, auth, path| get_expense_context(state, auth, path, d4.clone())),
        )
        .route(
            "/concierge-services/{service_id}/expenses",
            get(list_expenses).post(move |state, auth, path, multipart| {
                submit_expense(state, auth, path, multipart, d5.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/receipt",
            get(move |state, auth, path| download_receipt(state, auth, path, d6.clone())),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/post",
            post(move |state, auth, path, body| {
                post_expense(state, auth, path, body, deps.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/reject",
            post(reject_expense),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/reverse",
            post(reverse_expense),
        )
        .layer(DefaultBodyLimit::max(max_body))
}
