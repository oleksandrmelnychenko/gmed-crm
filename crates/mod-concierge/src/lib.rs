#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

use axum::{Json, http::StatusCode, response::IntoResponse};
use uuid::Uuid;

pub mod concierge_operational_items;
pub mod concierge_service_tasks;
pub mod concierge_services;
pub mod patient_recommendations;
pub mod projects;
pub mod service_packages;
pub mod tasks;
pub mod workflow_checklists;

pub trait PatientViewRuleLookup: Send + Sync {
    fn decision(&self, patient_id: Uuid) -> Option<bool>;
}

pub(crate) fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

#[cfg(test)]
mod router_wiring_tests {
    use axum::response::Response;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use serde_json::Value;
    use uuid::Uuid;

    use crate::{
        PatientViewRuleLookup,
        concierge_operational_items::{ConciergeOperationalItemsDeps, UpdateItemStatusRequest},
        concierge_services::{ConciergeServicesDeps, ReverseServiceInput},
        patient_recommendations::PatientRecommendationsDeps,
        projects::ProjectsDeps,
        service_packages::ServicePackagesDeps,
        tasks::TasksDeps,
        workflow_checklists::WorkflowChecklistsDeps,
    };

    #[derive(Clone, Copy)]
    struct StubDeps;

    struct StubViewRules;

    impl PatientViewRuleLookup for StubViewRules {
        fn decision(&self, _patient_id: Uuid) -> Option<bool> {
            None
        }
    }

    struct StubReversal;

    impl ProjectsDeps for StubDeps {
        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }
    }

    impl TasksDeps for StubDeps {
        type PatientViewRules = StubViewRules;

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::PatientViewRules, Response> {
            Ok(StubViewRules)
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }

        async fn update_item_status(
            &self,
            _state: AppState,
            _auth: AuthUser,
            _item_id: Uuid,
            _body: UpdateItemStatusRequest,
        ) -> Response {
            axum::response::IntoResponse::into_response(axum::http::StatusCode::OK)
        }
    }

    impl WorkflowChecklistsDeps for StubDeps {
        async fn can_access_order_preparation(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _order_id: Uuid,
            _patient_id: Option<Uuid>,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        fn reads_full_orders(&self, _auth: &AuthUser) -> bool {
            true
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }
    }

    impl PatientRecommendationsDeps for StubDeps {
        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn cancel_open_appointment_request(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _id: Uuid,
            _own_patient_id: Option<Uuid>,
            _reason: Option<String>,
            _by_patient: bool,
        ) -> Response {
            axum::response::IntoResponse::into_response(axum::http::StatusCode::OK)
        }

        async fn ensure_patient_processing_allows(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
            _blocked_message: &str,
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

        async fn ensure_assigned_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }
    }

    impl ServicePackagesDeps for StubDeps {
        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        fn order_closed_for_new_services(&self) -> Response {
            axum::response::IntoResponse::into_response(axum::http::StatusCode::CONFLICT)
        }

        fn require_full_order_read(&self, _auth: &AuthUser) -> Result<(), Response> {
            Ok(())
        }

        async fn ensure_billing_patient_access(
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

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn ensure_patient_processing_not_restricted(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }

        fn other_representative_payer_sql(&self, _invoice: &str, _viewer: &str) -> String {
            "FALSE".to_string()
        }

        fn invoice_recipient_value_sql(&self) -> &'static str {
            "NULL::jsonb"
        }

        fn third_party_payer_sql(&self) -> &'static str {
            "FALSE"
        }
    }

    impl ConciergeOperationalItemsDeps for StubDeps {
        type PatientViewRules = StubViewRules;

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::PatientViewRules, Response> {
            Ok(StubViewRules)
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn cancel_slot_of_cancelled_service_in_tx(
            &self,
            _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            _service_id: Uuid,
            _cancelled_by: Uuid,
        ) -> Result<Option<(Uuid, Option<Uuid>)>, Response> {
            Ok(None)
        }

        async fn publish_cancelled_service_slot(
            &self,
            _state: &AppState,
            _actor_user_id: Uuid,
            _slot: Option<(Uuid, Option<Uuid>)>,
        ) {
        }

        async fn read_document_storage_bytes(
            &self,
            _document_id: Uuid,
            _storage_key: &str,
            _mime_type: Option<&str>,
            _original_filename: Option<&str>,
            _auto_name: Option<&str>,
        ) -> Result<Vec<u8>, std::io::Error> {
            Ok(Vec::new())
        }

        async fn store_document_blob(
            &self,
            _data: &[u8],
            _original_filename: &str,
        ) -> Result<(i64, String, String), Response> {
            Ok((0, String::new(), String::new()))
        }

        async fn remove_document_blob(&self, _storage_key: &str) {}
    }

    impl ConciergeServicesDeps for StubDeps {
        type ServiceReversal = StubReversal;

        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }

        fn order_paused_for_new_work(&self) -> Response {
            axum::response::IntoResponse::into_response(axum::http::StatusCode::CONFLICT)
        }

        async fn cancel_slot_of_cancelled_service_in_tx(
            &self,
            _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            _service_id: Uuid,
            _cancelled_by: Uuid,
        ) -> Result<Option<(Uuid, Option<Uuid>)>, Response> {
            Ok(None)
        }

        async fn publish_cancelled_service_slot(
            &self,
            _state: &AppState,
            _actor_user_id: Uuid,
            _slot: Option<(Uuid, Option<Uuid>)>,
        ) {
        }

        fn is_valid_reversal_reason(&self, _reason: &str) -> bool {
            true
        }

        fn can_issue_credit_notes(&self, _auth: &AuthUser) -> bool {
            true
        }

        async fn preview_order_service_reversal(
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

        async fn discard_service_reversal_documents(&self, _reversal: &mut Self::ServiceReversal) {}

        async fn publish_service_reversal(
            &self,
            _state: &AppState,
            _user_id: Uuid,
            _reversal: &Self::ServiceReversal,
        ) {
        }

        fn service_reversal_credit_notes_json(
            &self,
            _reversal: &Self::ServiceReversal,
        ) -> Vec<Value> {
            Vec::new()
        }

        fn service_reversal_to_json(&self, _reversal: &Self::ServiceReversal) -> Value {
            Value::Null
        }
    }

    #[test]
    fn all_extracted_routers_construct_without_route_conflicts() {
        let _protected = axum::Router::<AppState>::new()
            .merge(crate::projects::router_with_deps(StubDeps))
            .merge(crate::tasks::router_with_deps(StubDeps))
            .merge(crate::workflow_checklists::router_with_deps(StubDeps))
            .merge(crate::patient_recommendations::router_with_deps(StubDeps))
            .merge(crate::service_packages::router_with_deps(StubDeps))
            .merge(crate::concierge_operational_items::router_with_deps(
                StubDeps,
            ))
            .merge(crate::concierge_services::router_with_deps(StubDeps));
    }
}
