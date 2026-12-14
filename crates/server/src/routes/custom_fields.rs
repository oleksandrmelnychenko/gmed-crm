use axum::{Router, response::Response};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::custom_fields::*;

#[derive(Clone, Copy)]
struct ServerCustomFieldsDeps;

impl CustomFieldsDeps for ServerCustomFieldsDeps {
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

    fn lead_converted_response(&self, patient_id: Uuid) -> Response {
        super::leads::lead_converted_response(patient_id)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerCustomFieldsDeps)
}
