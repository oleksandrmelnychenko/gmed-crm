use axum::Router;
use gmed_server_core::{auth::middleware::AuthUser, state::AppState};
use uuid::Uuid;

pub mod mollie_client;
pub mod mollie_connection;
pub mod mollie_payments;
pub mod pay_link;

pub trait PaymentsDeps: Clone + Send + Sync + 'static {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;
}

pub fn router_with_deps<D: PaymentsDeps>(deps: D) -> Router<AppState> {
    Router::new()
        .merge(mollie_connection::router())
        .merge(mollie_payments::router_with_deps(deps))
}

pub fn public_webhook_router() -> Router<AppState> {
    mollie_payments::public_router()
}

pub fn public_pay_link_router() -> Router<AppState> {
    pay_link::public_router()
}
