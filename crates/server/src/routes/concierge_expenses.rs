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

use crate::{
    audit,
    auth::middleware::AuthUser,
    file_scan::{FileScanOutcome, scan_upload_bytes},
    file_sniff::validate_upload_magic_bytes,
    money::CommercialRounding,
    routes::documents::{
        MAX_FILE_SIZE, read_document_storage_bytes, remove_document_blob, store_document_blob,
    },
    state::AppState,
};
use gmed_domain::role::Role;

mod context_access;
mod listing_receipts;
mod models_helpers;
mod posting;
mod reject_reverse;
mod submission;
#[cfg(test)]
mod tests;

use context_access::*;
use listing_receipts::*;
use models_helpers::*;
use posting::*;
use reject_reverse::*;
use submission::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/concierge-expenses", get(list_expense_review_queue))
        .route(
            "/tasks/{task_id}/expense-context",
            get(get_task_expense_context),
        )
        .route(
            "/tasks/{task_id}/expenses",
            get(list_task_expenses).post(submit_task_expense),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/receipt",
            get(download_task_receipt),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/post",
            post(post_task_expense),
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
            get(get_expense_context),
        )
        .route(
            "/concierge-services/{service_id}/expenses",
            get(list_expenses).post(submit_expense),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/receipt",
            get(download_receipt),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/post",
            post(post_expense),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/reject",
            post(reject_expense),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/reverse",
            post(reverse_expense),
        )
        .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024))
}
