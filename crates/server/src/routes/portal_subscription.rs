use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_finance_ops::portal_subscription::*;

#[derive(Clone, Copy)]
struct ServerPortalSubscriptionDeps;

impl PortalSubscriptionDeps for ServerPortalSubscriptionDeps {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }
}

pub(crate) async fn require_subscription_or_pause(
    state: &AppState,
    auth: &AuthUser,
) -> Result<(), Response> {
    require_subscription_or_pause_with_deps(&ServerPortalSubscriptionDeps, state, auth).await
}

pub async fn middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    middleware_with_deps(&ServerPortalSubscriptionDeps, state, req, next).await
}
