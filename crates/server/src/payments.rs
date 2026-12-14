use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

pub use gmed_mod_invoices::payments::{
    mollie_client, mollie_connection, mollie_payments, pay_link,
};

#[derive(Clone, Copy)]
struct ServerPaymentsDeps;

impl gmed_mod_invoices::payments::PaymentsDeps for ServerPaymentsDeps {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send {
        crate::routes::me::resolve_self_patient_id(state, auth)
    }
}

pub fn router() -> Router<AppState> {
    gmed_mod_invoices::payments::router_with_deps(ServerPaymentsDeps)
}

pub fn public_webhook_router() -> Router<AppState> {
    gmed_mod_invoices::payments::public_webhook_router()
}

pub fn public_pay_link_router() -> Router<AppState> {
    gmed_mod_invoices::payments::public_pay_link_router()
}
