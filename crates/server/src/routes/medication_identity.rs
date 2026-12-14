use axum::Router;
use uuid::Uuid;

use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_clinical::medication_identity::*;

#[derive(Clone, Copy)]
struct ServerMedicationIdentityDeps;

impl MedicationIdentityDeps for ServerMedicationIdentityDeps {
    fn ensure_patient_processing_allows(
        &self,
        state: &AppState,
        patient_id: Uuid,
        blocked: &str,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::patients::ensure_patient_processing_allows(state, patient_id, blocked)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerMedicationIdentityDeps)
}
