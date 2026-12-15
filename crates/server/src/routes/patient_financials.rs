use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_invoices::patient_financials::{
    INVOICE_RECIPIENT_VALUE, THIRD_PARTY_PAYER, staff_balance_summaries, staff_balance_summary,
};

#[derive(Clone, Copy)]
struct ServerPatientFinancialsDeps;

impl gmed_mod_invoices::patient_financials::PatientFinancialsDeps for ServerPatientFinancialsDeps {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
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

pub(crate) async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    gmed_mod_invoices::patient_financials::ensure_patient_access_with_deps(
        &ServerPatientFinancialsDeps,
        state,
        auth,
        patient_id,
    )
    .await
}

pub fn router() -> Router<AppState> {
    gmed_mod_invoices::patient_financials::router_with_deps(ServerPatientFinancialsDeps)
}
