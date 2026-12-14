use axum::{Router, response::Response};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::feedback::*;

#[derive(Clone, Copy)]
struct ServerFeedbackDeps;

impl FeedbackDeps for ServerFeedbackDeps {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerFeedbackDeps)
}
