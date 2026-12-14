use std::collections::BTreeMap;

use axum::{Router, response::Response};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::patient_next_actions::*;

#[derive(Clone, Copy)]
struct ServerPatientNextActionsDeps;

impl PatientNextActionsDeps for ServerPatientNextActionsDeps {
    fn portal_current_document_sql(&self) -> &'static str {
        super::me::PORTAL_CURRENT_DOCUMENT_SQL
    }

    fn counted_quantity_sql(&self) -> &'static str {
        super::service_packages::COUNTED_QUANTITY_SQL
    }

    fn other_representative_payer_sql(&self, invoice: &str, viewer: &str) -> String {
        super::invoices::payer::other_representative_payer_sql(invoice, viewer)
    }

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn invoice_amounts_to_pay(
        &self,
        pool: &sqlx::PgPool,
        invoice_ids: &[Uuid],
    ) -> impl std::future::Future<Output = Result<BTreeMap<Uuid, Decimal>, sqlx::Error>> + Send
    {
        super::invoices::advance_application::invoice_amounts_to_pay(pool, invoice_ids)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerPatientNextActionsDeps)
}
