//! Final settlement of orders stopped by framework contract termination.
//!
//! The patient may terminate the framework contract at any time (§ 6 of the
//! client template). Every order still open under the contract then stops:
//! planned services are cancelled and the order is billed for what actually
//! accrued up to the termination:
//!
//! * order services that were delivered or approved, at their own line prices;
//!   a service invoiced in advance counts only once it was actually delivered
//!   (`delivered_at`, or approved);
//! * flat fees marked `due_in_full_on_termination` in the catalog (the
//!   treatment-organisation Pauschale), even if they were still planned;
//! * third-party costs (external/provider invoices of the order that are a
//!   patient receivable) unless they are attributed to an order service this
//!   settlement bills, regular or pass-through: then they are GMED's cost of
//!   that service and the service line is the patient's claim;
//! * approved package overages of the order, at their consumption snapshot
//!   (QA 2026-11-01, T3-1): the regular final invoice bills them, and a stopped
//!   order has no other way onto an invoice.
//!
//! One basis, the same as the patient's account statement:
//!
//! * `invoiced` — released non-advance invoices minus credit notes;
//! * `uninvoiced` — what accrued but is not on a released invoice yet: the
//!   service quantities no invoice line bills yet (`billable`), third-party
//!   costs still to re-invoice and amounts on draft invoices;
//! * `paid` — patient cash on the order's invoices, advances included, minus
//!   refunds (applied advances are part of that cash, not counted twice);
//! * `to_credit` — services invoiced in advance but never delivered: what
//!   released invoices bill for them and credit notes have not credited yet.
//!   They did not accrue, so the patient gets them credited (and refunded);
//! * `balance = invoiced - to_credit + uninvoiced - paid`.
//!
//! Credit notes lower `invoiced`; only a line credited in full gives its
//! quantity back (`invoice_quote_line_credited`).
//! Which service an invoice line bills is decided line by line, legacy quote
//! lines without a service link included (see [`invoiced_lines`]), so "create
//! final invoice" bills exactly the uninvoiced service amount.
//!
//! The settlement row keeps the snapshot taken at termination; every read also
//! returns the live values billing works against.
//!
//! Completed orders are left alone: an order with a terminal status
//! (`completed`/`cancelled`) or in the final `followup` phase (stage 5/5, its
//! services delivered) keeps its status and phase and gets no settlement;
//! cancelling it would misreport a finished order.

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
    CreateInvoiceLineSelection, InvoiceCreationSnapshot, MoneyInput,
    build_invoice_snapshot_with_approved_package_overages_on, build_selected_invoice_snapshot_on,
    can_access_patient, can_create_invoices, can_manage_invoice_finance, can_read_invoices,
    compute_invoice_line_parts, decimal_to_string, ensure_patient_access, err,
    invoice_json_decimal, invoice_snapshot_has_package_overage, link_package_consumptions_tx,
    load_allocated_quote_quantities_on, load_invoice_detail, load_quote_invoice_context_on,
    package_overage_description, payer, write_invoice_audit_tx,
};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;

pub(crate) mod invoiced_lines;

use invoiced_lines::{InvoicedLine, ServiceKey, attribute_invoiced_lines, normalize_name};

/// `orders.cancellation_reason` of an order stopped by contract termination.
pub(crate) const CONTRACT_TERMINATED_REASON: &str = "contract_terminated";
/// Invoice line source for services billed directly from the order line
/// because no open quote line covers them.
const TERMINATION_ORDER_SERVICE_SOURCE: &str = "termination_order_service";
const FINAL_INVOICE_NOTE: &str = "Abrechnung der bis zur Kündigung des Rahmendienstleistungsvertrags angefallenen Leistungen und Aufwendungen (§ 6).";
const CANCELLED_ORDER_FINAL_INVOICE_NOTE: &str =
    "Abrechnung der bis zur Stornierung des Auftrags angefallenen Leistungen und Aufwendungen.";

pub fn router() -> axum::Router<AppState> {
    Router::new()
        .route(
            "/invoices/termination-settlements",
            get(list_termination_settlements),
        )
        .route(
            "/orders/{order_id}/termination-settlement",
            get(get_order_termination_settlement),
        )
        .route(
            "/orders/{order_id}/termination-settlement/final-invoice",
            post(create_termination_final_invoice),
        )
        .route(
            "/orders/{order_id}/termination-settlement/settle",
            post(settle_termination_settlement),
        )
        .route(
            "/patients/{patient_id}/termination-settlements",
            get(list_patient_termination_settlements),
        )
}

fn money_tolerance() -> Decimal {
    Decimal::new(1, 2)
}

fn is_zero_money(value: Decimal) -> bool {
    value.abs() < money_tolerance()
}

/// One accrued (or cancelled) position of the settlement breakdown.
#[derive(Clone)]
pub(crate) struct SettlementLine {
    source: &'static str,
    order_leistung_id: Option<Uuid>,
    external_invoice_id: Option<Uuid>,
    description: String,
    unit_label: Option<String>,
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
    /// The order line's discount in percent (owner 2026-11-18); 0 elsewhere.
    discount_percent: Decimal,
    net: Decimal,
    vat: Decimal,
    gross: Decimal,
    status: String,
    due_in_full: bool,
    is_cost_passthrough: bool,
    /// Service or overage quantity not yet covered by an active invoice.
    uninvoiced_quantity: Decimal,
    /// Third-party cost still to be re-invoiced to the patient.
    remaining_receivable_gross: Decimal,
    /// Third-party cost can be put on a patient invoice now (agency paid it).
    billable_now: bool,
    source_document_id: Option<Uuid>,
    source_invoice_date: Option<NaiveDate>,
}

impl SettlementLine {
    fn to_json(&self) -> Value {
        json!({
            "source": self.source,
            "order_leistung_id": self.order_leistung_id,
            "external_invoice_id": self.external_invoice_id,
            "description": self.description,
            "quantity": decimal_to_string(self.quantity),
            "unit_price": decimal_to_string(self.unit_price),
            "vat_rate": decimal_to_string(self.vat_rate),
            "discount_percent": decimal_to_string(self.discount_percent),
            "net": decimal_to_string(self.net),
            "vat": decimal_to_string(self.vat),
            "gross": decimal_to_string(self.gross),
            "status": self.status,
            "due_in_full": self.due_in_full,
            "is_cost_passthrough": self.is_cost_passthrough,
        })
    }
}

/// Settlement figures of one order, computed from the current database state.
pub(crate) struct OrderSettlement {
    pub order_id: Uuid,
    pub order_number: String,
    pub order_status: String,
    pub patient_id: Option<Uuid>,
    pub currency: String,
    pub accrued_net: Decimal,
    pub accrued_gross: Decimal,
    pub invoiced_gross: Decimal,
    /// Issued advance invoices minus credit notes: outside `invoiced_gross`
    /// (they pay for the invoices, they bill nothing of their own), shown
    /// beside it so an issued advance does not read as "nothing invoiced"
    /// (QA 2026-11-01, T3-9).
    pub advance_invoiced_gross: Decimal,
    pub paid_gross: Decimal,
    /// Non-advance draft invoices of the order: billed, not released yet.
    pub draft_gross: Decimal,
    /// Part of `draft_gross` that re-bills third-party costs the account
    /// statement still shows as external receivables.
    pub draft_external_gross: Decimal,
    /// Invoice lines that bill no accrued service or third-party cost.
    pub unmatched_invoiced_gross: Decimal,
    lines: Vec<SettlementLine>,
    cancelled_lines: Vec<SettlementLine>,
    /// Services invoiced in advance but never delivered; `gross` is what
    /// released invoices still bill for them (after credit notes).
    undelivered_lines: Vec<SettlementLine>,
    /// Package overage nobody decided yet: outside the figures, it joins them
    /// when approved (QA 2026-11-01, X3 NEW-7).
    pending_overage_gross: Decimal,
    warnings: Vec<&'static str>,
}

impl OrderSettlement {
    pub fn balance_gross(&self) -> Decimal {
        (self.invoiced_gross - self.to_credit_gross() + self.uninvoiced_gross() - self.paid_gross)
            .round_cents()
    }

    /// Billed in advance, never delivered, not credited yet: the patient is
    /// owed a credit note (and a refund of what was paid for it).
    pub fn to_credit_gross(&self) -> Decimal {
        self.undelivered_lines
            .iter()
            .map(|line| line.gross)
            .sum::<Decimal>()
            .round_cents()
    }

    /// Service and package overage amounts no invoice line bills yet: what
    /// "create final invoice" puts on the invoice.
    pub fn service_uninvoiced_gross(&self) -> Decimal {
        self.lines
            .iter()
            .filter(|line| {
                matches!(line.source, "order_service" | "package_overage")
                    && line.uninvoiced_quantity > Decimal::ZERO
            })
            .map(|line| {
                compute_invoice_line_parts(
                    line.uninvoiced_quantity,
                    line.unit_price,
                    line.vat_rate,
                    line.discount_percent,
                )
                .2
            })
            .sum::<Decimal>()
            .round_cents()
    }

    /// Third-party costs still to re-invoice to the patient.
    pub fn third_party_uninvoiced_gross(&self) -> Decimal {
        self.lines
            .iter()
            .filter(|line| line.source == "third_party_cost")
            .map(|line| line.remaining_receivable_gross)
            .sum::<Decimal>()
            .round_cents()
    }

    /// What the next final invoice bills now: uninvoiced services and the
    /// third-party costs the agency already paid.
    pub fn billable_gross(&self) -> Decimal {
        (self.service_uninvoiced_gross()
            + self
                .lines
                .iter()
                .filter(|line| line.source == "third_party_cost" && line.billable_now)
                .map(|line| line.remaining_receivable_gross)
                .sum::<Decimal>())
        .round_cents()
    }

    /// Accrued but not on a released invoice: uninvoiced services, third-party
    /// costs still to re-invoice and draft invoices.
    pub fn uninvoiced_gross(&self) -> Decimal {
        (self.service_uninvoiced_gross() + self.third_party_uninvoiced_gross() + self.draft_gross)
            .round_cents()
    }

    /// Part of `uninvoiced` the patient's account statement does not already
    /// carry: its external receivables are the third-party costs, also those
    /// on a draft until it is released (QA 2026-11-01, R4-2: 138 against 19).
    pub fn statement_uninvoiced_gross(&self) -> Decimal {
        (self.service_uninvoiced_gross() + self.draft_gross - self.draft_external_gross)
            .round_cents()
    }

    fn is_balanced(&self) -> bool {
        is_zero_money(self.balance_gross())
            && is_zero_money(self.uninvoiced_gross())
            && is_zero_money(self.to_credit_gross())
    }

    fn lines_json(&self) -> Value {
        Value::Array(self.lines.iter().map(SettlementLine::to_json).collect())
    }

    fn amounts_json(&self) -> Value {
        json!({
            "accrued_net": decimal_to_string(self.accrued_net),
            "accrued_gross": decimal_to_string(self.accrued_gross),
            "invoiced_gross": decimal_to_string(self.invoiced_gross),
            // Shown beside `invoiced_gross` as in the preview (QA T2-02).
            "advance_invoiced_gross": decimal_to_string(self.advance_invoiced_gross),
            "paid_gross": decimal_to_string(self.paid_gross),
            "balance_gross": decimal_to_string(self.balance_gross()),
            "uninvoiced_gross": decimal_to_string(self.uninvoiced_gross()),
            "draft_gross": decimal_to_string(self.draft_gross),
            "billable_gross": decimal_to_string(self.billable_gross()),
            "unmatched_invoiced_gross": decimal_to_string(self.unmatched_invoiced_gross),
            "to_credit_gross": decimal_to_string(self.to_credit_gross()),
            "undelivered_lines": self.undelivered_lines.iter().map(SettlementLine::to_json).collect::<Vec<_>>(),
        })
    }

    /// Preview/termination view of an open order.
    pub(crate) fn preview_json(&self) -> Value {
        json!({
            "id": self.order_id,
            "order_number": self.order_number,
            "status": self.order_status,
            "currency": self.currency,
            "accrued_net": decimal_to_string(self.accrued_net),
            "accrued_gross": decimal_to_string(self.accrued_gross),
            "invoiced_gross": decimal_to_string(self.invoiced_gross),
            "advance_invoiced_gross": decimal_to_string(self.advance_invoiced_gross),
            "paid_gross": decimal_to_string(self.paid_gross),
            "balance_gross": decimal_to_string(self.balance_gross()),
            "uninvoiced_gross": decimal_to_string(self.uninvoiced_gross()),
            "draft_gross": decimal_to_string(self.draft_gross),
            "billable_gross": decimal_to_string(self.billable_gross()),
            "unmatched_invoiced_gross": decimal_to_string(self.unmatched_invoiced_gross),
            "to_credit_gross": decimal_to_string(self.to_credit_gross()),
            "undelivered_lines": self.undelivered_lines.iter().map(SettlementLine::to_json).collect::<Vec<_>>(),
            "lines": self.lines_json(),
            "cancelled_lines": self.cancelled_lines.iter().map(SettlementLine::to_json).collect::<Vec<_>>(),
            "pending_overage_gross": decimal_to_string(self.pending_overage_gross),
            "warnings": self.warnings,
        })
    }
}

/// Compute the settlement of an order from the current state. Planned services
/// that are due in full count as accrued; other planned services are listed as
/// cancelled (termination cancels them).
pub(crate) async fn compute_order_settlement(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<OrderSettlement>, sqlx::Error> {
    let Some(order) = sqlx::query(
        r#"SELECT o.id, o.order_number, o.status,
                  COALESCE(o.patient_id, source_lead.converted_patient_id) AS patient_id,
                  UPPER(o.currency) AS currency
           FROM orders o
           LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let currency = order
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());

    let service_rows = sqlx::query(
        r#"SELECT service.id,
                  COALESCE(NULLIF(BTRIM(service.agency_service_name_snapshot), ''), service.description)
                      AS description,
                  service.description AS raw_description,
                  service.agency_service_unit_label_snapshot AS unit_label,
                  service.status, service.quantity,
                  service.delivered_at IS NOT NULL AS delivered,
                  (service.approved_at IS NOT NULL OR service.approved_by IS NOT NULL)
                      AS approved_stage,
                  service.unit_price_snapshot AS unit_price,
                  service.vat_rate_snapshot AS vat_rate,
                  service.discount_percent,
                  service.is_cost_passthrough,
                  UPPER(service.currency) AS currency,
                  COALESCE(catalog.due_in_full_on_termination, false) AS due_in_full
           FROM order_leistungen service
           LEFT JOIN agency_service_catalog catalog ON catalog.id = service.agency_service_id
           WHERE service.order_id = $1
             -- «Erfasst, nicht berechnen» (order basket, 2026-12-01): work the
             -- patient is never billed for accrues nothing and reaches no
             -- settlement invoice.
             AND (service.patient_billable OR service.status = 'cancelled')
           ORDER BY service.created_at, service.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?;

    // What the order's non-cancelled settlement invoices (drafts included)
    // already bill, line by line, excluding fully-credited invoices and lines
    // credited in full; legacy lines without a service link are matched by
    // name, price and VAT rate.
    let invoiced_lines = sqlx::query_scalar::<_, Value>(
        r#"SELECT item.value
           FROM invoices invoice
           CROSS JOIN LATERAL jsonb_array_elements(
               CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                    THEN invoice.line_items ELSE '[]'::jsonb END
           ) WITH ORDINALITY AS item(value, position)
           WHERE invoice.order_id = $1
             AND invoice.invoice_type <> 'advance'
             AND invoice.status <> 'cancelled'
             AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
             AND (
                 COALESCE(item.value ->> 'quote_line_index', '') !~ '^[0-9]+$'
                 OR NOT invoice_quote_line_credited(
                     invoice.id,
                     (item.value ->> 'quote_line_index')::INTEGER
                 )
             )
             AND (
                 COALESCE(NULLIF(item.value ->> 'line_gross', '')::NUMERIC, 0) <= 0
                 OR COALESCE(NULLIF(item.value ->> 'line_gross', '')::NUMERIC, 0) > COALESCE((
                     SELECT SUM(
                         CASE WHEN credit.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                         * COALESCE(NULLIF(credit_line.value ->> 'line_gross', '')::NUMERIC, 0)
                     )
                     FROM invoice_credit_note_transactions credit
                     CROSS JOIN LATERAL jsonb_array_elements(
                         CASE WHEN jsonb_typeof(credit.line_items) = 'array'
                              THEN credit.line_items ELSE '[]'::jsonb END
                     ) AS credit_line(value)
                     WHERE credit.invoice_id = invoice.id
                       AND NULLIF(credit_line.value ->> 'invoice_line_index', '')::INTEGER
                           = (item.position - 1)::INTEGER
                 ), 0)
             )
           ORDER BY invoice.issued_at, invoice.created_at, invoice.id, item.position"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?
    .iter()
    .map(InvoicedLine::from_json)
    .collect::<Vec<_>>();
    let service_keys = service_rows
        .iter()
        .map(|row| {
            let is_cost_passthrough = row
                .try_get::<bool, _>("is_cost_passthrough")
                .unwrap_or(false);
            ServiceKey {
                id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
                names: ["description", "raw_description"]
                    .iter()
                    .filter_map(|column| row.try_get::<Option<String>, _>(*column).ok().flatten())
                    .map(|name| normalize_name(&name))
                    .collect(),
                quantity: row
                    .try_get::<Decimal, _>("quantity")
                    .unwrap_or(Decimal::ZERO),
                unit_price: row
                    .try_get::<Decimal, _>("unit_price")
                    .unwrap_or(Decimal::ZERO),
                vat_rate: if is_cost_passthrough {
                    Decimal::ZERO
                } else {
                    row.try_get::<Decimal, _>("vat_rate")
                        .unwrap_or(Decimal::ZERO)
                },
            }
        })
        .collect::<Vec<_>>();
    let invoiced_quantities = attribute_invoiced_lines(&service_keys, &invoiced_lines);

    // What released invoices still bill per service after line credit notes
    // (reversals restore the credited lines).
    let open_billed_by_service = sqlx::query(
        r#"WITH billed AS (
               SELECT invoice.id AS invoice_id,
                      (item.position - 1)::INTEGER AS line_index,
                      item.value ->> 'source_order_leistung_id' AS service_id,
                      COALESCE(NULLIF(item.value ->> 'line_gross', '')::NUMERIC, 0) AS gross
               FROM invoices invoice
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                        THEN invoice.line_items ELSE '[]'::jsonb END
               ) WITH ORDINALITY AS item(value, position)
               WHERE invoice.order_id = $1
                 AND invoice.released_at IS NOT NULL
                 AND invoice.status <> 'cancelled'
                 AND invoice.invoice_type <> 'advance'
                 AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
                 AND COALESCE(item.value ->> 'source_order_leistung_id', '') <> ''
           ), credited AS (
               SELECT credit.invoice_id,
                      NULLIF(line.value ->> 'invoice_line_index', '')::INTEGER AS line_index,
                      SUM(
                          CASE WHEN credit.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                          * COALESCE(NULLIF(line.value ->> 'line_gross', '')::NUMERIC, 0)
                      ) AS gross
               FROM invoice_credit_note_transactions credit
               JOIN invoices invoice ON invoice.id = credit.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(credit.line_items) = 'array'
                        THEN credit.line_items ELSE '[]'::jsonb END
               ) AS line(value)
               WHERE invoice.order_id = $1
               GROUP BY credit.invoice_id, 2
           )
           SELECT billed.service_id,
                  SUM(GREATEST(billed.gross - COALESCE(credited.gross, 0), 0)) AS open_gross
           FROM billed
           LEFT JOIN credited
             ON credited.invoice_id = billed.invoice_id
            AND credited.line_index = billed.line_index
           GROUP BY billed.service_id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter_map(|row| {
        let service_id = row
            .try_get::<Option<String>, _>("service_id")
            .ok()
            .flatten()
            .and_then(|value| Uuid::parse_str(&value).ok())?;
        Some((
            service_id,
            row.try_get::<Decimal, _>("open_gross")
                .unwrap_or(Decimal::ZERO),
        ))
    })
    .collect::<BTreeMap<_, _>>();

    let mut lines = Vec::new();
    let mut cancelled_lines = Vec::new();
    let mut undelivered_lines = Vec::new();
    let mut warnings = Vec::new();
    let mut accrued_net = Decimal::ZERO;
    let mut accrued_gross = Decimal::ZERO;

    for row in service_rows {
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let due_in_full = row.try_get::<bool, _>("due_in_full").unwrap_or(false);
        // Accrual follows actual delivery: a service invoiced ahead of its
        // delivery (e.g. billed in advance) accrued only if it was delivered
        // or approved; otherwise it is credited to the patient.
        let reached_delivery = row.try_get::<bool, _>("delivered").unwrap_or(false)
            || row.try_get::<bool, _>("approved_stage").unwrap_or(false);
        let accrued = matches!(status.as_str(), "delivered" | "approved")
            || (status == "invoiced" && (reached_delivery || due_in_full))
            || (status == "planned" && due_in_full);
        let undelivered = status == "invoiced" && !accrued;
        let cancelled = status == "cancelled" || (status == "planned" && !due_in_full);
        if !accrued && !cancelled && !undelivered {
            continue;
        }
        let quantity = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ZERO);
        let unit_price = row
            .try_get::<Decimal, _>("unit_price")
            .unwrap_or(Decimal::ZERO);
        let is_cost_passthrough = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            row.try_get::<Decimal, _>("vat_rate")
                .unwrap_or(Decimal::ZERO)
        };
        if quantity <= Decimal::ZERO
            || unit_price < Decimal::ZERO
            || vat_rate < Decimal::ZERO
            || vat_rate > Decimal::new(100, 0)
        {
            warnings.push("order_service_amount_invalid");
            continue;
        }
        if row.try_get::<String, _>("currency").unwrap_or_default() != currency {
            warnings.push("order_service_currency_mismatch");
            continue;
        }
        let discount_percent = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            row.try_get::<Decimal, _>("discount_percent")
                .unwrap_or(Decimal::ZERO)
        };
        let (net, vat, gross) =
            compute_invoice_line_parts(quantity, unit_price, vat_rate, discount_percent);
        let allocated = row
            .try_get::<Uuid, _>("id")
            .ok()
            .and_then(|id| invoiced_quantities.by_service.get(&id).copied())
            .unwrap_or(Decimal::ZERO);
        let line = SettlementLine {
            source: "order_service",
            order_leistung_id: row.try_get::<Uuid, _>("id").ok(),
            external_invoice_id: None,
            description: row.try_get::<String, _>("description").unwrap_or_default(),
            unit_label: row
                .try_get::<Option<String>, _>("unit_label")
                .unwrap_or_default(),
            quantity,
            unit_price,
            vat_rate,
            discount_percent,
            net,
            vat,
            gross,
            status: status.clone(),
            due_in_full,
            is_cost_passthrough,
            uninvoiced_quantity: if status == "invoiced" && !accrued {
                Decimal::ZERO
            } else {
                (quantity - allocated).max(Decimal::ZERO)
            },
            remaining_receivable_gross: Decimal::ZERO,
            billable_now: false,
            source_document_id: None,
            source_invoice_date: None,
        };
        if accrued {
            accrued_net += net;
            accrued_gross += gross;
            lines.push(line);
        } else if undelivered {
            let open_billed = line
                .order_leistung_id
                .and_then(|id| open_billed_by_service.get(&id).copied())
                .unwrap_or(Decimal::ZERO)
                .round_cents();
            if open_billed > Decimal::ZERO {
                undelivered_lines.push(SettlementLine {
                    gross: open_billed,
                    ..line
                });
            }
        } else {
            cancelled_lines.push(line);
        }
    }

    // Supplier/clinic invoices that are a patient receivable. One attributed to
    // a service this settlement bills (regular or pass-through) is GMED's cost
    // of that service, not a third-party cost to bill on top. A service that
    // termination cancels bills nothing, so the cost GMED paid for it is billed
    // at cost; the live receivable view agrees once the service is cancelled.
    // That view drops a cost its service still covers, so the waivers are read
    // here: what GMED bears is never billed (QA 2026-10-31).
    let external_rows = sqlx::query(
        r#"SELECT external.id, external.status, external.paid_by, external.external_invoice_number,
                  external.invoice_date, external.source_document_id,
                  UPPER(external.currency) AS currency,
                  GREATEST(external.patient_receivable_gross - waiver.waived_gross, 0)
                      AS patient_receivable_gross,
                  COALESCE(NULLIF(BTRIM(provider.name), ''), external.supplier_name, 'Provider')
                      AS provider_name,
                  settlement.remaining_provider_liability_gross,
                  GREATEST(
                      external.patient_receivable_gross - waiver.waived_gross
                      - receivable.allocated_receivable_gross,
                      0
                  ) AS remaining_receivable_gross
           FROM external_invoices external
           LEFT JOIN providers provider ON provider.id = external.provider_id
           LEFT JOIN order_leistungen linked_service ON linked_service.id = external.order_leistung_id
           LEFT JOIN agency_service_catalog linked_catalog
             ON linked_catalog.id = linked_service.agency_service_id
           JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = external.id
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(active_waiver.amount_gross), 0) AS waived_gross
               FROM external_invoice_rebilling_waivers active_waiver
               WHERE active_waiver.external_invoice_id = external.id
                 AND active_waiver.reversed_at IS NULL
           ) waiver
           WHERE external.order_id = $1
             AND external.invoice_scope = 'patient_order'
             AND external.status <> 'cancelled'
             AND external.patient_receivable_gross - waiver.waived_gross > 0
             AND NOT COALESCE(
                 linked_service.status IN ('delivered', 'approved', 'invoiced')
                 OR (linked_service.status = 'planned'
                     AND COALESCE(linked_catalog.due_in_full_on_termination, false)),
                 false
             )
           ORDER BY external.invoice_date NULLS LAST, external.created_at, external.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?;
    for row in external_rows {
        if row.try_get::<String, _>("currency").unwrap_or_default() != currency {
            warnings.push("external_invoice_currency_mismatch");
            continue;
        }
        let gross = row
            .try_get::<Decimal, _>("patient_receivable_gross")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let remaining_receivable = row
            .try_get::<Decimal, _>("remaining_receivable_gross")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let billable_now = status == "paid"
            && row.try_get::<String, _>("paid_by").unwrap_or_default() == "agency"
            && row
                .try_get::<Decimal, _>("remaining_provider_liability_gross")
                .unwrap_or(Decimal::ZERO)
                == Decimal::ZERO
            && remaining_receivable > Decimal::ZERO;
        accrued_net += gross;
        accrued_gross += gross;
        lines.push(SettlementLine {
            source: "third_party_cost",
            order_leistung_id: None,
            external_invoice_id: row.try_get::<Uuid, _>("id").ok(),
            description: format!(
                "{} · {}",
                row.try_get::<String, _>("provider_name")
                    .unwrap_or_else(|_| "Provider".to_string()),
                row.try_get::<String, _>("external_invoice_number")
                    .unwrap_or_default()
            ),
            unit_label: Some("invoice".to_string()),
            quantity: Decimal::ONE,
            unit_price: gross,
            vat_rate: Decimal::ZERO,
            discount_percent: Decimal::ZERO,
            net: gross,
            vat: Decimal::ZERO,
            gross,
            status,
            due_in_full: false,
            is_cost_passthrough: true,
            uninvoiced_quantity: Decimal::ZERO,
            remaining_receivable_gross: remaining_receivable,
            billable_now,
            source_document_id: row
                .try_get::<Option<Uuid>, _>("source_document_id")
                .unwrap_or_default(),
            source_invoice_date: row
                .try_get::<Option<NaiveDate>, _>("invoice_date")
                .unwrap_or_default(),
        });
    }

    // Approved overage accrued; the draft or released invoice that bills it
    // counts on its own side of the balance.
    let overage_rows = sqlx::query(
        r#"SELECT consumption.overage_quantity,
                  consumption.unit_price_net_snapshot AS unit_price,
                  consumption.vat_rate_snapshot AS vat_rate,
                  consumption.invoice_id IS NULL AS unbilled,
                  package.name AS package_name,
                  COALESCE(NULLIF(item.description, ''), catalog.service_name, package.name,
                           'Mehrverbrauch') AS item_description,
                  COALESCE(NULLIF(item.unit_label, ''), 'unit') AS unit_label
           FROM service_package_consumptions consumption
           JOIN patient_service_packages patient_package
             ON patient_package.id = consumption.patient_service_package_id
           JOIN service_packages package ON package.id = patient_package.package_id
           LEFT JOIN service_package_items item ON item.id = consumption.package_item_id
           LEFT JOIN agency_service_catalog catalog ON catalog.id = item.agency_service_id
           WHERE COALESCE(consumption.order_id, patient_package.order_id) = $1
             AND consumption.overage_quantity > 0
             AND consumption.approval_status = 'approved'
             AND consumption.unit_price_net_snapshot > 0
           ORDER BY consumption.created_at, consumption.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?;
    let pending_overage_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(line.net + ROUND(line.net * line.vat_rate / 100, 2)), 0)
           FROM (
               SELECT ROUND(consumption.overage_quantity * consumption.unit_price_net_snapshot, 2) AS net,
                      consumption.vat_rate_snapshot AS vat_rate
               FROM service_package_consumptions consumption
               JOIN patient_service_packages patient_package
                 ON patient_package.id = consumption.patient_service_package_id
               WHERE COALESCE(consumption.order_id, patient_package.order_id) = $1
                 AND consumption.overage_quantity > 0
                 AND consumption.approval_status = 'pending'
           ) line"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;
    for row in overage_rows {
        let quantity = row
            .try_get::<Decimal, _>("overage_quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        let unit_price = row
            .try_get::<Decimal, _>("unit_price")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let vat_rate = row
            .try_get::<Decimal, _>("vat_rate")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        let (net, vat, gross) =
            compute_invoice_line_parts(quantity, unit_price, vat_rate, Decimal::ZERO);
        accrued_net += net;
        accrued_gross += gross;
        lines.push(SettlementLine {
            source: "package_overage",
            order_leistung_id: None,
            external_invoice_id: None,
            description: package_overage_description(
                &row.try_get::<String, _>("package_name").unwrap_or_default(),
                &row.try_get::<String, _>("item_description")
                    .unwrap_or_default(),
            ),
            unit_label: row
                .try_get::<Option<String>, _>("unit_label")
                .unwrap_or_default(),
            quantity,
            unit_price,
            vat_rate,
            discount_percent: Decimal::ZERO,
            net,
            vat,
            gross,
            status: "approved".to_string(),
            due_in_full: false,
            is_cost_passthrough: false,
            uninvoiced_quantity: if row.try_get::<bool, _>("unbilled").unwrap_or(false) {
                quantity
            } else {
                Decimal::ZERO
            },
            remaining_receivable_gross: Decimal::ZERO,
            billable_now: false,
            source_document_id: None,
            source_invoice_date: None,
        });
    }

    let invoiced_gross = sqlx::query_scalar::<_, Decimal>(
        r#"WITH credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0)
                          AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
               GROUP BY transaction.invoice_id
           )
           SELECT COALESCE(SUM(GREATEST(invoice.total_gross - COALESCE(credits.amount_gross, 0), 0)), 0)
           FROM invoices invoice
           LEFT JOIN credits ON credits.invoice_id = invoice.id
           WHERE invoice.order_id = $1
             AND invoice.invoice_type <> 'advance'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;

    let advance_invoiced_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(GREATEST(total_gross - credited_amount, 0)), 0)
           FROM invoices
           WHERE order_id = $1
             AND invoice_type = 'advance'
             AND status IN ('sent', 'partially_paid', 'paid', 'overdue')"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;

    let paid_gross = sqlx::query_scalar::<_, Decimal>(
        r#"WITH payments AS (
               SELECT COALESCE(SUM(CASE WHEN transaction.transaction_type = 'payment'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0)
                          AS amount
               FROM invoice_payment_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND invoice.status <> 'cancelled'
           ), refunds AS (
               SELECT COALESCE(SUM(CASE WHEN transaction.transaction_type = 'refund'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0)
                          AS amount
               FROM invoice_refund_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND invoice.status <> 'cancelled'
           )
           SELECT payments.amount - refunds.amount FROM payments CROSS JOIN refunds"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;

    let draft_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(GREATEST(total_gross - credited_amount, 0)), 0)
           FROM invoices
           WHERE order_id = $1
             AND invoice_type <> 'advance'
             AND status = 'draft'"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;
    // As the statement's ledger: its receivable stays while the allocation
    // waits on the draft (`external-allocation-reopened`).
    let draft_external_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = allocation.external_invoice_id
           WHERE invoice.order_id = $1
             AND invoice.invoice_type <> 'advance'
             AND invoice.status = 'draft'
             AND invoice.updated_at >= allocation.created_at
             AND allocation.reversed_at IS NULL
             AND receivable.patient_receivable_gross + receivable.waived_receivable_gross > 0"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;
    if invoiced_quantities.unmatched_gross > Decimal::ZERO {
        warnings.push("unmatched_invoice_lines");
    }

    Ok(Some(OrderSettlement {
        order_id,
        order_number: order
            .try_get::<String, _>("order_number")
            .unwrap_or_default(),
        order_status: order.try_get::<String, _>("status").unwrap_or_default(),
        patient_id: order
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        currency,
        accrued_net: accrued_net.round_cents(),
        accrued_gross: accrued_gross.round_cents(),
        invoiced_gross: invoiced_gross.round_cents(),
        advance_invoiced_gross: advance_invoiced_gross.round_cents(),
        paid_gross: paid_gross.round_cents(),
        draft_gross: draft_gross.round_cents(),
        draft_external_gross: draft_external_gross.round_cents(),
        unmatched_invoiced_gross: invoiced_quantities.unmatched_gross.round_cents(),
        lines,
        cancelled_lines,
        undelivered_lines,
        pending_overage_gross: pending_overage_gross.round_cents(),
        warnings,
    }))
}

/// Settlement preview of every order still open under a contract; nothing is
/// written. Unconfirmed intake drafts are not settled (they are only detached
/// from the contract) and completed orders (final `followup` phase) are left
/// alone, so neither is part of the preview.
pub(crate) async fn preview_open_orders(
    state: &AppState,
    contract_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let mut transaction = state.db.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *transaction)
        .await?;
    // Same selection as `terminate_open_orders_tx`.
    let order_ids = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM orders
           WHERE contract_id = $1 AND status IN ('active', 'paused')
             AND intake_state <> 'draft'
             AND phase <> 'followup'
           ORDER BY created_at, order_number"#,
    )
    .bind(contract_id)
    .fetch_all(&mut *transaction)
    .await?;
    let mut previews = Vec::with_capacity(order_ids.len());
    for order_id in order_ids {
        if let Some(settlement) = compute_order_settlement(&mut transaction, order_id).await? {
            let mut preview = settlement.preview_json();
            // The termination cancels the order's upcoming appointments and
            // past ones nothing shows to have taken place (QA 2026-10-11 C-15,
            // QA T2-06): the preview names them beforehand.
            let appointments = crate::routes::appointments::order_appointments_to_cancel_preview(
                &mut transaction,
                order_id,
            )
            .await?;
            preview["cancelled_appointments"] = json!(
                appointments
                    .into_iter()
                    .map(|(id, date, time_start)| json!({
                        "id": id,
                        "date": date,
                        "time_start": time_start.map(|time| time.format("%H:%M").to_string()),
                    }))
                    .collect::<Vec<_>>()
            );
            previews.push(preview);
        }
    }
    transaction.commit().await?;
    Ok(previews)
}

/// An order stopped by a contract termination inside the termination
/// transaction; used for the response, audit and realtime events after commit.
pub(crate) struct TerminatedOrder {
    order_id: Uuid,
    order_number: String,
    previous_status: String,
    settlement_id: Option<Uuid>,
    settlement_status: Option<&'static str>,
    accrued_gross: Decimal,
    invoiced_gross: Decimal,
    advance_invoiced_gross: Decimal,
    paid_gross: Decimal,
    balance_gross: Decimal,
    uninvoiced_gross: Decimal,
    cancelled_services: u64,
    flat_fees_due: u64,
    /// Appointments cancelled with the order, like a manual cancel: upcoming
    /// ones and past ones nothing shows to have taken place (QA T2-06).
    pub(crate) cancelled_appointment_ids: Vec<Uuid>,
    /// Pending amount amendments rejected with the order.
    pub(crate) rejected_amendment_ids: Vec<Uuid>,
}

impl TerminatedOrder {
    pub(crate) fn order_id(&self) -> Uuid {
        self.order_id
    }

    pub fn summary_json(&self) -> Value {
        json!({
            "order_id": self.order_id,
            "order_number": self.order_number,
            "settlement_id": self.settlement_id,
            "settlement_status": self.settlement_status,
            "accrued_gross": decimal_to_string(self.accrued_gross),
            "invoiced_gross": decimal_to_string(self.invoiced_gross),
            "advance_invoiced_gross": decimal_to_string(self.advance_invoiced_gross),
            "paid_gross": decimal_to_string(self.paid_gross),
            "balance_gross": decimal_to_string(self.balance_gross),
            "uninvoiced_gross": decimal_to_string(self.uninvoiced_gross),
            "cancelled_services": self.cancelled_services,
            "flat_fees_due": self.flat_fees_due,
            "cancelled_appointment_ids": self.cancelled_appointment_ids,
            "rejected_amendment_ids": self.rejected_amendment_ids,
        })
    }
}

/// An unconfirmed intake draft (e.g. a repeat intake) that was linked to the
/// terminated contract. It is not stopped or settled: it only loses the
/// contract link and needs a new contract before it can be confirmed.
pub(crate) struct DetachedDraftOrder {
    order_id: Uuid,
    order_number: String,
    source_lead_id: Option<Uuid>,
}

impl DetachedDraftOrder {
    pub fn summary_json(&self) -> Value {
        json!({
            "order_id": self.order_id,
            "order_number": self.order_number,
            "source_lead_id": self.source_lead_id,
        })
    }
}

/// Detach every unconfirmed intake draft from the contract being terminated.
/// Runs inside the caller's termination transaction.
pub(crate) async fn detach_draft_orders_tx(
    transaction: &mut Transaction<'_, Postgres>,
    contract_id: Uuid,
) -> Result<Vec<DetachedDraftOrder>, sqlx::Error> {
    let rows = sqlx::query(
        r#"UPDATE orders
           SET contract_id = NULL
           WHERE contract_id = $1 AND intake_state = 'draft'
           RETURNING id, order_number, source_lead_id"#,
    )
    .bind(contract_id)
    .fetch_all(&mut **transaction)
    .await?;
    let mut detached = Vec::with_capacity(rows.len());
    for row in rows {
        detached.push(DetachedDraftOrder {
            order_id: row.try_get("id")?,
            order_number: row.try_get("order_number").unwrap_or_default(),
            source_lead_id: row.try_get("source_lead_id").unwrap_or_default(),
        });
    }
    detached.sort_by(|a, b| a.order_number.cmp(&b.order_number));
    if detached.is_empty() {
        return Ok(detached);
    }
    // The patient order intake keeps the selected contract in its draft data;
    // clear it there too so the draft asks for a new contract.
    let order_ids: Vec<Uuid> = detached.iter().map(|order| order.order_id).collect();
    sqlx::query(
        r#"UPDATE order_intakes
           SET data = jsonb_set(data, '{contract_id}', 'null'::jsonb),
               prepared_data = CASE
                   WHEN prepared_data ? 'contract_id'
                   THEN jsonb_set(prepared_data, '{contract_id}', 'null'::jsonb)
                   ELSE prepared_data
               END,
               revision = revision + 1,
               updated_at = now()
           WHERE order_id = ANY($1)
             AND data->>'contract_id' = $2::uuid::text"#,
    )
    .bind(&order_ids)
    .bind(contract_id)
    .execute(&mut **transaction)
    .await?;
    Ok(detached)
}

fn detached_draft_payload(order: &DetachedDraftOrder, contract_id: Uuid) -> Value {
    let mut payload = order.summary_json();
    payload["contract_id"] = json!(contract_id);
    payload["reason"] = json!(CONTRACT_TERMINATED_REASON);
    payload
}

fn terminated_order_payload(order: &TerminatedOrder, contract_id: Uuid) -> Value {
    let mut payload = order.summary_json();
    payload["contract_id"] = json!(contract_id);
    payload["from_status"] = json!(order.previous_status);
    payload["status"] = json!("cancelled");
    payload["cancellation_reason"] = json!(CONTRACT_TERMINATED_REASON);
    payload
}

/// Audit rows of the stopped orders (with their settlements) and detached
/// drafts, written in the termination transaction before it commits.
pub(crate) async fn audit_termination_tx(
    transaction: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    contract_id: Uuid,
    orders: &[TerminatedOrder],
    drafts: &[DetachedDraftOrder],
) -> Result<(), sqlx::Error> {
    for order in orders {
        audit::write_in_transaction(
            transaction,
            &audit::domain_event(
                "terminate_order_for_contract",
                Some(actor_user_id),
                "order",
                Some(order.order_id),
                terminated_order_payload(order, contract_id),
            ),
        )
        .await?;
    }
    for order in drafts {
        audit::write_in_transaction(
            transaction,
            &audit::domain_event(
                "detach_draft_order_from_terminated_contract",
                Some(actor_user_id),
                "order",
                Some(order.order_id),
                detached_draft_payload(order, contract_id),
            ),
        )
        .await?;
    }
    Ok(())
}

/// Realtime events for drafts detached by a committed termination (audited
/// by [`audit_termination_tx`]).
pub(crate) async fn publish_detached_draft_orders(
    state: &AppState,
    actor_user_id: Uuid,
    contract_id: Uuid,
    orders: &[DetachedDraftOrder],
) {
    for order in orders {
        let payload = detached_draft_payload(order, contract_id);
        crate::realtime::publish_order_event(
            state,
            Some(actor_user_id),
            "order.contract_detached",
            order.order_id,
            payload,
        )
        .await;
    }
}

/// Stop every active/paused order under the contract and snapshot its final
/// settlement. Unconfirmed intake drafts are skipped; the caller detaches them
/// with [`detach_draft_orders_tx`]. Completed orders — already in the final
/// `followup` phase — are skipped too: they keep their status, phase and
/// services and get no settlement. Runs inside the caller's termination
/// transaction.
pub(crate) async fn terminate_open_orders_tx(
    transaction: &mut Transaction<'_, Postgres>,
    contract_id: Uuid,
    actor_user_id: Uuid,
) -> Result<Vec<TerminatedOrder>, sqlx::Error> {
    // Same selection as `preview_open_orders`.
    let orders = sqlx::query(
        r#"SELECT id, order_number, status
           FROM orders
           WHERE contract_id = $1 AND status IN ('active', 'paused')
             AND intake_state <> 'draft'
             AND phase <> 'followup'
           ORDER BY created_at, order_number
           FOR UPDATE"#,
    )
    .bind(contract_id)
    .fetch_all(&mut **transaction)
    .await?;

    let mut terminated = Vec::with_capacity(orders.len());
    for order in orders {
        let order_id = order.try_get::<Uuid, _>("id")?;
        let previous_status = order.try_get::<String, _>("status").unwrap_or_default();

        // Flat fees are owed in full on termination (§ 6): they count as
        // delivered now. Everything else still planned is cancelled.
        let flat_fees_due = sqlx::query(
            r#"UPDATE order_leistungen service
               SET status = 'delivered',
                   delivered_at = COALESCE(service.delivered_at, now())
               FROM agency_service_catalog catalog
               WHERE service.order_id = $1
                 AND service.status = 'planned'
                 AND catalog.id = service.agency_service_id
                 AND catalog.due_in_full_on_termination"#,
        )
        .bind(order_id)
        .execute(&mut **transaction)
        .await?
        .rows_affected();
        let cancelled_services = sqlx::query(
            "UPDATE order_leistungen SET status = 'cancelled' WHERE order_id = $1 AND status = 'planned'",
        )
        .bind(order_id)
        .execute(&mut **transaction)
        .await?
        .rows_affected();

        let settlement = compute_order_settlement(transaction, order_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;

        sqlx::query(
            r#"UPDATE orders
               SET status = 'cancelled',
                   cancellation_reason = $2,
                   cancelled_at = now()
               WHERE id = $1"#,
        )
        .bind(order_id)
        .bind(CONTRACT_TERMINATED_REASON)
        .execute(&mut **transaction)
        .await?;

        let (settlement_id, settlement_status) =
            match insert_settlement_tx(transaction, &settlement, Some(contract_id), actor_user_id)
                .await?
            {
                Some((settlement_id, status)) => (Some(settlement_id), Some(status)),
                // A lead-only order has no patient to bill; it is only stopped.
                None => (None, None),
            };

        terminated.push(TerminatedOrder {
            order_id,
            order_number: settlement.order_number.clone(),
            previous_status,
            settlement_id,
            settlement_status,
            accrued_gross: settlement.accrued_gross,
            invoiced_gross: settlement.invoiced_gross,
            advance_invoiced_gross: settlement.advance_invoiced_gross,
            paid_gross: settlement.paid_gross,
            balance_gross: settlement.balance_gross(),
            uninvoiced_gross: settlement.uninvoiced_gross(),
            cancelled_services,
            flat_fees_due,
            cancelled_appointment_ids: Vec::new(),
            rejected_amendment_ids: Vec::new(),
        });
    }
    Ok(terminated)
}

/// Records the settlement of a stopped order with a patient. Nothing accrued,
/// invoiced or paid: there is nothing for billing to settle, so it is closed
/// right away.
async fn insert_settlement_tx(
    transaction: &mut Transaction<'_, Postgres>,
    settlement: &OrderSettlement,
    contract_id: Option<Uuid>,
    actor_user_id: Uuid,
) -> Result<Option<(Uuid, &'static str)>, sqlx::Error> {
    let Some(patient_id) = settlement.patient_id else {
        return Ok(None);
    };
    let nothing_to_settle = settlement.accrued_gross.is_zero()
        && settlement.invoiced_gross.is_zero()
        && settlement.draft_gross.is_zero()
        && settlement.paid_gross.is_zero();
    let status = if nothing_to_settle { "settled" } else { "open" };
    let settlement_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_termination_settlements (
               order_id, patient_id, contract_id, terminated_at, currency,
               accrued_net, accrued_gross, invoiced_gross, paid_gross,
               balance_gross, uninvoiced_gross, lines, status,
               settled_at, settled_by, settlement_note, settled_balance_gross,
               created_by, to_credit_gross
           ) VALUES (
               $1, $2, $3, now(), $4,
               $5, $6, $7, $8,
               $9, $10, $11, $12,
               CASE WHEN $12 = 'settled' THEN now() END,
               CASE WHEN $12 = 'settled' THEN $13::uuid END,
               CASE WHEN $12 = 'settled' THEN 'Nothing accrued, invoiced or paid' END,
               CASE WHEN $12 = 'settled' THEN 0::numeric END,
               $13, $14
           )
           RETURNING id"#,
    )
    .bind(settlement.order_id)
    .bind(patient_id)
    .bind(contract_id)
    .bind(&settlement.currency)
    .bind(settlement.accrued_net)
    .bind(settlement.accrued_gross)
    .bind(settlement.invoiced_gross)
    .bind(settlement.paid_gross)
    .bind(settlement.balance_gross())
    .bind(settlement.uninvoiced_gross())
    .bind(settlement.lines_json())
    .bind(status)
    .bind(actor_user_id)
    .bind(settlement.to_credit_gross())
    .fetch_one(&mut **transaction)
    .await?;
    Ok(Some((settlement_id, status)))
}

/// Opens the settlement of an order cancelled by hand: section 7 of the status
/// doc applies the termination rule to it, so delivered work can still be
/// billed and a paid advance has its record (QA 2026-10-31, R4-1, R3-6). Runs
/// in the cancellation transaction, the order already cancelled. An unconfirmed
/// intake draft is not settled, as on a termination.
pub(crate) async fn open_cancelled_order_settlement_tx(
    transaction: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    actor_user_id: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(order) = sqlx::query("SELECT contract_id, intake_state FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&mut **transaction)
        .await?
    else {
        return Ok(());
    };
    if order
        .try_get::<String, _>("intake_state")
        .unwrap_or_default()
        == "draft"
    {
        return Ok(());
    }
    let Some(settlement) = compute_order_settlement(transaction, order_id).await? else {
        return Ok(());
    };
    let contract_id = order
        .try_get::<Option<Uuid>, _>("contract_id")
        .unwrap_or_default();
    let Some((settlement_id, status)) =
        insert_settlement_tx(transaction, &settlement, contract_id, actor_user_id).await?
    else {
        return Ok(());
    };
    audit::write_in_transaction(
        transaction,
        &audit::domain_event(
            "open_cancelled_order_settlement",
            Some(actor_user_id),
            "order",
            Some(order_id),
            json!({
                "termination_settlement_id": settlement_id,
                "status": status,
                "accrued_gross": decimal_to_string(settlement.accrued_gross),
                "invoiced_gross": decimal_to_string(settlement.invoiced_gross),
                "paid_gross": decimal_to_string(settlement.paid_gross),
                "balance_gross": decimal_to_string(settlement.balance_gross()),
            }),
        ),
    )
    .await
}

/// Realtime events for orders stopped by a committed termination (audited by
/// [`audit_termination_tx`]).
pub(crate) async fn publish_terminated_orders(
    state: &AppState,
    actor_user_id: Uuid,
    contract_id: Uuid,
    orders: &[TerminatedOrder],
) {
    for order in orders {
        let payload = terminated_order_payload(order, contract_id);
        crate::realtime::publish_order_event(
            state,
            Some(actor_user_id),
            "order.status_changed",
            order.order_id,
            payload,
        )
        .await;
        crate::routes::appointments::publish_cancelled_order_appointments(
            state,
            actor_user_id,
            order.order_id,
            &order.cancelled_appointment_ids,
            "order_cancelled",
        )
        .await;
    }
}

#[derive(Default)]
struct SettlementFilter {
    order_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    status: Option<String>,
}

async fn load_settlement_payloads(
    state: &AppState,
    filter: SettlementFilter,
) -> Result<Vec<(Uuid, Value)>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT settlement.id, settlement.order_id, settlement.patient_id, settlement.contract_id,
                  settlement.terminated_at, settlement.currency, settlement.status,
                  settlement.accrued_net, settlement.accrued_gross, settlement.invoiced_gross,
                  settlement.paid_gross, settlement.balance_gross, settlement.uninvoiced_gross,
                  settlement.to_credit_gross,
                  settlement.lines, settlement.final_invoice_id, settlement.settled_at,
                  settlement.settlement_note, settlement.settlement_forced,
                  settlement.settled_balance_gross, settlement.created_at,
                  patient_order.order_number, patient_order.status AS order_status,
                  patient.patient_id AS patient_pid,
                  CONCAT_WS(' ', patient.first_name, patient.last_name) AS patient_name,
                  contract.contract_number,
                  settler.name AS settled_by_name,
                  creator.name AS created_by_name,
                  final_invoice.invoice_number AS final_invoice_number,
                  final_invoice.status AS final_invoice_status,
                  final_invoice.total_gross AS final_invoice_total_gross
           FROM order_termination_settlements settlement
           JOIN orders patient_order ON patient_order.id = settlement.order_id
           JOIN patients patient ON patient.id = settlement.patient_id
           LEFT JOIN framework_contracts contract ON contract.id = settlement.contract_id
           LEFT JOIN users settler ON settler.id = settlement.settled_by
           LEFT JOIN users creator ON creator.id = settlement.created_by
           LEFT JOIN invoices final_invoice ON final_invoice.id = settlement.final_invoice_id
           WHERE ($1::uuid IS NULL OR settlement.order_id = $1)
             AND ($2::uuid IS NULL OR settlement.patient_id = $2)
             AND ($3::text IS NULL OR settlement.status = $3)
           ORDER BY settlement.terminated_at DESC, settlement.id DESC
           LIMIT 500"#,
    )
    .bind(filter.order_id)
    .bind(filter.patient_id)
    .bind(filter.status)
    .fetch_all(&state.db)
    .await?;

    let mut connection = state.db.acquire().await?;
    let mut payloads = Vec::with_capacity(rows.len());
    for row in rows {
        let order_id = row.try_get::<Uuid, _>("order_id")?;
        let patient_id = row.try_get::<Uuid, _>("patient_id")?;
        let current = compute_order_settlement(&mut connection, order_id).await?;
        let decimal = |column: &str| {
            decimal_to_string(row.try_get::<Decimal, _>(column).unwrap_or(Decimal::ZERO))
        };
        let final_invoice_id = row
            .try_get::<Option<Uuid>, _>("final_invoice_id")
            .unwrap_or_default();
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let (current_json, can_settle) = match current.as_ref() {
            Some(current) => {
                let mut amounts = current.amounts_json();
                amounts["warnings"] = json!(current.warnings);
                (amounts, status == "open" && current.is_balanced())
            }
            None => (Value::Null, false),
        };
        payloads.push((
            patient_id,
            json!({
                "id": row.try_get::<Uuid, _>("id")?,
                "order_id": order_id,
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "order_status": row.try_get::<String, _>("order_status").unwrap_or_default(),
                "patient_id": patient_id,
                "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
                "contract_id": row.try_get::<Uuid, _>("contract_id").ok(),
                "contract_number": row.try_get::<Option<String>, _>("contract_number").unwrap_or_default(),
                "terminated_at": row.try_get::<DateTime<Utc>, _>("terminated_at").ok().map(|value| value.to_rfc3339()),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                "status": status,
                "snapshot": {
                    "accrued_net": decimal("accrued_net"),
                    "accrued_gross": decimal("accrued_gross"),
                    "invoiced_gross": decimal("invoiced_gross"),
                    "paid_gross": decimal("paid_gross"),
                    "balance_gross": decimal("balance_gross"),
                    "uninvoiced_gross": decimal("uninvoiced_gross"),
                    "to_credit_gross": decimal("to_credit_gross"),
                },
                "current": current_json,
                "can_settle": can_settle,
                "lines": row.try_get::<Value, _>("lines").unwrap_or_else(|_| json!([])),
                "final_invoice": final_invoice_id.map(|id| json!({
                    "id": id,
                    "invoice_number": row.try_get::<Option<String>, _>("final_invoice_number").unwrap_or_default(),
                    "status": row.try_get::<Option<String>, _>("final_invoice_status").unwrap_or_default(),
                    "total_gross": row.try_get::<Option<Decimal>, _>("final_invoice_total_gross").unwrap_or_default().map(decimal_to_string),
                })),
                "settled_at": row.try_get::<Option<DateTime<Utc>>, _>("settled_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "settled_by_name": row.try_get::<Option<String>, _>("settled_by_name").unwrap_or_default(),
                "settlement_note": row.try_get::<Option<String>, _>("settlement_note").unwrap_or_default(),
                "settlement_forced": row.try_get::<bool, _>("settlement_forced").unwrap_or(false),
                "settled_balance_gross": row.try_get::<Option<Decimal>, _>("settled_balance_gross").unwrap_or_default().map(decimal_to_string),
                "created_at": row.try_get::<DateTime<Utc>, _>("created_at").ok().map(|value| value.to_rfc3339()),
                "created_by_name": row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default(),
            }),
        ));
    }
    Ok(payloads)
}

async fn load_order_settlement_payload(
    state: &AppState,
    order_id: Uuid,
) -> Result<Option<Value>, axum::response::Response> {
    load_settlement_payloads(
        state,
        SettlementFilter {
            order_id: Some(order_id),
            ..SettlementFilter::default()
        },
    )
    .await
    .map(|mut payloads| payloads.pop().map(|(_, payload)| payload))
    .map_err(|error| {
        tracing::error!(%error, %order_id, "load termination settlement");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load termination settlement",
        )
    })
}

/// Patient of the order's settlement, or 404.
async fn load_settlement_patient(
    state: &AppState,
    order_id: Uuid,
) -> Result<Uuid, axum::response::Response> {
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT patient_id FROM order_termination_settlements WHERE order_id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => Ok(patient_id),
        Ok(None) => Err(err(
            StatusCode::NOT_FOUND,
            "Order has no termination settlement",
        )),
        Err(error) => {
            tracing::error!(%error, %order_id, "load termination settlement patient");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load termination settlement",
            ))
        }
    }
}

async fn get_order_termination_settlement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    // A settlement is a financial record: `orders.view` alone (the concierge's
    // and the interpreter team lead's read-only part of an order) is not enough.
    if !auth.role.can(Capability::InvoicesView) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match load_settlement_patient(&state, order_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id).await {
        return response;
    }
    match load_order_settlement_payload(&state, order_id).await {
        Ok(Some(payload)) => Json(payload).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Order has no termination settlement"),
        Err(response) => response,
    }
}

async fn list_patient_termination_settlements(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id).await {
        return response;
    }
    match load_settlement_payloads(
        &state,
        SettlementFilter {
            patient_id: Some(patient_id),
            ..SettlementFilter::default()
        },
    )
    .await
    {
        Ok(payloads) => Json(
            payloads
                .into_iter()
                .map(|(_, payload)| payload)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => {
            tracing::error!(%error, %patient_id, "list patient termination settlements");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load termination settlements",
            )
        }
    }
}

#[derive(Deserialize)]
struct ListTerminationSettlementsQuery {
    status: Option<String>,
}

/// Billing queue of termination settlements (default: open ones).
async fn list_termination_settlements(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListTerminationSettlementsQuery>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let status = match query.status.as_deref().map(str::trim) {
        None | Some("") | Some("open") => Some("open".to_string()),
        Some("settled") => Some("settled".to_string()),
        Some("all") => None,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "status must be open, settled or all",
            );
        }
    };
    let payloads = match load_settlement_payloads(
        &state,
        SettlementFilter {
            status,
            ..SettlementFilter::default()
        },
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, "list termination settlements");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load termination settlements",
            );
        }
    };
    let mut visible = Vec::with_capacity(payloads.len());
    for (patient_id, payload) in payloads {
        match can_access_patient(&state, &auth, patient_id).await {
            Ok(true) => visible.push(payload),
            Ok(false) => {}
            Err(response) => return response,
        }
    }
    Json(visible).into_response()
}

/// Create the draft final invoice for what accrued but is not invoiced yet.
///
/// Services covered by an open quote line are billed through that quote (the
/// normal allocation path, with the "every remaining line" rule relaxed for
/// terminated orders); services outside any quote are billed from the order
/// line itself; agency-paid third-party costs are re-invoiced like in the
/// patient billing constructor. Paid advances are credited automatically when
/// the final invoice is released (see `advance_application`).
async fn create_termination_final_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match load_settlement_patient(&state, order_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id).await {
        return response;
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %order_id, "create termination final invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create final invoice",
        )
    };

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => return failed(error),
    };
    let locked = match sqlx::query(
        r#"SELECT settlement.id, settlement.status, settlement.final_invoice_id,
                  final_invoice.status AS final_invoice_status,
                  settled_order.cancellation_reason
           FROM order_termination_settlements settlement
           JOIN orders settled_order ON settled_order.id = settlement.order_id
           LEFT JOIN invoices final_invoice ON final_invoice.id = settlement.final_invoice_id
           WHERE settlement.order_id = $1
           FOR UPDATE OF settlement"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(StatusCode::NOT_FOUND, "Order has no termination settlement");
        }
        Err(error) => return failed(error),
    };
    let settlement_id = locked.try_get::<Uuid, _>("id").unwrap_or_default();
    if locked.try_get::<String, _>("status").unwrap_or_default() == "settled" {
        return err(
            StatusCode::CONFLICT,
            "The termination settlement is already closed",
        );
    }
    if let Some(existing_invoice_id) = locked
        .try_get::<Option<Uuid>, _>("final_invoice_id")
        .unwrap_or_default()
        && locked
            .try_get::<Option<String>, _>("final_invoice_status")
            .unwrap_or_default()
            .as_deref()
            == Some("draft")
    {
        drop(transaction);
        return match load_invoice_detail(&state, existing_invoice_id, &auth).await {
            Ok(Some(mut invoice)) => {
                invoice["idempotent_replay"] = json!(true);
                invoice["termination_settlement_id"] = json!(settlement_id);
                Json(invoice).into_response()
            }
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(response) => response,
        };
    }

    let settlement = match compute_order_settlement(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error),
    };

    // Uninvoiced quantity per accrued service.
    let mut remaining = settlement
        .lines
        .iter()
        .filter(|line| line.source == "order_service" && line.uninvoiced_quantity > Decimal::ZERO)
        .filter_map(|line| {
            line.order_leistung_id
                .map(|service_id| (service_id, line.uninvoiced_quantity))
        })
        .collect::<BTreeMap<_, _>>();

    // Bill through the latest quote that can still take a final invoice. A
    // superseded quote is closed for invoicing; the quote lock keeps a newer
    // quote from closing it while this invoice is created.
    let anchor_quote_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT quote.id
           FROM quotes quote
           WHERE quote.order_id = $1
             AND quote.status NOT IN ('rejected', 'expired', 'superseded')
             AND NOT EXISTS (
                 SELECT 1 FROM invoices invoice
                 WHERE invoice.quote_id = quote.id
                   AND invoice.invoice_type = 'final'
                   AND invoice.status <> 'cancelled'
                   AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
             )
           ORDER BY quote.created_at DESC, quote.id DESC
           LIMIT 1
           FOR UPDATE OF quote"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => return failed(error),
    };

    let mut snapshot = InvoiceCreationSnapshot {
        total_net: Decimal::ZERO,
        total_vat: Decimal::ZERO,
        total_gross: Decimal::ZERO,
        line_items: Value::Array(Vec::new()),
        allocations: Vec::new(),
        consumption_ids: Vec::new(),
    };
    let mut invoice_quote_id = None;
    if let Some(quote_id) = anchor_quote_id {
        let context = match load_quote_invoice_context_on(&mut transaction, quote_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::CONFLICT, "Quote changed; reload and try again"),
            Err(response) => return response,
        };
        let allocated = match load_allocated_quote_quantities_on(&mut transaction, quote_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        let mut selections = Vec::new();
        for (line_index, item) in context
            .line_items
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let Some(service_id) = item
                .get("source_order_leistung_id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            else {
                continue;
            };
            let Some(service_remaining) = remaining.get_mut(&service_id) else {
                continue;
            };
            let quoted = invoice_json_decimal(item, "quantity")
                .unwrap_or(Decimal::ZERO)
                .round_commercial(2);
            let quote_remaining = (quoted
                - allocated
                    .get(&line_index)
                    .copied()
                    .unwrap_or(Decimal::ZERO)
                    .round_commercial(2))
            .max(Decimal::ZERO);
            let quantity = service_remaining.round_commercial(2).min(quote_remaining);
            if quantity <= Decimal::ZERO {
                continue;
            }
            *service_remaining = (*service_remaining - quantity).max(Decimal::ZERO);
            selections.push(CreateInvoiceLineSelection {
                line_index,
                quantity: MoneyInput::String(decimal_to_string(quantity)),
                comment: None,
                discount_percent: None,
            });
        }
        if !selections.is_empty() {
            snapshot = match build_selected_invoice_snapshot_on(
                &mut transaction,
                &context,
                "final",
                Some(selections.as_slice()),
            )
            .await
            {
                Ok(value) => value,
                Err(response) => return response,
            };
            invoice_quote_id = Some(quote_id);
        }
    }

    let mut invoiced_service_ids = snapshot
        .allocations
        .iter()
        .filter_map(|allocation| allocation.order_leistung_id)
        .collect::<Vec<_>>();
    let mut external_allocations = Vec::new();
    {
        let Some(line_items) = snapshot.line_items.as_array_mut() else {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create final invoice",
            );
        };
        for line in &settlement.lines {
            match line.source {
                "order_service" => {
                    let Some(service_id) = line.order_leistung_id else {
                        continue;
                    };
                    let quantity = remaining.get(&service_id).copied().unwrap_or_default();
                    if quantity <= Decimal::ZERO {
                        continue;
                    }
                    let (line_net, line_vat, line_gross) = compute_invoice_line_parts(
                        quantity,
                        line.unit_price,
                        line.vat_rate,
                        line.discount_percent,
                    );
                    let mut item = json!({
                        "description": line.description,
                        "quantity": decimal_to_string(quantity),
                        "unit": line.unit_label.clone().unwrap_or_else(|| "unit".to_string()),
                        "unit_price": decimal_to_string(line.unit_price),
                        "vat_rate": decimal_to_string(line.vat_rate),
                        "line_net": decimal_to_string(line_net),
                        "line_vat": decimal_to_string(line_vat),
                        "line_gross": decimal_to_string(line_gross),
                        "is_cost_passthrough": line.is_cost_passthrough,
                        "source": TERMINATION_ORDER_SERVICE_SOURCE,
                        "source_order_leistung_id": service_id,
                    });
                    if line.discount_percent > Decimal::ZERO
                        && let Some(map) = item.as_object_mut()
                    {
                        map.insert(
                            "discount_percent".to_string(),
                            json!(decimal_to_string(line.discount_percent)),
                        );
                    }
                    crate::money::store_line_discount_amount(
                        &mut item,
                        quantity,
                        line.unit_price,
                        line_net,
                    );
                    line_items.push(item);
                    snapshot.total_net = (snapshot.total_net + line_net).round_cents();
                    snapshot.total_vat = (snapshot.total_vat + line_vat).round_cents();
                    snapshot.total_gross = (snapshot.total_gross + line_gross).round_cents();
                    invoiced_service_ids.push(service_id);
                }
                "third_party_cost" => {
                    let Some(external_id) = line.external_invoice_id else {
                        continue;
                    };
                    if !line.billable_now || line.remaining_receivable_gross <= Decimal::ZERO {
                        continue;
                    }
                    let amount = line.remaining_receivable_gross;
                    line_items.push(json!({
                        "description": line.description,
                        "quantity": "1",
                        "unit": "invoice",
                        "unit_price": decimal_to_string(amount),
                        "vat_rate": "0",
                        "line_net": decimal_to_string(amount),
                        "line_vat": "0",
                        "line_gross": decimal_to_string(amount),
                        "is_cost_passthrough": true,
                        "source": "external_invoice",
                        "source_external_invoice_id": external_id,
                        "source_document_id": line.source_document_id,
                        "source_order_id": order_id,
                        "source_invoice_date": line.source_invoice_date,
                    }));
                    snapshot.total_net = (snapshot.total_net + amount).round_cents();
                    snapshot.total_gross = (snapshot.total_gross + amount).round_cents();
                    external_allocations.push((external_id, amount));
                }
                _ => {}
            }
        }
    }
    // A cancelled order's quote already brought them along.
    if !invoice_snapshot_has_package_overage(&snapshot) {
        let line_items = snapshot.line_items.as_array().cloned().unwrap_or_default();
        let with_overages = match build_invoice_snapshot_with_approved_package_overages_on(
            &mut transaction,
            patient_id,
            order_id,
            None,
            (
                snapshot.total_net,
                snapshot.total_vat,
                snapshot.total_gross,
                line_items,
            ),
        )
        .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        snapshot = InvoiceCreationSnapshot {
            allocations: snapshot.allocations,
            ..with_overages
        };
    }
    if snapshot.line_items.as_array().is_none_or(Vec::is_empty) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "nothing_to_invoice",
                "message": "Everything that accrued is already invoiced or not yet billable",
            })),
        )
            .into_response();
    }
    invoiced_service_ids.sort();
    invoiced_service_ids.dedup();
    // Order lines created with the former English catalogue texts are billed
    // with the German ones; the order lines themselves stay as created.
    crate::order_document_texts::germanize_legacy_catalog_lines(&mut snapshot.line_items);

    // The draft gets its invoice number when it is released.
    let payer =
        match payer::inherited_invoice_payer(&mut transaction, Some(order_id), patient_id).await {
            Ok(value) => value,
            Err(error) => return failed(error),
        };
    let invoice_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoices (
                quote_id, order_id, patient_id, invoice_type, status,
                total_net, total_vat, total_gross, line_items, notes, created_by
           ) VALUES ($1, $2, $3, 'final', 'draft', $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(invoice_quote_id)
    .bind(order_id)
    .bind(patient_id)
    .bind(snapshot.total_net)
    .bind(snapshot.total_vat)
    .bind(snapshot.total_gross)
    .bind(snapshot.line_items.clone())
    .bind(
        if locked
            .try_get::<Option<String>, _>("cancellation_reason")
            .unwrap_or_default()
            .as_deref()
            == Some(CONTRACT_TERMINATED_REASON)
        {
            FINAL_INVOICE_NOTE
        } else {
            CANCELLED_ORDER_FINAL_INVOICE_NOTE
        },
    )
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) if super::invoice_line_profile_conflict(&error).is_some() => {
            return super::invoice_line_profile_conflict(&error)
                .unwrap_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(
                StatusCode::CONFLICT,
                "Invoices of this order changed; reload and try again",
            );
        }
        Err(error) => return failed(error),
    };
    if let Err(error) =
        payer::store_invoice_payer(&mut transaction, invoice_id, &payer.record, None).await
    {
        return failed(error);
    }

    if let Some(quote_id) = invoice_quote_id {
        for allocation in &snapshot.allocations {
            if let Err(error) = sqlx::query(
                r#"INSERT INTO invoice_order_line_allocations (
                       invoice_id, quote_id, quote_line_index, order_leistung_id, quantity,
                       description_snapshot, unit_price_net_snapshot, vat_rate_snapshot,
                       amount_net_snapshot, amount_vat_snapshot, amount_gross_snapshot,
                       discount_percent_snapshot)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
            )
            .bind(invoice_id)
            .bind(quote_id)
            .bind(allocation.quote_line_index)
            .bind(allocation.order_leistung_id)
            .bind(allocation.quantity)
            .bind(&allocation.description)
            .bind(allocation.unit_price_net)
            .bind(allocation.vat_rate)
            .bind(allocation.amount_net)
            .bind(allocation.amount_vat)
            .bind(allocation.amount_gross)
            .bind(allocation.discount_percent)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(%error, %invoice_id, "insert termination final invoice allocation");
                return err(
                    StatusCode::CONFLICT,
                    "Invoice quantities changed; reload and try again",
                );
            }
        }
    }
    for (external_id, amount) in &external_allocations {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO external_invoice_patient_invoice_allocations
                  (external_invoice_id, patient_invoice_id, amount_gross, created_by, request_id)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(external_id)
        .bind(invoice_id)
        .bind(amount)
        .bind(auth.user_id)
        .bind(Uuid::new_v4())
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(%error, %invoice_id, %external_id, "reserve termination third-party cost");
            return err(
                StatusCode::CONFLICT,
                "A third-party invoice was billed by another draft; reload and try again",
            );
        }
    }
    if !snapshot.consumption_ids.is_empty()
        && let Err(response) =
            link_package_consumptions_tx(&mut transaction, invoice_id, &snapshot.consumption_ids)
                .await
    {
        return response;
    }
    // The draft reserves its services (its lines and allocations count as
    // billed); they become `invoiced` when the final invoice is released.
    if let Err(error) =
        sqlx::query("UPDATE order_termination_settlements SET final_invoice_id = $2 WHERE id = $1")
            .bind(settlement_id)
            .bind(invoice_id)
            .execute(&mut *transaction)
            .await
    {
        return failed(error);
    }

    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "create_termination_final_invoice",
        invoice_id,
        json!({
            "order_id": order_id,
            "patient_id": patient_id,
            "quote_id": invoice_quote_id,
            "termination_settlement_id": settlement_id,
            "service_line_count": invoiced_service_ids.len(),
            "external_invoice_count": external_allocations.len(),
            "total_gross": decimal_to_string(snapshot.total_gross),
        }),
    )
    .await
    {
        return failed(error);
    }
    if let Err(error) = transaction.commit().await {
        return failed(error);
    }
    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.created",
        invoice_id,
        json!({
            "invoice_number": null,
            "invoice_type": "final",
            "order_id": order_id,
            "patient_id": patient_id,
            "status": "draft",
            "termination_settlement_id": settlement_id,
        }),
    )
    .await;
    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(mut invoice)) => {
            invoice["idempotent_replay"] = json!(false);
            invoice["termination_settlement_id"] = json!(settlement_id);
            (StatusCode::CREATED, Json(invoice)).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

#[derive(Deserialize)]
struct SettleTerminationSettlementRequest {
    note: Option<String>,
    force: Option<bool>,
}

/// Close a termination settlement. Allowed when the live balance and the
/// uninvoiced amount are zero; `force` (with a note) records a write-off.
async fn settle_termination_settlement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    body: super::JsonBody<SettleTerminationSettlementRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match super::read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let patient_id = match load_settlement_patient(&state, order_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id).await {
        return response;
    }
    let force = body.force.unwrap_or(false);
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if note
        .as_ref()
        .is_some_and(|value| value.chars().count() > 1000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The settlement note cannot exceed 1000 characters",
        );
    }
    if force && note.as_ref().is_none_or(|value| value.chars().count() < 3) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A note of at least 3 characters is required to settle with an open balance",
        );
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %order_id, "settle termination settlement");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to settle termination settlement",
        )
    };
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => return failed(error),
    };
    let (settlement_id, status) = match sqlx::query(
        "SELECT id, status FROM order_termination_settlements WHERE order_id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => (
            row.try_get::<Uuid, _>("id").unwrap_or_default(),
            row.try_get::<String, _>("status").unwrap_or_default(),
        ),
        Ok(None) => {
            return err(StatusCode::NOT_FOUND, "Order has no termination settlement");
        }
        Err(error) => return failed(error),
    };
    if status == "settled" {
        return err(
            StatusCode::CONFLICT,
            "The termination settlement is already closed",
        );
    }
    let current = match compute_order_settlement(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error),
    };
    let balanced = current.is_balanced();
    if !balanced && !force {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "termination_settlement_not_balanced",
                "message": "Balance and uninvoiced amount must be zero; settle with force and a note to write off the difference",
                "current": current.amounts_json(),
            })),
        )
            .into_response();
    }
    let forced = !balanced;
    if let Err(error) = sqlx::query(
        r#"UPDATE order_termination_settlements
           SET status = 'settled',
               settled_at = now(),
               settled_by = $2,
               settlement_note = $3,
               settlement_forced = $4,
               settled_balance_gross = $5
           WHERE id = $1"#,
    )
    .bind(settlement_id)
    .bind(auth.user_id)
    .bind(&note)
    .bind(forced)
    .bind(current.balance_gross())
    .execute(&mut *transaction)
    .await
    {
        return failed(error);
    }
    let payload = json!({
        "termination_settlement_id": settlement_id,
        "forced": forced,
        "balance_gross": decimal_to_string(current.balance_gross()),
        "uninvoiced_gross": decimal_to_string(current.uninvoiced_gross()),
        "to_credit_gross": decimal_to_string(current.to_credit_gross()),
        "has_note": note.is_some(),
    });
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "settle_order_termination_settlement",
            Some(auth.user_id),
            "order",
            Some(order_id),
            payload.clone(),
        ),
    )
    .await
    {
        return failed(error);
    }
    if let Err(error) = transaction.commit().await {
        return failed(error);
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.termination_settlement_settled",
        order_id,
        payload,
    )
    .await;

    match load_order_settlement_payload(&state, order_id).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Order has no termination settlement"),
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gmed_domain::role::Role;

    #[test]
    fn money_tolerance_treats_sub_cent_differences_as_zero() {
        assert!(is_zero_money(Decimal::new(4, 3)));
        assert!(is_zero_money(Decimal::new(-9, 3)));
        assert!(!is_zero_money(Decimal::new(1, 2)));
        assert!(!is_zero_money(Decimal::new(-1, 2)));
    }

    #[test]
    fn settlement_role_matrix_matches_invoice_capabilities() {
        assert!(Role::Billing.can(Capability::InvoicesFinance));
        assert!(!Role::PatientManager.can(Capability::InvoicesFinance));
        assert!(!Role::Interpreter.can_any(&[Capability::OrdersView, Capability::InvoicesView]));
        // Every role that read settlements through `orders.view` also holds
        // `invoices.view`; the order-part readers do not.
        for role in [Role::PatientManager, Role::Billing, Role::CeoAssistant] {
            assert!(role.can(Capability::InvoicesView), "{role:?}");
        }
        for role in [Role::Concierge, Role::TeamleadInterpreter] {
            assert!(role.can(Capability::OrdersView), "{role:?}");
            assert!(!role.can(Capability::InvoicesView), "{role:?}");
        }
    }
}
