use axum::Router;

use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::auth::*;

#[derive(Clone, Copy)]
struct ServerAuthDeps;

impl AuthDeps for ServerAuthDeps {
    fn record_login_attempt(&self, outcome: &'static str, reason: &'static str) {
        metrics::counter!(
            crate::business_metrics::LOGIN_ATTEMPTS_TOTAL,
            "outcome" => outcome,
            "reason" => reason,
        )
        .increment(1);
    }
}

pub fn public_router() -> Router<AppState> {
    public_router_with_deps(ServerAuthDeps)
}
