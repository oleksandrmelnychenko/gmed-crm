use axum::{Router, response::Response};
use serde_json::Value;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_clinical::patient_vaccinations::*;

#[derive(Clone, Copy)]
struct ServerPatientVaccinationsDeps;

impl PatientVaccinationsDeps for ServerPatientVaccinationsDeps {
    fn require_clinical_record_access(&self, auth: &AuthUser) -> Result<(), Response> {
        super::patients::require_clinical_record_access(auth)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_edit_access(state, auth, patient_id)
    }

    fn load_patient_clinical_retention_years(
        &self,
        state: &AppState,
        default: i64,
    ) -> impl std::future::Future<Output = i64> + Send {
        super::patients::load_patient_clinical_retention_years(state, default)
    }

    fn load_vaccinations_snapshot(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Value, sqlx::Error>> + Send {
        super::patients::load_patient_section_snapshot(
            tx,
            patient_id,
            super::patients::PatientClinicalSection::Vaccinations,
        )
    }

    fn log_vaccinations_version(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        patient_id: Uuid,
        user_id: Uuid,
        retention_years: i64,
        old_value: Value,
        new_value: Value,
    ) -> impl std::future::Future<Output = Result<(), sqlx::Error>> + Send {
        super::patients::patient_version_log(
            tx,
            patient_id,
            user_id,
            super::patients::PatientClinicalSection::Vaccinations,
            None,
            retention_years,
            old_value,
            new_value,
        )
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerPatientVaccinationsDeps)
}
