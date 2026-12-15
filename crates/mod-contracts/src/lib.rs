#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

pub mod contracts;

#[cfg(test)]
mod router_wiring_tests {
    use axum::response::Response;
    use gmed_mod_invoices::invoices::termination_settlements::TerminatedOrder;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use serde_json::Value;
    use sqlx::{PgConnection, Postgres, Transaction};
    use uuid::Uuid;

    use crate::contracts::ContractsDeps;

    #[derive(Clone, Copy)]
    struct StubDeps;

    impl ContractsDeps for StubDeps {
        async fn has_patient_access(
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

        async fn check_contract_agency_signature(
            &self,
            _conn: &mut PgConnection,
            _contract_id: Option<Uuid>,
            _lead_id: Option<Uuid>,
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

        async fn cancel_open_order_appointments_in_tx(
            &self,
            _tx: &mut Transaction<'_, Postgres>,
            _order_id: Uuid,
            _cancelled_by: Uuid,
        ) -> Result<Vec<Uuid>, Response> {
            Ok(Vec::new())
        }

        async fn preview_open_orders(
            &self,
            _state: &AppState,
            _contract_id: Uuid,
        ) -> Result<Vec<Value>, sqlx::Error> {
            Ok(Vec::new())
        }

        async fn publish_terminated_orders(
            &self,
            _state: &AppState,
            _actor_user_id: Uuid,
            _contract_id: Uuid,
            _orders: &[TerminatedOrder],
        ) {
        }
    }

    #[test]
    fn contracts_router_constructs_without_route_conflicts() {
        let _protected =
            axum::Router::<AppState>::new().merge(crate::contracts::router_with_deps(StubDeps));
    }
}
