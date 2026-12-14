use axum::Router;
use serde_json::Value;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::routes::invoices::service_reversal;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_concierge::concierge_services::*;

#[derive(Clone, Copy)]
struct ServerConciergeServicesDeps;

impl ConciergeServicesDeps for ServerConciergeServicesDeps {
    type ServiceReversal = service_reversal::ServiceReversal;

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, change)
    }

    fn order_paused_for_new_work(&self) -> axum::response::Response {
        super::orders::order_paused_for_new_work()
    }

    fn cancel_slot_of_cancelled_service_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        service_id: Uuid,
        cancelled_by: Uuid,
    ) -> impl std::future::Future<
        Output = Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response>,
    > + Send {
        super::appointments::cancel_slot_of_cancelled_service_in_tx(tx, service_id, cancelled_by)
    }

    fn publish_cancelled_service_slot(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        slot: Option<(Uuid, Option<Uuid>)>,
    ) -> impl std::future::Future<Output = ()> + Send {
        super::appointments::publish_cancelled_service_slot(state, actor_user_id, slot)
    }

    fn is_valid_reversal_reason(&self, reason: &str) -> bool {
        service_reversal::is_valid_reason(reason)
    }

    fn can_issue_credit_notes(&self, auth: &AuthUser) -> bool {
        service_reversal::can_issue_credit_notes(auth)
    }

    async fn preview_order_service_reversal(
        &self,
        conn: &mut sqlx::PgConnection,
        line_id: Uuid,
    ) -> Result<Option<Value>, sqlx::Error> {
        Ok(
            service_reversal::preview_order_service_reversal(conn, line_id)
                .await?
                .map(|preview| preview.to_json()),
        )
    }

    async fn reverse_order_service_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        request: ReverseServiceInput<'_>,
    ) -> Result<Self::ServiceReversal, axum::response::Response> {
        service_reversal::reverse_order_service_in_tx(
            tx,
            &service_reversal::ReverseServiceRequest {
                leistung_id: request.leistung_id,
                reason: request.reason,
                allow_credit_note: request.allow_credit_note,
                actor: request.actor,
                origin: request.origin,
                origin_id: request.origin_id,
            },
        )
        .await
    }

    async fn discard_service_reversal_documents(&self, reversal: &mut Self::ServiceReversal) {
        reversal.discard_documents().await;
    }

    async fn publish_service_reversal(
        &self,
        state: &AppState,
        user_id: Uuid,
        reversal: &Self::ServiceReversal,
    ) {
        reversal.publish(state, user_id).await;
    }

    fn service_reversal_credit_notes_json(&self, reversal: &Self::ServiceReversal) -> Vec<Value> {
        reversal.credit_notes_json()
    }

    fn service_reversal_to_json(&self, reversal: &Self::ServiceReversal) -> Value {
        reversal.to_json()
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerConciergeServicesDeps)
}
