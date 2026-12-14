use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_clinical::cases::*;

#[derive(Clone, Copy)]
struct ServerCasesDeps;

impl CasesDeps for ServerCasesDeps {
    async fn load_patient_view_rule_summary(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<CasePatientViewRuleSummary, axum::response::Response> {
        let view_rule_scope = super::patients::load_patient_view_rule_scope(state, auth).await?;
        Ok(CasePatientViewRuleSummary {
            denied_patient_ids: view_rule_scope
                .record_rule_ids()
                .filter(|id| view_rule_scope.decision(*id) == Some(false))
                .collect(),
            allowed_patient_ids: view_rule_scope.allowed_record_ids().collect(),
            deny_all_patients: view_rule_scope.all_decision() == Some(false),
            allow_all_patients: view_rule_scope.all_decision() == Some(true),
        })
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_edit_access(state, auth, patient_id)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerCasesDeps)
}
