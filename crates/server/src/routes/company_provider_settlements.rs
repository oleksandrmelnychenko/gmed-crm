use axum::{Router, response::Response};

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_analytics::company_provider_settlements::*;

#[derive(Clone, Copy)]
struct ServerCompanyProviderSettlementsDeps;

impl CompanyProviderSettlementsDeps for ServerCompanyProviderSettlementsDeps {
    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, Response>> + Send {
        super::patients::patient_not_denied_sql(state, auth, patient_col)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerCompanyProviderSettlementsDeps)
}
