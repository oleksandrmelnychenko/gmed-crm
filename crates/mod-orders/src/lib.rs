#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

use serde_json::Value;

pub mod order_payment_tracking;
pub mod orders;

#[derive(Clone, Default)]
pub struct PatientRecheckReadinessSummary {
    pub can_create_order: bool,
    pub blocking_reasons: Vec<String>,
    pub payload: Value,
}

#[cfg(test)]
mod router_wiring_tests {
    use axum::response::Response;
    use gmed_db::DbPool;
    use gmed_mod_appointments::appointments::{
        OrderAppointmentCancellation, PatientViewRuleSummary,
    };
    use gmed_mod_invoices::invoices::service_reversal::{
        ReverseServiceRequest, ServiceReversalPreview,
    };
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use serde_json::Value;
    use sqlx::{PgConnection, Postgres, Transaction};
    use uuid::Uuid;

    use crate::PatientRecheckReadinessSummary;
    use crate::orders::OrdersDeps;

    #[derive(Clone, Copy)]
    struct StubDeps;

    struct StubReversal;

    impl OrdersDeps for StubDeps {
        type ServiceReversal = StubReversal;

        async fn ensure_assigned_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn ensure_patient_processing_allows(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
            _blocked: &str,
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

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn current_user_can_view_document(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _document_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn visible_patient_document_ids(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<Vec<Uuid>, Response> {
            Ok(Vec::new())
        }

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<PatientViewRuleSummary, Response> {
            Ok(PatientViewRuleSummary::default())
        }

        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, Response> {
            Ok("TRUE".to_string())
        }

        async fn load_patient_recheck_readiness(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
        ) -> Result<Option<PatientRecheckReadinessSummary>, Response> {
            Ok(Some(PatientRecheckReadinessSummary {
                can_create_order: true,
                ..Default::default()
            }))
        }

        async fn cancel_open_appointments_in_tx(
            &self,
            _tx: &mut Transaction<'_, Postgres>,
            _appointment_ids: &[Uuid],
            _cancelled_by: Uuid,
        ) -> Result<Vec<Uuid>, Response> {
            Ok(Vec::new())
        }

        async fn cancel_open_order_appointments_in_tx(
            &self,
            _tx: &mut Transaction<'_, Postgres>,
            _order_id: Uuid,
            _cancelled_by: Uuid,
        ) -> Result<OrderAppointmentCancellation, Response> {
            Ok(OrderAppointmentCancellation {
                cancelled: Vec::new(),
                cancelled_past: Vec::new(),
                kept_past: Vec::new(),
            })
        }

        async fn publish_cancelled_order_appointments(
            &self,
            _state: &AppState,
            _actor_user_id: Uuid,
            _order_id: Uuid,
            _appointment_ids: &[Uuid],
            _reason: &'static str,
        ) {
        }

        async fn preview_order_service_reversal(
            &self,
            _conn: &mut PgConnection,
            _leistung_id: Uuid,
        ) -> Result<Option<ServiceReversalPreview>, sqlx::Error> {
            Ok(None)
        }

        async fn reverse_order_service_in_tx(
            &self,
            _tx: &mut Transaction<'_, Postgres>,
            _request: &ReverseServiceRequest<'_>,
        ) -> Result<Self::ServiceReversal, Response> {
            Ok(StubReversal)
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

        fn contact_organisation_shown(
            &self,
            _contact_name: Option<String>,
            answer: Option<bool>,
        ) -> Option<bool> {
            answer
        }

        async fn sync_lead_order_payers(
            &self,
            _db: &DbPool,
            _lead_id: Uuid,
            _actor: Uuid,
        ) -> Result<(), sqlx::Error> {
            Ok(())
        }

        async fn preset_patient_order_payer(
            &self,
            _db: &DbPool,
            _order_id: Uuid,
            _patient_id: Uuid,
            _actor: Uuid,
        ) -> Result<bool, sqlx::Error> {
            Ok(false)
        }

        async fn check_order_agency_signature(
            &self,
            _db: &DbPool,
            _order_id: Uuid,
            _signed_patient: Option<bool>,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn contract_subject_details_missing(
            &self,
            _conn: &mut PgConnection,
            _lead_id: Option<Uuid>,
            _patient_id: Option<Uuid>,
            _order_id: Option<Uuid>,
        ) -> Result<Vec<String>, sqlx::Error> {
            Ok(Vec::new())
        }

        fn contract_details_incomplete(&self, _missing: &[String]) -> Response {
            axum::response::IntoResponse::into_response(axum::http::StatusCode::CONFLICT)
        }

        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn can_discard_draft(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _order_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(false)
        }

        async fn order_sanctions_hold(
            &self,
            _state: &AppState,
            _patient_id: Option<Uuid>,
            _lead_id: Option<Uuid>,
        ) -> Option<&'static str> {
            None
        }

        fn order_cost_coverage_pending_sql(&self) -> &'static str {
            "SELECT FALSE"
        }
    }

    #[test]
    fn orders_router_constructs_without_route_conflicts() {
        let _protected =
            axum::Router::<AppState>::new().merge(crate::orders::router_with_deps(StubDeps));
    }
}
