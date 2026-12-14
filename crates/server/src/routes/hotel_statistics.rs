use axum::{Router, response::Response};
use gmed_domain::access::resource_access::AccessCapability;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_analytics::hotel_statistics::*;

#[derive(Clone, Copy)]
struct ServerHotelStatisticsDeps;

impl HotelStatisticsDeps for ServerHotelStatisticsDeps {
    type ProviderScope = super::providers::ProviderRuleScope;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, change)
    }

    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, Response>> + Send {
        super::patients::patient_not_denied_sql(state, auth, patient_col)
    }

    fn load_provider_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
        capability: AccessCapability,
    ) -> impl std::future::Future<Output = Result<Self::ProviderScope, Response>> + Send {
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
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::providers::can_access_provider_with_scope(
            state,
            auth,
            provider_id,
            provider_type,
            capability,
            scope,
        )
    }

    fn ensure_provider_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        provider_id: Uuid,
        require_edit: bool,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::providers::ensure_provider_access(state, auth, provider_id, require_edit)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerHotelStatisticsDeps)
}
