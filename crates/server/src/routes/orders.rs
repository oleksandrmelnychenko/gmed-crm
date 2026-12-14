use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::routes::invoices::{payer, service_reversal};
use crate::services::contracting_party;
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::Deserialize;
use sqlx::Row;
use std::str::FromStr;
use uuid::Uuid;

mod access_helpers;
mod amendments_groups;
mod amendments_groups_parties;
pub(crate) mod basket;
mod basket_create;
mod basket_mutations;
mod budget;
pub(crate) mod client_terms;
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
pub(crate) mod line_tax;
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
pub(crate) use access_helpers::{
    OrderReadScope, can_access_order_preparation, order_closed_for_new_services,
    order_paused_for_new_work, owns_lead_order, reads_full_orders, require_full_order_read,
};
#[allow(unused_imports)]
pub(crate) use amendments_groups::sync_order_total_estimated;
#[allow(unused_imports)]
pub(crate) use crud::{carry_lead_needs_into_order_planning, ensure_created_order_state};
#[allow(unused_imports)]
pub(crate) use crud_detail::order_line_notes_for_reader;
#[allow(unused_imports)]
pub(crate) use external_invoices::{
    EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION, EXTERNAL_INVOICE_SERVICE_REQUIRED,
    external_invoice_active_allocation_count, external_invoice_guard_response,
};
pub use external_invoices::{
    ExternalInvoiceDeadlineRunSummary, run_external_invoice_deadline_scheduler_once,
    spawn_external_invoice_deadline_scheduler,
};
#[allow(unused_imports)]
pub(crate) use leistungen::SIGNATURE_RESET_REASON;
#[allow(unused_imports)]
pub(crate) use lifecycle_flows::{
    LEAD_ARCHIVED_CANCELLATION_REASON, LEAD_DELETED_CANCELLATION_REASON, WithdrawnLeadOrder,
    publish_withdrawn_lead_orders, reopen_withdrawn_lead_orders_in_tx, withdraw_lead_orders_in_tx,
};
#[allow(unused_imports)]
pub(super) use models::ensure_due_not_before_invoice_date;
#[allow(unused_imports)]
pub(crate) use models::gen_order_number;
#[allow(unused_imports)]
pub(crate) use workflow_gates::{ESTIMATE_OUTDATED_REASON, ensure_order_steps_open};

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(incoming_invoices::router())
        .merge(unassigned_invoices::router())
        .merge(budget::router())
        .merge(pipeline::router())
        .merge(visit_invoices::router())
        .merge(visit_drafts::router())
        .route("/me/followup-milestones", get(list_my_followup_milestones))
        .route("/orders", get(list_orders).post(create_order))
        .route("/orders/debt-management", get(list_debt_management_queue))
        .route("/orders/{order_id}", get(get_order))
        .route("/orders/{order_id}/economics", get(get_order_economics))
        .route("/orders/{order_id}/status", post(update_status))
        .route(
            "/orders/{order_id}/cancellation-preview",
            get(preview_order_cancellation),
        )
        .route(
            "/orders/{order_id}/debt-management",
            post(update_debt_management),
        )
        .route("/orders/{order_id}/phase", post(update_phase))
        .route(
            "/orders/{order_id}/execution-flow",
            post(update_execution_flow),
        )
        .route(
            "/orders/{order_id}/followup-flow",
            post(update_followup_flow),
        )
        .route(
            "/orders/{order_id}/planning-preparation",
            post(update_planning_preparation),
        )
        .route(
            "/orders/{order_id}/process-gates",
            post(update_process_gates),
        )
        .route(
            "/orders/{order_id}/leistungen",
            get(list_leistungen).post(add_leistung),
        )
        .route(
            "/orders/{order_id}/basket",
            get(basket::list_basket).post(basket::create_basket_item),
        )
        .route(
            "/orders/{order_id}/basket/{leistung_id}",
            axum::routing::patch(basket::update_basket_item).delete(basket::delete_basket_item),
        )
        .route(
            "/orders/{order_id}/basket/{leistung_id}/split",
            post(basket::split_basket_item),
        )
        .route(
            "/orders/{order_id}/leistungen/sync-lead-wizard",
            post(sync_lead_wizard_leistungen),
        )
        .route(
            "/orders/{order_id}/external-invoices",
            get(list_external_invoices).post(create_external_invoice),
        )
        .route(
            "/external-invoices/company",
            post(create_company_external_invoice),
        )
        .route(
            "/patients/{patient_id}/external-invoices",
            post(create_patient_external_invoice),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/update",
            post(update_external_invoice),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/allocations",
            get(get_external_invoice_allocations).post(create_external_invoice_allocation),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/allocations/{allocation_id}/reverse",
            post(reverse_external_invoice_allocation),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/approve",
            post(approve_leistung),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/deliver",
            post(deliver_leistung),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/service-date",
            post(set_leistung_service_date),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/planned-cost",
            post(update_leistung_planned_cost),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/cancel",
            post(cancel_leistung),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/terms",
            post(line_terms::update_leistung_terms),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/cancellation-preview",
            get(leistung_cancellation_preview),
        )
        .route(
            "/orders/{order_id}/amendments",
            get(list_order_amendments).post(create_order_amendment),
        )
        .route(
            "/orders/{order_id}/amendments/{amendment_id}/decision",
            post(decide_order_amendment),
        )
        .route(
            "/orders/{order_id}/amendments/{amendment_id}/billing-line",
            post(bill_order_amendment),
        )
        .route(
            "/orders/{order_id}/group",
            get(get_order_group).post(group_order),
        )
        .route("/orders/{order_id}/ungroup", post(ungroup_order))
        .route("/orders/{order_id}/merge", post(merge_orders))
        .route("/orders/{order_id}/payer", post(set_order_payer))
        .route(
            "/orders/{order_id}/contracting-party",
            get(get_order_contracting_party).post(set_order_contracting_party),
        )
        .route(
            "/orders/{order_id}/commercial-basis",
            post(update_order_commercial_basis),
        )
}
