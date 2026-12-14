use axum::Router;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_clinical::providers::*;

#[derive(Clone, Copy)]
struct ServerProvidersDeps;

impl ProvidersDeps for ServerProvidersDeps {
    async fn load_patient_view_rules(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<PatientViewRuleScopeData, axum::response::Response> {
        let rules = super::patients::load_patient_view_rule_scope(state, auth).await?;
        Ok(PatientViewRuleScopeData {
            allowed_record_ids: rules.allowed_record_ids().collect(),
            record_rule_ids: rules.record_rule_ids().collect(),
            all_decision: rules.all_decision(),
        })
    }

    fn is_blocked_slot(&self, auth: &AuthUser, appointment_type: &str) -> bool {
        super::appointments::is_blocked_slot(auth, appointment_type)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerProvidersDeps)
}

pub(crate) async fn load_linked_patient_scope(
    state: &AppState,
    auth: &AuthUser,
) -> Result<LinkedPatientScope, axum::response::Response> {
    load_linked_patient_scope_with_deps(&ServerProvidersDeps, state, auth).await
}
