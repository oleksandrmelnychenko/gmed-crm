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

/// Without a sign-in: Mollie's webhook and the pay link page.
pub fn public_router() -> Router<AppState> {
    Router::new()
        .merge(mollie_payments::public_router())
        .merge(pay_link::public_router())
}
