use axum::Router;

use crate::state::AppState;

pub mod mollie_client;
pub mod mollie_connection;
pub mod mollie_payments;
pub mod pay_link;

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(mollie_connection::router())
        .merge(mollie_payments::router())
}

pub fn public_webhook_router() -> Router<AppState> {
    mollie_payments::public_router()
}

pub fn public_pay_link_router() -> Router<AppState> {
    pay_link::public_router()
}
