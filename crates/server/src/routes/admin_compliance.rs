use std::io::{Cursor, Write};

use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;
use zip::write::SimpleFileOptions;

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

mod consents;
mod erasure_anonymization;
mod erasure_scrubbing;
mod export_payload;
mod export_rules;
mod models;
mod privacy_requests;
#[cfg(test)]
mod tests;

use consents::*;
use erasure_anonymization::*;
use erasure_scrubbing::*;
use export_payload::*;
use export_rules::*;
use models::*;
use privacy_requests::*;

#[allow(unused_imports)]
pub(crate) use erasure_anonymization::anonymize_patient_identity;
#[allow(unused_imports)]
pub(crate) use export_payload::{build_patient_export_payload, export_patient_data_response};
#[allow(unused_imports)]
pub(crate) use export_rules::{
    OTHER_PERSON_EXPORT_TYPES, PORTAL_EXPORT_CLOSED_TYPES, PatientExportAudience,
    PatientExportFormat, PatientExportQuery, parse_patient_export_format,
};
#[allow(unused_imports)]
pub(crate) use models::{
    OpenBusiness, load_open_business, load_open_business_in_tx,
    privacy_request_requires_identity_verification,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/admin/compliance/patient/{patient_id}/export",
            get(export_patient_data),
        )
        .route(
            "/admin/compliance/patient/{patient_id}/restriction/lift",
            post(lift_processing_restriction),
        )
        .route(
            "/admin/compliance/patient/{patient_id}/recipients",
            get(list_patient_recipients),
        )
        .route(
            "/admin/compliance/patient/{patient_id}/consents",
            get(list_patient_consents).post(upsert_patient_consent),
        )
        .route(
            "/admin/compliance/patient/{patient_id}/privacy-requests",
            get(list_patient_privacy_requests).post(create_patient_privacy_request),
        )
        .route("/admin/compliance/patient-lookup", get(patient_lookup))
        .route("/admin/compliance/consents", get(consent_dashboard))
        .route("/admin/compliance/consents/expired", get(expired_consents))
        .route(
            "/admin/compliance/privacy-requests",
            get(list_privacy_requests),
        )
        .route(
            "/admin/compliance/privacy-requests/{request_id}/review",
            post(review_privacy_request),
        )
        .route(
            "/admin/compliance/privacy-requests/{request_id}/step",
            post(record_privacy_request_step),
        )
        .route(
            "/admin/compliance/privacy-requests/{request_id}/execute",
            post(execute_privacy_request),
        )
}
