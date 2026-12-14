use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_concierge::projects::*;

#[derive(Clone, Copy)]
struct ServerProjectsDeps;

impl ProjectsDeps for ServerProjectsDeps {
    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerProjectsDeps)
}
