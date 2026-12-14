use axum::{
    Json, Router,
    extract::{Extension, Path, State},
};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

use gmed_mod_concierge::PatientViewRuleLookup;
use gmed_mod_concierge::concierge_operational_items::UpdateItemStatusRequest;
#[allow(unused_imports)]
pub use gmed_mod_concierge::tasks::*;

struct ServerPatientViewRules(super::patients::PatientViewRuleScope);

impl PatientViewRuleLookup for ServerPatientViewRules {
    fn decision(&self, patient_id: Uuid) -> Option<bool> {
        self.0.decision(patient_id)
    }
}

#[derive(Clone, Copy)]
struct ServerTasksDeps;

impl TasksDeps for ServerTasksDeps {
    type PatientViewRules = ServerPatientViewRules;

    async fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<Self::PatientViewRules, axum::response::Response> {
        super::patients::load_patient_view_rule_scope(state, auth)
            .await
            .map(ServerPatientViewRules)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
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

    fn update_item_status(
        &self,
        state: AppState,
        auth: AuthUser,
        item_id: Uuid,
        body: UpdateItemStatusRequest,
    ) -> impl std::future::Future<Output = axum::response::Response> + Send {
        super::concierge_operational_items::update_item_status(
            State(state),
            Extension(auth),
            Path(item_id),
            Json(body),
        )
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerTasksDeps)
}
