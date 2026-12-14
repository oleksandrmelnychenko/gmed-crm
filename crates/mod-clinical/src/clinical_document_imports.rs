#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, PRAGMA},
    },
    middleware::map_response,
    response::IntoResponse,
    routing::{get, post},
};
use gmed_doc_engine::file_scan::{FileScanOutcome, scan_upload_bytes};
use gmed_doc_engine::file_sniff::validate_upload_magic_bytes;
use gmed_doc_pdfs::country::is_iso_country_code;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_server_core::{
    audit, auth::middleware::AuthUser, config::is_production_env_from_process, realtime,
    state::AppState,
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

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

pub struct NormalizedCandidateProvenance {
    pub source_candidate_id: Option<String>,
    pub source_import_id: Option<Uuid>,
    pub source_country: Option<String>,
}

pub trait ClinicalDocumentImportsDeps: Clone + Send + Sync + 'static {
    type DocumentScope: Send + Sync;

    fn nfkc(&self, value: &str) -> String;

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

    fn load_assignment_set(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Self::DocumentScope, axum::response::Response>> + Send;

    fn caller_can_view_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
        assignments: &Self::DocumentScope,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn current_user_can_view_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn current_user_can_use_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send;

    fn validate_lab_result_payload(
        &self,
        raw_body: &Value,
    ) -> Result<NormalizedCandidateProvenance, axum::response::Response>;

    fn validate_vital_measurement_payload(
        &self,
        raw_body: &Value,
    ) -> Result<NormalizedCandidateProvenance, axum::response::Response>;
}

async fn apply_no_store_headers(
    mut response: axum::response::Response,
) -> axum::response::Response {
    response
        .headers_mut()
        .insert(PRAGMA, HeaderValue::from_static("no-cache"));
    response.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, max-age=0"),
    );
    response
}

pub fn router_with_deps<D: ClinicalDocumentImportsDeps>(deps: D) -> Router<AppState> {
    let d_list = deps.clone();
    let d_create = deps.clone();
    let d_get = deps.clone();
    let d_delete = deps.clone();
    let d_retry = deps.clone();
    let d_rescan = deps.clone();
    let d_abandon = deps.clone();
    let d_complete = deps.clone();
    let d_prepare = deps.clone();
    let d_persist_med = deps.clone();
    let d_med_history = deps;
    Router::new()
        .route(
            "/patients/{patient_id}/clinical-document-imports",
            get(move |state, auth, path| list_imports(state, auth, path, d_list.clone())).post(
                move |state, auth, path, body| {
                    create_import(state, auth, path, body, d_create.clone())
                },
            ),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}",
            get(move |state, auth, path| get_import(state, auth, path, d_get.clone())).delete(
                move |state, auth, path| delete_import(state, auth, path, d_delete.clone()),
            ),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/retry",
            post(move |state, auth, path| retry_import(state, auth, path, d_retry.clone())),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/rescan",
            post(move |state, auth, path| rescan_import(state, auth, path, d_rescan.clone())),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/abandon",
            post(move |state, auth, path, body| {
                abandon_import(state, auth, path, body, d_abandon.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/complete",
            post(move |state, auth, path, body| {
                complete_import(state, auth, path, body, d_complete.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/prepare",
            post(move |state, auth, path, body| {
                prepare_import(state, auth, path, body, d_prepare.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/clinical-document-imports/{import_id}/medications",
            post(move |state, auth, path, body| {
                persist_imported_medication(state, auth, path, body, d_persist_med.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/medication-import-history",
            get(move |state, auth, path, query| {
                list_medication_import_history(state, auth, path, query, d_med_history.clone())
            }),
        )
        .layer(map_response(apply_no_store_headers))
}
