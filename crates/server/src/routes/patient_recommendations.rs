use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_concierge::patient_recommendations::*;

#[derive(Clone, Copy)]
struct ServerPatientRecommendationsDeps;

impl PatientRecommendationsDeps for ServerPatientRecommendationsDeps {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn cancel_open_appointment_request(
        &self,
        state: &AppState,
        auth: &AuthUser,
        id: Uuid,
        own_patient_id: Option<Uuid>,
        reason: Option<String>,
        by_patient: bool,
    ) -> impl std::future::Future<Output = axum::response::Response> + Send {
        super::appointments::cancel_open_appointment_request(
            state,
            auth,
            id,
            own_patient_id,
            reason,
            by_patient,
        )
    }

    fn ensure_patient_processing_allows(
        &self,
        state: &AppState,
        patient_id: Uuid,
        blocked_message: &str,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::patients::ensure_patient_processing_allows(state, patient_id, blocked_message)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn ensure_assigned_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::patients::ensure_assigned_patient_access(state, auth, patient_id)
    }

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, change)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerPatientRecommendationsDeps)
}
