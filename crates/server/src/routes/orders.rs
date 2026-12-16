use axum::{Router, response::Response};
use gmed_db::DbPool;
use gmed_mod_appointments::appointments::{OrderAppointmentCancellation, PatientViewRuleSummary};
use gmed_mod_invoices::invoices::service_reversal::{
    ReverseServiceRequest, ServiceReversalPreview,
};
use gmed_mod_orders::PatientRecheckReadinessSummary;
use serde_json::Value;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::routes::invoices::service_reversal;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_orders::orders::*;

#[derive(Clone, Copy)]
struct ServerOrdersDeps;

impl OrdersDeps for ServerOrdersDeps {
    type ServiceReversal = service_reversal::ServiceReversal;

    fn ensure_assigned_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::patients::ensure_assigned_patient_access(state, auth, patient_id)
    }

    fn ensure_patient_processing_allows(
        &self,
        state: &AppState,
        patient_id: Uuid,
        blocked: &str,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::patients::ensure_patient_processing_allows(state, patient_id, blocked)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_edit_access(state, auth, patient_id)
    }

    fn current_user_can_view_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::documents::current_user_can_view_document(state, auth, document_id)
    }

    fn visible_patient_document_ids(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<Uuid>, Response>> + Send {
        super::documents::visible_patient_document_ids(state, auth, patient_id)
    }

    async fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<PatientViewRuleSummary, Response> {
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

    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, Response>> + Send {
        super::patients::patient_not_denied_sql(state, auth, patient_col)
    }

    async fn load_patient_recheck_readiness(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> Result<Option<PatientRecheckReadinessSummary>, Response> {
        let Some(readiness) =
            super::patients::load_patient_recheck_readiness(state, patient_id).await?
        else {
            return Ok(None);
        };
        Ok(Some(PatientRecheckReadinessSummary {
            can_create_order: readiness.can_create_order,
            blocking_reasons: readiness.blocking_reasons,
            payload: readiness.payload,
        }))
    }

    fn cancel_open_appointments_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        appointment_ids: &[Uuid],
        cancelled_by: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<Uuid>, Response>> + Send {
        super::appointments::cancel_open_appointments_in_tx(tx, appointment_ids, cancelled_by)
    }

    fn cancel_open_order_appointments_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        order_id: Uuid,
        cancelled_by: Uuid,
    ) -> impl std::future::Future<Output = Result<OrderAppointmentCancellation, Response>> + Send
    {
        super::appointments::cancel_open_order_appointments_in_tx(tx, order_id, cancelled_by)
    }

    fn publish_cancelled_order_appointments(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        order_id: Uuid,
        appointment_ids: &[Uuid],
        reason: &'static str,
    ) -> impl std::future::Future<Output = ()> + Send {
        super::appointments::publish_cancelled_order_appointments(
            state,
            actor_user_id,
            order_id,
            appointment_ids,
            reason,
        )
    }

    fn preview_order_service_reversal(
        &self,
        conn: &mut PgConnection,
        leistung_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Option<ServiceReversalPreview>, sqlx::Error>> + Send
    {
        service_reversal::preview_order_service_reversal(conn, leistung_id)
    }

    fn reverse_order_service_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        request: &ReverseServiceRequest<'_>,
    ) -> impl std::future::Future<Output = Result<Self::ServiceReversal, Response>> + Send {
        service_reversal::reverse_order_service_in_tx(tx, request)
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

    fn contact_organisation_shown(
        &self,
        contact_name: Option<String>,
        answer: Option<bool>,
    ) -> Option<bool> {
        super::invoices::payer::contact_organisation_shown(contact_name, answer)
    }

    fn sync_lead_order_payers(
        &self,
        db: &DbPool,
        lead_id: Uuid,
        actor: Uuid,
    ) -> impl std::future::Future<Output = Result<(), sqlx::Error>> + Send {
        super::lead_payer::sync_lead_order_payers(db, lead_id, actor)
    }

    fn preset_patient_order_payer(
        &self,
        db: &DbPool,
        order_id: Uuid,
        patient_id: Uuid,
        actor: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, sqlx::Error>> + Send {
        super::lead_payer::preset_patient_order_payer(db, order_id, patient_id, actor)
    }

    fn check_order_agency_signature(
        &self,
        db: &DbPool,
        order_id: Uuid,
        signed_patient: Option<bool>,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::lead_payer::check_order_agency_signature(db, order_id, signed_patient)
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

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn can_discard_draft(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::order_intakes::can_discard_draft(state, auth, order_id)
    }

    async fn order_sanctions_hold(
        &self,
        state: &AppState,
        patient_id: Option<Uuid>,
        lead_id: Option<Uuid>,
    ) -> Option<&'static str> {
        let scope = crate::sanctions::gate::Scope {
            patient_ids: patient_id.into_iter().collect(),
            lead_ids: lead_id.into_iter().collect(),
            ..Default::default()
        };
        if scope.is_empty() {
            return None;
        }
        match crate::sanctions::gate::evaluate(
            state,
            scope,
            crate::sanctions::gate::GateAction::OrderContractWork,
        )
        .await
        {
            Ok(block) => block.map(|block| block.code),
            Err(error) => {
                tracing::error!(%error, "order sanctions hold");
                None
            }
        }
    }

    fn order_cost_coverage_pending_sql(&self) -> &'static str {
        crate::document_signatures::ORDER_COST_COVERAGE_PENDING_SQL
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerOrdersDeps)
}

pub(crate) async fn can_access_order_preparation(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Option<Uuid>,
) -> Result<bool, Response> {
    can_access_order_preparation_with_deps(state, auth, order_id, patient_id, &ServerOrdersDeps)
        .await
}

pub(crate) async fn withdraw_lead_orders_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    lead_id: Uuid,
    actor_id: Uuid,
    reason: &'static str,
    lead_reason: &str,
) -> Result<Vec<WithdrawnLeadOrder>, Response> {
    withdraw_lead_orders_in_tx_with_deps(
        tx,
        lead_id,
        actor_id,
        reason,
        lead_reason,
        &ServerOrdersDeps,
    )
    .await
}

pub(crate) async fn publish_withdrawn_lead_orders(
    state: &AppState,
    actor_id: Uuid,
    withdrawn: &[WithdrawnLeadOrder],
) {
    publish_withdrawn_lead_orders_with_deps(state, actor_id, withdrawn, &ServerOrdersDeps).await;
}
