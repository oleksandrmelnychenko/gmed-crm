use crate::access::{self, resolve_explicit_resource_access};
use crate::audit;
use crate::auth::{middleware::AuthUser, password};
use crate::money::CommercialRounding;
use crate::routes::clinical_edits::{
    PatientClinicalSaveQuery, guard_clinical_edit, remove_clinical_entries,
};
use crate::routes::documents::{
    can_view_document_row, document_access_allowed, is_iso_country_code, load_assignment_set,
    load_document_acl_candidates,
};
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, patch, post, put},
};
use chrono::Datelike;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::{
    AccessCapability, ResourceAccessDecision, ResourceAccessRequest, ResourceType,
};
use gmed_domain::role::Role;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::postgres::PgRow;
use sqlx::types::Json as SqlxJson;
use sqlx::{Postgres, Row, Transaction};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

mod acl;
mod clinical;
mod clinical_append;
mod clinical_narrative;
mod clinical_warnings;
mod clinical_writes;
mod documents_recheck;
mod examination_types;
mod lab_categories;
mod lab_presentation;
mod lab_results;
mod lab_results_parsing;
mod legal_portal;
mod listing;
mod listing_related;
mod medical_orders;
mod profile;
mod profile_lifecycle;
mod profile_update;
mod relations;
mod reports_pdfs;
#[cfg(test)]
mod tests;
mod timeline;
mod vitals_orders;

use acl::*;
use clinical::*;
use clinical_narrative::*;
use clinical_warnings::*;
use clinical_writes::*;
use documents_recheck::*;
use examination_types::*;
use lab_categories::*;
use lab_results::*;
use lab_results_parsing::*;
use legal_portal::*;
use listing::*;
use listing_related::*;
use medical_orders::*;
use profile::*;
use profile_lifecycle::*;
use profile_update::*;
use relations::*;
use reports_pdfs::*;
use timeline::*;
use vitals_orders::*;

#[allow(unused_imports)]
pub(crate) use acl::{
    CLINICAL_SECTION_READ_ROLES, PatientViewRuleScope, birth_date_visible,
    ensure_assigned_patient_access, ensure_billing_patient_access,
    ensure_patient_processing_allows, ensure_patient_processing_not_restricted,
    filter_list_visible_patients, has_assigned_patient_access, has_billing_patient_access,
    has_patient_access, has_patient_edit_access, load_patient_view_rule_scope,
    patient_not_denied_sql, require_clinical_record_access,
};
#[allow(unused_imports)]
pub(crate) use clinical::{
    ClinicalFieldVisibility, PatientClinicalSection, load_clinical_field_visibility,
    load_patient_clinical_record_export, load_patient_clinical_retention_years,
    load_patient_section_snapshot, patient_version_log,
};
pub(crate) use clinical_append::{ClinicalAppendTarget, append_clinical_text};
#[allow(unused_imports)]
pub(crate) use clinical_warnings::{
    ALLERGY_CATEGORIES, CRITICAL_ALLERGY_CATEGORIES, NO_KNOWN_ALLERGIES,
    allergy_category_sort_rank, is_critical_allergy_category, parse_allergy_category_input,
};
#[allow(unused_imports)]
pub(crate) use documents_recheck::{
    PatientDocumentAlertsSummary, PatientRecheckReadiness, load_patient_document_alerts_summary,
    load_patient_recheck_readiness, nest_previous_document_versions,
    patient_document_alerts_payload, retain_visible_document_alert_matches,
};
#[allow(unused_imports)]
pub(crate) use lab_results_parsing::{
    NormalizedPatientLabResult, normalize_patient_lab_result_payload,
};
#[allow(unused_imports)]
pub(crate) use legal_portal::{
    DOCUMENT_BOUND_LEGAL_ITEMS, DocumentBoundLegalItem, changed_profile_fields,
    legal_status_changed_keys, manual_document_bound_changes, withdraw_document_bound_items,
};
#[allow(unused_imports)]
pub(crate) use profile::{
    ALLOWED_PATIENT_LANGUAGES, ISO_3166_ALPHA_2_COUNTRY_CODES, is_valid_contact_email,
    is_valid_contact_phone,
};
#[allow(unused_imports)]
pub(crate) use relations::{
    GUARDIAN_ACCESS_REVOKED_BY_STAFF, end_access_of_former_representatives_in_tx,
    end_guardian_child_access_in_tx, logins_named_by_relation_in_tx, publish_guardian_access_ended,
};
pub(crate) use reports_pdfs::{
    PATIENT_LABEL_FORMATS, PatientLabelAgencySettings, PatientLabelFormat,
    load_clinical_report_data, load_patient_label_agency_settings, patient_label_country_code,
    patient_label_salutation,
};
#[allow(unused_imports)]
pub(crate) use vitals_orders::{
    NormalizedPatientVitalMeasurement, normalize_patient_vital_measurement_payload,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/patients", get(list_patients).post(create_patient))
        .route("/patients/{patient_id}", get(get_patient))
        .route(
            "/patients/{patient_id}/vitals",
            get(list_patient_vitals).post(create_patient_vital_measurement),
        )
        .route(
            "/patients/{patient_id}/vitals/{measurement_id}/update",
            post(update_patient_vital_measurement),
        )
        .route(
            "/patients/{patient_id}/vitals/{measurement_id}/delete",
            post(delete_patient_vital_measurement),
        )
        .route(
            "/patients/{patient_id}/lab-results",
            get(list_patient_lab_results).post(create_patient_lab_result),
        )
        .route(
            "/examination-types",
            get(list_examination_types).post(create_examination_type),
        )
        .route(
            "/examination-types/{id}",
            put(update_examination_type).delete(delete_examination_type),
        )
        .route(
            "/lab-analytes",
            get(list_lab_analytes).put(set_lab_category),
        )
        .route("/lab-analytes/unit", put(set_lab_unit))
        .route(
            "/lab-analytes/names",
            post(join_lab_analytes).delete(split_lab_analyte),
        )
        .route(
            "/patients/{patient_id}/lab-results.pdf",
            get(get_patient_lab_results_pdf),
        )
        .route(
            "/patients/{patient_id}/lab-results/{lab_result_id}",
            patch(update_patient_lab_result).delete(delete_patient_lab_result),
        )
        .route("/patients/{patient_id}/clinical", get(get_patient_clinical))
        .route("/doctors", get(list_all_doctors))
        .route(
            "/patients/{patient_id}/diagnoses",
            post(save_patient_diagnoses),
        )
        .route(
            "/patients/{patient_id}/medications",
            post(save_patient_medications),
        )
        .route(
            "/patients/{patient_id}/examinations",
            post(save_patient_examinations),
        )
        .route(
            "/patients/{patient_id}/narrative",
            post(save_patient_narrative),
        )
        .route(
            "/patients/{patient_id}/narrative/history",
            get(list_patient_narrative_history),
        )
        .route(
            "/patients/{patient_id}/narrative/{narrative_id}/delete",
            post(delete_patient_narrative),
        )
        .route("/patients/{patient_id}/verlauf", post(save_patient_verlauf))
        .route(
            "/patients/{patient_id}/procedures",
            post(save_patient_procedures),
        )
        .route(
            "/patients/{patient_id}/clinical-warnings",
            post(save_patient_clinical_warnings),
        )
        .route(
            "/patients/{patient_id}/impfstatus",
            get(get_patient_impfstatus).post(save_patient_impfstatus),
        )
        .route(
            "/patients/{patient_id}/clinical.pdf",
            get(get_patient_clinical_pdf),
        )
        .route(
            "/patients/{patient_id}/medikationsplan.pdf",
            get(get_patient_medikationsplan_pdf),
        )
        .route(
            "/patients/{patient_id}/card-entries",
            get(list_patient_card_entries).post(create_patient_card_entry),
        )
        .route(
            "/patients/{patient_id}/medical-orders",
            get(list_patient_medical_orders).post(create_patient_medical_order),
        )
        .route(
            "/patients/{patient_id}/risk-scores",
            get(list_patient_risk_scores).post(create_patient_risk_score),
        )
        .route(
            "/patients/{patient_id}/risk-scores/{risk_score_id}/update",
            post(update_patient_risk_score),
        )
        .route(
            "/patients/{patient_id}/risk-scores/{risk_score_id}/delete",
            post(delete_patient_risk_score),
        )
        .route("/patients/{patient_id}/recheck", get(get_patient_recheck))
        .route("/patients/{patient_id}/assignments", get(list_assignments))
        .route(
            "/patients/{patient_id}/portal-account/activate",
            post(activate_patient_portal_account),
        )
        .route("/patients/{patient_id}/cases", get(list_patient_cases))
        .route("/patients/{patient_id}/orders", get(list_patient_orders))
        .route(
            "/patients/{patient_id}/appointments",
            get(list_patient_appointments),
        )
        .route(
            "/patients/{patient_id}/documents",
            get(list_patient_documents),
        )
        .route(
            "/patients/{patient_id}/document-alerts",
            get(get_patient_document_alerts),
        )
        .route(
            "/patients/{patient_id}/framework-contracts",
            get(list_patient_framework_contracts),
        )
        .route(
            "/patients/{patient_id}/invoices",
            get(list_patient_invoices),
        )
        .route(
            "/patients/{patient_id}/service-report",
            get(get_patient_service_report),
        )
        .route(
            "/patients/{patient_id}/relations",
            get(list_relations).post(create_relation),
        )
        .route("/patients/{patient_id}/label", get(get_patient_label))
        .route(
            "/patients/{patient_id}/label.pdf",
            get(get_patient_label_pdf),
        )
        .route("/patients/{patient_id}/timeline", get(get_patient_timeline))
        .route("/patients/{patient_id}/update", post(update_patient))
        .route("/patients/{patient_id}/assign", post(assign_patient))
        .route("/patients/{patient_id}/revoke", post(revoke_assignment))
        .route(
            "/patients/{patient_id}/medical-orders/{medical_order_id}/update",
            post(update_patient_medical_order),
        )
        .route(
            "/patients/{patient_id}/relations/{relation_id}/update",
            post(update_relation),
        )
        .route(
            "/patients/{patient_id}/relations/{relation_id}/link",
            post(link_relation),
        )
        .route(
            "/patients/{patient_id}/relations/{relation_id}/delete",
            post(delete_relation),
        )
        .route("/patients/{patient_id}/activate", post(activate_patient))
        .route(
            "/patients/{patient_id}/deactivate",
            post(deactivate_patient),
        )
        .route("/patients/{patient_id}/delete", post(delete_patient))
}
