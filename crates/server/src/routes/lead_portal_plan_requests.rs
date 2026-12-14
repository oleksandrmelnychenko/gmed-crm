use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_finance_ops::lead_portal_plan_requests::*;

#[derive(Clone, Copy)]
struct ServerLeadPortalPlanRequestDeps;

impl LeadPortalPlanRequestDeps for ServerLeadPortalPlanRequestDeps {
    fn subscription_kind(&self, package_key: &str) -> &'static str {
        super::service_packages::subscription_kind(package_key)
    }

    fn require_patient(&self, auth: &AuthUser) -> Result<(), axum::response::Response> {
        super::lead_portal_intake::require_patient(auth)
    }

    async fn lock_my_lead(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        lead_id: Uuid,
        user_id: Uuid,
    ) -> Result<Option<&'static str>, sqlx::Error> {
        Ok(
            super::lead_portal_intake::lock_my_lead(tx, lead_id, user_id)
                .await?
                .map(|(access, _)| access.as_str()),
        )
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerLeadPortalPlanRequestDeps)
}
