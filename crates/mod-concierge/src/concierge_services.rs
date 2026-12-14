use crate::concierge_service_tasks as service_tasks;
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use gmed_doc_engine::app_time;
use gmed_doc_engine::patient_notice_language::{self, Texts as PatientNoticeTexts};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::{access, assignment_eligibility};
use gmed_server_core::{audit, auth::middleware::AuthUser, realtime, state::AppState};
use gmed_shared::money::{self, CommercialRounding};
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
pub use models_portal::{bootstrap_default_service, mark_services_ready_for_billing};
#[allow(unused_imports)]
pub use patient_notices::notify_patient_of_service_change;
#[allow(unused_imports)]
pub use service_queries::ensure_task_for_service;

pub struct ReverseServiceInput<'a> {
    pub leistung_id: Uuid,
    pub reason: &'a str,
    pub allow_credit_note: bool,
    pub actor: &'a AuthUser,
    pub origin: &'static str,
    pub origin_id: Option<Uuid>,
}

pub trait ConciergeServicesDeps: Clone + Send + Sync + 'static {
    type ServiceReversal: Send;

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn order_paused_for_new_work(&self) -> axum::response::Response;

    fn cancel_slot_of_cancelled_service_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        service_id: Uuid,
        cancelled_by: Uuid,
    ) -> impl std::future::Future<
        Output = Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response>,
    > + Send;

    fn publish_cancelled_service_slot(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        slot: Option<(Uuid, Option<Uuid>)>,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn is_valid_reversal_reason(&self, reason: &str) -> bool;

    fn can_issue_credit_notes(&self, auth: &AuthUser) -> bool;

    fn preview_order_service_reversal(
        &self,
        conn: &mut sqlx::PgConnection,
        line_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Option<serde_json::Value>, sqlx::Error>> + Send;

    fn reverse_order_service_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        request: ReverseServiceInput<'_>,
    ) -> impl std::future::Future<Output = Result<Self::ServiceReversal, axum::response::Response>> + Send;

    fn discard_service_reversal_documents(
        &self,
        reversal: &mut Self::ServiceReversal,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn publish_service_reversal(
        &self,
        state: &AppState,
        user_id: Uuid,
        reversal: &Self::ServiceReversal,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn service_reversal_credit_notes_json(
        &self,
        reversal: &Self::ServiceReversal,
    ) -> Vec<serde_json::Value>;

    fn service_reversal_to_json(&self, reversal: &Self::ServiceReversal) -> serde_json::Value;
}

pub fn router_with_deps<D: ConciergeServicesDeps>(deps: D) -> Router<AppState> {
    let d_my_list = deps.clone();
    let d_my_create = deps.clone();
    let d_my_cancel = deps.clone();
    let d_list = deps.clone();
    let d_create = deps.clone();
    let d_get = deps.clone();
    let d_delete = deps.clone();
    let d_update = deps.clone();
    let d_book = deps.clone();
    let d_keep = deps.clone();
    let d_order = deps.clone();
    let d_rev_opts = deps.clone();
    let d_rev_cancel = deps.clone();
    let d_list_keys = deps.clone();
    let d_rec_keys = deps.clone();
    let d_list_pi = deps.clone();
    let d_rec_pi = deps.clone();
    let d_apply_pi = deps.clone();
    let d_task_book = deps.clone();
    let d_task_list_keys = deps.clone();
    let d_task_rec_keys = deps.clone();
    let d_task_list_pi = deps.clone();
    let d_task_rec_pi = deps.clone();
    let d_task_apply_pi = deps;
    Router::new()
        .route(
            "/me/concierge-services",
            get(move |state, auth| list_my_concierge_services(state, auth, d_my_list.clone()))
                .post(move |state, auth, body| {
                    create_my_concierge_service(state, auth, body, d_my_create.clone())
                }),
        )
        .route(
            "/me/concierge-services/{service_id}/cancel",
            post(move |state, auth, path| {
                cancel_my_concierge_service(state, auth, path, d_my_cancel.clone())
            }),
        )
        .route(
            "/concierge-services",
            get(move |state, auth, query| {
                list_concierge_services(state, auth, query, d_list.clone())
            })
            .post(move |state, auth, body| {
                create_concierge_service(state, auth, body, d_create.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}",
            get(move |state, auth, path| get_concierge_service(state, auth, path, d_get.clone()))
                .delete(move |state, auth, path, body| {
                    delete_concierge_service(state, auth, path, body, d_delete.clone())
                }),
        )
        .route(
            "/concierge-services/{service_id}/update",
            post(move |state, auth, path, body| {
                update_concierge_service(state, auth, path, body, d_update.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/book-provider",
            post(move |state, auth, path, body| {
                book_concierge_service_provider(state, auth, path, body, d_book.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/keep-booking",
            post(move |state, auth, path| {
                keep_concierge_service_booking(state, auth, path, d_keep.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/order",
            post(move |state, auth, path, body| {
                link_concierge_service_order(state, auth, path, body, d_order.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/billing-reversal-options",
            get(move |state, auth, path| {
                concierge_service_billing_reversal_options(state, auth, path, d_rev_opts.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/cancel-with-billing-reversal",
            post(move |state, auth, path, body| {
                cancel_concierge_service_with_billing_reversal(
                    state,
                    auth,
                    path,
                    body,
                    d_rev_cancel.clone(),
                )
            }),
        )
        .route(
            "/concierge-services/{service_id}/key-events",
            get(move |state, auth, path| {
                list_concierge_service_key_events(state, auth, path, d_list_keys.clone())
            })
            .post(move |state, auth, path, body| {
                record_concierge_service_key_event(state, auth, path, body, d_rec_keys.clone())
            }),
        )
        .route(
            "/concierge-services/{service_id}/partner-interactions",
            get(move |state, auth, path| {
                list_concierge_service_partner_interactions(state, auth, path, d_list_pi.clone())
            })
            .post(move |state, auth, path, body| {
                record_concierge_service_partner_interaction(
                    state,
                    auth,
                    path,
                    body,
                    d_rec_pi.clone(),
                )
            }),
        )
        .route(
            "/concierge-services/{service_id}/partner-interactions/{interaction_id}/apply-cost-estimate",
            post(move |state, auth, path| {
                apply_partner_quote_as_cost_estimate(state, auth, path, d_apply_pi.clone())
            }),
        )
        .route(
            "/tasks/{task_id}/book-provider",
            post(move |state, auth, path, body| {
                book_task_provider(state, auth, path, body, d_task_book.clone())
            }),
        )
        .route(
            "/tasks/{task_id}/key-events",
            get(move |state, auth, path| {
                list_task_key_events(state, auth, path, d_task_list_keys.clone())
            })
            .post(move |state, auth, path, body| {
                record_task_key_event(state, auth, path, body, d_task_rec_keys.clone())
            }),
        )
        .route(
            "/tasks/{task_id}/partner-interactions",
            get(move |state, auth, path| {
                list_task_partner_interactions(state, auth, path, d_task_list_pi.clone())
            })
            .post(move |state, auth, path, body| {
                record_task_partner_interaction(state, auth, path, body, d_task_rec_pi.clone())
            }),
        )
        .route(
            "/tasks/{task_id}/partner-interactions/{interaction_id}/apply-cost-estimate",
            post(move |state, auth, path| {
                apply_task_partner_quote_as_cost_estimate(state, auth, path, d_task_apply_pi.clone())
            }),
        )
}
