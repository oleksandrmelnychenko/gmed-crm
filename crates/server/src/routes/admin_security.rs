use axum::Router;

use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::admin_security::*;

#[derive(Clone, Copy)]
struct ServerAdminSecurityDeps;

impl AdminSecurityDeps for ServerAdminSecurityDeps {
    fn legacy_governance_review_id(&self) -> &'static str {
        crate::services::medication_ai_jobs::LEGACY_GOVERNANCE_REVIEW_ID
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerAdminSecurityDeps)
}
