#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

pub mod appointments;
pub mod interpreter_booking_links;

#[cfg(test)]
mod router_wiring_tests {
    use axum::response::Response;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use serde_json::Value;
    use uuid::Uuid;

    use crate::appointments::{
        AppointmentsDeps, AutoPreparationDocumentSendSummary, PatientViewRuleSummary,
        ReverseServiceInput,
    };

    #[derive(Clone, Copy)]
    struct StubDeps;

    struct StubReversal;

    impl AppointmentsDeps for StubDeps {
        type ServiceReversal = StubReversal;
        type ClosedVideoCalls = ();

        async fn ensure_assigned_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn ensure_patient_processing_allows(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
            _blocked: &str,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<PatientViewRuleSummary, Response> {
            Ok(PatientViewRuleSummary::default())
        }

        fn order_paused_for_new_work(&self) -> Response {
            axum::response::IntoResponse::into_response(axum::http::StatusCode::CONFLICT)
        }

        fn line_billed_sql(&self) -> &'static str {
            "FALSE"
        }

        async fn sync_order_total_estimated(
            &self,
            _conn: &mut sqlx::PgConnection,
            _order_id: Uuid,
        ) -> Result<(), sqlx::Error> {
            Ok(())
        }

        async fn ensure_order_steps_open(
            &self,
            _state: &AppState,
            _order_id: Uuid,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn can_access_order_preparation(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _order_id: Uuid,
            _patient_id: Option<Uuid>,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn auto_send_provider_preparation_documents(
            &self,
            _state: &AppState,
            _actor_user_id: Uuid,
            _appointment_id: Uuid,
        ) -> Result<AutoPreparationDocumentSendSummary, Response> {
            Ok(AutoPreparationDocumentSendSummary::default())
        }

        fn is_valid_reversal_reason(&self, _reason: &str) -> bool {
            true
        }

        async fn preview_order_service_reversal_json(
            &self,
            _conn: &mut sqlx::PgConnection,
            _line_id: Uuid,
        ) -> Result<Option<Value>, sqlx::Error> {
            Ok(None)
        }

        async fn reverse_order_service_in_tx(
            &self,
            _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            _request: ReverseServiceInput<'_>,
        ) -> Result<Self::ServiceReversal, Response> {
            Ok(StubReversal)
        }

        fn reversal_order_id(&self, _reversal: &Self::ServiceReversal) -> Uuid {
            Uuid::nil()
        }

        fn reversal_credit_notes_json(&self, _reversal: &Self::ServiceReversal) -> Vec<Value> {
            Vec::new()
        }

        fn reversal_to_json(&self, _reversal: &Self::ServiceReversal) -> Value {
            Value::Null
        }

        async fn discard_reversal_documents(&self, _reversal: &mut Self::ServiceReversal) {}

        async fn publish_reversal(
            &self,
            _state: &AppState,
            _user_id: Uuid,
            _reversal: &Self::ServiceReversal,
        ) {
        }

        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn close_appointment_video_calls_in_tx(
            &self,
            _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            _appointment_ids: &[Uuid],
            _actor: Option<Uuid>,
        ) -> Result<Self::ClosedVideoCalls, sqlx::Error> {
            Ok(())
        }

        async fn publish_closed_video_calls(
            &self,
            _state: &AppState,
            _closed: Self::ClosedVideoCalls,
        ) {
        }

        async fn publish_recently_closed_appointment_video_calls(
            &self,
            _state: &AppState,
            _appointment_ids: &[Uuid],
        ) {
        }
    }

    #[test]
    fn appointments_router_constructs_without_route_conflicts() {
        let _protected =
            axum::Router::<AppState>::new().merge(crate::appointments::router_with_deps(StubDeps));
    }
}
