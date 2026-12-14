use axum::Router;
use gmed_domain::access::resource_access::AccessCapability;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_finance_ops::provider_people::*;

#[derive(Clone, Copy)]
struct ServerProviderPeopleAccess;

impl ProviderPeopleAccess for ServerProviderPeopleAccess {
    type ProviderScope = super::providers::ProviderRuleScope;

    fn can_access_linked_patient(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::providers::can_access_linked_patient(state, auth, patient_id)
    }

    fn load_provider_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
        capability: AccessCapability,
    ) -> impl std::future::Future<Output = Result<Self::ProviderScope, axum::response::Response>> + Send
    {
        super::providers::load_provider_rule_scope(state, auth, capability)
    }

    fn can_access_provider_with_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
        provider_id: Uuid,
        provider_type: &str,
        capability: AccessCapability,
        scope: &Self::ProviderScope,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::providers::can_access_provider_with_scope(
            state,
            auth,
            provider_id,
            provider_type,
            capability,
            scope,
        )
    }

    async fn load_linked_patient_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<LinkedPatientScopeData, axum::response::Response> {
        let scope = super::providers::load_linked_patient_scope(state, auth).await?;
        Ok(LinkedPatientScopeData {
            none: scope.none,
            finance_only: scope.finance_only,
            requires_assignment: scope.requires_assignment,
            baseline_patient_ids: scope.baseline_patient_ids,
            allowed_record_ids: scope.allowed_record_ids,
            record_rule_ids: scope.record_rule_ids,
            all_decision: scope.all_decision,
        })
    }
}

pub fn router() -> Router<AppState> {
    router_with_access(ServerProviderPeopleAccess)
}
