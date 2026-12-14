use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_finance_ops::interpreter_patient_history::*;

#[derive(Clone, Copy)]
struct ServerInterpreterHistoryAccess;

impl InterpreterHistoryAccess for ServerInterpreterHistoryAccess {
    type ViewRuleScope = super::patients::PatientViewRuleScope;

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Self::ViewRuleScope, axum::response::Response>> + Send
    {
        super::patients::load_patient_view_rule_scope(state, auth)
    }

    fn view_rule_decision(&self, scope: &Self::ViewRuleScope, patient_id: Uuid) -> Option<bool> {
        scope.decision(patient_id)
    }

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, change)
    }
}

pub fn router() -> Router<AppState> {
    router_with_access(ServerInterpreterHistoryAccess)
}
