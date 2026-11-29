//! Online payment of invoices through Mollie (owner 2026-11-28,
//! docs/superpowers/specs/2026-11-28-mollie-payments-design.md).

use axum::Router;

use crate::state::AppState;

pub mod mollie_client;
pub mod mollie_connection;
pub mod mollie_payments;
pub mod pay_link;

/// Signed-in routes: the key form and the patient's pay button.
pub fn router() -> Router<AppState> {
    Router::new()
        .merge(mollie_connection::router())
        .merge(mollie_payments::router())
}

/// Without a sign-in: Mollie's webhook (dedicated limiter).
pub fn public_webhook_router() -> Router<AppState> {
    mollie_payments::public_router()
}

/// Without a sign-in: the QR pay link page (dedicated tight limiter).
pub fn public_pay_link_router() -> Router<AppState> {
    pay_link::public_router()
}
