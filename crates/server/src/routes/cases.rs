use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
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

#[allow(unused_imports)]
pub(crate) use history::load_case_retention_years;
pub use medication_expiry::{
    MedicationExpiryRunSummary, run_medication_expiry_scheduler_once,
    spawn_medication_expiry_scheduler,
};
#[allow(unused_imports)]
pub(crate) use models::gen_case_id;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/cases", get(list_cases).post(create_case))
        .route("/cases/meta/doctors", get(list_case_doctors))
        .route(
            "/cases/text-snippets",
            get(list_case_text_snippets).post(create_case_text_snippet),
        )
        .route(
            "/cases/text-snippets/{snippet_id}/update",
            post(update_case_text_snippet),
        )
        .route("/cases/{case_id}", get(get_case_full))
        .route("/cases/{case_id}/history", get(get_case_history))
        .route("/cases/{case_id}/status", post(update_case_status))
        .route("/cases/{case_id}/anamnesis", post(update_anamnesis))
        .route(
            "/cases/{case_id}/intake-completion",
            post(update_intake_completion),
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
        .route("/cases/{case_id}/pain", post(save_pain_records))
        .route("/cases/{case_id}/symptome", post(save_symptome))
        .route(
            "/patients/{patient_id}/pain",
            get(get_patient_pain_records).post(save_patient_pain_records),
        )
        .route(
            "/patients/{patient_id}/symptoms",
            get(get_patient_symptoms).post(save_patient_symptoms),
        )
        .route(
            "/patients/{patient_id}/symptome",
            get(get_patient_symptoms).post(save_patient_symptoms),
        )
        .route("/cases/{case_id}/cardiology", post(save_cardiology))
        .route(
            "/cases/{case_id}/gastroenterology",
            post(save_gastroenterology),
        )
        .route("/cases/{case_id}/orthopedics", post(save_orthopedics))
        .route("/cases/{case_id}/neurology", post(save_neurology))
        .route("/cases/{case_id}/pulmonology", post(save_pulmonology))
        .route("/cases/{case_id}/urology", post(save_urology))
        .route(
            "/cases/{case_id}/vegetative",
            post(retired_case_clinical_route),
        )
        .route(
            "/cases/{case_id}/impfstatus",
            post(retired_case_clinical_route),
        )
}
