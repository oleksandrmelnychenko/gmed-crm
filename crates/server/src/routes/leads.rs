use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::file_scan::{FileScanOutcome, scan_upload_bytes};
use crate::file_sniff::validate_upload_magic_bytes;
use crate::routes::documents::{NewStoredDocument, persist_document_file};
use crate::state::AppState;
use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Multipart, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{Datelike, NaiveDate};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashSet;
use uuid::Uuid;

mod attachments_intake;
mod conversion;
mod conversion_execute;
mod conversion_transfer;
mod crud;
mod crud_update;
mod listing_pickers;
mod models;
mod qualification;
mod qualification_actions;
mod qualification_readiness;
mod retention_purge;
mod retention_unqualified;
#[cfg(test)]
mod tests;

use attachments_intake::*;
use conversion::*;
use conversion_execute::*;
use conversion_transfer::*;
use crud::*;
use crud_update::*;
use listing_pickers::*;
use models::*;
use qualification::*;
use qualification_actions::*;
use qualification_readiness::*;
use retention_purge::*;
use retention_unqualified::*;

#[allow(unused_imports)]
pub(crate) use attachments_intake::{
    AttachmentImportSummary, LeadAttachmentRefusal, check_lead_attachment, validate_lead_attachment,
};
#[allow(unused_imports)]
pub(crate) use listing_pickers::take_over_patient_login_in_tx;
#[allow(unused_imports)]
pub(crate) use models::{
    LEAD_CONVERTED, RELATION_GUARDIAN_NEEDS_CUSTODY, RELATION_PARENT_UNDER_GUARDIANSHIP,
    converted_patient_languages, lead_converted_response, normalize_intake_language,
    refuse_if_converted,
};
#[allow(unused_imports)]
pub(crate) use qualification::{
    is_legal_guardian_relation, is_minor_on, is_parent_or_guardian_relation,
    normalized_patient_relation_type,
};
pub use retention_purge::{
    ANONYMIZED_FIRST_NAME, ANONYMIZED_LAST_NAME, DEFAULT_ARCHIVED_LEAD_RETENTION_DAYS,
    LeadPurgeReport, auto_purge_stale_archived,
};
#[allow(unused_imports)]
pub(crate) use retention_purge::{
    ERASED_AUDIT_TEXT, LeadFreeTextScrub, anonymised_failure_reason, anonymize_lead_pii,
    failure_reason_is_free_text, scrub_lead_free_text_in_tx,
};
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use retention_purge::{should_auto_purge, should_purge_prospect};
#[doc(hidden)]
pub use retention_unqualified::purge_unqualified_leads;
pub use retention_unqualified::{
    DEFAULT_UNQUALIFIED_LEAD_RETENTION_DAYS, LEAD_PURGED_EVENT, LEAD_PURGED_NOTIFICATION_KIND,
    LEAD_RETENTION_WARNING_EVENT, UNQUALIFIED_LEAD_WARNING_DAYS, UnqualifiedLeadPurgeReport,
    UnqualifiedLeadRetention, auto_purge_unqualified_leads, effective_deletion_at,
    load_unqualified_lead_retention,
};
#[allow(unused_imports)]
pub(crate) use retention_unqualified::{
    is_outside_unqualified_purge, unqualified_lead_deletion_at,
};

pub fn public_router() -> Router<AppState> {
    Router::new().route(
        "/public/lead-intake",
        post(ingest_lead_intake).layer(axum::extract::DefaultBodyLimit::max(30 * 1024 * 1024)),
    )
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/patients/{patient_id}/repeat-intakes",
            get(list_repeat_intakes),
        )
        .route(
            "/patients/{patient_id}/previous-requests",
            get(list_previous_requests),
        )
        .route("/leads", get(list_leads).post(create_lead))
        .route("/leads/referrer-patients", get(list_lead_referrer_patients))
        .route("/leads/guardian-candidates", get(list_guardian_candidates))
        .route(
            "/patients/{patient_id}/repeat-intake",
            post(retired_repeat_patient_intake),
        )
        .route("/leads/{lead_id}", get(get_lead))
        .route("/leads/{lead_id}/update", post(update_lead))
        .route(
            "/leads/{lead_id}/import-attachments",
            post(import_lead_attachments),
        )
        .route(
            "/leads/{lead_id}/promote-console",
            post(promote_lead_to_console),
        )
        .route("/leads/{lead_id}/qualify", post(qualify_lead))
        .route("/leads/{lead_id}/prospect", post(create_prospect_patient))
        .route("/leads/{lead_id}/convert", post(convert_lead))
        .route("/leads/{lead_id}/wizard-convert", post(wizard_convert_lead))
        .route("/leads/{lead_id}/failed-flow", post(resolve_failed_lead))
        .route(
            "/leads/{lead_id}/attachments/{attachment_id}",
            get(download_attachment),
        )
}
