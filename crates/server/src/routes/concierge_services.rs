use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::patient_notice_language::Texts as PatientNoticeTexts;
use crate::routes::invoices::service_reversal;
use crate::routes::me::resolve_self_patient_id;
use crate::services::concierge_service_tasks as service_tasks;
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

mod billing_reversals;
mod crud;
mod details;
mod models_portal;
mod patient_notices;
mod service_provider_workflows;
mod service_queries;
mod task_provider_workflows;
#[cfg(test)]
mod tests;
mod updates;
mod validation_projection;

use billing_reversals::*;
use crud::*;
use models_portal::*;
use patient_notices::*;
use service_provider_workflows::*;
use service_queries::*;
use task_provider_workflows::*;
use updates::*;
use validation_projection::*;

#[allow(unused_imports)]
pub(crate) use models_portal::{bootstrap_default_service, mark_services_ready_for_billing};
#[allow(unused_imports)]
pub(crate) use patient_notices::notify_patient_of_service_change;
#[allow(unused_imports)]
pub(crate) use service_queries::ensure_task_for_service;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/me/concierge-services",
            get(list_my_concierge_services).post(create_my_concierge_service),
        )
        .route(
            "/me/concierge-services/{service_id}/cancel",
            post(cancel_my_concierge_service),
        )
        .route(
            "/concierge-services",
            get(list_concierge_services).post(create_concierge_service),
        )
        .route(
            "/concierge-services/{service_id}",
            get(get_concierge_service).delete(delete_concierge_service),
        )
        .route(
            "/concierge-services/{service_id}/update",
            post(update_concierge_service),
        )
        .route(
            "/concierge-services/{service_id}/book-provider",
            post(book_concierge_service_provider),
        )
        .route(
            "/concierge-services/{service_id}/keep-booking",
            post(keep_concierge_service_booking),
        )
        .route(
            "/concierge-services/{service_id}/order",
            post(link_concierge_service_order),
        )
        .route(
            "/concierge-services/{service_id}/billing-reversal-options",
            get(concierge_service_billing_reversal_options),
        )
        .route(
            "/concierge-services/{service_id}/cancel-with-billing-reversal",
            post(cancel_concierge_service_with_billing_reversal),
        )
        .route(
            "/concierge-services/{service_id}/key-events",
            get(list_concierge_service_key_events).post(record_concierge_service_key_event),
        )
        .route(
            "/concierge-services/{service_id}/partner-interactions",
            get(list_concierge_service_partner_interactions)
                .post(record_concierge_service_partner_interaction),
        )
        .route(
            "/concierge-services/{service_id}/partner-interactions/{interaction_id}/apply-cost-estimate",
            post(apply_partner_quote_as_cost_estimate),
        )
        .route(
            "/tasks/{task_id}/book-provider",
            post(book_task_provider),
        )
        .route(
            "/tasks/{task_id}/key-events",
            get(list_task_key_events).post(record_task_key_event),
        )
        .route(
            "/tasks/{task_id}/partner-interactions",
            get(list_task_partner_interactions).post(record_task_partner_interaction),
        )
        .route(
            "/tasks/{task_id}/partner-interactions/{interaction_id}/apply-cost-estimate",
            post(apply_task_partner_quote_as_cost_estimate),
        )
}
