#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, PRAGMA},
    },
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use tower_http::set_header::SetResponseHeaderLayer;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::file_scan::{FileScanOutcome, scan_upload_bytes};
use crate::file_sniff::validate_upload_magic_bytes;
use crate::routes::documents::{is_iso_country_code, read_document_storage_bytes};
use crate::routes::patients::{
    normalize_patient_lab_result_payload, normalize_patient_vital_measurement_payload,
};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

mod lifecycle;
mod medication_normalization;
mod medication_persistence;
mod review_commit;
mod subject_identity;
#[cfg(test)]
mod tests;

use lifecycle::*;
use medication_normalization::*;
use medication_persistence::*;
use review_commit::*;
use subject_identity::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/patients/{patient_id}/clinical-document-imports",
            get(list_imports).post(create_import),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}",
            get(get_import).delete(delete_import),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/retry",
            post(retry_import),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/rescan",
            post(rescan_import),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/abandon",
            post(abandon_import),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/complete",
            post(complete_import),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/prepare",
            post(prepare_import),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/medications",
            post(persist_imported_medication),
        )
        .route(
            "/patients/{patient_id}/medication-import-history",
            get(list_medication_import_history),
        )
        .layer(SetResponseHeaderLayer::overriding(
            PRAGMA,
            HeaderValue::from_static("no-cache"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            CACHE_CONTROL,
            HeaderValue::from_static("private, no-store, max-age=0"),
        ))
}
