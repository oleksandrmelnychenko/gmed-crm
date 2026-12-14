use axum::{Router, response::Response};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::patient_document_requests::*;

#[derive(Clone, Copy)]
struct ServerPatientDocumentRequestsDeps;

impl PatientDocumentRequestsDeps for ServerPatientDocumentRequestsDeps {
    fn portal_current_document_sql(&self) -> &'static str {
        super::me::PORTAL_CURRENT_DOCUMENT_SQL
    }

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerPatientDocumentRequestsDeps)
}
