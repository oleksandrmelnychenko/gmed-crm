use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::{
    CreateInvoiceLineSelection, InvoiceCreationSnapshot, InvoicesDeps, MoneyInput,
    build_invoice_snapshot_with_approved_package_overages_on, build_selected_invoice_snapshot_on,
    can_access_patient, can_create_invoices, can_manage_invoice_finance, can_read_invoices,
    compute_invoice_line_parts, decimal_to_string, ensure_patient_access, err,
    invoice_json_decimal, invoice_snapshot_has_package_overage, link_package_consumptions_tx,
    load_allocated_quote_quantities_on, load_invoice_detail, load_quote_invoice_context_on,
    package_overage_description, payer, write_invoice_audit_tx,
};
use gmed_domain::access::capabilities::Capability;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::CommercialRounding;

pub(crate) mod invoiced_lines;

use invoiced_lines::{InvoicedLine, ServiceKey, attribute_invoiced_lines, normalize_name};

mod calculation;
mod final_invoice;
mod lifecycle;
mod queries;
#[cfg(test)]
mod tests;

use final_invoice::*;
use queries::*;

#[allow(unused_imports)]
pub use calculation::{
    OrderSettlement, SettlementLine, compute_order_settlement, preview_open_orders_with_deps,
};
#[allow(unused_imports)]
pub use lifecycle::{
    DetachedDraftOrder, TerminatedOrder, audit_termination_tx, detach_draft_orders_tx,
    open_cancelled_order_settlement_tx, publish_detached_draft_orders,
    publish_terminated_orders_with_deps, terminate_open_orders_tx,
};

pub const CONTRACT_TERMINATED_REASON: &str = "contract_terminated";
const TERMINATION_ORDER_SERVICE_SOURCE: &str = "termination_order_service";
const FINAL_INVOICE_NOTE: &str = "Abrechnung der bis zur Kündigung des Rahmendienstleistungsvertrags angefallenen Leistungen und Aufwendungen (§ 6).";
const CANCELLED_ORDER_FINAL_INVOICE_NOTE: &str =
    "Abrechnung der bis zur Stornierung des Auftrags angefallenen Leistungen und Aufwendungen.";

pub(super) fn router_with_deps<D: InvoicesDeps>(deps: D) -> axum::Router<AppState> {
    let list_deps = deps.clone();
    let get_deps = deps.clone();
    let create_deps = deps.clone();
    let settle_deps = deps.clone();
    let patient_deps = deps;
    Router::new()
        .route(
            "/invoices/termination-settlements",
            get(move |state, auth, query| {
                list_termination_settlements(state, auth, query, list_deps.clone())
            }),
        )
        .route(
            "/orders/{order_id}/termination-settlement",
            get(move |state, auth, path| {
                get_order_termination_settlement(state, auth, path, get_deps.clone())
            }),
        )
        .route(
            "/orders/{order_id}/termination-settlement/final-invoice",
            post(move |state, auth, path| {
                create_termination_final_invoice(state, auth, path, create_deps.clone())
            }),
        )
        .route(
            "/orders/{order_id}/termination-settlement/settle",
            post(move |state, auth, path, body| {
                settle_termination_settlement(state, auth, path, body, settle_deps.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/termination-settlements",
            get(move |state, auth, path| {
                list_patient_termination_settlements(state, auth, path, patient_deps.clone())
            }),
        )
}
