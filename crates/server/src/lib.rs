#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

pub mod access;
pub mod app_time;
pub mod audit;
pub mod auth;
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use gmed_shared::bmp;
pub mod business_metrics;
pub mod config;
pub mod consent_choices;
pub mod content_disposition;
pub use gmed_shared::crypto;
pub mod datev;
pub mod document_signatures;
pub(crate) mod docx_render;
pub mod email_address;
pub use gmed_shared::email_domain;
pub mod file_scan;
pub mod file_sniff;
pub(crate) mod lead_self_disclosure;
pub mod mail;
pub use gmed_shared::money;
pub(crate) mod order_document_texts;
pub(crate) mod patient_notice_language;
pub mod payments;
pub(crate) use gmed_shared::pdf_logo;
pub(crate) mod pdf_text;
pub mod rate_limit;
pub mod realtime;
pub mod risk;
pub mod routes;
pub mod sanctions;
pub mod security_headers;
pub(crate) mod service_description;
pub mod services;
pub mod settings;
pub mod state;
pub(crate) mod subprocess;
pub mod tax_exemptions;
pub mod telemetry;
pub mod video;
mod websocket;

use axum::{Json, Router, http::StatusCode, middleware, response::IntoResponse};
use serde_json::json;

async fn api_not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "error": "not_found",
            "message": "API route not found",
        })),
    )
}

pub fn build_app(app_state: state::AppState) -> Router {
    build_app_inner(app_state)
}

#[doc(hidden)]
pub fn build_app_for_role_contract_tests(app_state: state::AppState) -> Router {
    build_app_inner(app_state)
}

fn build_app_inner(app_state: state::AppState) -> Router {
    let auth_public = rate_limit::apply_auth_tight(
        routes::auth::public_router().merge(routes::totp::public_router()),
    );
    let payer_link_public =
        rate_limit::apply_auth_tight(routes::lead_payer_link::public_tight_router());
    let access_request_public =
        rate_limit::apply_auth_tight(routes::portal_access_request::public_router());
    let pay_link_public = rate_limit::apply_pay_link(payments::public_pay_link_router());
    let payment_webhook_public = rate_limit::apply_webhook(payments::public_webhook_router());
    // LiveKit's webhook: outside `require_auth` (no IP allow-list, no
    // maintenance mode); the general per-IP bucket fits one LiveKit server.
    let livekit_webhook_public = rate_limit::apply_general(video::public_webhook_router());

    let misc_public = rate_limit::apply_general(
        Router::new()
            .merge(datev::public_router())
            .merge(routes::leads::public_router())
            .merge(routes::lead_payer_link::public_router())
            .merge(routes::legal::public_router())
            .merge(routes::messages::public_router())
            .merge(routes::realtime::public_router())
            .merge(routes::e2e_support::public_router()),
    );

    let protected_routes = routes::protected_router()
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            routes::patient_portal_closure::middleware,
        ))
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            routes::portal_subscription::middleware,
        ))
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            routes::lead_portal_intake::lead_portal_guard,
        ))
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            risk::gate::middleware,
        ))
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            sanctions::gate::middleware,
        ))
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            audit::middleware,
        ));
    let protected_routes = protected_routes.layer(middleware::from_fn_with_state(
        app_state.clone(),
        auth::middleware::require_auth,
    ));
    let protected = rate_limit::apply_general(protected_routes);

    let api_router = auth_public
        .merge(payer_link_public)
        .merge(access_request_public)
        .merge(pay_link_public)
        .merge(payment_webhook_public)
        .merge(livekit_webhook_public)
        .merge(misc_public)
        .merge(protected)
        .fallback(api_not_found);

    let router = Router::new()
        .merge(routes::health::router())
        .nest("/api/v1", api_router)
        .with_state(app_state);

    security_headers::apply(router)
}
