use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_concierge::workflow_checklists::*;

#[derive(Clone, Copy)]
struct ServerWorkflowChecklistsDeps;

impl WorkflowChecklistsDeps for ServerWorkflowChecklistsDeps {
    fn can_access_order_preparation(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
        patient_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::orders::can_access_order_preparation(state, auth, order_id, patient_id)
    }

    fn reads_full_orders(&self, auth: &AuthUser) -> bool {
        super::orders::reads_full_orders(auth)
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

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerWorkflowChecklistsDeps)
}
