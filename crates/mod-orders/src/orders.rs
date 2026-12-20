use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use gmed_db::DbPool;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_mod_appointments::appointments::{OrderAppointmentCancellation, PatientViewRuleSummary};
use gmed_mod_invoices::invoices::service_reversal::{
    ReverseServiceRequest, ServiceReversalPreview,
};
use gmed_mod_invoices::invoices::{payer, service_reversal};
use gmed_ops_core::access;
use gmed_ops_core::contracting_party;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgConnection, Postgres, Row, Transaction};
use std::str::FromStr;
use uuid::Uuid;

use crate::PatientRecheckReadinessSummary;

mod access_helpers;
mod amendments_groups;
mod amendments_groups_parties;
pub mod basket;
mod basket_create;
pub mod basket_documents;
mod basket_mutations;
mod budget;
pub mod client_terms;
mod crud;
mod crud_detail;
mod economics;
mod economics_calc;
mod external_invoices;
mod external_invoices_ops;
mod incoming_invoices;
mod leistungen;
mod leistungen_lifecycle;
mod lifecycle_flows;
mod lifecycle_phase_updates;
pub mod line_tax;
mod line_terms;
mod listing;
mod models;
mod pipeline;
#[cfg(test)]
mod tests;
mod unassigned_invoices;
mod visit_drafts;
mod visit_invoices;
mod workflow_gates;
mod workflow_readiness;

use access_helpers::*;
use amendments_groups::*;
use amendments_groups_parties::*;
use crud::*;
use crud_detail::*;
use economics::*;
use economics_calc::*;
use external_invoices::*;
use external_invoices_ops::*;
use leistungen::*;
use leistungen_lifecycle::*;
use lifecycle_flows::*;
use lifecycle_phase_updates::*;
use listing::*;
use models::*;
use workflow_gates::*;
use workflow_readiness::*;

#[allow(unused_imports)]
pub use access_helpers::{
    CONCIERGE_SERVICE_LINE_SQL, OrderReadScope, can_access_order_preparation_with_deps,
    order_closed_for_new_services, order_paused_for_new_work, owns_lead_order, reads_full_orders,
    require_full_order_read,
};
#[allow(unused_imports)]
pub use amendments_groups::sync_order_total_estimated;
#[allow(unused_imports)]
pub use crud::{carry_lead_needs_into_order_planning, ensure_created_order_state};
#[allow(unused_imports)]
pub use crud_detail::order_line_notes_for_reader;
#[allow(unused_imports)]
pub use external_invoices::{
    EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION, EXTERNAL_INVOICE_SERVICE_REQUIRED,
    external_invoice_active_allocation_count, external_invoice_guard_response,
};
pub use external_invoices::{
    ExternalInvoiceDeadlineRunSummary, run_external_invoice_deadline_scheduler_once,
    spawn_external_invoice_deadline_scheduler,
};
#[allow(unused_imports)]
pub use leistungen::SIGNATURE_RESET_REASON;
#[allow(unused_imports)]
pub use lifecycle_flows::{
    LEAD_ARCHIVED_CANCELLATION_REASON, LEAD_DELETED_CANCELLATION_REASON, WithdrawnLeadOrder,
    publish_withdrawn_lead_orders_with_deps, reopen_withdrawn_lead_orders_in_tx,
    withdraw_lead_orders_in_tx_with_deps,
};
#[allow(unused_imports)]
pub use models::ensure_due_not_before_invoice_date;
#[allow(unused_imports)]
pub use models::gen_order_number;
#[allow(unused_imports)]
pub use workflow_gates::{ESTIMATE_OUTDATED_REASON, ensure_order_steps_open};

pub trait OrdersDeps: Clone + Send + Sync + 'static {
    type ServiceReversal: Send + Sync;

    fn ensure_assigned_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn ensure_patient_processing_allows(
        &self,
        state: &AppState,
        patient_id: Uuid,
        blocked: &str,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn current_user_can_view_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn visible_patient_document_ids(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<Uuid>, axum::response::Response>> + Send;

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<PatientViewRuleSummary, axum::response::Response>> + Send;

    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, axum::response::Response>> + Send;

    fn load_patient_recheck_readiness(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<
        Output = Result<Option<PatientRecheckReadinessSummary>, axum::response::Response>,
    > + Send;

    fn cancel_open_appointments_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        appointment_ids: &[Uuid],
        cancelled_by: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<Uuid>, axum::response::Response>> + Send;

    fn cancel_open_order_appointments_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        order_id: Uuid,
        cancelled_by: Uuid,
    ) -> impl std::future::Future<
        Output = Result<OrderAppointmentCancellation, axum::response::Response>,
    > + Send;

    fn publish_cancelled_order_appointments(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        order_id: Uuid,
        appointment_ids: &[Uuid],
        reason: &'static str,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn preview_order_service_reversal(
        &self,
        conn: &mut PgConnection,
        leistung_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Option<ServiceReversalPreview>, sqlx::Error>> + Send;

    fn reverse_order_service_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        request: &ReverseServiceRequest<'_>,
    ) -> impl std::future::Future<Output = Result<Self::ServiceReversal, axum::response::Response>> + Send;

    fn reversal_to_json(&self, reversal: &Self::ServiceReversal) -> Value;

    fn discard_reversal_documents(
        &self,
        reversal: &mut Self::ServiceReversal,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn publish_reversal(
        &self,
        state: &AppState,
        user_id: Uuid,
        reversal: &Self::ServiceReversal,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn contact_organisation_shown(
        &self,
        contact_name: Option<String>,
        answer: Option<bool>,
    ) -> Option<bool>;

    fn sync_lead_order_payers(
        &self,
        db: &DbPool,
        lead_id: Uuid,
        actor: Uuid,
    ) -> impl std::future::Future<Output = Result<(), sqlx::Error>> + Send;

    fn preset_patient_order_payer(
        &self,
        db: &DbPool,
        order_id: Uuid,
        patient_id: Uuid,
        actor: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, sqlx::Error>> + Send;

    fn check_order_agency_signature(
        &self,
        db: &DbPool,
        order_id: Uuid,
        signed_patient: Option<bool>,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn contract_subject_details_missing(
        &self,
        conn: &mut PgConnection,
        lead_id: Option<Uuid>,
        patient_id: Option<Uuid>,
        order_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<Vec<String>, sqlx::Error>> + Send;

    fn contract_details_incomplete(&self, missing: &[String]) -> axum::response::Response;

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;

    fn can_discard_draft(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn order_sanctions_hold(
        &self,
        state: &AppState,
        patient_id: Option<Uuid>,
        lead_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Option<&'static str>> + Send;

    fn order_cost_coverage_pending_sql(&self) -> &'static str;
}

pub fn router_with_deps<D: OrdersDeps>(deps: D) -> Router<AppState> {
    let d = deps;
    let d1 = d.clone();
    let d2 = d.clone();
    let d3 = d.clone();
    let d4 = d.clone();
    let d5 = d.clone();
    let d6 = d.clone();
    let d7 = d.clone();
    let d8 = d.clone();
    let d9 = d.clone();
    let d10 = d.clone();
    let d11 = d.clone();
    let d12 = d.clone();
    let d13 = d.clone();
    let d14 = d.clone();
    let d15 = d.clone();
    let d16 = d.clone();
    let d17 = d.clone();
    let d18 = d.clone();
    let d19 = d.clone();
    let d20 = d.clone();
    let d21 = d.clone();
    let d22 = d.clone();
    let d23 = d.clone();
    let d24 = d.clone();
    let d25 = d.clone();
    let basket_documents_deps = d.clone();
    let d26 = d.clone();
    let d27 = d.clone();
    let d28 = d.clone();
    let d29 = d.clone();
    let d30 = d.clone();
    let d31 = d.clone();
    let d32 = d.clone();
    let d33 = d.clone();
    let d34 = d.clone();
    let d35 = d.clone();
    let d36 = d.clone();
    let d37 = d.clone();
    let d38 = d.clone();
    let d39 = d.clone();
    let d40 = d.clone();
    let d41 = d.clone();
    let d42 = d.clone();
    let d43 = d.clone();
    let d44 = d.clone();
    let d45 = d.clone();
    let d46 = d.clone();
    let d47 = d.clone();
    let d48 = d.clone();
    let d49 = d.clone();
    let d50 = d.clone();
    let d51 = d.clone();
    let d52 = d.clone();
    let d53 = d.clone();
    let d54 = d;

    Router::new()
        .merge(incoming_invoices::router_with_deps(d1))
        .merge(unassigned_invoices::router())
        .merge(budget::router_with_deps(d2))
        .merge(pipeline::router_with_deps(d3))
        .merge(visit_invoices::router_with_deps(d4))
        .merge(visit_drafts::router_with_deps(d5))
        .route(
            "/me/followup-milestones",
            get(move |state, auth| list_my_followup_milestones(state, auth, d6.clone())),
        )
        .route(
            "/orders",
            get(move |state, auth, query| list_orders(state, auth, query, d7.clone())).post(
                move |state, auth, body| create_order(state, auth, body, d8.clone()),
            ),
        )
        .route(
            "/orders/debt-management",
            get(move |state, auth, query| {
                list_debt_management_queue(state, auth, query, d9.clone())
            }),
        )
        .route(
            "/orders/{order_id}",
            get(move |state, auth, path| get_order(state, auth, path, d10.clone())),
        )
        .route(
            "/orders/{order_id}/economics",
            get(move |state, auth, path| get_order_economics(state, auth, path, d11.clone())),
        )
        .route(
            "/orders/{order_id}/status",
            post(move |state, auth, path, body| {
                update_status(state, auth, path, body, d12.clone())
            }),
        )
        .route(
            "/orders/{order_id}/cancellation-preview",
            get(move |state, auth, path| {
                preview_order_cancellation(state, auth, path, d13.clone())
            }),
        )
        .route(
            "/orders/{order_id}/debt-management",
            post(move |state, auth, path, body| {
                update_debt_management(state, auth, path, body, d14.clone())
            }),
        )
        .route(
            "/orders/{order_id}/phase",
            post(move |state, auth, path, body| update_phase(state, auth, path, body, d15.clone())),
        )
        .route(
            "/orders/{order_id}/execution-flow",
            post(move |state, auth, path, body| {
                update_execution_flow(state, auth, path, body, d16.clone())
            }),
        )
        .route(
            "/orders/{order_id}/followup-flow",
            post(move |state, auth, path, body| {
                update_followup_flow(state, auth, path, body, d17.clone())
            }),
        )
        .route(
            "/orders/{order_id}/planning-preparation",
            post(move |state, auth, path, body| {
                update_planning_preparation(state, auth, path, body, d18.clone())
            }),
        )
        .route(
            "/orders/{order_id}/process-gates",
            post(move |state, auth, path, body| {
                update_process_gates(state, auth, path, body, d19.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen",
            get(move |state, auth, path| list_leistungen(state, auth, path, d20.clone())).post(
                move |state, auth, path, body| add_leistung(state, auth, path, body, d21.clone()),
            ),
        )
        .route(
            "/orders/{order_id}/basket",
            get(move |state, auth, path| basket::list_basket(state, auth, path, d22.clone())).post(
                move |state, auth, path, body| {
                    basket::create_basket_item(state, auth, path, body, d23.clone())
                },
            ),
        )
        .route(
            "/orders/{order_id}/basket/documents",
            get(move |state, auth, path| {
                basket_documents::list_basket_documents(state, auth, path, basket_documents_deps.clone())
            }),
        )
        .route(
            "/orders/{order_id}/basket/{leistung_id}",
            axum::routing::patch(move |state, auth, path, body| {
                basket::update_basket_item(state, auth, path, body, d24.clone())
            })
            .delete(move |state, auth, path, body| {
                basket::delete_basket_item(state, auth, path, body, d25.clone())
            }),
        )
        .route(
            "/orders/{order_id}/basket/{leistung_id}/split",
            post(move |state, auth, path, body| {
                basket::split_basket_item(state, auth, path, body, d26.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen/sync-lead-wizard",
            post(move |state, auth, path, body| {
                sync_lead_wizard_leistungen(state, auth, path, body, d27.clone())
            }),
        )
        .route(
            "/orders/{order_id}/external-invoices",
            get(move |state, auth, path| list_external_invoices(state, auth, path, d28.clone()))
                .post(move |state, auth, path, body| {
                    create_external_invoice(state, auth, path, body, d29.clone())
                }),
        )
        .route(
            "/external-invoices/company",
            post(move |state, auth, body| {
                create_company_external_invoice(state, auth, body, d30.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/external-invoices",
            post(move |state, auth, path, body| {
                create_patient_external_invoice(state, auth, path, body, d31.clone())
            }),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/update",
            post(move |state, auth, path, body| {
                update_external_invoice(state, auth, path, body, d32.clone())
            }),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/allocations",
            get(move |state, auth, path| {
                get_external_invoice_allocations(state, auth, path, d33.clone())
            })
            .post(move |state, auth, path, body| {
                create_external_invoice_allocation(state, auth, path, body, d34.clone())
            }),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/allocations/{allocation_id}/reverse",
            post(move |state, auth, path, body| {
                reverse_external_invoice_allocation(state, auth, path, body, d35.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/approve",
            post(move |state, auth, path| approve_leistung(state, auth, path, d36.clone())),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/deliver",
            post(move |state, auth, path, body| {
                deliver_leistung(state, auth, path, body, d37.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/service-date",
            post(move |state, auth, path, body| {
                set_leistung_service_date(state, auth, path, body, d38.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/planned-cost",
            post(move |state, auth, path, body| {
                update_leistung_planned_cost(state, auth, path, body, d39.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/cancel",
            post(move |state, auth, path, body| {
                cancel_leistung(state, auth, path, body, d40.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/terms",
            post(move |state, auth, path, body| {
                line_terms::update_leistung_terms(state, auth, path, body, d41.clone())
            }),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/cancellation-preview",
            get(move |state, auth, path| {
                leistung_cancellation_preview(state, auth, path, d42.clone())
            }),
        )
        .route(
            "/orders/{order_id}/amendments",
            get(move |state, auth, path| list_order_amendments(state, auth, path, d43.clone()))
                .post(move |state, auth, path, body| {
                    create_order_amendment(state, auth, path, body, d44.clone())
                }),
        )
        .route(
            "/orders/{order_id}/amendments/{amendment_id}/decision",
            post(move |state, auth, path, body| {
                decide_order_amendment(state, auth, path, body, d45.clone())
            }),
        )
        .route(
            "/orders/{order_id}/amendments/{amendment_id}/billing-line",
            post(move |state, auth, path, body| {
                bill_order_amendment(state, auth, path, body, d46.clone())
            }),
        )
        .route(
            "/orders/{order_id}/group",
            get(move |state, auth, path| get_order_group(state, auth, path, d47.clone())).post(
                move |state, auth, path, body| group_order(state, auth, path, body, d48.clone()),
            ),
        )
        .route(
            "/orders/{order_id}/ungroup",
            post(move |state, auth, path| ungroup_order(state, auth, path, d49.clone())),
        )
        .route(
            "/orders/{order_id}/merge",
            post(move |state, auth, path, body| merge_orders(state, auth, path, body, d50.clone())),
        )
        .route(
            "/orders/{order_id}/payer",
            post(move |state, auth, path, body| {
                set_order_payer(state, auth, path, body, d51.clone())
            }),
        )
        .route(
            "/orders/{order_id}/contracting-party",
            get(move |state, auth, path| {
                get_order_contracting_party(state, auth, path, d52.clone())
            })
            .post(move |state, auth, path, body| {
                set_order_contracting_party(state, auth, path, body, d53.clone())
            }),
        )
        .route(
            "/orders/{order_id}/commercial-basis",
            post(move |state, auth, path, body| {
                update_order_commercial_basis(state, auth, path, body, d54.clone())
            }),
        )
}
