use axum::Router;
use serde_json::Value;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::routes::invoices::service_reversal;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_appointments::appointments::*;

#[derive(Clone, Copy)]
struct ServerAppointmentsDeps;

impl AppointmentsDeps for ServerAppointmentsDeps {
    type ServiceReversal = service_reversal::ServiceReversal;
    type ClosedVideoCalls = Vec<crate::video::lifecycle::CallRow>;

    fn ensure_assigned_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::patients::ensure_assigned_patient_access(state, auth, patient_id)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn ensure_patient_processing_allows(
        &self,
        state: &AppState,
        patient_id: Uuid,
        blocked: &str,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::patients::ensure_patient_processing_allows(state, patient_id, blocked)
    }

    async fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<PatientViewRuleSummary, axum::response::Response> {
        let scope = super::patients::load_patient_view_rule_scope(state, auth).await?;
        let denied_record_ids = scope
            .record_rule_ids()
            .filter(|id| scope.decision(*id) == Some(false))
            .collect();
        let allowed_record_ids = scope.allowed_record_ids().collect();
        let all_decision = scope.all_decision();
        Ok(PatientViewRuleSummary {
            denied_record_ids,
            allowed_record_ids,
            all_decision,
        })
    }

    fn order_paused_for_new_work(&self) -> axum::response::Response {
        super::orders::order_paused_for_new_work()
    }

    fn line_billed_sql(&self) -> &'static str {
        super::orders::basket::LINE_BILLED_SQL
    }

    fn sync_order_total_estimated(
        &self,
        conn: &mut sqlx::PgConnection,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), sqlx::Error>> + Send {
        super::orders::sync_order_total_estimated(conn, order_id)
    }

    fn ensure_order_steps_open(
        &self,
        state: &AppState,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send {
        super::orders::ensure_order_steps_open(state, order_id)
    }

    fn can_access_order_preparation(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
        patient_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::orders::can_access_order_preparation(state, auth, order_id, patient_id)
    }

    async fn auto_send_provider_preparation_documents(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        appointment_id: Uuid,
    ) -> Result<AutoPreparationDocumentSendSummary, axum::response::Response> {
        let result =
            super::documents::auto_send_provider_preparation_documents_for_confirmed_appointment(
                state,
                actor_user_id,
                appointment_id,
            )
            .await?;
        Ok(AutoPreparationDocumentSendSummary {
            template_count: result.template_count,
            generated_document_count: result.generated_document_count,
            reused_document_count: result.reused_document_count,
            portal_release_count: result.portal_release_count,
            marked_sent: result.marked_sent,
        })
    }

    fn is_valid_reversal_reason(&self, reason: &str) -> bool {
        service_reversal::is_valid_reason(reason)
    }

    async fn preview_order_service_reversal_json(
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

    fn reversal_order_id(&self, reversal: &Self::ServiceReversal) -> Uuid {
        reversal.order_id
    }

    fn reversal_credit_notes_json(&self, reversal: &Self::ServiceReversal) -> Vec<Value> {
        reversal.credit_notes_json()
    }

    fn reversal_to_json(&self, reversal: &Self::ServiceReversal) -> Value {
        reversal.to_json()
    }

    async fn discard_reversal_documents(&self, reversal: &mut Self::ServiceReversal) {
        reversal.discard_documents().await;
    }

    async fn publish_reversal(
        &self,
        state: &AppState,
        user_id: Uuid,
        reversal: &Self::ServiceReversal,
    ) {
        reversal.publish(state, user_id).await;
    }

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    async fn close_appointment_video_calls_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        appointment_ids: &[Uuid],
        actor: Option<Uuid>,
    ) -> Result<Self::ClosedVideoCalls, sqlx::Error> {
        crate::video::lifecycle::close_appointment_calls_in_tx(tx, appointment_ids, actor).await
    }

    async fn publish_closed_video_calls(&self, state: &AppState, closed: Self::ClosedVideoCalls) {
        for call in &closed {
            crate::video::lifecycle::after_close(state, call).await;
        }
    }

    async fn publish_recently_closed_appointment_video_calls(
        &self,
        state: &AppState,
        appointment_ids: &[Uuid],
    ) {
        match crate::video::lifecycle::load_recently_closed_appointment_calls(
            &state.db,
            appointment_ids,
        )
        .await
        {
            Ok(closed) => {
                for call in &closed {
                    crate::video::lifecycle::after_close(state, call).await;
                }
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    "load recently closed appointment video calls for post-commit publish"
                );
            }
        }
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerAppointmentsDeps)
}

pub async fn run_interpreter_report_billing_sync_once(
    state: &AppState,
) -> Result<InterpreterReportBillingSyncSummary, sqlx::Error> {
    run_interpreter_report_billing_sync_once_with_deps(state, &ServerAppointmentsDeps).await
}

pub fn spawn_interpreter_report_billing_sync_scheduler(state: AppState) {
    spawn_interpreter_report_billing_sync_scheduler_with_deps(state, ServerAppointmentsDeps);
}

pub(crate) async fn cancel_open_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
) -> Result<Vec<Uuid>, axum::response::Response> {
    cancel_open_appointments_in_tx_with_deps(
        tx,
        appointment_ids,
        cancelled_by,
        &ServerAppointmentsDeps,
    )
    .await
}

pub(crate) async fn cancel_open_order_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    cancelled_by: Uuid,
) -> Result<OrderAppointmentCancellation, axum::response::Response> {
    cancel_open_order_appointments_in_tx_with_deps(
        tx,
        order_id,
        cancelled_by,
        &ServerAppointmentsDeps,
    )
    .await
}

pub(crate) async fn cancel_slot_of_cancelled_service_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    service_id: Uuid,
    cancelled_by: Uuid,
) -> Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response> {
    cancel_slot_of_cancelled_service_in_tx_with_deps(
        tx,
        service_id,
        cancelled_by,
        &ServerAppointmentsDeps,
    )
    .await
}

pub async fn publish_cancelled_service_slot(
    state: &AppState,
    actor_user_id: Uuid,
    slot: Option<(Uuid, Option<Uuid>)>,
) {
    publish_cancelled_service_slot_with_deps(state, actor_user_id, slot, &ServerAppointmentsDeps)
        .await;
}

pub async fn publish_cancelled_order_appointments(
    state: &AppState,
    actor_user_id: Uuid,
    order_id: Uuid,
    appointment_ids: &[Uuid],
    reason: &'static str,
) {
    publish_cancelled_order_appointments_with_deps(
        state,
        actor_user_id,
        order_id,
        appointment_ids,
        reason,
        &ServerAppointmentsDeps,
    )
    .await;
}

pub(crate) async fn cancel_open_appointment_request(
    state: &AppState,
    auth: &AuthUser,
    id: Uuid,
    own_patient_id: Option<Uuid>,
    reason: Option<String>,
    by_patient: bool,
) -> axum::response::Response {
    cancel_open_appointment_request_with_deps(
        state,
        auth,
        id,
        own_patient_id,
        reason,
        by_patient,
        &ServerAppointmentsDeps,
    )
    .await
}
