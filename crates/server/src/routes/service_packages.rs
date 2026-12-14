use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_concierge::service_packages::*;

#[derive(Clone, Copy)]
struct ServerServicePackagesDeps;

impl ServicePackagesDeps for ServerServicePackagesDeps {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn order_closed_for_new_services(&self) -> axum::response::Response {
        super::orders::order_closed_for_new_services()
    }

    fn require_full_order_read(&self, auth: &AuthUser) -> Result<(), axum::response::Response> {
        super::orders::require_full_order_read(auth)
    }

    fn ensure_billing_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::patients::ensure_billing_patient_access(state, auth, patient_id)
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

    fn ensure_patient_processing_not_restricted(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::patients::ensure_patient_processing_not_restricted(state, patient_id)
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

    fn other_representative_payer_sql(&self, invoice: &str, viewer: &str) -> String {
        super::invoices::payer::other_representative_payer_sql(invoice, viewer)
    }

    fn invoice_recipient_value_sql(&self) -> &'static str {
        super::patient_financials::INVOICE_RECIPIENT_VALUE
    }

    fn third_party_payer_sql(&self) -> &'static str {
        super::patient_financials::THIRD_PARTY_PAYER
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerServicePackagesDeps)
}
