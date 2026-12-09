//! The basket of an order («Leistungskorb», client requirement 2026-12-01).
//!
//! During an order staff collect what was actually delivered, each with a
//! day or a period, like adding to a basket: interpreter hours on a day,
//! «Organisation der Behandlung» over a period, a concierge service. GMED's
//! paid outlays go in as they happen as a «Kostenübernahme»: a description of
//! the paid invoice (clinic, doctor, pharmacy …), the payment day if known,
//! the amount 1:1 without VAT (pass-through) and the PDF of the original
//! invoice. Every item can carry a note printed on the patient invoice. At the
//! end Billing reviews the basket, may give discounts and bills it on the
//! final (or an interim) invoice: plan is not done, the basket is the truth.
//!
//! A basket item is an order service (`order_leistungen`) inserted as
//! delivered (`basket_added_at`). It is a billing actual: it never changes the
//! terms the client signed (no signature reset, no new estimate). The basket
//! lists every delivered or approved service of the order, so the lines an
//! approved interpreter report or a completed visit added are reviewed there
//! too; only basket items change their day, quantity or amount here.
//!
//! A Kostenübernahme also files its supplier invoice (`external_invoices`,
//! linked to the line, received and unpaid: GMED records the payment in the
//! company settlements with its account), so the cost side and the rule that
//! a supplier invoice names its order service (2026-11-30) stay consistent.
//!
//! `patient_billable = false` (client addition 17:20) keeps an item as
//! information for the interpreter's pay and for statistics while the patient
//! is not invoiced for it, because another item covers it.

use axum::{
    Json,
    extract::{Extension, Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::{client_terms, coded_err, err, line_tax};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

/// Kind of a basket item: a catalogue service.
pub(crate) const KIND_SERVICE: &str = "service";
/// Kind of a basket item: a paid outlay re-billed 1:1 without VAT.
pub(crate) const KIND_KOSTENUEBERNAHME: &str = "kostenuebernahme";
/// What a Kostenübernahme paid: an invoice addressed to the patient.
pub(crate) const OUTLAY_PATIENT_INVOICE: &str = "patient_invoice";
/// What a Kostenübernahme paid: an invoice of GMED's subcontractor.
pub(crate) const OUTLAY_SUBCONTRACTOR: &str = "subcontractor";
/// Prefix of the description of a Kostenübernahme line (invoices are German).
pub(crate) const KOSTENUEBERNAHME_PREFIX: &str = "Kostenübernahme: ";
/// Longest invoice note, like every invoice line comment.
const NOTE_MAX_CHARS: usize = 300;
/// Error code: an active invoice already bills the item.
pub(crate) const BASKET_ITEM_INVOICED: &str = "basket_item_invoiced";
/// Error code: an amount, unit price or line total above 9.999.999.999,99 (QA T3-08).
const AMOUNT_OUT_OF_RANGE: &str = "basket_amount_out_of_range";
/// Error code: a catalogue service counted in whole pieces (rides, pieces,
/// appointments) was given a fractional quantity (QA T2-36).
const ORDER_SERVICE_WHOLE_QUANTITY: &str = "order_service_whole_quantity";

/// The service is on an active settlement invoice, draft included: the rule
/// invoices bill by (`final_delivery`). An advance asks for money ahead and
/// bills no delivery, an invoice credited in full gives the service back, so
/// neither keeps it out of the basket or out of Billing's queue.
pub(crate) const LINE_BILLED_SQL: &str = r#"(
    EXISTS (
        SELECT 1 FROM invoice_order_line_allocations allocation
        JOIN invoices invoice ON invoice.id = allocation.invoice_id
        WHERE allocation.order_leistung_id = line.id
          AND invoice.status <> 'cancelled'
          AND invoice.invoice_type <> 'advance'
          AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
    ) OR EXISTS (
        SELECT 1 FROM invoices invoice
        WHERE (invoice.order_id = line.order_id OR invoice.patient_id = line.patient_id)
          AND invoice.status <> 'cancelled'
          AND invoice.invoice_type <> 'advance'
          AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
          AND invoice.line_items @> jsonb_build_array(
              jsonb_build_object('source_order_leistung_id', line.id::text))
    )
)"#;

/// The quantity of the service active invoices bill, drafts included, read
/// like the invoiced quantity of an estimate line
/// (`quote_line_invoiced_quantities`): a credited line gives its quantity
/// back.
pub(crate) const LINE_BILLED_QUANTITY_SQL: &str = r#"COALESCE((
    SELECT SUM(billing.quantity)
    FROM invoice_service_billings billing
    JOIN invoices invoice ON invoice.id = billing.invoice_id
    WHERE billing.order_leistung_id = line.id
      AND billing.order_id = line.order_id
      AND billing.quantity > 0
      AND invoice.status <> 'cancelled'
      AND invoice.invoice_type <> 'advance'
      AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
      AND (billing.quote_line_index IS NULL
           OR NOT invoice_quote_line_credited(invoice.id, billing.quote_line_index))
), 0)"#;

/// The quantity still to bill. An interim from «Счета» may bill part of an
/// estimate line: the line is on an invoice and its rest is still open.
pub(crate) fn open_quantity(quantity: Decimal, on_invoice: bool, billed: Decimal) -> Decimal {
    if !on_invoice {
        quantity
    } else if billed > Decimal::ZERO && billed < quantity {
        quantity - billed
    } else {
        Decimal::ZERO
    }
}

/// The supplier invoice of a Kostenübernahme is approved or paid: the item
/// changes or goes only after that is undone in the incoming invoices.
const OUTLAY_SUPPLIER_INVOICE_SETTLED: &str = "basket_outlay_supplier_invoice_settled";

fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

#[derive(Deserialize)]
pub(super) struct CreateBasketItemRequest {
    /// Client request id: the same id twice adds the item once.
    #[serde(default)]
    request_id: Option<Uuid>,
    kind: String,
    // A catalogue service.
    #[serde(default)]
    agency_service_id: Option<Uuid>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    quantity: Option<Value>,
    #[serde(default)]
    unit_price: Option<Value>,
    #[serde(default)]
    service_date: Option<String>,
    #[serde(default)]
    service_date_to: Option<String>,
    // A Kostenübernahme.
    #[serde(default)]
    amount_gross: Option<Value>,
    #[serde(default)]
    paid_on: Option<String>,
    #[serde(default)]
    outlay_kind: Option<String>,
    /// The uploaded original invoice (`/invoices/import-document`).
    #[serde(default)]
    document_id: Option<Uuid>,
    #[serde(default)]
    supplier_name: Option<String>,
    /// Optional system provider (clinic, pharmacy, partner) for a Kostenübernahme.
    #[serde(default)]
    provider_id: Option<Uuid>,
    #[serde(default)]
    external_invoice_number: Option<String>,
    /// The date on the paid invoice; without it the payment day stands in.
    #[serde(default)]
    invoice_date: Option<String>,
    // Both.
    #[serde(default)]
    invoice_note: Option<String>,
    #[serde(default)]
    patient_billable: Option<bool>,
    #[serde(default)]
    not_billable_reason: Option<String>,
    /// Staff member who performed the work; default the author, explicit
    /// `null` records none.
    #[serde(default, deserialize_with = "double_option")]
    performed_by: Option<Option<Uuid>>,
}

#[derive(Deserialize)]
pub(super) struct UpdateBasketItemRequest {
    #[serde(default)]
    service_date: Option<String>,
    /// Explicit `null` ends the period (a single day again).
    #[serde(default, deserialize_with = "double_option")]
    service_date_to: Option<Option<String>>,
    #[serde(default)]
    quantity: Option<Value>,
    #[serde(default)]
    unit_price: Option<Value>,
    #[serde(default)]
    amount_gross: Option<Value>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    outlay_kind: Option<String>,
    #[serde(default)]
    discount_percent: Option<Value>,
    /// Explicit `null` removes the note.
    #[serde(default, deserialize_with = "double_option")]
    invoice_note: Option<Option<String>>,
    #[serde(default)]
    patient_billable: Option<bool>,
    #[serde(default, deserialize_with = "double_option")]
    not_billable_reason: Option<Option<String>>,
    /// Explicit `null` removes the performer.
    #[serde(default, deserialize_with = "double_option")]
    performed_by: Option<Option<Uuid>>,
    /// Explicit `null` unlinks the system provider on a Kostenübernahme.
    #[serde(default, deserialize_with = "double_option")]
    provider_id: Option<Option<Uuid>>,
    /// The original invoice of a Kostenübernahme added or replaced later
    /// (`/invoices/import-document`; QA 2026-12-08, T3-09).
    #[serde(default)]
    document_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct DeleteBasketItemRequest {
    reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct SplitBasketItemRequest {
    /// The quantity the patient is invoiced for; the item keeps it.
    quantity: Value,
    /// The rest: `open` (default) stays in the basket, `not_billable` is
    /// recorded as not billed to the patient.
    #[serde(default)]
    remainder: Option<String>,
    #[serde(default)]
    not_billable_reason: Option<String>,
}

/// Error code: more than the delivered quantity was to be billed.
pub(crate) const BASKET_QUANTITY_ABOVE_DELIVERED: &str = "basket_quantity_above_delivered";

/// Roles that fill and review the basket. Concierge keeps its receipt flow.
fn require_basket_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_any_role(&[Role::PatientManager, Role::Billing])
}

/// A quantity or an amount as the forms send it: a JSON number or a string
/// («1,5», «1.234,56»). `Ok(None)` when absent. Never negative, whichever way
/// it is sent: the dialog sends a number, and a negative unit price went
/// through to an issued invoice (QA 2026-12-08, T3-01).
fn decimal_input(value: Option<&Value>, subject: &str) -> Result<Option<Decimal>, String> {
    let invalid = || format!("Invalid {subject}");
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => money::parse_non_negative_amount(text)
            .map(Some)
            .ok_or_else(invalid),
        Some(Value::Number(number)) => number
            .to_string()
            .parse::<Decimal>()
            .ok()
            .filter(|amount| !amount.is_sign_negative())
            .map(Some)
            .ok_or_else(invalid),
        Some(_) => Err(invalid()),
    }
}

/// A quantity as the forms send it. Unlike an amount it has no thousands
/// groups: «1.255» is 1,255 units (hours with three decimals), not 1255.
pub(super) fn quantity_input(
    value: Option<&Value>,
    subject: &str,
) -> Result<Option<Decimal>, String> {
    if let Some(Value::String(text)) = value {
        let text = text.trim();
        if !text.contains(',') && text.matches('.').count() == 1 {
            return text
                .parse::<Decimal>()
                .ok()
                .filter(|quantity| !quantity.is_sign_negative())
                .map(Some)
                .ok_or_else(|| format!("Invalid {subject}"));
        }
    }
    decimal_input(value, subject)
}

fn parse_day(raw: Option<&str>, field: &str) -> Result<Option<NaiveDate>, String> {
    match raw.map(str::trim).filter(|raw| !raw.is_empty()) {
        None => Ok(None),
        Some(raw) => NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| format!("Invalid {field} (YYYY-MM-DD)")),
    }
}

/// The note printed on the invoice: trimmed, none when blank, ≤ 300 chars.
fn note_input(raw: Option<&str>, field: &str) -> Result<Option<String>, String> {
    // Stored like an invoice line comment (one line, no control characters),
    // so the invoice prints it as it is stored.
    crate::routes::invoices::line_comments::normalize_line_comment(raw)
        .map_err(|_| format!("{field} is longer than {NOTE_MAX_CHARS} characters"))
}

fn outlay_kind_input(raw: Option<&str>) -> Result<Option<&'static str>, &'static str> {
    match raw.map(str::trim).filter(|raw| !raw.is_empty()) {
        None => Ok(None),
        Some(OUTLAY_PATIENT_INVOICE) => Ok(Some(OUTLAY_PATIENT_INVOICE)),
        Some(OUTLAY_SUBCONTRACTOR) => Ok(Some(OUTLAY_SUBCONTRACTOR)),
        Some(_) => Err("outlay_kind must be patient_invoice or subcontractor"),
    }
}

/// The day and the optional end of a period: the day never ahead of today,
/// the end never before the day (it may lie ahead: a period still running).
fn period(
    day: Option<NaiveDate>,
    until: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<(NaiveDate, Option<NaiveDate>), &'static str> {
    let day = day.unwrap_or(today);
    if day > today {
        return Err("The service date cannot lie in the future");
    }
    match until {
        Some(until) if until < day => Err("The end of the period lies before its first day"),
        Some(until) if until == day => Ok((day, None)),
        until => Ok((day, until)),
    }
}

fn unprocessable(message: &str) -> axum::response::Response {
    err(StatusCode::UNPROCESSABLE_ENTITY, message)
}

fn failed(error: impl std::fmt::Display, context: &str) -> axum::response::Response {
    tracing::error!(error = %error, "{context}");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
}

fn maximum_amount() -> Decimal {
    Decimal::new(999_999_999_999, 2)
}

/// The amounts of one basket line as the invoice will bill it.
pub(crate) fn line_amounts(
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
    discount: Decimal,
    pass_through: bool,
) -> money::LineAmounts {
    money::line_amounts(
        quantity,
        unit_price,
        money::billed_vat_rate(pass_through, vat_rate),
        discount,
    )
}

#[derive(Default)]
struct Sums {
    net: Decimal,
    vat: Decimal,
    gross: Decimal,
}

impl Sums {
    fn add(&mut self, amounts: money::LineAmounts) {
        self.net += amounts.net;
        self.vat += amounts.vat;
        self.gross += amounts.gross;
    }

    fn json(&self) -> Value {
        json!({
            "net": money::money_string(self.net.round_cents()),
            "vat": money::money_string(self.vat.round_cents()),
            "gross": money::money_string(self.gross.round_cents()),
        })
    }
}

/// `GET /orders/{id}/basket`: the delivered and approved services of the
/// order not billed yet (cancelled, invoiced and waived ones are not), with
/// the sums: services net/VAT/gross, Kostenübernahme (0 % VAT) per kind, the
/// items the patient is not billed for («Intern») and the total.
pub(super) async fn list_basket(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    if let Err(response) = super::require_full_order_read(&auth) {
        return response;
    }
    match super::can_access_order_preparation(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let sql = format!(
        r#"SELECT line.id, line.description, line.quantity, line.unit_price_snapshot AS unit_price,
                  line.vat_rate_snapshot AS vat_rate, line.discount_percent, line.is_cost_passthrough,
                  line.status, line.service_date, line.service_date_to, line.invoice_note,
                  line.outlay_kind, line.patient_billable, line.not_billable_reason,
                  line.external_document_id, line.basket_added_at, line.basket_added_by,
                  line.agency_service_id, line.delivered_at, line.approved_at,
                  line.source_interpreter_report_id, line.source_medical_appointment_id,
                  line.source_service_group_id, UPPER(line.currency) AS currency,
                  COALESCE(NULLIF(BTRIM(line.agency_service_name_snapshot), ''), catalog.service_name) AS service_name,
                  COALESCE(line.agency_service_unit_label_snapshot, catalog.unit_label) AS unit_label,
                  profile.vat_category,
                  doc.original_filename AS document_filename,
                  doc.auto_name AS document_auto_name,
                  doc.mime_type AS document_mime_type,
                  added_by.name AS added_by_name,
                  line.performed_by, performer.name AS performed_by_name,
                  line.provider_id, provider.name AS provider_name,
                  {billed} AS on_invoice,
                  {billed_quantity} AS billed_quantity,
                  EXISTS (
                      SELECT 1 FROM quotes quote
                      WHERE quote.order_id = line.order_id
                        AND quote.status NOT IN ('superseded', 'rejected', 'expired')
                        AND quote.line_items @> jsonb_build_array(
                            jsonb_build_object('source_order_leistung_id', line.id::text))
                  ) AS quoted,
                  (SELECT external.id FROM external_invoices external
                    WHERE external.order_leistung_id = line.id AND external.status <> 'cancelled'
                    ORDER BY external.created_at LIMIT 1) AS external_invoice_id
           FROM order_leistungen line
           LEFT JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
           LEFT JOIN tax_profiles profile ON profile.id = line.tax_profile_id
           LEFT JOIN documents doc ON doc.id = line.external_document_id
           LEFT JOIN users added_by ON added_by.id = line.basket_added_by
           LEFT JOIN users performer ON performer.id = line.performed_by
           LEFT JOIN providers provider ON provider.id = line.provider_id
           WHERE line.order_id = $1
             AND line.status IN ('delivered', 'approved')
             AND line.billing_waived_at IS NULL
           ORDER BY COALESCE(line.service_date, (line.delivered_at AT TIME ZONE 'Europe/Berlin')::date),
                    line.created_at, line.id"#,
        billed = LINE_BILLED_SQL,
        billed_quantity = LINE_BILLED_QUANTITY_SQL,
    );
    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(order_id)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error, "list order basket"),
    };
    // The day the order was created: the dialogs warn about a day far before
    // it (QA 2026-12-08, T3-11), never refuse it (backdated outlays are real).
    let (order_currency, order_created_on) = match sqlx::query_as::<_, (String, NaiveDate)>(
        r#"SELECT UPPER(currency), (created_at AT TIME ZONE 'Europe/Berlin')::date
           FROM orders WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "load order currency for basket"),
    };
    let mut items = Vec::with_capacity(rows.len());
    let mut services = Sums::default();
    let mut outlays = Sums::default();
    let mut outlays_patient_invoice = Sums::default();
    let mut outlays_subcontractor = Sums::default();
    let mut internal = Sums::default();
    let mut currency = order_currency.clone();
    for row in rows {
        let quantity = row.try_get::<Decimal, _>("quantity").unwrap_or_default();
        let unit_price = row.try_get::<Decimal, _>("unit_price").unwrap_or_default();
        let vat_rate = row.try_get::<Decimal, _>("vat_rate").unwrap_or_default();
        let discount = row
            .try_get::<Decimal, _>("discount_percent")
            .unwrap_or_default();
        let pass_through = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
        let outlay_kind = row
            .try_get::<Option<String>, _>("outlay_kind")
            .unwrap_or_default();
        let amounts = line_amounts(quantity, unit_price, vat_rate, discount, pass_through);
        if let Ok(value) = row.try_get::<String, _>("currency") {
            currency = value;
        }
        let on_invoice = row.try_get::<bool, _>("on_invoice").unwrap_or(false);
        let billed_quantity = row
            .try_get::<Decimal, _>("billed_quantity")
            .unwrap_or_default();
        let open = open_quantity(quantity, on_invoice, billed_quantity);
        let open_amounts = line_amounts(open, unit_price, vat_rate, discount, pass_through);
        // The sums are what is still to bill: an item a draft invoice bills
        // counts only with its rest, like Billing's queue (QA 2026-12-08, T3-15).
        if !billable {
            internal.add(open_amounts);
        } else if pass_through {
            outlays.add(open_amounts);
            match outlay_kind.as_deref() {
                Some(OUTLAY_PATIENT_INVOICE) => outlays_patient_invoice.add(open_amounts),
                Some(OUTLAY_SUBCONTRACTOR) => outlays_subcontractor.add(open_amounts),
                _ => {}
            }
        } else {
            services.add(open_amounts);
        }
        let basket_added_at = row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("basket_added_at")
            .unwrap_or_default();
        let source = if basket_added_at.is_some() {
            "basket"
        } else if row
            .try_get::<Option<Uuid>, _>("source_interpreter_report_id")
            .unwrap_or_default()
            .is_some()
        {
            "interpreter_report"
        } else if row
            .try_get::<Option<Uuid>, _>("source_medical_appointment_id")
            .unwrap_or_default()
            .is_some()
            || row
                .try_get::<Option<Uuid>, _>("source_service_group_id")
                .unwrap_or_default()
                .is_some()
        {
            "appointment"
        } else {
            "order"
        };
        // A Kostenübernahme added without its payment day shows none, not
        // the day it was added (QA 2026-12-08, T3-10).
        let undated_outlay = pass_through && basket_added_at.is_some();
        let service_date = row
            .try_get::<Option<NaiveDate>, _>("service_date")
            .unwrap_or_default()
            .or_else(|| {
                if undated_outlay {
                    return None;
                }
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("delivered_at")
                    .unwrap_or_default()
                    .map(crate::app_time::date_of)
            });
        items.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "kind": if pass_through { KIND_KOSTENUEBERNAHME } else { KIND_SERVICE },
            "source": source,
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "description": row.try_get::<String, _>("description").unwrap_or_default(),
            "agency_service_id": row.try_get::<Option<Uuid>, _>("agency_service_id").unwrap_or_default(),
            "service_name": row.try_get::<Option<String>, _>("service_name").unwrap_or_default(),
            "unit_label": row.try_get::<Option<String>, _>("unit_label").unwrap_or_default(),
            "service_date": service_date.map(|day| day.to_string()),
            "service_date_to": row.try_get::<Option<NaiveDate>, _>("service_date_to").unwrap_or_default().map(|day| day.to_string()),
            "quantity": money::money_string(quantity.round_commercial(2)),
            "unit_price": money::money_string(unit_price),
            "discount_percent": money::money_string(discount),
            "vat_rate": money::money_string(money::billed_vat_rate(pass_through, vat_rate)),
            "vat_category": row.try_get::<Option<String>, _>("vat_category").unwrap_or_default(),
            "net": money::money_string(amounts.net),
            "vat": money::money_string(amounts.vat),
            "gross": money::money_string(amounts.gross),
            "is_cost_passthrough": pass_through,
            "outlay_kind": outlay_kind,
            "invoice_note": row.try_get::<Option<String>, _>("invoice_note").unwrap_or_default(),
            "patient_billable": billable,
            "not_billable_reason": row.try_get::<Option<String>, _>("not_billable_reason").unwrap_or_default(),
            "document_id": row.try_get::<Option<Uuid>, _>("external_document_id").unwrap_or_default(),
            "document_name": row.try_get::<Option<String>, _>("document_auto_name").unwrap_or_default()
                .or_else(|| row.try_get::<Option<String>, _>("document_filename").unwrap_or_default()),
            // The receipt's kind: a photo of a receipt is no «PDF» (QA T3-09).
            "document_mime_type": row.try_get::<Option<String>, _>("document_mime_type").unwrap_or_default(),
            "external_invoice_id": row.try_get::<Option<Uuid>, _>("external_invoice_id").unwrap_or_default(),
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
            "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
            "added_by": row.try_get::<Option<Uuid>, _>("basket_added_by").unwrap_or_default(),
            "performed_by": row.try_get::<Option<Uuid>, _>("performed_by").unwrap_or_default(),
            "performed_by_name": row.try_get::<Option<String>, _>("performed_by_name").unwrap_or_default(),
            "added_by_name": row.try_get::<Option<String>, _>("added_by_name").unwrap_or_default(),
            "added_at": basket_added_at,
            "on_invoice": on_invoice,
            "billed_quantity": money::money_string(billed_quantity.round_commercial(2)),
            "open_quantity": money::money_string(open.round_commercial(2)),
            "open_gross": money::money_string(open_amounts.gross),
            "quoted": row.try_get::<bool, _>("quoted").unwrap_or(false),
            // Day, quantity and amount change only on basket items; the note,
            // the discount and «not billed» on any item no invoice bills.
            "editable": !on_invoice,
            "basket_item": basket_added_at.is_some(),
        }));
    }

    // Completed billable concierge services («Бух», billing_status = 'ready')
    // linked to this order join the basket so Billing can invoice them in the
    // same patient invoice alongside medical services and Kostenübernahme.
    let concierge_vat_rate: Decimal = match sqlx::query_scalar::<_, Decimal>(
        r#"SELECT vat_rate
           FROM tax_profiles
           WHERE is_default AND is_active
             AND valid_from <= CURRENT_DATE
             AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)
           ORDER BY valid_from DESC
           LIMIT 1"#,
    )
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(rate)) => rate.round_commercial(2),
        Ok(None) => Decimal::from(19),
        Err(error) => return failed(error, "load default tax profile for basket"),
    };
    let concierge_rows = match sqlx::query(
        r#"SELECT cs.id, cs.title, cs.quantity, cs.unit_price, UPPER(cs.currency) AS currency,
                  cs.starts_at, cs.completed_at, cs.billing_notes, cs.assigned_concierge_id,
                  u.name AS assigned_concierge_name,
                  EXISTS (
                      SELECT 1
                      FROM invoice_concierge_service_lines link
                      JOIN invoices invoice ON invoice.id = link.invoice_id
                      WHERE link.concierge_service_id = cs.id
                        AND invoice.status <> 'cancelled'
                        AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                  ) AS on_invoice
           FROM concierge_services cs
           LEFT JOIN appointments a ON a.id = cs.appointment_id
           LEFT JOIN users u ON u.id = cs.assigned_concierge_id
           WHERE COALESCE(cs.order_id, a.order_id) = $1
             AND cs.billing_status = 'ready'
             AND cs.status <> 'cancelled'
             AND NOT EXISTS (
                 SELECT 1
                 FROM concierge_receipt_services crs
                 JOIN external_invoice_patient_invoice_allocations alloc
                   ON alloc.external_invoice_id = crs.external_invoice_id
                  AND alloc.reversed_at IS NULL
                 JOIN invoices inv ON inv.id = alloc.patient_invoice_id
                 WHERE crs.concierge_service_id = cs.id
                   AND inv.status <> 'cancelled'
                   AND NOT (inv.total_gross > 0 AND COALESCE(inv.credited_amount, 0) >= inv.total_gross)
             )
           ORDER BY COALESCE(cs.starts_at, cs.completed_at, cs.created_at), cs.id"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error, "list basket concierge services"),
    };
    // A ready service with no sale price waits for its manager: it is shown,
    // read-only, outside the sums and the billing queue (QA 2026-12-08, T7-21).
    let mut concierge_awaiting_price = Vec::new();
    for row in concierge_rows {
        let quantity = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ONE);
        let on_invoice = row.try_get::<bool, _>("on_invoice").unwrap_or(false);
        let item_currency = row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| order_currency.clone());
        let service_date = row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
            .unwrap_or_default()
            .or_else(|| {
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at")
                    .unwrap_or_default()
            })
            .map(crate::app_time::date_of);
        let Some(unit_price) = row
            .try_get::<Option<Decimal>, _>("unit_price")
            .unwrap_or_default()
            .filter(|price| *price > Decimal::ZERO)
        else {
            if !on_invoice {
                concierge_awaiting_price.push(json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "description": row.try_get::<String, _>("title").unwrap_or_default(),
                    "service_date": service_date.map(|d| d.format("%Y-%m-%d").to_string()),
                    "quantity": quantity.normalize().to_string(),
                    "currency": item_currency,
                    "performed_by_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
                    "state": "awaiting_price",
                }));
            }
            continue;
        };
        let currency_mismatch = item_currency != order_currency;
        let amounts = line_amounts(
            quantity,
            unit_price,
            concierge_vat_rate,
            Decimal::ZERO,
            false,
        );
        if !on_invoice && !currency_mismatch {
            services.add(amounts);
        }
        let title = row.try_get::<String, _>("title").unwrap_or_default();
        items.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "kind": KIND_SERVICE,
            "source": "concierge_service",
            "status": "delivered",
            "description": title,
            "agency_service_id": Option::<Uuid>::None,
            "service_name": Option::<String>::None,
            "unit_label": Option::<String>::None,
            "service_date": service_date.map(|d| d.format("%Y-%m-%d").to_string()),
            "service_date_to": Option::<String>::None,
            "quantity": quantity.normalize().to_string(),
            "unit_price": money::money_string(unit_price),
            "discount_percent": "0.00",
            "vat_rate": money::money_string(concierge_vat_rate),
            "vat_category": Option::<String>::None,
            "currency": item_currency,
            "currency_mismatch": currency_mismatch,
            "net": money::money_string(amounts.net),
            "vat": money::money_string(amounts.vat),
            "gross": money::money_string(amounts.gross),
            "is_cost_passthrough": false,
            "outlay_kind": Option::<String>::None,
            "invoice_note": row.try_get::<Option<String>, _>("billing_notes").unwrap_or_default(),
            "patient_billable": true,
            "not_billable_reason": Option::<String>::None,
            "document_id": Option::<Uuid>::None,
            "document_name": Option::<String>::None,
            "external_invoice_id": Option::<Uuid>::None,
            "provider_id": Option::<Uuid>::None,
            "provider_name": Option::<String>::None,
            "added_by": Option::<Uuid>::None,
            "performed_by": row.try_get::<Option<Uuid>, _>("assigned_concierge_id").unwrap_or_default(),
            "performed_by_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
            "added_by_name": Option::<String>::None,
            "added_at": Option::<chrono::DateTime<chrono::Utc>>::None,
            "on_invoice": on_invoice,
            "quoted": false,
            "editable": false,
            "basket_item": false,
        }));
    }

    // Posted Concierge receipts of the order, read-only and outside the sums
    // and the billing queue: Billing re-bills them from the receipt (owner
    // 2026-12-08, QA T7-19).
    let receipt_rows = match sqlx::query(
        r#"SELECT external.id, external.external_invoice_number,
                  COALESCE(external.invoice_date, receipt.expense_date) AS receipt_date,
                  COALESCE(NULLIF(BTRIM(service.title), ''), NULLIF(BTRIM(task.title), ''))
                      AS description,
                  COALESCE(NULLIF(BTRIM(receipt.vendor_name), ''), NULLIF(BTRIM(provider.name), ''),
                           external.supplier_name) AS vendor_name,
                  external.amount_gross, UPPER(external.currency) AS currency, external.paid_by,
                  service.id AS concierge_service_id,
                  receivable.remaining_receivable_gross, receivable.waived_receivable_gross,
                  receivable.order_service_billed, receivable.concierge_sale_billed,
                  rebilling.invoice_id AS rebilling_invoice_id,
                  rebilling.invoice_number AS rebilling_invoice_number,
                  rebilling.invoice_status AS rebilling_invoice_status,
                  sale.invoice_id AS sale_invoice_id,
                  sale.invoice_number AS sale_invoice_number,
                  sale.invoice_status AS sale_invoice_status
           FROM external_invoices external
           JOIN concierge_expense_submissions receipt
             ON receipt.id = external.source_concierge_expense_id
           LEFT JOIN tasks task ON task.id = receipt.task_id
           LEFT JOIN concierge_services service
             ON service.id = COALESCE(receipt.concierge_service_id, task.concierge_service_id)
           LEFT JOIN providers provider ON provider.id = external.provider_id
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = external.id
           LEFT JOIN LATERAL (
               SELECT invoice.id AS invoice_id, invoice.invoice_number,
                      invoice.status AS invoice_status
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
               WHERE allocation.external_invoice_id = external.id
                 AND allocation.reversed_at IS NULL
                 AND invoice.status <> 'cancelled'
               ORDER BY allocation.created_at DESC
               LIMIT 1
           ) rebilling ON true
           LEFT JOIN LATERAL (
               SELECT invoice.id AS invoice_id, invoice.invoice_number,
                      invoice.status AS invoice_status
               FROM invoice_concierge_service_lines link
               JOIN invoices invoice ON invoice.id = link.invoice_id
               WHERE link.concierge_service_id = service.id
                 AND invoice.status <> 'cancelled'
                 AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
               ORDER BY link.created_at DESC
               LIMIT 1
           ) sale ON true
           WHERE external.order_id = $1
             AND external.source_concierge_expense_id IS NOT NULL
             AND external.status <> 'cancelled'
           ORDER BY COALESCE(external.invoice_date, receipt.expense_date), external.created_at, external.id"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error, "list basket concierge receipts"),
    };
    let concierge_receipts = receipt_rows
        .iter()
        .map(|row| {
            let rebilling_invoice = row
                .try_get::<Option<Uuid>, _>("rebilling_invoice_id")
                .unwrap_or_default();
            let sale_billed = row
                .try_get::<bool, _>("concierge_sale_billed")
                .unwrap_or(false);
            let remaining = row
                .try_get::<Decimal, _>("remaining_receivable_gross")
                .unwrap_or_default();
            let waived = row
                .try_get::<Decimal, _>("waived_receivable_gross")
                .unwrap_or_default();
            let (receipt_state, prefix) = if rebilling_invoice.is_some() {
                ("on_patient_invoice", "rebilling")
            } else if sale_billed {
                ("billed_as_service", "sale")
            } else if row
                .try_get::<bool, _>("order_service_billed")
                .unwrap_or(false)
            {
                ("billed_as_service", "")
            } else if row.try_get::<String, _>("paid_by").unwrap_or_default() == "patient" {
                ("paid_by_patient", "")
            } else if remaining <= Decimal::ZERO && waived > Decimal::ZERO {
                ("not_rebilled", "")
            } else {
                ("awaiting_rebilling", "")
            };
            // The patient invoice that re-bills the receipt, or bills its
            // service at the sale price.
            let invoice_field = |name: &str| -> Option<String> {
                if prefix.is_empty() {
                    return None;
                }
                row.try_get::<Option<String>, _>(format!("{prefix}_invoice_{name}").as_str())
                    .unwrap_or_default()
            };
            let invoice_id = if prefix.is_empty() {
                None
            } else {
                row.try_get::<Option<Uuid>, _>(format!("{prefix}_invoice_id").as_str())
                    .unwrap_or_default()
            };
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "external_invoice_number": row.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
                "date": row.try_get::<Option<NaiveDate>, _>("receipt_date").unwrap_or_default().map(|day| day.to_string()),
                "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                "vendor_name": row.try_get::<Option<String>, _>("vendor_name").unwrap_or_default(),
                "amount_gross": money::money_string(row.try_get::<Decimal, _>("amount_gross").unwrap_or_default()),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
                "state": receipt_state,
                "invoice_id": invoice_id,
                "invoice_number": invoice_field("number"),
                "invoice_status": invoice_field("status"),
            })
        })
        .collect::<Vec<_>>();

    let total_gross = (services.gross + outlays.gross).round_cents();
    // The staff the «Ausgeführt von» picker offers, for those who fill the
    // basket.
    let staff = if require_basket_role(&auth).is_ok() {
        match sqlx::query(
            r#"SELECT id, name, role FROM users
               WHERE is_active AND role <> 'patient'
               ORDER BY name, id"#,
        )
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows
                .iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "name": row.try_get::<String, _>("name").unwrap_or_default(),
                        "role": row.try_get::<String, _>("role").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
            Err(error) => return failed(error, "list basket performers"),
        }
    } else {
        Vec::new()
    };
    Json(json!({
        "order_id": order_id,
        "currency": currency,
        "order_created_on": order_created_on.to_string(),
        "items": items,
        "concierge_receipts": concierge_receipts,
        "concierge_awaiting_price": concierge_awaiting_price,
        "staff": staff,
        "sums": {
            "services": services.json(),
            "kostenuebernahme": outlays.json(),
            "kostenuebernahme_patient_invoice": outlays_patient_invoice.json(),
            "kostenuebernahme_subcontractor": outlays_subcontractor.json(),
            "internal": internal.json(),
            "total_gross": money::money_string(total_gross),
        },
    }))
    .into_response()
}

/// The patient and currency of an order the basket may write to. Completed
/// orders still accept late outlays (Kostenübernahme) and delivered services
/// as clinic/lab invoices arrive months later; only cancelled orders stay
/// locked (settled by their termination).
async fn writable_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
) -> Result<(Uuid, String), axum::response::Response> {
    match super::can_access_order(state, auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(response) => return Err(response),
    }
    let row = sqlx::query(
        "SELECT patient_id, status, UPPER(currency) AS currency FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "load order for the basket"))?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if status == "cancelled" {
        return Err(super::order_closed_for_new_services());
    }
    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return Err(unprocessable("patient_required"));
    };
    Ok((
        patient_id,
        row.try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    ))
}

/// The basket item a client request id already added (idempotency), as the
/// first answer gave it: the item and the supplier invoice of an outlay.
async fn existing_request(
    state: &AppState,
    order_id: Uuid,
    reference: &str,
) -> Result<Option<Value>, axum::response::Response> {
    sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        r#"SELECT line.id,
                  (SELECT external.id FROM external_invoices external
                    WHERE external.order_leistung_id = line.id AND external.status <> 'cancelled'
                    ORDER BY external.created_at LIMIT 1)
           FROM order_leistungen line
           WHERE line.order_id = $1 AND line.client_reference = $2"#,
    )
    .bind(order_id)
    .bind(reference)
    .fetch_optional(&state.db)
    .await
    .map(|found| {
        found.map(|(id, external_invoice_id)| {
            json!({ "id": id, "external_invoice_id": external_invoice_id, "duplicate": true })
        })
    })
    .map_err(|error| failed(error, "check basket request id"))
}

/// Refuses a fractional quantity when `unit_label` counts whole pieces only
/// (`Stück`, `Fahrt`, `Termin` and their plural/RU/DE variants; QA T2-36).
fn check_whole_piece_quantity(
    unit_label: Option<&str>,
    quantity: Decimal,
) -> Result<(), axum::response::Response> {
    if !quantity.fract().is_zero()
        && unit_label.is_some_and(crate::order_document_texts::is_whole_piece_unit)
    {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            ORDER_SERVICE_WHOLE_QUANTITY,
            "This service is counted in whole units: enter a whole quantity",
        ));
    }
    Ok(())
}

/// Whether a Kostenübernahme basket edit may sync `external_invoices.source_document_id`:
/// always on open (`expected`/`received`) supplier invoices, when attaching the
/// first receipt to a settled invoice without one, or when already synced to
/// the same document. Replacing an existing receipt on an approved/paid
/// supplier invoice is refused so basket and accounting never diverge.
fn can_sync_outlay_supplier_receipt(
    invoice_status: &str,
    existing_document_id: Option<Uuid>,
    next_document_id: Option<Uuid>,
) -> bool {
    existing_document_id == next_document_id
        || matches!(invoice_status, "expected" | "received")
        || existing_document_id.is_none()
}

/// A catalogue service priced on `day`: price version, unit price, VAT rate,
/// the catalogue's tax profile, unit label and name.
struct CatalogPrice {
    price_version_id: Option<Uuid>,
    unit_price: Decimal,
    vat_rate: Decimal,
    tax_profile_id: Option<Uuid>,
    name: String,
    unit_label: String,
    currency: String,
}

async fn catalog_price(
    state: &AppState,
    agency_service_id: Uuid,
    day: NaiveDate,
) -> Result<Option<CatalogPrice>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT price.id AS price_version_id,
                  COALESCE(price.unit_price, catalog.unit_price) AS unit_price,
                  UPPER(COALESCE(price.currency, catalog.currency)) AS currency,
                  COALESCE(price.vat_rate, catalog.vat_rate) AS vat_rate,
                  catalog.tax_profile_id,
                  catalog.service_name,
                  catalog.unit_label
           FROM agency_service_catalog catalog
           LEFT JOIN LATERAL (
               SELECT version.id, version.unit_price, version.currency, version.vat_rate
               FROM agency_service_price_versions version
               WHERE version.agency_service_id = catalog.id
                 AND version.valid_from <= $2
                 AND (version.valid_to IS NULL OR version.valid_to >= $2)
               ORDER BY version.valid_from DESC, version.created_at DESC
               LIMIT 1
           ) price ON true
           WHERE catalog.id = $1
             AND catalog.is_active"#,
    )
    .bind(agency_service_id)
    .bind(day)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|row| CatalogPrice {
        price_version_id: row
            .try_get::<Option<Uuid>, _>("price_version_id")
            .unwrap_or_default(),
        unit_price: row.try_get::<Decimal, _>("unit_price").unwrap_or_default(),
        vat_rate: row.try_get::<Decimal, _>("vat_rate").unwrap_or_default(),
        tax_profile_id: row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default(),
        name: row.try_get::<String, _>("service_name").unwrap_or_default(),
        unit_label: row.try_get::<String, _>("unit_label").unwrap_or_default(),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    }))
}

/// The staff member named as performer: an active user who is no patient
/// account.
async fn check_performer(state: &AppState, user_id: Uuid) -> Result<(), axum::response::Response> {
    let staff = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND is_active AND role <> 'patient')",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "validate basket performer"))?;
    if staff {
        Ok(())
    } else {
        Err(unprocessable(
            "The performer must be an active staff member",
        ))
    }
}

/// The uploaded original invoice: a non-medical document of this patient and
/// order that is still there.
async fn check_document(
    state: &AppState,
    document_id: Uuid,
    patient_id: Uuid,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let valid = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM documents
               WHERE id = $1 AND patient_id = $2 AND order_id = $3
                 AND is_medical = false AND file_deleted_at IS NULL
                 AND status <> 'archived'
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "validate basket document"))?;
    if valid {
        Ok(())
    } else {
        Err(unprocessable(
            "The invoice document must belong to the same patient and order",
        ))
    }
}

/// `POST /orders/{id}/basket`: adds a delivered service or a Kostenübernahme.
pub(super) async fn create_basket_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    body: Result<Json<CreateBasketItemRequest>, JsonRejection>,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let (patient_id, order_currency) = match writable_order(&state, &auth, order_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reference = body.request_id.map(|id| format!("basket:{id}"));
    if let Some(reference) = reference.as_deref() {
        match existing_request(&state, order_id, reference).await {
            Ok(Some(existing)) => return (StatusCode::OK, Json(existing)).into_response(),
            Ok(None) => {}
            Err(response) => return response,
        }
    }
    let today = crate::app_time::today();
    let invoice_note = match note_input(body.invoice_note.as_deref(), "invoice_note") {
        Ok(value) => value,
        Err(message) => return unprocessable(&message),
    };
    let patient_billable = body.patient_billable.unwrap_or(true);
    let not_billable_reason = if patient_billable {
        None
    } else {
        match note_input(body.not_billable_reason.as_deref(), "not_billable_reason") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        }
    };

    let item = match body.kind.trim() {
        KIND_SERVICE => match service_item(&state, &body, today, &order_currency).await {
            Ok(item) => item,
            Err(response) => return response,
        },
        KIND_KOSTENUEBERNAHME => match outlay_item(&state, &body, today).await {
            Ok(item) => item,
            Err(response) => return response,
        },
        _ => return unprocessable("kind must be service or kostenuebernahme"),
    };
    if let Some(document_id) = item.document_id
        && let Err(response) = check_document(&state, document_id, patient_id, order_id).await
    {
        return response;
    }
    let performed_by = match body.performed_by {
        None => Some(auth.user_id),
        Some(chosen) => chosen,
    };
    if let Some(Some(chosen)) = body.performed_by
        && let Err(response) = check_performer(&state, chosen).await
    {
        return response;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket item"),
    };
    // The order row is locked and its terms read: a signed order keeps its
    // signature (a delivered fact is no change of the signed terms).
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket item"),
    };
    let profile = match line_tax::resolve(
        &mut tx,
        None,
        item.pass_through,
        item.catalog_tax_profile_id,
        item.vat_rate,
    )
    .await
    {
        Ok(Ok(profile)) => profile,
        Ok(Err(message)) => return unprocessable(message),
        Err(error) => return failed(error, "resolve the tax profile of a basket item"),
    };
    let (tax_profile_id, vat_source, vat_rate) = match profile {
        Some(profile) => (Some(profile.id), "tax_profile", profile.vat_rate),
        None if item.pass_through => (None, "manual", Decimal::ZERO),
        None if item.agency_service_id.is_some() => (None, "catalog", item.vat_rate),
        None => (None, "manual", item.vat_rate),
    };
    let inserted = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, agency_service_price_version_id,
               description, quantity, unit_price, currency, vat_rate,
               is_cost_passthrough, tax_profile_id, vat_source, external_document_id,
               client_reference, status, delivered_at, service_date, service_date_to,
               invoice_note, basket_added_by, basket_added_at, outlay_kind,
               patient_billable, not_billable_reason, performed_by, provider_id
           ) VALUES (
               $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
               'delivered', now(), $15, $16, $17, $18, now(), $19, $20, $21, $22, $23
           )
           ON CONFLICT (order_id, client_reference) DO NOTHING
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(item.agency_service_id)
    .bind(item.price_version_id)
    .bind(&item.description)
    .bind(item.quantity)
    .bind(item.unit_price)
    .bind(&order_currency)
    .bind(vat_rate)
    .bind(item.pass_through)
    .bind(tax_profile_id)
    .bind(vat_source)
    .bind(item.document_id)
    .bind(reference.as_deref())
    .bind(item.service_date)
    .bind(item.service_date_to)
    .bind(invoice_note.as_deref())
    .bind(auth.user_id)
    .bind(item.outlay_kind)
    .bind(patient_billable)
    .bind(not_billable_reason.as_deref())
    .bind(performed_by)
    .bind(item.provider_id)
    .fetch_optional(&mut *tx)
    .await;
    let line_id = match inserted {
        Ok(Some(id)) => id,
        Ok(None) => {
            // A concurrent request with the same id won.
            drop(tx);
            let existing = match reference.as_deref() {
                Some(reference) => existing_request(&state, order_id, reference)
                    .await
                    .ok()
                    .flatten(),
                None => None,
            };
            return (
                StatusCode::OK,
                Json(existing.unwrap_or_else(|| json!({ "id": null, "duplicate": true }))),
            )
                .into_response();
        }
        Err(error) => return failed(error, "insert basket item"),
    };

    let mut external_invoice_id = None;
    if item.pass_through {
        match insert_outlay_supplier_invoice(
            &mut tx,
            &auth,
            order_id,
            patient_id,
            line_id,
            &item,
            &order_currency,
        )
        .await
        {
            Ok(id) => external_invoice_id = Some(id),
            Err(response) => return response,
        }
    }
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total for a basket item");
    }
    if let Err(error) = client_terms::keep_signature_for_actual(
        &mut tx,
        order_id,
        &terms_before,
        Some(auth.user_id),
        line_id,
        "keep_order_client_signature_on_basket_item",
    )
    .await
    {
        return failed(error, "keep the order signature for a basket item");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "add_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "kind": if item.pass_through { KIND_KOSTENUEBERNAHME } else { KIND_SERVICE },
                "description": &item.description,
                "agency_service_id": item.agency_service_id,
                "quantity": item.quantity.to_string(),
                "unit_price": item.unit_price.to_string(),
                "vat_rate": vat_rate.to_string(),
                "service_date": item.service_date.map(|day| day.to_string()),
                "service_date_to": item.service_date_to.map(|day| day.to_string()),
                "outlay_kind": item.outlay_kind,
                "patient_billable": patient_billable,
                "performed_by": performed_by,
                "document_id": item.document_id,
                "provider_id": item.provider_id,
                "external_invoice_id": external_invoice_id,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket item");
    }
    if let Err(error) = tx.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &error,
            )
        {
            return response;
        }
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation())
        {
            return err(
                StatusCode::CONFLICT,
                "This invoice number or source document has already been imported",
            );
        }
        return failed(error, "commit basket item");
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_added",
        order_id,
        json!({
            "leistung_id": line_id,
            "description": &item.description,
            "is_cost_passthrough": item.pass_through,
            "basket": true,
        }),
    )
    .await;
    (
        StatusCode::CREATED,
        Json(json!({
            "id": line_id,
            "external_invoice_id": external_invoice_id,
            "signature_reset": false,
        })),
    )
        .into_response()
}

/// A basket item validated and priced, ready to insert.
struct NewItem {
    pass_through: bool,
    agency_service_id: Option<Uuid>,
    price_version_id: Option<Uuid>,
    catalog_tax_profile_id: Option<Uuid>,
    description: String,
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
    /// A service's day; a Kostenübernahme's payment day, none when not known
    /// (QA 2026-12-08, T3-10: an empty optional payment day became today).
    service_date: Option<NaiveDate>,
    service_date_to: Option<NaiveDate>,
    outlay_kind: Option<&'static str>,
    document_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    supplier_name: Option<String>,
    external_invoice_number: Option<String>,
    invoice_date: Option<NaiveDate>,
}

async fn service_item(
    state: &AppState,
    body: &CreateBasketItemRequest,
    today: NaiveDate,
    order_currency: &str,
) -> Result<NewItem, axum::response::Response> {
    let Some(agency_service_id) = body.agency_service_id else {
        return Err(unprocessable("Choose the catalogue service"));
    };
    if body.amount_gross.is_some() || body.outlay_kind.is_some() || body.provider_id.is_some() {
        return Err(unprocessable(
            "A service takes quantity and unit price, not an outlay amount or provider",
        ));
    }
    let day =
        parse_day(body.service_date.as_deref(), "service_date").map_err(|m| unprocessable(&m))?;
    let until = parse_day(body.service_date_to.as_deref(), "service_date_to")
        .map_err(|m| unprocessable(&m))?;
    let (service_date, service_date_to) = period(day, until, today).map_err(unprocessable)?;
    let quantity = quantity_input(body.quantity.as_ref(), "quantity")
        .map_err(|m| unprocessable(&m))?
        .unwrap_or(Decimal::ONE)
        .round_commercial(4);
    if quantity <= Decimal::ZERO || quantity > Decimal::new(1_000_000, 0) {
        return Err(unprocessable("Service quantity must be greater than zero"));
    }
    let catalog = match catalog_price(state, agency_service_id, service_date).await {
        Ok(Some(catalog)) => catalog,
        Ok(None) => {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "agency_service_no_active_price",
                "The catalogue service is not active",
            ));
        }
        Err(error) => return Err(failed(error, "price a basket service")),
    };
    if catalog.currency != order_currency {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "agency_service_currency_mismatch",
            "Agency service currency must match order currency",
        ));
    }
    check_whole_piece_quantity(Some(&catalog.unit_label), quantity)?;
    let unit_price = decimal_input(body.unit_price.as_ref(), "unit price")
        .map_err(|m| unprocessable(&m))?
        .unwrap_or(catalog.unit_price)
        .round_cents();
    if unit_price > maximum_amount() || quantity * unit_price > maximum_amount() {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            AMOUNT_OUT_OF_RANGE,
            "Service quantity or price is outside the supported amount range",
        ));
    }
    let description = body
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| catalog.name.trim().to_string());
    if description.is_empty() || description.chars().count() > 500 {
        return Err(unprocessable("Service description is required"));
    }
    Ok(NewItem {
        pass_through: false,
        agency_service_id: Some(agency_service_id),
        price_version_id: catalog.price_version_id,
        catalog_tax_profile_id: catalog.tax_profile_id,
        description,
        quantity,
        unit_price,
        vat_rate: catalog.vat_rate.round_commercial(2),
        service_date: Some(service_date),
        service_date_to,
        outlay_kind: None,
        document_id: None,
        provider_id: None,
        supplier_name: None,
        external_invoice_number: None,
        invoice_date: None,
    })
}

async fn load_provider_name(
    state: &AppState,
    provider_id: Uuid,
) -> Result<String, axum::response::Response> {
    let name = match sqlx::query_scalar::<_, String>("SELECT name FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(name)) => name,
        Ok(None) => return Err(unprocessable("Selected provider does not exist")),
        Err(error) => return Err(failed(error, "check provider for basket outlay")),
    };
    // A newly chosen provider takes new records only while active (QA
    // 2026-12-08, T3-17: the API accepted an archived one; the picker hides it).
    match crate::services::assignment_eligibility::provider_accepts_new_work(&state.db, provider_id)
        .await
    {
        Ok(Some(false)) => Err(unprocessable(
            crate::services::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
        )),
        Ok(_) => Ok(name),
        Err(error) => Err(failed(error, "check provider status for basket outlay")),
    }
}

async fn outlay_item(
    state: &AppState,
    body: &CreateBasketItemRequest,
    today: NaiveDate,
) -> Result<NewItem, axum::response::Response> {
    if body.agency_service_id.is_some() || body.unit_price.is_some() {
        return Err(unprocessable(
            "A Kostenübernahme has an individual amount, no catalogue price",
        ));
    }
    let what = body
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| unprocessable("Describe the paid invoice"))?;
    if what.chars().count() > 400 {
        return Err(unprocessable("The description is too long"));
    }
    let Some(outlay_kind) =
        outlay_kind_input(body.outlay_kind.as_deref()).map_err(unprocessable)?
    else {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outlay_kind_required",
            "Choose whether the patient's invoice or a subcontractor's invoice was paid",
        ));
    };
    let amount = decimal_input(body.amount_gross.as_ref(), "amount")
        .map_err(|m| unprocessable(&m))?
        .map(|amount| amount.round_cents())
        .filter(|amount| *amount > Decimal::ZERO)
        .ok_or_else(|| unprocessable("The amount must be greater than zero"))?;
    if amount > maximum_amount() {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            AMOUNT_OUT_OF_RANGE,
            "The amount is outside the supported range",
        ));
    }
    let paid_on = parse_day(body.paid_on.as_deref(), "paid_on").map_err(|m| unprocessable(&m))?;
    if paid_on.is_some_and(|day| day > today) {
        return Err(unprocessable("The payment date cannot lie in the future"));
    }
    let invoice_date =
        parse_day(body.invoice_date.as_deref(), "invoice_date").map_err(|m| unprocessable(&m))?;
    if invoice_date.is_some_and(|day| day > today) {
        return Err(unprocessable("The invoice date cannot lie in the future"));
    }
    let text =
        |value: &Option<String>, max: usize| -> Result<Option<String>, axum::response::Response> {
            match value
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                None => Ok(None),
                Some(text) if text.chars().count() > max => {
                    Err(unprocessable("A text field is too long"))
                }
                Some(text) => Ok(Some(text.to_string())),
            }
        };
    let mut supplier_name = text(&body.supplier_name, 500)?;
    if let Some(provider_id) = body.provider_id {
        let provider_name = load_provider_name(state, provider_id).await?;
        if supplier_name.is_none() {
            supplier_name = Some(provider_name);
        }
    }
    Ok(NewItem {
        pass_through: true,
        agency_service_id: None,
        price_version_id: None,
        catalog_tax_profile_id: None,
        description: format!("{KOSTENUEBERNAHME_PREFIX}{what}"),
        quantity: Decimal::ONE,
        unit_price: amount,
        vat_rate: Decimal::ZERO,
        service_date: paid_on,
        service_date_to: None,
        outlay_kind: Some(outlay_kind),
        document_id: body.document_id,
        provider_id: body.provider_id,
        supplier_name,
        external_invoice_number: text(&body.external_invoice_number, 120)?,
        invoice_date,
    })
}

/// The supplier invoice of a Kostenübernahme: the paid invoice at the same
/// amount without VAT, linked to the line, with its PDF; received and not
/// paid yet in the books (the payment goes through the company settlements).
#[allow(clippy::too_many_arguments)]
async fn insert_outlay_supplier_invoice(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Uuid,
    line_id: Uuid,
    item: &NewItem,
    currency: &str,
) -> Result<Uuid, axum::response::Response> {
    let number = item
        .external_invoice_number
        .clone()
        .unwrap_or_else(|| format!("KU-{}", &line_id.simple().to_string()[..12]));
    let what = item
        .description
        .strip_prefix(KOSTENUEBERNAHME_PREFIX)
        .unwrap_or(&item.description)
        .to_string();
    let supplier = item
        .supplier_name
        .clone()
        .unwrap_or_else(|| what.chars().take(500).collect::<String>());
    let invoice_date = item.invoice_date.or_else(|| {
        item.service_date
            .filter(|day| *day <= crate::app_time::today())
    });
    let id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, order_leistung_id, provider_id,
               external_invoice_number, invoice_date,
               amount_net, amount_vat, amount_gross, currency, status, paid_by,
               service_delivered, notes, received_at, created_by, source_document_id,
               supplier_name
           ) VALUES (
               $1, $2, $3, $4, $5, $6, $7, 0, $7, $8, 'received', 'unpaid',
               true, $9, now(), $10, $11, $12
           )
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(line_id)
    .bind(item.provider_id)
    .bind(&number)
    .bind(invoice_date)
    .bind(item.unit_price)
    .bind(currency)
    .bind(format!(
        "Kostenübernahme ({}): {what}",
        match item.outlay_kind {
            Some(OUTLAY_SUBCONTRACTOR) => "Subunternehmer",
            _ => "Rechnung des Patienten, von GMED bezahlt",
        }
    ))
    .bind(auth.user_id)
    .bind(item.document_id)
    .bind(supplier)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation())
        {
            return err(
                StatusCode::CONFLICT,
                "This invoice number or source document has already been imported",
            );
        }
        failed(error, "insert Kostenübernahme supplier invoice")
    })?;
    match crate::routes::invoices::sync_external_invoice_accounting_entries_tx(
        tx,
        id,
        Some(auth.user_id),
    )
    .await
    {
        Ok(None) => {}
        Ok(Some(available)) => {
            return Err(
                crate::routes::company_financial_accounts::cash_account_insufficient_balance(
                    available,
                ),
            );
        }
        Err(error) => {
            return Err(failed(
                error,
                "sync Kostenübernahme supplier invoice ledger",
            ));
        }
    }
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "create_external_invoice",
            Some(auth.user_id),
            "order",
            Some(order_id),
            json!({
                "external_invoice_id": id,
                "external_invoice_number": number,
                "order_leistung_id": line_id,
                "provider_id": item.provider_id,
                "source_document_id": item.document_id,
                "status": "received",
                "paid_by": "unpaid",
                "service_delivered": true,
                "amount_gross": item.unit_price.to_string(),
                "origin": "order_basket",
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit Kostenübernahme supplier invoice"))?;
    Ok(id)
}

/// The line as an edit reads it, locked.
struct CurrentLine {
    status: String,
    pass_through: bool,
    basket_item: bool,
    billed: bool,
    billed_quantity: Decimal,
    waived: bool,
    quantity: Decimal,
    unit_price: Decimal,
    discount: Decimal,
    service_date: Option<NaiveDate>,
    service_date_to: Option<NaiveDate>,
    invoice_note: Option<String>,
    outlay_kind: Option<String>,
    patient_billable: bool,
    not_billable_reason: Option<String>,
    description: String,
    performed_by: Option<Uuid>,
    provider_id: Option<Uuid>,
    document_id: Option<Uuid>,
    unit_label: Option<String>,
    /// An open estimate line bills it: its terms are the estimate's.
    quoted: bool,
}

async fn lock_line(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    line_id: Uuid,
) -> Result<CurrentLine, axum::response::Response> {
    let sql = format!(
        r#"SELECT line.status, line.is_cost_passthrough, line.basket_added_at IS NOT NULL AS basket_item,
                  line.billing_waived_at IS NOT NULL AS waived,
                  line.quantity, line.unit_price, line.discount_percent,
                  line.service_date, line.service_date_to, line.invoice_note, line.outlay_kind,
                  line.patient_billable, line.not_billable_reason, line.description,
                  line.performed_by, line.provider_id, line.external_document_id,
                  COALESCE(line.agency_service_unit_label_snapshot, catalog.unit_label) AS unit_label,
                  EXISTS (
                      SELECT 1 FROM quotes quote
                      WHERE quote.order_id = line.order_id
                        AND quote.status NOT IN ('superseded', 'rejected', 'expired')
                        AND quote.line_items @> jsonb_build_array(
                            jsonb_build_object('source_order_leistung_id', line.id::text))
                  ) AS quoted,
                  {billed} AS billed,
                  {billed_quantity} AS billed_quantity
           FROM order_leistungen line
           LEFT JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
           WHERE line.id = $1 AND line.order_id = $2
           FOR UPDATE OF line"#,
        billed = LINE_BILLED_SQL,
        billed_quantity = LINE_BILLED_QUANTITY_SQL,
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(line_id)
        .bind(order_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| failed(error, "lock basket line"))?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Order service not found"));
    };
    Ok(CurrentLine {
        status: row.try_get("status").unwrap_or_default(),
        pass_through: row.try_get("is_cost_passthrough").unwrap_or(false),
        basket_item: row.try_get("basket_item").unwrap_or(false),
        billed: row.try_get("billed").unwrap_or(false),
        billed_quantity: row.try_get("billed_quantity").unwrap_or_default(),
        waived: row.try_get("waived").unwrap_or(false),
        quantity: row.try_get("quantity").unwrap_or_default(),
        unit_price: row.try_get("unit_price").unwrap_or_default(),
        discount: row.try_get("discount_percent").unwrap_or_default(),
        service_date: row.try_get("service_date").unwrap_or_default(),
        service_date_to: row.try_get("service_date_to").unwrap_or_default(),
        invoice_note: row.try_get("invoice_note").unwrap_or_default(),
        outlay_kind: row.try_get("outlay_kind").unwrap_or_default(),
        patient_billable: row.try_get("patient_billable").unwrap_or(true),
        not_billable_reason: row.try_get("not_billable_reason").unwrap_or_default(),
        description: row.try_get("description").unwrap_or_default(),
        performed_by: row.try_get("performed_by").unwrap_or_default(),
        provider_id: row.try_get("provider_id").unwrap_or_default(),
        document_id: row.try_get("external_document_id").unwrap_or_default(),
        unit_label: row.try_get("unit_label").unwrap_or_default(),
        quoted: row.try_get("quoted").unwrap_or(false),
    })
}

/// 409 for an item an invoice bills (draft included) or that is no longer
/// open in the basket.
fn ensure_open(line: &CurrentLine) -> Result<(), axum::response::Response> {
    if line.status == "invoiced"
        || line.billed
        || line.billed_quantity > Decimal::ZERO
        || line.waived
    {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({
                "error": BASKET_ITEM_INVOICED,
                "message": "An invoice already bills this item: it stays as billed",
            })),
        )
            .into_response());
    }
    if !matches!(line.status.as_str(), "delivered" | "approved") {
        return Err(err(
            StatusCode::CONFLICT,
            "Only a delivered or approved service is in the basket",
        ));
    }
    Ok(())
}

/// Error code: a patient invoice bills the outlay of this supplier invoice.
const OUTLAY_SUPPLIER_INVOICE_BILLED: &str = "basket_outlay_supplier_invoice_billed";
/// Error code: a basket outlay and its supplier invoice go together, in the
/// basket (also refused for its order service, `cancel_leistung`).
const OUTLAY_CANCEL_IN_BASKET: &str = "basket_outlay_cancel_in_basket";

/// Why the supplier invoice of a Kostenübernahme may not leave its line
/// (cancelled, or moved to another service) in the order's incoming
/// invoices; `None` when it may. QA 2026-12-08, T3-03: cancelled there in one
/// click, the patient kept paying a billed pass-through cost GMED no longer
/// booked, and an open basket outlay stayed billable with no supplier
/// invoice (an amount edit filed none either). While an active invoice bills
/// the outlay (a draft too), the invoice is undone first; an open basket
/// outlay is removed in the basket, which cancels both together.
pub(super) async fn outlay_supplier_invoice_leave_refusal(
    db: &sqlx::PgPool,
    line_id: Uuid,
) -> Result<Option<axum::response::Response>, sqlx::Error> {
    let sql = format!(
        r#"SELECT line.is_cost_passthrough, line.status,
                  line.basket_added_at IS NOT NULL AS basket_item,
                  {billed} AS billed
           FROM order_leistungen line
           WHERE line.id = $1"#,
        billed = LINE_BILLED_SQL,
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(line_id)
        .fetch_optional(db)
        .await?
    else {
        return Ok(None);
    };
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if !row
        .try_get::<bool, _>("is_cost_passthrough")
        .unwrap_or(false)
        || status == "cancelled"
    {
        return Ok(None);
    }
    if row.try_get::<bool, _>("billed").unwrap_or(false) {
        return Ok(Some(coded_err(
            StatusCode::CONFLICT,
            OUTLAY_SUPPLIER_INVOICE_BILLED,
            "A patient invoice bills the outlay of this supplier invoice: remove it from the draft or credit the invoice first",
        )));
    }
    if row.try_get::<bool, _>("basket_item").unwrap_or(false)
        && matches!(status.as_str(), "delivered" | "approved")
    {
        return Ok(Some(coded_err(
            StatusCode::CONFLICT,
            OUTLAY_CANCEL_IN_BASKET,
            "A Kostenübernahme is removed in the order basket, together with its supplier invoice",
        )));
    }
    Ok(None)
}

/// `PATCH /orders/{id}/basket/{lid}`: the day or period, quantity, price or
/// amount of a basket item; the invoice note, the discount and «not billed to
/// the patient» of any item no invoice bills yet.
pub(super) async fn update_basket_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, line_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<UpdateBasketItemRequest>, JsonRejection>,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let changes_terms = body.service_date.is_some()
        || body.service_date_to.is_some()
        || body.quantity.is_some()
        || body.unit_price.is_some()
        || body.amount_gross.is_some()
        || body.description.is_some()
        || body.outlay_kind.is_some()
        || body.provider_id.is_some()
        || body.document_id.is_some();
    let patient_id = match writable_order(&state, &auth, order_id).await {
        Ok((patient_id, _)) => patient_id,
        Err(response) => return response,
    };
    if let Some(document_id) = body.document_id
        && let Err(response) = check_document(&state, document_id, patient_id, order_id).await
    {
        return response;
    }
    let today = crate::app_time::today();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket edit"),
    };
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket edit"),
    };
    let current = match lock_line(&mut tx, order_id, line_id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    if let Err(response) = ensure_open(&current) {
        return response;
    }
    if changes_terms && !current.basket_item {
        return err(
            StatusCode::CONFLICT,
            "Day, quantity and amount change only on items added through the basket",
        );
    }

    if body.document_id.is_some() && !current.pass_through {
        return unprocessable("Only a Kostenübernahme carries the original invoice");
    }

    // Day and period. The payment day of a Kostenübernahme is optional: a
    // blank one clears it, and an unknown one stays unknown instead of
    // becoming today on any edit (QA 2026-12-08, T3-10).
    let clears_day = current.pass_through
        && body
            .service_date
            .as_deref()
            .is_some_and(|raw| raw.trim().is_empty());
    let day = match parse_day(body.service_date.as_deref(), "service_date") {
        Ok(Some(day)) => Some(day),
        Ok(None) if clears_day => None,
        Ok(None) => current.service_date,
        Err(message) => return unprocessable(&message),
    };
    let until = match &body.service_date_to {
        None => current.service_date_to,
        Some(raw) => match parse_day(raw.as_deref(), "service_date_to") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        },
    };
    let (service_date, service_date_to) = if current.basket_item {
        if current.pass_through && day.is_none() && until.is_none() {
            (None, None)
        } else {
            match period(day, until, today) {
                Ok((day, until)) => (Some(day), until),
                Err(message) => return unprocessable(message),
            }
        }
    } else {
        (current.service_date, current.service_date_to)
    };
    let document_id = body.document_id.or(current.document_id);
    // Quantity and price; a Kostenübernahme has one unit at its amount.
    let mut quantity = current.quantity;
    let mut unit_price = current.unit_price;
    if current.pass_through {
        if body.quantity.is_some() || body.unit_price.is_some() {
            return unprocessable("A Kostenübernahme changes its amount, not quantity or price");
        }
        match decimal_input(body.amount_gross.as_ref(), "amount") {
            Ok(Some(amount))
                if amount.round_cents() > Decimal::ZERO && amount <= maximum_amount() =>
            {
                unit_price = amount.round_cents();
                quantity = Decimal::ONE;
            }
            Ok(Some(_)) => return unprocessable("The amount must be greater than zero"),
            Ok(None) => {}
            Err(message) => return unprocessable(&message),
        }
    } else {
        if body.amount_gross.is_some() || body.outlay_kind.is_some() {
            return unprocessable("A service changes quantity and price, not an outlay amount");
        }
        match quantity_input(body.quantity.as_ref(), "quantity") {
            Ok(Some(value)) if value > Decimal::ZERO && value <= Decimal::new(1_000_000, 0) => {
                let next_quantity = value.round_commercial(4);
                if next_quantity != current.quantity
                    && let Err(response) =
                        check_whole_piece_quantity(current.unit_label.as_deref(), next_quantity)
                {
                    return response;
                }
                quantity = next_quantity;
            }
            Ok(Some(_)) => return unprocessable("Service quantity must be greater than zero"),
            Ok(None) => {}
            Err(message) => return unprocessable(&message),
        }
        match decimal_input(body.unit_price.as_ref(), "unit price") {
            Ok(Some(value)) if value <= maximum_amount() => unit_price = value.round_cents(),
            Ok(Some(_)) => {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    AMOUNT_OUT_OF_RANGE,
                    "The unit price is outside the supported range",
                );
            }
            Ok(None) => {}
            Err(message) => return unprocessable(&message),
        }
        if quantity * unit_price > maximum_amount() {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                AMOUNT_OUT_OF_RANGE,
                "Service quantity or price is outside the supported amount range",
            );
        }
    }
    let discount = match body.discount_percent.as_ref() {
        None => current.discount,
        Some(value) => match money::discount_percent_input(Some(value)) {
            Ok(value) => value,
            Err(message) => return unprocessable(message),
        },
    };
    if current.pass_through && discount > Decimal::ZERO {
        return unprocessable("A pass-through cost cannot have a discount");
    }
    // A service an estimate line bills keeps the estimate's terms; its
    // discount changes with a new estimate version (signed terms).
    if current.quoted && discount != current.discount {
        return coded_err(
            StatusCode::CONFLICT,
            "basket_item_quoted_terms",
            "An estimate line bills this service: change its discount in the order services",
        );
    }
    let invoice_note = match &body.invoice_note {
        None => current.invoice_note.clone(),
        Some(raw) => match note_input(raw.as_deref(), "invoice_note") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        },
    };
    let outlay_kind = match body.outlay_kind.as_deref() {
        None => current.outlay_kind.clone(),
        Some(raw) => match outlay_kind_input(Some(raw)) {
            Ok(Some(kind)) => Some(kind.to_string()),
            Ok(None) => {
                return unprocessable("outlay_kind must be patient_invoice or subcontractor");
            }
            Err(message) => return unprocessable(message),
        },
    };
    let description = match body.description.as_deref().map(str::trim) {
        None => current.description.clone(),
        Some("") => return unprocessable("Service description is required"),
        Some(text) if text.chars().count() > 400 => {
            return unprocessable("The description is too long");
        }
        Some(text) if current.pass_through => format!("{KOSTENUEBERNAHME_PREFIX}{text}"),
        Some(text) => text.to_string(),
    };
    let performed_by = match body.performed_by {
        None => current.performed_by,
        Some(None) => None,
        Some(Some(user_id)) if Some(user_id) != current.performed_by => {
            if let Err(response) = check_performer(&state, user_id).await {
                return response;
            }
            Some(user_id)
        }
        Some(Some(user_id)) => Some(user_id),
    };
    // The supplier named on the supplier invoice: the new provider, or after
    // an unlink the description of the paid invoice, as when the outlay was
    // added without a provider. Unlinked, it kept the old provider's name
    // (QA 2026-12-08, T3-02).
    let (provider_id, supplier_name_for_invoice) = match body.provider_id {
        None => (current.provider_id, None),
        Some(_) if !current.pass_through => {
            return unprocessable("Only a Kostenübernahme links to a provider");
        }
        Some(None) if current.provider_id.is_some() => {
            let what = description
                .strip_prefix(KOSTENUEBERNAHME_PREFIX)
                .unwrap_or(&description);
            (None, Some(what.chars().take(500).collect::<String>()))
        }
        Some(None) => (None, None),
        Some(Some(pid)) if Some(pid) != current.provider_id => {
            let name = match load_provider_name(&state, pid).await {
                Ok(name) => name,
                Err(response) => return response,
            };
            (Some(pid), Some(name))
        }
        Some(Some(pid)) => (Some(pid), None),
    };
    let patient_billable = body.patient_billable.unwrap_or(current.patient_billable);
    let not_billable_reason = if patient_billable {
        None
    } else {
        match &body.not_billable_reason {
            None => current.not_billable_reason.clone(),
            Some(raw) => match note_input(raw.as_deref(), "not_billable_reason") {
                Ok(value) => value,
                Err(message) => return unprocessable(&message),
            },
        }
    };

    // The line and its supplier invoice guard each other's provider: two
    // triggers refuse a pair of different providers, whichever row changes
    // first. A switch from one provider to another therefore detaches the
    // invoice first; the update further down attaches the new provider.
    if current.pass_through
        && provider_id.is_some()
        && current.provider_id.is_some()
        && provider_id != current.provider_id
    {
        let settled = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1 FROM external_invoices
                   WHERE order_leistung_id = $1
                     AND status NOT IN ('expected', 'received', 'cancelled')
               )"#,
        )
        .bind(line_id)
        .fetch_one(&mut *tx)
        .await;
        match settled {
            Ok(false) => {}
            Ok(true) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    OUTLAY_SUPPLIER_INVOICE_SETTLED,
                    "The supplier invoice of this outlay is already approved or paid: change its provider there first",
                );
            }
            Err(error) => return failed(error, "check Kostenübernahme supplier invoice"),
        }
        if let Err(error) = sqlx::query(
            r#"UPDATE external_invoices
               SET provider_id = NULL
               WHERE order_leistung_id = $1 AND provider_id IS NOT NULL"#,
        )
        .bind(line_id)
        .execute(&mut *tx)
        .await
        {
            return failed(error, "detach Kostenübernahme supplier invoice provider");
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE order_leistungen
           SET service_date = $2, service_date_to = $3, quantity = $4, unit_price = $5,
               discount_percent = $6, invoice_note = $7, outlay_kind = $8,
               patient_billable = $9, not_billable_reason = $10, description = $11,
               performed_by = $12, provider_id = $13, external_document_id = $14
           WHERE id = $1"#,
    )
    .bind(line_id)
    .bind(service_date)
    .bind(service_date_to)
    .bind(quantity)
    .bind(unit_price)
    .bind(discount)
    .bind(invoice_note.as_deref())
    .bind(outlay_kind.as_deref())
    .bind(patient_billable)
    .bind(not_billable_reason.as_deref())
    .bind(&description)
    .bind(performed_by)
    .bind(provider_id)
    .bind(document_id)
    .execute(&mut *tx)
    .await
    {
        return failed(error, "update basket item");
    }
    // The supplier invoice keeps the payment day as its date when it had no
    // date of its own (it stood in for it at filing), while it is open: the
    // amount followed, the date did not (QA 2026-12-08, T3-06).
    if current.pass_through
        && service_date != current.service_date
        && let Err(error) = sqlx::query(
            r#"UPDATE external_invoices
               SET invoice_date = $2
               WHERE order_leistung_id = $1
                 AND status IN ('expected', 'received')
                 AND invoice_date IS NOT DISTINCT FROM $3"#,
        )
        .bind(line_id)
        .bind(service_date)
        .bind(current.service_date)
        .execute(&mut *tx)
        .await
    {
        return failed(error, "move the Kostenübernahme supplier invoice date");
    }
    // A receipt added or replaced later is the open supplier invoice's
    // source document too, and the first one of a settled invoice without one.
    // Replacing an existing receipt on an already approved or paid supplier
    // invoice is refused so the basket line and accounting never diverge.
    if current.pass_through && document_id != current.document_id {
        let externals = match sqlx::query_as::<_, (Uuid, String, Option<Uuid>)>(
            r#"SELECT id, status, source_document_id
               FROM external_invoices
               WHERE order_leistung_id = $1 AND status <> 'cancelled'
               FOR UPDATE"#,
        )
        .bind(line_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                return failed(error, "load Kostenübernahme supplier invoice for receipt");
            }
        };
        for (external_id, status, existing_document_id) in externals {
            if !can_sync_outlay_supplier_receipt(&status, existing_document_id, document_id) {
                return coded_err(
                    StatusCode::CONFLICT,
                    OUTLAY_SUPPLIER_INVOICE_SETTLED,
                    "The supplier invoice of this outlay is already approved or paid: its receipt can no longer be replaced here",
                );
            }
            if existing_document_id == document_id {
                continue;
            }
            let moved = sqlx::query(
                r#"UPDATE external_invoices
                   SET source_document_id = $2
                   WHERE id = $1
                     AND status <> 'cancelled'
                     AND (status IN ('expected', 'received') OR source_document_id IS NULL)"#,
            )
            .bind(external_id)
            .bind(document_id)
            .execute(&mut *tx)
            .await;
            match moved {
                Ok(result) if result.rows_affected() == 1 => {}
                Ok(_) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        OUTLAY_SUPPLIER_INVOICE_SETTLED,
                        "The supplier invoice of this outlay is already approved or paid: its receipt can no longer be replaced here",
                    );
                }
                Err(error) => {
                    if error
                        .as_database_error()
                        .is_some_and(|error| error.is_unique_violation())
                    {
                        return err(
                            StatusCode::CONFLICT,
                            "This invoice number or source document has already been imported",
                        );
                    }
                    return failed(error, "attach the Kostenübernahme receipt");
                }
            }
        }
    }
    // The supplier invoice of a Kostenübernahme follows its amount and linked
    // provider while nothing was paid or approved on it.
    if current.pass_through
        && (unit_price != current.unit_price || provider_id != current.provider_id)
    {
        let open = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT id FROM external_invoices
               WHERE order_leistung_id = $1 AND status <> 'cancelled'"#,
        )
        .bind(line_id)
        .fetch_all(&mut *tx)
        .await;
        let ids = match open {
            Ok(ids) => ids,
            Err(error) => return failed(error, "load Kostenübernahme supplier invoice"),
        };
        for external_id in ids {
            let updated = sqlx::query(
                r#"UPDATE external_invoices
                   SET amount_net = $2, amount_vat = 0, amount_gross = $2,
                       provider_id = $3,
                       supplier_name = COALESCE($4, supplier_name)
                   WHERE id = $1 AND status IN ('expected', 'received')"#,
            )
            .bind(external_id)
            .bind(unit_price)
            .bind(provider_id)
            .bind(supplier_name_for_invoice.as_deref())
            .execute(&mut *tx)
            .await;
            match updated {
                Ok(result) if result.rows_affected() == 1 => {}
                Ok(_) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        OUTLAY_SUPPLIER_INVOICE_SETTLED,
                        "The supplier invoice of this outlay is already approved or paid: change its amount there first",
                    );
                }
                Err(error) => return failed(error, "update Kostenübernahme supplier invoice"),
            }
            match crate::routes::invoices::sync_external_invoice_accounting_entries_tx(
                &mut tx,
                external_id,
                Some(auth.user_id),
            )
            .await
            {
                Ok(None) => {}
                Ok(Some(available)) => {
                    return crate::routes::company_financial_accounts::cash_account_insufficient_balance(available);
                }
                Err(error) => return failed(error, "sync Kostenübernahme supplier invoice ledger"),
            }
        }
    }
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total after a basket edit");
    }
    if let Err(error) = client_terms::keep_signature_for_actual(
        &mut tx,
        order_id,
        &terms_before,
        Some(auth.user_id),
        line_id,
        "keep_order_client_signature_on_basket_item",
    )
    .await
    {
        return failed(error, "keep the order signature for a basket edit");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "update_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "previous": {
                    "service_date": current.service_date.map(|day| day.to_string()),
                    "service_date_to": current.service_date_to.map(|day| day.to_string()),
                    "quantity": current.quantity.to_string(),
                    "unit_price": current.unit_price.to_string(),
                    "discount_percent": current.discount.to_string(),
                    "invoice_note": current.invoice_note,
                    "outlay_kind": current.outlay_kind,
                    "patient_billable": current.patient_billable,
                    "not_billable_reason": current.not_billable_reason,
                    "description": current.description,
                    "performed_by": current.performed_by,
                    "provider_id": current.provider_id,
                    "document_id": current.document_id,
                },
                "service_date": service_date.map(|day| day.to_string()),
                "service_date_to": service_date_to.map(|day| day.to_string()),
                "quantity": quantity.to_string(),
                "unit_price": unit_price.to_string(),
                "discount_percent": discount.to_string(),
                "invoice_note": invoice_note,
                "outlay_kind": outlay_kind,
                "patient_billable": patient_billable,
                "not_billable_reason": not_billable_reason,
                "description": description,
                "performed_by": performed_by,
                // A provider switch is traceable (QA 2026-12-08, T3-07).
                "provider_id": provider_id,
                "document_id": document_id,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket edit");
    }
    if let Err(error) = tx.commit().await {
        return failed(error, "commit basket edit");
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.updated",
        order_id,
        json!({ "action": "update_order_basket_item", "leistung_id": line_id }),
    )
    .await;
    Json(json!({ "id": line_id, "signature_reset": false })).into_response()
}

/// `DELETE /orders/{id}/basket/{lid}`: cancels a basket item no invoice bills
/// (with a reason, like the cancel route); a Kostenübernahme also cancels its
/// supplier invoice while nothing was paid or allocated on it.
pub(super) async fn delete_basket_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, line_id)): Path<(Uuid, Uuid)>,
    body: Option<Json<DeleteBasketItemRequest>>,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let reason = body
        .as_ref()
        .and_then(|Json(body)| body.reason.as_deref())
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .unwrap_or("Aus dem Leistungskorb entfernt")
        .to_string();
    if !crate::routes::invoices::service_reversal::is_valid_reason(&reason) {
        return unprocessable("A cancellation reason of 3 to 1000 characters is required");
    }
    if let Err(response) = writable_order(&state, &auth, order_id).await {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket delete"),
    };
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket delete"),
    };
    let current = match lock_line(&mut tx, order_id, line_id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    if let Err(response) = ensure_open(&current) {
        return response;
    }
    if !current.basket_item {
        return err(
            StatusCode::CONFLICT,
            "Only an item added through the basket is removed here; cancel other services in the order services",
        );
    }
    let externals = match sqlx::query(
        r#"SELECT id, status FROM external_invoices
           WHERE order_leistung_id = $1 AND status <> 'cancelled'
           FOR UPDATE"#,
    )
    .bind(line_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error, "load basket supplier invoices"),
    };
    let mut cancelled_external = Vec::new();
    for row in externals {
        let external_id: Uuid = row.try_get("id").unwrap_or_default();
        let status: String = row.try_get("status").unwrap_or_default();
        if status == "paid" {
            return coded_err(
                StatusCode::CONFLICT,
                OUTLAY_SUPPLIER_INVOICE_SETTLED,
                "The supplier invoice of this outlay is paid: reverse the payment first",
            );
        }
        match super::external_invoice_active_allocation_count(&mut *tx, external_id).await {
            Ok(0) => {}
            Ok(_) => {
                return err(
                    StatusCode::CONFLICT,
                    super::EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION,
                );
            }
            Err(error) => return failed(error, "count basket supplier invoice allocations"),
        }
        if let Err(error) =
            sqlx::query("UPDATE external_invoices SET status = 'cancelled' WHERE id = $1")
                .bind(external_id)
                .execute(&mut *tx)
                .await
        {
            tracing::warn!(error = %error, %external_id, "cancel basket supplier invoice");
            return coded_err(
                StatusCode::CONFLICT,
                OUTLAY_SUPPLIER_INVOICE_SETTLED,
                "The supplier invoice of this outlay has payments: reverse them first",
            );
        }
        match crate::routes::invoices::sync_external_invoice_accounting_entries_tx(
            &mut tx,
            external_id,
            Some(auth.user_id),
        )
        .await
        {
            Ok(None) => {}
            Ok(Some(available)) => {
                return crate::routes::company_financial_accounts::cash_account_insufficient_balance(available);
            }
            Err(error) => return failed(error, "sync cancelled basket supplier invoice"),
        }
        cancelled_external.push(external_id);
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = $3
           WHERE id = $1"#,
    )
    .bind(line_id)
    .bind(auth.user_id)
    .bind(&reason)
    .execute(&mut *tx)
    .await
    {
        return failed(error, "cancel basket item");
    }
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total after a basket delete");
    }
    if let Err(error) = client_terms::keep_signature_for_actual(
        &mut tx,
        order_id,
        &terms_before,
        Some(auth.user_id),
        line_id,
        "keep_order_client_signature_on_basket_item",
    )
    .await
    {
        return failed(error, "keep the order signature for a basket delete");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "cancel_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "previous_status": current.status,
                "reason": reason,
                "cancelled_external_invoice_ids": cancelled_external,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket delete");
    }
    if let Err(error) = tx.commit().await {
        return failed(error, "commit basket delete");
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.updated",
        order_id,
        json!({ "action": "cancel_order_basket_item", "leistung_id": line_id }),
    )
    .await;
    Json(json!({ "id": line_id, "status": "cancelled" })).into_response()
}

/// `POST /orders/{id}/basket/{lid}/split`: the patient is invoiced only part
/// of a delivered quantity (client 2026-12-01: 5 h reported and paid, 4 h
/// billed). The item keeps the billed quantity; the rest becomes an item of
/// its own on the same service, day and performer, open or recorded as not
/// billed. The interpreter report and its pay data stay untouched: the rest
/// names the line it was split from, so the report's hours count once.
pub(super) async fn split_basket_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, line_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<SplitBasketItemRequest>, JsonRejection>,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let billed = match quantity_input(Some(&body.quantity), "quantity") {
        Ok(Some(value)) if value > Decimal::ZERO => value.round_commercial(4),
        Ok(_) => return unprocessable("The billed quantity must be greater than zero"),
        Err(message) => return unprocessable(&message),
    };
    let remainder_billable = match body.remainder.as_deref().map(str::trim) {
        None | Some("") | Some("open") => true,
        Some("not_billable") => false,
        Some(_) => return unprocessable("remainder must be open or not_billable"),
    };
    let reason = if remainder_billable {
        None
    } else {
        match note_input(body.not_billable_reason.as_deref(), "not_billable_reason") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        }
    };
    if let Err(response) = writable_order(&state, &auth, order_id).await {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket split"),
    };
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket split"),
    };
    let current = match lock_line(&mut tx, order_id, line_id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    if let Err(response) = ensure_open(&current) {
        return response;
    }
    if !current.patient_billable {
        return err(
            StatusCode::CONFLICT,
            "The item is recorded as not billed to the patient",
        );
    }
    if current.pass_through {
        return unprocessable("A Kostenübernahme is billed at its amount, not in parts");
    }
    if let Err(response) = check_whole_piece_quantity(current.unit_label.as_deref(), billed) {
        return response;
    }
    if billed > current.quantity {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            BASKET_QUANTITY_ABOVE_DELIVERED,
            "The billed quantity is above the delivered quantity",
        );
    }
    if billed == current.quantity {
        return Json(json!({ "id": line_id, "remainder_id": null })).into_response();
    }
    let rest = current.quantity - billed;
    if let Err(error) = sqlx::query("UPDATE order_leistungen SET quantity = $2 WHERE id = $1")
        .bind(line_id)
        .bind(billed)
        .execute(&mut *tx)
        .await
    {
        return failed(error, "reduce basket item to the billed quantity");
    }
    // The rest: the same service, terms, day (the visit's day for a report or
    // visit line), performer and basket marker; no report or visit link of
    // its own (those stay unique on the billed line).
    let remainder = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, agency_service_price_version_id,
               description, quantity, unit_price, currency, vat_rate, discount_percent,
               is_cost_passthrough, tax_profile_id, vat_source, provider_id, doctor_id, notes,
               status, delivered_at, approved_at, approved_by,
               service_date, service_date_to, invoice_note, basket_added_by, basket_added_at,
               performed_by, patient_billable, not_billable_reason, split_from_leistung_id
           )
           SELECT parent.order_id, parent.patient_id, parent.agency_service_id,
                  parent.agency_service_price_version_id, parent.description, $2,
                  parent.unit_price, parent.currency, parent.vat_rate, parent.discount_percent,
                  false, parent.tax_profile_id, parent.vat_source, parent.provider_id,
                  parent.doctor_id, parent.notes,
                  parent.status, COALESCE(parent.delivered_at, now()), parent.approved_at,
                  parent.approved_by,
                  COALESCE(
                      parent.service_date,
                      (SELECT visit.date FROM interpreter_reports report
                         JOIN appointments visit ON visit.id = report.appointment_id
                        WHERE report.id = parent.source_interpreter_report_id),
                      (SELECT visit.date FROM appointments visit
                        WHERE visit.id = parent.source_medical_appointment_id),
                      (parent.delivered_at AT TIME ZONE 'Europe/Berlin')::date
                  ),
                  parent.service_date_to, parent.invoice_note, parent.basket_added_by,
                  parent.basket_added_at, parent.performed_by, $3, $4,
                  COALESCE(parent.split_from_leistung_id, parent.id)
           FROM order_leistungen parent
           WHERE parent.id = $1
           RETURNING id"#,
    )
    .bind(line_id)
    .bind(rest)
    .bind(remainder_billable)
    .bind(reason.as_deref())
    .fetch_one(&mut *tx)
    .await;
    let remainder_id = match remainder {
        Ok(id) => id,
        Err(error) => return failed(error, "insert the rest of a split basket item"),
    };
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total after a basket split");
    }
    if let Err(error) = client_terms::keep_signature_for_actual(
        &mut tx,
        order_id,
        &terms_before,
        Some(auth.user_id),
        line_id,
        "keep_order_client_signature_on_basket_item",
    )
    .await
    {
        return failed(error, "keep the order signature for a basket split");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "split_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "previous_quantity": current.quantity.to_string(),
                "billed_quantity": billed.to_string(),
                "remainder_id": remainder_id,
                "remainder_quantity": rest.to_string(),
                "remainder_patient_billable": remainder_billable,
                "remainder_not_billable_reason": reason,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket split");
    }
    if let Err(error) = tx.commit().await {
        return failed(error, "commit basket split");
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.updated",
        order_id,
        json!({ "action": "split_order_basket_item", "leistung_id": line_id }),
    )
    .await;
    Json(json!({ "id": line_id, "remainder_id": remainder_id })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_period_ends_on_or_after_its_day_and_starts_no_later_than_today() {
        let today = day("2026-12-01");
        assert_eq!(
            period(Some(day("2026-11-30")), Some(day("2026-12-08")), today),
            Ok((day("2026-11-30"), Some(day("2026-12-08"))))
        );
        assert_eq!(
            period(Some(day("2026-11-30")), Some(day("2026-11-30")), today),
            Ok((day("2026-11-30"), None))
        );
        assert!(period(Some(day("2026-11-30")), Some(day("2026-11-29")), today).is_err());
        assert!(period(Some(day("2026-12-02")), None, today).is_err());
        assert_eq!(period(None, None, today), Ok((today, None)));
    }

    #[test]
    fn amounts_read_numbers_and_german_text() {
        assert_eq!(
            decimal_input(Some(&json!("1.234,56")), "amount").unwrap(),
            Some(Decimal::new(123_456, 2))
        );
        assert_eq!(
            decimal_input(Some(&json!(2.5)), "quantity").unwrap(),
            Some(Decimal::new(25, 1))
        );
        assert_eq!(decimal_input(Some(&json!("")), "quantity").unwrap(), None);
        assert!(decimal_input(Some(&json!("-3")), "quantity").is_err());
        // A number is as little negative as a text (QA T3-01).
        assert!(decimal_input(Some(&json!(-25)), "unit price").is_err());
        assert!(decimal_input(Some(&json!(-0.01)), "unit price").is_err());
        assert_eq!(
            decimal_input(Some(&json!(0)), "unit price").unwrap(),
            Some(Decimal::ZERO)
        );
        // A quantity has no thousands groups (an amount has).
        assert_eq!(
            quantity_input(Some(&json!("1.255")), "quantity").unwrap(),
            Some(Decimal::new(1255, 3))
        );
        assert_eq!(
            quantity_input(Some(&json!("0.125")), "quantity").unwrap(),
            Some(Decimal::new(125, 3))
        );
        assert_eq!(
            quantity_input(Some(&json!("1,5")), "quantity").unwrap(),
            Some(Decimal::new(15, 1))
        );
        assert!(quantity_input(Some(&json!("-1.5")), "quantity").is_err());
    }

    #[test]
    fn a_note_is_trimmed_and_limited() {
        assert_eq!(note_input(Some("  "), "note").unwrap(), None);
        assert_eq!(
            note_input(Some(" Apotheke "), "note").unwrap(),
            Some("Apotheke".to_string())
        );
        assert!(note_input(Some(&"x".repeat(301)), "note").is_err());
    }

    #[test]
    fn whole_piece_units_reject_fractional_quantities_in_the_basket() {
        for unit in [
            "Stück",
            "pro stück",
            "pcs",
            "piece",
            "pieces",
            "Fahrt",
            "Fahrten",
            "ride",
            "rides",
            "trip",
            "trips",
            "transfer",
            "поездки",
            "Termin",
            "Termine",
            "appointment",
            "appointments",
            "приёмы",
        ] {
            let err = check_whole_piece_quantity(Some(unit), Decimal::new(15, 1)).unwrap_err();
            assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY, "{unit}");
            assert!(
                check_whole_piece_quantity(Some(unit), Decimal::new(20000, 4)).is_ok(),
                "{unit} must accept whole 2.0000"
            );
        }
        for unit in [
            Some("hour"),
            Some("day"),
            Some("unit"),
            Some("package"),
            Some("Paket"),
            Some("Pauschale"),
            Some("Sitzung"),
            None,
        ] {
            assert!(
                check_whole_piece_quantity(unit, Decimal::new(15, 1)).is_ok(),
                "{unit:?} must allow fractional 1.5"
            );
        }
    }

    #[test]
    fn outlay_receipt_sync_refuses_replacing_a_settled_invoices_existing_receipt() {
        let doc_a = Uuid::new_v4();
        let doc_b = Uuid::new_v4();
        // Open supplier invoices can add or replace receipts.
        assert!(can_sync_outlay_supplier_receipt(
            "expected",
            None,
            Some(doc_a)
        ));
        assert!(can_sync_outlay_supplier_receipt(
            "received",
            Some(doc_a),
            Some(doc_b)
        ));
        // A settled invoice without a receipt may still attach its first receipt.
        assert!(can_sync_outlay_supplier_receipt(
            "approved",
            None,
            Some(doc_a)
        ));
        assert!(can_sync_outlay_supplier_receipt("paid", None, Some(doc_a)));
        // Already synced to the same document is a no-op.
        assert!(can_sync_outlay_supplier_receipt(
            "paid",
            Some(doc_a),
            Some(doc_a)
        ));
        // Settled invoices with an existing receipt refuse replacement to avoid divergence.
        assert!(!can_sync_outlay_supplier_receipt(
            "approved",
            Some(doc_a),
            Some(doc_b)
        ));
        assert!(!can_sync_outlay_supplier_receipt(
            "paid",
            Some(doc_a),
            Some(doc_b)
        ));
    }
}
