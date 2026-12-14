use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::documents::StagedDocumentDelete;
use crate::routes::lead_payer;
use crate::routes::lead_portal_guardians::same_person_name;
use crate::routes::lead_portal_intake::{
    self as intake, AccessKind, FieldError, UploadKind, field_error,
};
use crate::services::citizenships::{normalize_citizenships, normalize_country_code};
use crate::state::AppState;
use axum::{
    Json,
    extract::{Extension, Multipart, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{DateTime, NaiveDate, Utc};
use gmed_domain::access::capabilities::Capability;
use serde_json::{Map, Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};
use std::collections::HashMap;
use uuid::Uuid;

mod cabinet;
mod loader;
mod models;
mod payloads;
mod readiness;
mod staff;
mod storage;
#[cfg(test)]
mod tests;

use cabinet::*;
use models::*;
use payloads::*;
#[cfg(test)]
use staff::*;
use storage::*;

#[allow(unused_imports)]
pub(crate) use cabinet::{
    country_question_fields, country_question_missing, remove_my_representative,
    representative_question_fields, save_my_country_questions, update_my_representation,
    upload_my_representative_authority_document, upload_my_representative_identity_document,
    upsert_my_representative,
};
#[allow(unused_imports)]
pub(crate) use loader::{
    load, load_on, min_reused_upload_time, payer_same_person, subject_of, subject_representative,
};
#[allow(unused_imports)]
pub(crate) use models::{
    ACCESS_STAFF, Answers, CUSTODY_GUARDIAN, CUSTODY_JOINT, CUSTODY_SOLE_PARENT, Extras, Loaded,
    REPRESENTATION_MARKER, ROLE_AUTHORISED_REPRESENTATIVE, ROLE_LEGAL_GUARDIAN,
    ROLE_LEGAL_REPRESENTATIVE, Representation, Representative, SLOT_AGENT, SLOT_GUARDIAN,
    SLOT_REP1, SLOT_REP2, UPLOAD_AUTHORITY, UPLOAD_IDENTITY, Upload, entry_id, name_parts, resolve,
};
#[allow(unused_imports)]
pub(crate) use payloads::{
    marker_value, mask_patient_linked, portal_payload, staff_payload, updated_at,
};
#[allow(unused_imports)]
pub(crate) use readiness::{
    SignatureDetails, check_identity_confirmation, consent_details_missing,
    consent_subject_details_missing, contract_details_incomplete, contract_details_missing,
    contract_subject_details_missing, form_parent_signer, missing_for_contract,
    missing_for_contract_party, missing_for_form_parent, missing_for_representative,
    missing_for_submit, patient_identity_missing, signature_details_incomplete,
    signature_details_missing,
};
#[allow(unused_imports)]
pub(crate) use staff::{
    ACCESS_REVOKED_CUSTODY_CHANGED, BillingRolesBefore, CUSTODY_CHANGE_PAYER_ROLE,
    end_patient_access_after_staff_change, keep_represented_contacts, notify_custody_access_ended,
    remove_lead_representative, remove_lead_trusted_contact, revoke_access_of_former_guardians,
    revoke_unplaced_parent_access, set_lead_custody, update_lead_representative_details,
    upload_lead_representative_authority_document, upload_lead_representative_identity_document,
};
#[allow(unused_imports)]
pub(crate) use storage::{
    CONTACT_DETAIL_FIELDS, ContactDetailsEdit, ensure_row_for_upload, publish_cabinet_change,
    sync_wizard_contacts, upload_target,
};
