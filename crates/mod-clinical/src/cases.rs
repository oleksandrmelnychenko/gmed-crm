use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use gmed_doc_engine::app_time;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::{audit, auth::middleware::AuthUser, realtime, state::AppState};
use sqlx::Row;

mod access_guards;
mod clinical_sections;
mod crud;
mod history;
mod lifecycle;
mod medication_expiry;
mod models;
mod specialties;

use access_guards::*;
use clinical_sections::*;
use crud::*;
use history::*;
use lifecycle::*;
use models::*;
use specialties::*;

pub use history::load_case_retention_years;
pub use medication_expiry::{
    MedicationExpiryRunSummary, run_medication_expiry_scheduler_once,
    spawn_medication_expiry_scheduler,
};
pub use models::gen_case_id;

pub struct CasePatientViewRuleSummary {
    pub denied_patient_ids: Vec<Uuid>,
    pub allowed_patient_ids: Vec<Uuid>,
    pub deny_all_patients: bool,
    pub allow_all_patients: bool,
}

pub trait CasesDeps: Clone + Send + Sync + 'static {
    fn load_patient_view_rule_summary(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<
        Output = Result<CasePatientViewRuleSummary, axum::response::Response>,
    > + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;
}

pub fn router_with_deps<D: CasesDeps>(deps: D) -> Router<AppState> {
    let d_list = deps.clone();
    let d_create = deps.clone();
    let d_full = deps.clone();
    let d_history = deps.clone();
    let d_status = deps.clone();
    let d_anamnesis = deps.clone();
    let d_intake = deps.clone();
    let d_pain = deps.clone();
    let d_symptome = deps.clone();
    let d_pt_pain_get = deps.clone();
    let d_pt_pain_post = deps.clone();
    let d_pt_sym_get = deps.clone();
    let d_pt_sym_post = deps.clone();
    let d_pt_sym2_get = deps.clone();
    let d_pt_sym2_post = deps.clone();
    let d_cardio = deps.clone();
    let d_gastro = deps.clone();
    let d_ortho = deps.clone();
    let d_neuro = deps.clone();
    let d_pulmo = deps.clone();
    let d_uro = deps;
    Router::new()
        .route(
            "/cases",
            get(move |state, auth, query| list_cases(state, auth, query, d_list.clone()))
                .post(move |state, auth, body| create_case(state, auth, body, d_create.clone())),
        )
        .route("/cases/meta/doctors", get(list_case_doctors))
        .route(
            "/cases/text-snippets",
            get(list_case_text_snippets).post(create_case_text_snippet),
        )
        .route(
            "/cases/text-snippets/{snippet_id}/update",
            post(update_case_text_snippet),
        )
        .route(
            "/cases/{case_id}",
            get(move |state, auth, path| get_case_full(state, auth, path, d_full.clone())),
        )
        .route(
            "/cases/{case_id}/history",
            get(move |state, auth, path, query| {
                get_case_history(state, auth, path, query, d_history.clone())
            }),
        )
        .route(
            "/cases/{case_id}/status",
            post(move |state, auth, path, body| {
                update_case_status(state, auth, path, body, d_status.clone())
            }),
        )
        .route(
            "/cases/{case_id}/anamnesis",
            post(move |state, auth, path, body| {
                update_anamnesis(state, auth, path, body, d_anamnesis.clone())
            }),
        )
        .route(
            "/cases/{case_id}/intake-completion",
            post(move |state, auth, path, body| {
                update_intake_completion(state, auth, path, body, d_intake.clone())
            }),
        )
        .route(
            "/cases/{case_id}/vorerkrankungen",
            post(retired_case_clinical_route),
        )
        .route(
            "/cases/{case_id}/allergien",
            post(retired_case_clinical_route),
        )
        .route(
            "/cases/{case_id}/operationen",
            post(retired_case_clinical_route),
        )
        .route(
            "/cases/{case_id}/medikamente",
            post(retired_case_clinical_route),
        )
        .route(
            "/cases/{case_id}/medikamente/{medication_id}/expiry-confirm",
            post(retired_case_medication_route),
        )
        .route(
            "/cases/{case_id}/pain",
            post(move |state, auth, path, body| {
                save_pain_records(state, auth, path, body, d_pain.clone())
            }),
        )
        .route(
            "/cases/{case_id}/symptome",
            post(move |state, auth, path, body| {
                save_symptome(state, auth, path, body, d_symptome.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/pain",
            get(move |state, auth, path| {
                get_patient_pain_records(state, auth, path, d_pt_pain_get.clone())
            })
            .post(move |state, auth, path, body| {
                save_patient_pain_records(state, auth, path, body, d_pt_pain_post.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/symptoms",
            get(move |state, auth, path| {
                get_patient_symptoms(state, auth, path, d_pt_sym_get.clone())
            })
            .post(move |state, auth, path, body| {
                save_patient_symptoms(state, auth, path, body, d_pt_sym_post.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/symptome",
            get(move |state, auth, path| {
                get_patient_symptoms(state, auth, path, d_pt_sym2_get.clone())
            })
            .post(move |state, auth, path, body| {
                save_patient_symptoms(state, auth, path, body, d_pt_sym2_post.clone())
            }),
        )
        .route(
            "/cases/{case_id}/cardiology",
            post(move |state, auth, path, body| {
                save_cardiology(state, auth, path, body, d_cardio.clone())
            }),
        )
        .route(
            "/cases/{case_id}/gastroenterology",
            post(move |state, auth, path, body| {
                save_gastroenterology(state, auth, path, body, d_gastro.clone())
            }),
        )
        .route(
            "/cases/{case_id}/orthopedics",
            post(move |state, auth, path, body| {
                save_orthopedics(state, auth, path, body, d_ortho.clone())
            }),
        )
        .route(
            "/cases/{case_id}/neurology",
            post(move |state, auth, path, body| {
                save_neurology(state, auth, path, body, d_neuro.clone())
            }),
        )
        .route(
            "/cases/{case_id}/pulmonology",
            post(move |state, auth, path, body| {
                save_pulmonology(state, auth, path, body, d_pulmo.clone())
            }),
        )
        .route(
            "/cases/{case_id}/urology",
            post(move |state, auth, path, body| {
                save_urology(state, auth, path, body, d_uro.clone())
            }),
        )
        .route(
            "/cases/{case_id}/vegetative",
            post(retired_case_clinical_route),
        )
        .route(
            "/cases/{case_id}/impfstatus",
            post(retired_case_clinical_route),
        )
}
