use axum::{
    Router,
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use gmed_domain::role::Role;
use serde_json::Value;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_finance_ops::patient_portal_closure::*;

#[derive(Clone, Copy)]
struct ServerPatientPortalClosureDeps;

impl PatientPortalClosureDeps for ServerPatientPortalClosureDeps {
    fn portal_current_document_sql(&self) -> &'static str {
        super::me::PORTAL_CURRENT_DOCUMENT_SQL
    }

    fn may_issue_portal_password(&self, role: Role) -> bool {
        super::lead_portal_account::may_issue_portal_password(role)
    }

    fn resolve_linked_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Option<Uuid>, Response>> + Send {
        super::me::resolve_linked_patient_id(state, auth)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_edit_access(state, auth, patient_id)
    }

    fn portal_clinical_view(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Value, Response>> + Send {
        super::me_clinical::portal_clinical_view(state, patient_id)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerPatientPortalClosureDeps)
}

pub(crate) async fn gate_for_request(
    state: &AppState,
    auth: &AuthUser,
) -> Result<PortalGate, Response> {
    gate_for_request_with_deps(&ServerPatientPortalClosureDeps, state, auth).await
}

pub async fn middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    middleware_with_deps(&ServerPatientPortalClosureDeps, state, req, next).await
}

#[allow(dead_code)]
pub(crate) async fn visible_portal_items(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<Value>, Response> {
    visible_portal_items_with_deps(&ServerPatientPortalClosureDeps, state, patient_id).await
}
