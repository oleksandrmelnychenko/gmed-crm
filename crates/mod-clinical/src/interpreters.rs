use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Multipart, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::{collections::HashSet, str::FromStr};
use uuid::Uuid;

use gmed_doc_engine::{
    app_time, content_disposition, email_address,
    file_scan::{FileScanOutcome, scan_upload_bytes},
    file_sniff::{self, validate_upload_magic_bytes},
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_ops_core::interpreter_suggestions::load_appointment_interpreter_suggestions_for_actor;
use gmed_server_core::{
    audit, auth::middleware::AuthUser, config::is_production_env_from_process, state::AppState,
};

mod access_policy;
mod languages;
mod models;
mod operations;
mod profile_documents;
mod profiles;
mod serialization;
mod structured_write;
#[cfg(test)]
mod tests;

use access_policy::*;
use languages::*;
use models::*;
use operations::*;
use profile_documents::*;
use profiles::*;
use serialization::*;
use structured_write::*;

pub struct InterpreterProfileDocumentPersistInput<'a> {
    pub auto_name: &'a str,
    pub original_filename: &'a str,
    pub document_kind: &'a str,
    pub mime_type: &'a str,
    pub notes: Option<&'a str>,
    pub document_date: NaiveDate,
    pub uploaded_by: Uuid,
}

pub trait InterpretersDeps: Clone + Send + Sync + 'static {
    fn max_file_size(&self) -> usize;

    fn invalid_citizenship_message(&self) -> &'static str;

    fn normalize_citizenships(&self, codes: &[String]) -> Result<Vec<String>, &'static str>;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn persist_profile_document(
        &self,
        state: &AppState,
        data: &[u8],
        input: &InterpreterProfileDocumentPersistInput<'_>,
    ) -> impl std::future::Future<
        Output = Result<(Uuid, i64, String, String), axum::response::Response>,
    > + Send;

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send;
}

pub fn router_with_deps<D: InterpretersDeps>(deps: D) -> Router<AppState> {
    let d_create = deps.clone();
    let d_update = deps.clone();
    let d_upload = deps.clone();
    let d_download = deps.clone();
    let d_suggest = deps;
    Router::new()
        .route(
            "/interpreters",
            get(list_interpreter_profiles).post(move |state, auth, body| {
                create_standalone_interpreter_profile(state, auth, body, d_create.clone())
            }),
        )
        .route(
            "/interpreters/{interpreter_id}/profile",
            get(get_interpreter_profile).put(move |state, auth, path, body| {
                update_interpreter_profile(state, auth, path, body, d_update.clone())
            }),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/operations",
            get(get_interpreter_profile_operations),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/documents",
            post(move |state, auth, path, multipart| {
                upload_interpreter_profile_document(state, auth, path, multipart, d_upload.clone())
            }),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/documents/{document_id}/download",
            get(move |state, auth, path| {
                download_interpreter_profile_document(state, auth, path, d_download.clone())
            }),
        )
        .route(
            "/appointments/{appointment_id}/interpreter-suggestions",
            get(move |state, auth, path| {
                get_interpreter_suggestions(state, auth, path, d_suggest.clone())
            }),
        )
        .route(
            "/interpreters/{interpreter_id}/languages",
            get(list_interpreter_languages).post(replace_interpreter_languages),
        )
}
