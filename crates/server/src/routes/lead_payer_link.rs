use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::auth::tokens::hash_token;
use crate::mail::connection::current_mailer;
use crate::mail::templates::{self, MailLanguage, PayerCodeEmail, PayerInvitationEmail};
use crate::mail::{MailError, OutgoingEmail, error_response};
use crate::routes::documents::{MAX_FILE_SIZE, NewStoredDocument, persist_document_file};
use crate::routes::invoices::payer::is_plausible_email;
use crate::routes::lead_enhanced_check::{self, EnhancedCheck};
use crate::routes::lead_payer::{
    self, Declaration, PaymentRouteBy, PortalBillingError, PortalBillingPatch,
};
use crate::routes::lead_portal_intake::{
    self as intake, FieldError, PORTAL_LEAD_SQL, UploadKind, coded, field_error,
};
use crate::routes::lead_representatives::{self, Representative};
use crate::services::citizenships::{normalize_citizenships, normalize_country_code};
use crate::state::AppState;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use chrono::{DateTime, Duration, NaiveDate, SecondsFormat, SubsecRound, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use rand::RngExt;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

mod lifecycle_exports;
mod parent_cabinet;
mod public_handlers;
mod questionnaire_session;
mod staff_paper;
mod statements;
#[cfg(test)]
mod tests;

use lifecycle_exports::*;
use parent_cabinet::*;
use public_handlers::*;
use questionnaire_session::*;
use staff_paper::*;
use statements::*;

#[allow(unused_imports)]
pub(crate) use lifecycle_exports::{
    PackageSubject, PayerOwnerLine, PayerSelfDisclosure, SubmittedPayer, answered_by_payer,
    cabinet_summary, intake_summary, link_can_be_sent, link_sent_for, names_another_payer,
    package_subject, paper_self_disclosure, payer_changed_in_tx, payer_has_records,
    payer_submitted_at, purge_in_tx, revoke_for_archive, revoke_for_cabinet_payer,
    revoke_for_conversion, self_disclosure, submitted_payer,
};
#[allow(unused_imports)]
pub(crate) use questionnaire_session::{funds_source_label, payment_route_marker};
pub use statements::{HEADER_LINK, HEADER_SESSION};
#[allow(unused_imports)]
pub(crate) use statements::{PREVIOUS_PAYER_PREFIX, PRIVACY_TEXT_VERSION, SOURCE_STAFF, same_hash};

pub fn public_tight_router() -> Router<AppState> {
    Router::new()
        .route("/public/payer-link", get(open_link))
        .route("/public/payer-link/code", post(send_code))
        .route("/public/payer-link/verify", post(verify_code))
        .layer(middleware::from_fn(payer_link_guard))
}

pub fn public_router() -> Router<AppState> {
    Router::new()
        .route(
            "/public/payer-link/questionnaire",
            get(get_questionnaire).post(patch_questionnaire),
        )
        .route("/public/payer-link/consent", post(give_consent))
        .route(
            "/public/payer-link/identity-document",
            post(upload_identity_document)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/public/payer-link/register-extract",
            post(upload_register_extract).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/public/payer-link/funds-proof",
            post(upload_funds_proof).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/public/payer-link/documents/{document_id}",
            delete(withdraw_upload),
        )
        .route(
            "/public/payer-link/documents/{document_id}/identity-recognition",
            post(recognize_upload),
        )
        .route("/public/payer-link/submit", post(submit))
        .route("/public/payer-link/code-status", get(code_status))
        .layer(middleware::from_fn(payer_link_guard))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/leads/{lead_id}/payer-link",
            get(staff_get).post(staff_send),
        )
        .route("/leads/{lead_id}/payer-link/revoke", post(staff_revoke))
        .route(
            "/leads/{lead_id}/payer-link/manual-code",
            post(staff_manual_code),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire",
            get(paper_get).post(paper_patch),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/consent",
            post(paper_consent),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/identity-document",
            post(paper_identity_document).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/identity-document-data",
            put(paper_identity_data),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/funds-proof",
            post(paper_funds_proof).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/submit",
            post(paper_submit),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/reopen",
            post(paper_reopen),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire",
            get(cabinet_get).post(cabinet_patch),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire/consent",
            post(cabinet_consent),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire/funds-proof",
            post(cabinet_funds_proof).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire/submit",
            post(cabinet_submit),
        )
}
