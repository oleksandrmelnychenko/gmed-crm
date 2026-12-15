use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::consent_choices;
use crate::routes::documents::{MAX_FILE_SIZE, NewStoredDocument, persist_document_file};
use crate::routes::lead_invoice_recipient;
use crate::routes::lead_payer::{
    self, PaymentRouteBy, PortalBillingError, PortalBillingPatch, PortalFundsError,
    PortalFundsPatch, PortalPayerError, PortalPayerInput,
};
use crate::routes::lead_representatives;
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post, put},
};
use chrono::{DateTime, NaiveDate, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

mod cabinet_handlers;
pub(crate) mod consents_access;
mod consents_trusted;
mod intake_state;
mod personal_identification;
mod services;
mod staff_intake;
#[cfg(test)]
mod tests;
mod uploads_submit;

use cabinet_handlers::*;
use consents_access::*;
use consents_trusted::*;
use intake_state::*;
use personal_identification::*;
use staff_intake::*;
use uploads_submit::*;

#[allow(unused_imports)]
pub(crate) use cabinet_handlers::{EnhancedDetailsPatch, apply_profile_patch};
#[allow(unused_imports)]
pub(crate) use consents_access::{
    ARCHIVED_LEAD_SQL, AccessKind, AfterSend, ConsentPurpose, GUARDIAN_ONLY,
    HEALTH_CONSENT_VERSION, OWN_LOGIN_CLOSED_SQL, PORTAL_LEAD_SQL, REQUEST_ALREADY_SENT,
    accessible_leads, active_consent, after_send_refusal, changes_await_send, coded,
    consent_text_kind, err, follow_up_open, guardian_only, health_consent_refusal,
    health_consent_text, inquiry_consent_text, internal, is_lead_only_login, is_staff_user,
    lead_portal_allows_path, lock_my_lead, me_portal, my_lead_access, not_found, own_login_closed,
    refused_after_send, request_already_sent, request_sent, require_cabinet_editor,
    require_patient,
};
pub use consents_access::{LeadVideoCallTarget, active_lead_portal_targets, lead_portal_guard};
pub use consents_trusted::TRUSTED_PERSON_EXISTS;
#[allow(unused_imports)]
pub(crate) use consents_trusted::{
    STAFF_CONSENT_CHANNELS, disclosure_company_name, load_trusted_persons, staff_consent_record,
};
#[allow(unused_imports)]
pub(super) use intake_state::CHANGED_SINCE_SUBMIT_SQL;
#[allow(unused_imports)]
pub(crate) use intake_state::{
    ExtraQuestions, ExtraState, PAYER_UPLOAD_KINDS, REFUSED_EXPIRED, REFUSED_UNREADABLE,
    RELATIONSHIP_PROOF_KIND, RefusedIdentityUpload, ReusedIdentityDocument, SELF_FUNDS_PROOF_KIND,
    UploadKind, extra_state, payment_route_by, refused_identity_uploads, request_payload,
    reused_own_identity_documents, upload_file_name, upload_taken_over, with_invoice_recipient,
};
#[allow(unused_imports)]
pub(crate) use personal_identification::{
    BILLING_MARKER, ENHANCED_DETAILS_MARKER, FieldError, ID_DOCUMENT_TYPE_VALUES,
    INVOICE_RECIPIENT_MARKER, Identification, IdentificationPatch, PAYER_MARKER, PROGRESS_FIELDS,
    PersonalData, PersonalDataPatch, STATEMENTS_MARKER, apply_identification_patch,
    apply_personal_data_patch, clean_city, clean_long_text, clean_name, clean_phone, clean_text,
    field_error, insurance_details_missing, load_identification, marker_time,
    name_needs_latin_spelling, one_of, optional_date, portal_update_time, unsent_personal_fields,
    value_marker,
};
#[allow(unused_imports)]
pub(crate) use staff_intake::{
    load_list_progress, purge_portal_intake_in_tx, upload_document_meta,
};
#[allow(unused_imports)]
pub(crate) use uploads_submit::{
    DOCUMENTS_ADDED_NOTICE, IDENTITY_DOCUMENT_MIME_TYPES, LEAD_NOTIFICATION_RECIPIENTS_SQL,
    LEAD_UPLOAD_ACCEPT, STAFF_UPLOAD_SOURCE, StoredUpload, content_sha256, discard_stored_document,
    duplicate_document, is_duplicate_upload, is_heic_upload, notify_lead_staff,
    notify_lead_staff_with, read_upload_file, store_my_upload, store_upload_document,
    unsupported_upload,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/lead-requests", get(list_my_lead_requests))
        .route("/me/lead-requests/{lead_id}", get(get_my_lead_request))
        .route(
            "/me/lead-requests/{lead_id}/services",
            post(services::update),
        )
        .route(
            "/me/lead-requests/{lead_id}/personal-data",
            post(update_my_personal_data),
        )
        .route("/me/lead-requests/{lead_id}/payer", post(update_my_payer))
        .route(
            "/me/lead-requests/{lead_id}/billing",
            post(update_my_billing),
        )
        .route(
            "/me/lead-requests/{lead_id}/enhanced-details",
            post(update_my_enhanced_details),
        )
        .route(
            "/me/lead-requests/{lead_id}/funds-proof",
            post(upload_my_funds_proof).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/me/lead-requests/{lead_id}/identification",
            post(update_my_identification),
        )
        .route(
            "/me/lead-requests/{lead_id}/identity-document",
            post(upload_my_identity_document)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/me/lead-requests/{lead_id}/representation",
            post(lead_representatives::update_my_representation),
        )
        .route(
            "/me/lead-requests/{lead_id}/representatives/{representative_id}",
            post(lead_representatives::upsert_my_representative)
                .delete(lead_representatives::remove_my_representative),
        )
        .route(
            "/me/lead-requests/{lead_id}/representatives/{representative_id}/identity-document",
            post(lead_representatives::upload_my_representative_identity_document)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/me/lead-requests/{lead_id}/representatives/{representative_id}/authority-document",
            post(lead_representatives::upload_my_representative_authority_document)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route("/me/lead-requests/{lead_id}/consent", post(give_consent))
        .route(
            "/me/lead-requests/{lead_id}/consent/revoke",
            post(revoke_consent),
        )
        .route(
            "/me/lead-requests/{lead_id}/consent-choices",
            post(save_consent_choices),
        )
        .route(
            "/me/lead-requests/{lead_id}/trusted-persons",
            post(save_trusted_persons),
        )
        .route(
            "/me/lead-requests/{lead_id}/documents",
            post(upload_my_lead_document).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/me/lead-requests/{lead_id}/documents/{document_id}",
            delete(withdraw_my_lead_document),
        )
        .route(
            "/me/lead-requests/{lead_id}/submit",
            post(submit_my_lead_request),
        )
        .route(
            "/leads/{lead_id}/portal-intake",
            get(get_lead_portal_intake),
        )
        .route(
            "/leads/{lead_id}/portal-intake/fill-mode",
            post(set_step1_fill_mode),
        )
        .route(
            "/leads/{lead_id}/portal-intake/documents/{document_id}/review",
            post(review_portal_upload),
        )
        .route(
            "/leads/{lead_id}/portal-intake/documents/{document_id}/move",
            post(move_portal_upload),
        )
        .route(
            "/leads/{lead_id}/representation",
            post(lead_representatives::set_lead_custody),
        )
        .route(
            "/leads/{lead_id}/representatives/{representative_id}",
            delete(lead_representatives::remove_lead_representative),
        )
        .route(
            "/leads/{lead_id}/representatives/{representative_id}/details",
            put(lead_representatives::update_lead_representative_details),
        )
        .route(
            "/leads/{lead_id}/trusted-contacts/{representative_id}",
            delete(lead_representatives::remove_lead_trusted_contact),
        )
        .route("/leads/{lead_id}/trusted-persons", post(add_trusted_person))
        .route(
            "/leads/{lead_id}/trusted-persons/{index}",
            post(correct_trusted_person).put(edit_trusted_person),
        )
}
