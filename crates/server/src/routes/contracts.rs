use axum::{Router, response::Response};
use serde_json::Value;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::routes::invoices::termination_settlements;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_contracts::contracts::*;

#[derive(Clone, Copy)]
struct ServerContractsDeps;

impl ContractsDeps for ServerContractsDeps {
    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn ensure_patient_processing_not_restricted(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::patients::ensure_patient_processing_not_restricted(state, patient_id)
    }

    fn check_contract_agency_signature(
        &self,
        conn: &mut PgConnection,
        contract_id: Option<Uuid>,
        lead_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::lead_payer::check_contract_agency_signature(conn, contract_id, lead_id)
    }

    fn contract_subject_details_missing(
        &self,
        conn: &mut PgConnection,
        lead_id: Option<Uuid>,
        patient_id: Option<Uuid>,
        order_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<Vec<String>, sqlx::Error>> + Send {
        super::lead_representatives::contract_subject_details_missing(
            conn, lead_id, patient_id, order_id,
        )
    }

    fn contract_details_incomplete(&self, missing: &[String]) -> Response {
        super::lead_representatives::contract_details_incomplete(missing)
    }

    async fn cancel_open_order_appointments_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        order_id: Uuid,
        cancelled_by: Uuid,
    ) -> Result<Vec<Uuid>, Response> {
        super::appointments::cancel_open_order_appointments_in_tx(tx, order_id, cancelled_by)
            .await
            .map(|appointments| appointments.cancelled)
    }

    fn preview_open_orders(
        &self,
        state: &AppState,
        contract_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<Value>, sqlx::Error>> + Send {
        termination_settlements::preview_open_orders(state, contract_id)
    }

    fn publish_terminated_orders(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        contract_id: Uuid,
        orders: &[termination_settlements::TerminatedOrder],
    ) -> impl std::future::Future<Output = ()> + Send {
        termination_settlements::publish_terminated_orders(
            state,
            actor_user_id,
            contract_id,
            orders,
        )
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerContractsDeps)
}
