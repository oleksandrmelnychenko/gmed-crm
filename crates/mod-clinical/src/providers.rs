use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use gmed_doc_engine::{app_time, email_address};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::{
    AccessCapability, ResourceAccessDecision, ResourceAccessRequest, ResourceType,
};
use gmed_domain::role::Role;
use gmed_ops_core::access::{self, resolve_explicit_resource_access, role_db_name};
use gmed_server_core::audit::{self as audit_mod};
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::realtime;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

mod acl;
mod crud;
mod doctor_relationships;
mod doctors;
mod listing;
mod payloads;
mod relation_loaders;
mod staff_services;
mod taxonomy;
mod taxonomy_sync;
#[cfg(test)]
mod tests;
mod work_types;

use acl::*;
use crud::*;
use doctor_relationships::*;
use doctors::*;
use listing::*;
use payloads::*;
use relation_loaders::*;
use staff_services::*;
use taxonomy::*;
use taxonomy_sync::*;
use work_types::*;

pub use acl::{
    LinkedPatientScope, ProviderRuleScope, can_access_linked_patient,
    can_access_provider_with_scope, ensure_provider_access, load_linked_patient_scope_with_deps,
    load_provider_rule_scope,
};

pub struct PatientViewRuleScopeData {
    pub allowed_record_ids: Vec<Uuid>,
    pub record_rule_ids: Vec<Uuid>,
    pub all_decision: Option<bool>,
}

pub trait ProvidersDeps: Clone + Send + Sync + 'static {
    fn load_patient_view_rules(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<
        Output = Result<PatientViewRuleScopeData, axum::response::Response>,
    > + Send;

    fn is_blocked_slot(&self, auth: &AuthUser, appointment_type: &str) -> bool;
}

pub fn router_with_deps<D: ProvidersDeps>(deps: D) -> Router<AppState> {
    let get_provider_deps = deps.clone();
    let list_provider_patients_deps = deps.clone();
    let list_doctors_deps = deps.clone();
    let get_doctor_deps = deps.clone();
    let list_doctor_patients_deps = deps;
    Router::new()
        .route("/providers", get(list_providers).post(create_provider))
        .route(
            "/providers/by-specializations",
            get(list_providers_by_specializations),
        )
        .route(
            "/providers/specializations",
            get(list_specializations).post(create_specialization),
        )
        .route(
            "/providers/specializations/{specialization_id}/update",
            post(update_specialization),
        )
        .route(
            "/providers/specializations/{specialization_id}/activate",
            post(activate_specialization),
        )
        .route(
            "/providers/specializations/{specialization_id}/deactivate",
            post(deactivate_specialization),
        )
        .route(
            "/providers/specializations/{specialization_id}/delete",
            post(delete_specialization),
        )
        .route(
            "/providers/specializations/{specialization_id}/work-types",
            get(list_specialization_work_types).post(create_specialization_work_type),
        )
        .route(
            "/providers/specializations/{specialization_id}/work-types/{work_type_id}",
            get(get_specialization_work_type)
                .post(update_specialization_work_type)
                .put(update_specialization_work_type)
                .delete(delete_specialization_work_type),
        )
        .route(
            "/providers/specializations/{specialization_id}/work-types/{work_type_id}/activate",
            post(activate_specialization_work_type),
        )
        .route(
            "/providers/specializations/{specialization_id}/work-types/{work_type_id}/deactivate",
            post(deactivate_specialization_work_type),
        )
        .route(
            "/providers/insurance-providers",
            get(list_insurance_providers),
        )
        .route("/providers/taxonomy", get(list_provider_taxonomy))
        .route(
            "/providers/staff-roles",
            get(list_provider_staff_roles).post(create_provider_staff_role),
        )
        .route(
            "/providers/staff-roles/{role_id}/update",
            post(update_provider_staff_role),
        )
        .route(
            "/providers/staff-roles/{role_id}/activate",
            post(activate_provider_staff_role),
        )
        .route(
            "/providers/staff-roles/{role_id}/deactivate",
            post(deactivate_provider_staff_role),
        )
        .route(
            "/providers/{provider_id}",
            get(move |state, auth, path| {
                get_provider(state, auth, path, get_provider_deps.clone())
            }),
        )
        .route("/providers/{provider_id}/update", post(update_provider))
        .route("/providers/{provider_id}/activate", post(activate_provider))
        .route(
            "/providers/{provider_id}/deactivate",
            post(deactivate_provider),
        )
        .route("/providers/{provider_id}/delete", post(delete_provider))
        .route(
            "/providers/{provider_id}/patients",
            get(move |state, auth, path| {
                list_provider_patients(state, auth, path, list_provider_patients_deps.clone())
            }),
        )
        .route(
            "/providers/{provider_id}/templates",
            get(list_provider_templates).post(create_provider_template),
        )
        .route(
            "/providers/{provider_id}/templates/{template_id}/update",
            post(update_provider_template),
        )
        .route(
            "/providers/{provider_id}/doctors",
            get(move |state, auth, path| {
                list_doctors(state, auth, path, list_doctors_deps.clone())
            })
            .post(create_doctor),
        )
        .route(
            "/providers/{provider_id}/doctors/{doctor_id}",
            get(move |state, auth, path| get_doctor(state, auth, path, get_doctor_deps.clone())),
        )
        .route(
            "/providers/{provider_id}/doctors/{doctor_id}/patients",
            get(move |state, auth, path| {
                list_doctor_patients(state, auth, path, list_doctor_patients_deps.clone())
            }),
        )
        .route(
            "/providers/{provider_id}/doctors/{doctor_id}/relationships",
            get(list_doctor_relationships).post(create_doctor_relationship),
        )
        .route(
            "/providers/{provider_id}/doctors/{doctor_id}/relationships/{relationship_id}/update",
            post(update_doctor_relationship),
        )
        .route(
            "/providers/{provider_id}/doctors/{doctor_id}/relationships/{relationship_id}/delete",
            post(delete_doctor_relationship),
        )
        .route(
            "/providers/{provider_id}/doctors/{doctor_id}/update",
            post(update_doctor),
        )
        .route(
            "/providers/{provider_id}/doctors/{doctor_id}/delete",
            post(delete_doctor),
        )
        .route(
            "/providers/{provider_id}/staff",
            get(list_provider_staff).post(create_provider_staff),
        )
        .route(
            "/providers/{provider_id}/staff/{staff_id}/update",
            post(update_provider_staff),
        )
        .route(
            "/providers/{provider_id}/staff/{staff_id}/delete",
            post(delete_provider_staff),
        )
        .route(
            "/providers/{provider_id}/services",
            get(list_services).post(create_service),
        )
        .route(
            "/providers/{provider_id}/services/{service_id}",
            get(get_service),
        )
        .route(
            "/providers/{provider_id}/services/{service_id}/update",
            post(update_service),
        )
        .route(
            "/providers/{provider_id}/services/{service_id}/delete",
            post(delete_service),
        )
}
