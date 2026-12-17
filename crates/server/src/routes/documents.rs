#![allow(clippy::result_large_err, clippy::too_many_arguments)]
#[path = "gwg_legal_entity_sheet.rs"]
mod gwg_legal_entity;
#[path = "order_intake_documents.rs"]
mod intake_documents;

pub(crate) use gwg_legal_entity::{
    FORM_BINDING_KEY as GWG_SHEET_FORM_KEY, LEGAL_ENTITY_FORM as GWG_LEGAL_ENTITY_FORM,
    signature_missing as gwg_legal_entity_signature_missing,
};

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path as FsPath, PathBuf},
    sync::OnceLock,
};

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post, put},
};
use chrono::{Datelike, NaiveDate, NaiveTime};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::services::contracting_party::{CourtGuardian, PartyKind};

use crate::{
    access, audit,
    auth::middleware::AuthUser,
    file_scan::{FileScanOutcome, scan_upload_bytes},
    file_sniff::validate_upload_magic_bytes,
    money,
    routes::{
        me::resolve_self_patient_id,
        patients::{
            PATIENT_LABEL_FORMATS, PatientLabelAgencySettings, PatientLabelFormat,
            load_patient_label_agency_settings, patient_label_country_code,
            patient_label_salutation,
        },
    },
    state::AppState,
};
use gmed_domain::{
    access::{
        capabilities::Capability,
        data_sensitivity::DataSensitivity,
        policy::{self, AccessContext},
        resource_access::{
            AccessCapability, AccessRuleSource, ResourceAccessDecision, ResourceAccessRequest,
            ResourceType, passes_absolute_resource_boundary,
        },
        share_status::ShareStatus,
    },
    role::Role,
};

mod acl;
mod acl_metadata;
mod category_directory;
mod clinical_contract_pdfs;
mod clinical_pdfs;
mod directory_names;
mod generation;
mod generation_clinical;
mod generation_helpers;
mod generation_lead;
mod generation_order;
mod gwg_aml;
mod gwg_aml_pdfs;
mod invoice_payer;
mod lead_forms;
mod lead_forms_disclosure;
mod legal_forms;
mod legal_forms_contracts;
mod legal_forms_patient;
mod listing;
mod ocr;
mod pdf_admin_layout;
mod pdf_layout;
mod shares;
mod signatures;
mod storage;
mod templates;
mod templates_catalog;
#[cfg(test)]
mod tests;
mod translations;
mod translations_render;
mod uploads_portal;
mod uploads_portal_release;
mod uploads_staff;

use acl::*;
use acl_metadata::*;
use category_directory::*;
use clinical_contract_pdfs::*;
use clinical_pdfs::*;
pub(crate) use directory_names::attach_directory_names;
use generation::*;
use generation_clinical::*;
use generation_helpers::*;
use generation_lead::*;
use generation_order::*;
use gwg_aml::*;
use gwg_aml_pdfs::*;
pub(crate) use invoice_payer::attach_invoice_payer;
use lead_forms::*;
use lead_forms_disclosure::*;
use legal_forms::*;
use legal_forms_contracts::*;
use legal_forms_patient::*;
use listing::*;
use ocr::*;
use pdf_admin_layout::*;
use pdf_layout::*;
use shares::*;
use signatures::*;
use storage::*;
use templates::*;
use templates_catalog::*;
use translations::*;
use translations_render::*;
use uploads_portal::*;
use uploads_portal_release::*;
use uploads_staff::*;

#[allow(unused_imports)]
pub(crate) use acl::{
    DocumentAclCandidates, DocumentPatientScope, caller_can_view_document, can_view_document_row,
    consent_document_closed_to_role, current_user_can_use_document, current_user_can_view_document,
    document_access_allowed, funds_evidence_closed_to_role, gwg_identity_copy_closed_to_role,
    is_consent_document_row, load_assignment_set, load_document_acl_candidates,
    signature_document_access,
};
#[allow(unused_imports)]
pub(crate) use generation_lead::{
    LeadDocumentGeneration, SystemConsentFormVersion, generate_consent_form_version_as_system,
    generate_lead_document,
};
#[cfg(test)]
pub(crate) use gwg_aml_pdfs::{GWG_STAFF_INSTRUCTIONS, GwgStaffReliability, GwgStaffTrainingSheet};
pub(crate) use lead_forms::payer_estimate_catalog_rows;
pub(crate) use lead_forms_disclosure::lead_single_form_group;
#[allow(unused_imports)]
pub(crate) use legal_forms::{
    CabinetPayingParent, adult_betreuer, contracting_parent_contact, contracting_parents_of_lead,
    decide_paying_parent, form_parent_contact, narrow_patient_party_to_paying_parent,
    only_paying_parent, paying_parent_contact,
};
pub(crate) use listing::visible_patient_document_ids;
pub(crate) use ocr::{create_private_ocr_temp_file, document_ocr_semaphore};
pub(crate) use pdf_admin_layout::{
    AGENCY_TEMPLATE_PAGE_FRAME, GeneratedPdf, SIGNATURE_ANCHORS_BINDING_KEY, SignatureAnchor,
    agency_template_preview_pdf,
};
pub(crate) use shares::THIRD_PARTY_SHARING_CONSENTS;
#[allow(unused_imports)]
pub(crate) use signatures::{
    CHILD_CONSENT_FORM_TYPES, DocumentSignatureRecord, DocumentSignatureRecordError,
    OTHER_PERSON_DOCUMENT_ARTS, compliance_kind_for_signed_document,
    document_in_active_signature_request, is_child_consent_form,
    is_dsgvo_consent_or_identity_document, is_other_person_document, is_payer_gwg_sheet,
    legal_status_kinds_of_signed_document, record_document_signature_tx,
};
pub use storage::backfill_document_content_hashes;
#[allow(unused_imports)]
pub(crate) use storage::{
    AutoPreparationDocumentSendResult, MAX_FILE_SIZE, NewStoredDocument, StagedDocumentDelete,
    display_document_file_name, display_original_filename, finalize_staged_document_delete,
    open_document_bytes, persist_document_file, read_document_storage_bytes, remove_document_blob,
    remove_document_blob_checked, rollback_staged_document_delete, seal_document_bytes,
    stage_document_file_delete, store_document_blob,
};
pub(crate) use templates::{german_document_country, is_iso_country_code};
#[allow(unused_imports)]
pub(crate) use uploads_portal::{StaffDocumentCopy, load_staff_document_copy};
#[allow(unused_imports)]
pub(crate) use uploads_portal_release::{
    DocumentDerivedContentPurge, SOURCE_DOCUMENT_DELETED_REASON,
    auto_send_provider_preparation_documents_for_confirmed_appointment,
    move_portal_release_to_version, purge_document_derived_content_in_tx,
    translated_documents_of_in_tx,
};

pub fn router() -> Router<AppState> {
    let upload_routes = Router::new()
        .route("/me/documents/upload", post(upload_my_document))
        .route("/documents/upload", post(upload_document))
        .route("/invoices/import-document", post(upload_invoice_document))
        .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024));

    Router::new()
        .merge(upload_routes)
        .route("/me/documents/uploads", get(list_my_uploaded_documents))
        .route(
            "/me/documents/uploads/{id}/download",
            get(download_my_uploaded_document),
        )
        .route("/documents", get(list_documents))
        .route("/documents/intake-queue", get(list_document_intake_queue))
        .route("/documents/templates", get(list_document_templates))
        .route("/documents/generate", post(generate_document))
        .route("/documents/meta/staff", get(list_document_staff))
        .route(
            "/documents/meta/upload-access",
            get(get_document_upload_access),
        )
        .route("/documents/meta/categories", get(list_document_categories))
        .route(
            "/documents/category-directory",
            get(list_category_directory).post(create_directory_category),
        )
        .route(
            "/documents/category-directory/{key}",
            put(update_directory_category).delete(delete_directory_category),
        )
        .route("/documents/shares/bulk", post(create_bulk_document_shares))
        .route(
            "/documents/translation-requests",
            get(list_document_translation_request_queue),
        )
        .route(
            "/documents/translation-requests/machine-translation",
            get(get_document_machine_translation_capability),
        )
        .route(
            "/documents/translation-requests/{request_id}/update",
            post(update_document_translation_request),
        )
        .route(
            "/documents/translation-requests/{request_id}/machine-draft",
            post(create_document_translation_machine_draft),
        )
        .route("/documents/{id}", get(get_document))
        .route(
            "/documents/{id}/text-extraction",
            get(get_document_text_extraction),
        )
        .route(
            "/documents/{id}/text-extraction/run",
            post(run_document_text_extraction),
        )
        .route("/documents/{id}/versions", get(list_document_versions))
        .route("/documents/{id}/update", post(update_document))
        .route("/documents/{id}/mark-signed", post(mark_document_signed))
        .route("/documents/{id}/delete", post(delete_document_file))
        .route("/documents/{id}/download", get(download_document))
        .route(
            "/documents/{id}/translation-requests",
            get(list_document_translation_requests).post(create_document_translation_request),
        )
        .route(
            "/documents/{id}/translations",
            get(list_document_translations).post(create_document_translation),
        )
        .route(
            "/documents/{id}/translations/preview",
            post(preview_document_translation),
        )
        .route(
            "/documents/{id}/translations/render-pdf",
            post(render_document_translation_pdf),
        )
        .route(
            "/documents/{id}/portal-release",
            post(release_document_to_patient_portal),
        )
        .route(
            "/documents/{id}/portal-release/revoke",
            post(revoke_document_from_patient_portal),
        )
        .route(
            "/documents/{id}/shares",
            get(list_document_shares).post(create_document_share),
        )
        .route(
            "/documents/{id}/shares/{share_id}/revoke",
            post(revoke_document_share),
        )
        .route(
            "/documents/{id}/shares/{share_id}/confirm",
            post(confirm_document_share),
        )
}
