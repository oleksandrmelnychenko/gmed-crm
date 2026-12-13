#![recursion_limit = "256"]
// Axum handlers intentionally return `Response` as their uniform HTTP error type.
// Clippy 1.98 flags that framework type as a large `Err` variant across the crate;
// changing hundreds of handler signatures would add boxing without reducing risk.
#![allow(clippy::result_large_err)]

pub mod access;
pub mod app_time;
pub mod audit;
pub mod auth;
// Legacy BMP 2.2 encoder fixtures; printable plans use the Unicode PDF renderer.
#[cfg(test)]
pub(crate) mod bmp;
pub mod business_metrics;
pub mod config;
pub mod consent_choices;
pub mod content_disposition;
pub mod crypto;
pub mod datev;
pub mod document_signatures;
pub(crate) mod docx_render;
pub mod email_address;
pub mod email_domain;
pub mod file_scan;
pub mod file_sniff;
pub(crate) mod lead_self_disclosure;
pub mod mail;
pub mod money;
pub(crate) mod order_document_texts;
pub(crate) mod patient_notice_language;
pub mod payments;
pub(crate) mod pdf_logo;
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

/// Build the full application router (for tests and main).
///
/// The layer stack is built bottom-up:
///
/// 1. Health endpoints carry no rate limit and no auth.
/// 2. Unauthenticated auth endpoints (`/auth/login`, `/auth/totp`,
///    `/auth/refresh`, `/auth/pending/{id}`) sit behind the tight per-IP limiter from
///    [`rate_limit::apply_auth_tight`].
/// 3. Other public endpoints (public `leads` and `messages` surfaces) sit
///    behind the general per-IP limiter. The payer's own link (token and
///    e-mail code, `routes::lead_payer_link`) opens, sends codes and checks
///    them behind a tight limiter of its own; its questionnaire calls and
///    the page's read-only code-status poll use the general one.
/// 4. Authenticated routes sit behind the require-auth middleware *and*
///    the general per-IP limiter.
/// 5. The whole tree is wrapped in [`security_headers::apply`] so every
///    response — including 429 responses from the limiters — carries the
///    hardened header baseline.
pub fn build_app(app_state: state::AppState) -> Router {
    build_app_inner(app_state)
}

/// Kept for the integration suites written against the former
/// release-workspace seam. Role access is now decided per route through
/// capabilities, so this is the same router as [`build_app`].
#[doc(hidden)]
pub fn build_app_for_role_contract_tests(app_state: state::AppState) -> Router {
    build_app_inner(app_state)
}

fn build_app_inner(app_state: state::AppState) -> Router {
    // The authenticator-code step shares the sign-in's tight bucket.
    let auth_public = rate_limit::apply_auth_tight(
        routes::auth::public_router().merge(routes::totp::public_router()),
    );
    // A bucket of its own: guessing codes must not share the login's budget.
    let payer_link_public =
        rate_limit::apply_auth_tight(routes::lead_payer_link::public_tight_router());
    // «Passwort vergessen?»: a tight bucket of its own (owner 2026-12-09).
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

    // Protected routes get three concentric middlewares, applied in
    // `.layer()` order (outermost first runtime-wise):
    //   1. require_auth — attaches AuthUser to the request extensions
    //   2. audit::middleware — records authenticated activity while skipping
    //      successful unannotated background polls, using the AuthUser left
    //      behind by require_auth
    //   3. rate_limit::apply_general — per-IP token bucket
    // After authentication: the sanctions and blocked-country gate
    // (docs/architecture/sanctions-screening_ua.md), then the risk gate, both
    // for staff only; innermost, a lead-only patient login reaches only its
    // request page and account (lead cabinet, owner decision 2026-10-03).
    let protected_routes = routes::protected_router()
        // A cabinet staff closed (owner decision 2026-11-30) answers the
        // portal paths of single items and new actions itself.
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
        // After the sanctions gate: the risk assessment holds the guarded
        // staff actions until staff decided (docs/architecture/
        // aml-enhanced-due-diligence_ua.md, «Тригери й рівні ризику»).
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
