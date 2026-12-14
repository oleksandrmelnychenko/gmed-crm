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

use crate::auth::middleware::AuthUser;
use crate::file_scan::{FileScanOutcome, scan_upload_bytes};
use crate::file_sniff::validate_upload_magic_bytes;
use crate::routes::documents::{
    MAX_FILE_SIZE, NewStoredDocument, persist_document_file, read_document_storage_bytes,
};
use crate::services::interpreter_suggestions::load_appointment_interpreter_suggestions_for_actor;
use crate::state::AppState;
use crate::{access, audit};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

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

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/interpreters",
            get(list_interpreter_profiles).post(create_standalone_interpreter_profile),
        )
        .route(
            "/interpreters/{interpreter_id}/profile",
            get(get_interpreter_profile).put(update_interpreter_profile),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/operations",
            get(get_interpreter_profile_operations),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/documents",
            post(upload_interpreter_profile_document),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/documents/{document_id}/download",
            get(download_interpreter_profile_document),
        )
        .route(
            "/appointments/{appointment_id}/interpreter-suggestions",
            get(get_interpreter_suggestions),
        )
        .route(
            "/interpreters/{interpreter_id}/languages",
            get(list_interpreter_languages).post(replace_interpreter_languages),
        )
}
