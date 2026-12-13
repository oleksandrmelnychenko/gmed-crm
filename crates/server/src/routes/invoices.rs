use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Path, Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{delete, get, post, put},
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use printpdf::{
    Color, Mm, Op, PaintMode, PdfDocument, PdfFontHandle, PdfPage, PdfWarnMsg, Point, Pt, Rect,
    Rgb, WindingOrder,
};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::Deserialize;
use serde_json::{Number as JsonNumber, Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::pdf_text::{
    add_onest_pdf_fonts, onest_cap_height_mm, onest_descender_mm, onest_text_width_mm,
    pdf_text_save_options, unicode_cap_height_mm, unicode_descender_mm, unicode_show_text_op,
    unicode_text_width_mm, wrap_onest_chars, wrap_onest_text, wrap_unicode_text,
};
use crate::routes::me::resolve_self_patient_id;
use crate::services::patient_pdf_brand::{
    PatientPdfBrand, append_company_chrome, append_company_chrome_onest,
    append_company_chrome_with_side_column, append_company_chrome_with_side_column_onest,
    append_din5008_fold_marks,
};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub(crate) mod advance_application;
mod advance_rows;
pub(crate) mod advance_settlement;
mod closing_final;
mod concierge_lines;
mod correction_einvoice;
mod counterparty;
mod credit_note_pdf;
pub(crate) mod credit_notes;
mod credit_transfers;
mod document;
mod document_terms;
mod drafts;
mod dunning_blocks;
mod dunning_letters;
pub(crate) mod final_delivery;
mod final_preview;
pub(crate) mod ledger_text;
pub(crate) mod line_comments;
pub(crate) mod line_dates;
pub(crate) mod line_terms;
pub(crate) mod online_payment;
mod patient_notices;
pub mod payer;
pub(crate) mod rebilling_waivers;
mod release;
pub(crate) use release::payment_term_days_from;
pub(crate) mod service_reversal;
mod stored_documents;
mod storno;
pub(crate) mod termination_settlements;
mod zugferd;

pub(crate) use zugferd::line_exemption_reason;

/// A JSON body the handler reads only after its permission check (QA D-45):
/// a role without the right gets 403 even for an empty or malformed body; an
/// allowed role keeps axum's own rejection (422/400/415).
pub(crate) type JsonBody<T> = Result<Json<T>, axum::extract::rejection::JsonRejection>;

#[allow(clippy::result_large_err)]
pub(crate) fn read_json_body<T>(body: JsonBody<T>) -> Result<T, axum::response::Response> {
    crate::routes::company_financial_accounts::read_body(body)
}

const INVOICE_PDF_PAGE_WIDTH_MM: f32 = 210.0;
const INVOICE_PDF_PAGE_HEIGHT_MM: f32 = 297.0;
const INVOICE_PDF_LEFT_MARGIN_MM: f32 = 18.0;
const INVOICE_PDF_RIGHT_MARGIN_MM: f32 = 18.0;
const INVOICE_PDF_TOP_MARGIN_MM: f32 = 34.5;
const INVOICE_PDF_CONTENT_BOTTOM_MM: f32 = 31.5;
const INVOICE_PDF_HEADER_REFERENCE_Y_MM: f32 = 278.0;
const INVOICE_PDF_HEADER_RULE_Y_MM: f32 = 274.5;
const INVOICE_PDF_FOOTER_RULE_Y_MM: f32 = 21.5;
const INVOICE_PDF_FOOTER_CONTENT_TOP_MM: f32 = 18.8;
/// Bank details and tax registration: the right footer column.
const INVOICE_PDF_FOOTER_SIDE_X_MM: f32 = 118.0;
/// The page counter sits in the header above «Dokument-Nr.», leaving the
/// footer its rows.
const INVOICE_PDF_PAGE_COUNTER_Y_MM: f32 = 282.5;
const INVOICE_PDF_HEADER_LOGO_TOP_MM: f32 = 284.5;
const INVOICE_PDF_HEADER_LOGO_HEIGHT_MM: f32 = 7.0;
const INVOICE_PDF_CELL_PAD_X_MM: f32 = 1.5;
const INVOICE_PDF_CONTENT_WIDTH_MM: f32 =
    INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_LEFT_MARGIN_MM - INVOICE_PDF_RIGHT_MARGIN_MM;
const AUTO_DUNNING_CHECK_INTERVAL_SECS: u64 = 60 * 60;
const DEFAULT_AUTO_DUNNING_SECOND_DELAY_DAYS: i64 = 14;
const DEFAULT_AUTO_DUNNING_COLLECTIONS_DELAY_DAYS: i64 = 28;
/// Days after the due date before the first automatic reminder
/// (`auto_dunning_grace_days`).
const DEFAULT_AUTO_DUNNING_GRACE_DAYS: i64 = 7;

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(termination_settlements::router())
        .merge(rebilling_waivers::router())
        .route("/me/invoices", get(list_my_invoices))
        .route("/me/invoices/{invoice_id}", get(get_my_invoice))
        .route(
            "/me/invoices/{invoice_id}/payments",
            get(list_my_invoice_payments),
        )
        .route(
            "/me/invoices/{invoice_id}/credit-notes",
            get(list_my_invoice_credit_notes),
        )
        .route(
            "/me/invoices/{invoice_id}/credit-notes/{credit_note_id}/pdf",
            get(credit_note_pdf::download_my_credit_note_pdf),
        )
        .route(
            "/me/invoices/{invoice_id}/refunds",
            get(list_my_invoice_refunds),
        )
        .route(
            "/me/invoices/{invoice_id}/storno/pdf",
            get(credit_note_pdf::download_my_storno_pdf),
        )
        .route(
            "/me/invoices/{invoice_id}/pdf",
            get(download_my_invoice_pdf),
        )
        .route(
            "/me/invoices/{invoice_id}/dunning",
            get(list_my_dunning_letters),
        )
        .route(
            "/me/invoices/{invoice_id}/dunning/{dunning_event_id}/pdf",
            get(download_my_dunning_letter),
        )
        .route("/invoices/accounting-ledger", get(get_accounting_ledger))
        .route(
            "/invoices/accounting-ledger/export",
            get(export_accounting_ledger),
        )
        .route(
            "/invoices/issuer-tax-registration",
            get(get_issuer_tax_registration),
        )
        .route(
            "/invoices/recipients/directory",
            get(counterparty::search_recipient_directory),
        )
        .route(
            "/invoices",
            get(list_invoices).post(counterparty::create_counterparty_invoice),
        )
        .route(
            "/invoices/{invoice_id}",
            get(get_invoice).delete(drafts::discard_invoice_draft),
        )
        .route(
            "/invoices/{invoice_id}/draft",
            get(drafts::get_invoice_draft_editor).put(drafts::update_invoice_draft),
        )
        .route(
            "/invoices/{invoice_id}/related-order",
            put(counterparty::update_counterparty_related_order),
        )
        .route("/invoices/{invoice_id}/pdf", get(download_invoice_pdf))
        .route(
            "/invoices/{invoice_id}/storno/pdf",
            get(credit_note_pdf::download_storno_pdf),
        )
        .route(
            "/invoices/{invoice_id}/zugferd.xml",
            get(download_invoice_zugferd_xml),
        )
        .route("/invoices/{invoice_id}/status", post(update_invoice_status))
        .route(
            "/invoices/{invoice_id}/payments",
            get(list_invoice_payments).post(create_invoice_payment),
        )
        .route(
            "/invoices/{invoice_id}/payments/{payment_id}/reversal",
            post(reverse_invoice_payment),
        )
        .route(
            "/invoices/{invoice_id}/payments/{payment_id}/correction",
            post(correct_invoice_payment),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes",
            get(list_invoice_credit_notes).post(create_invoice_credit_note),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes/{credit_note_id}/reversal",
            post(reverse_invoice_credit_note),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes/{credit_note_id}/pdf",
            get(credit_note_pdf::download_credit_note_pdf),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes/{credit_note_id}/zugferd.xml",
            get(credit_note_pdf::download_credit_note_zugferd_xml),
        )
        .route(
            "/invoices/{invoice_id}/storno/zugferd.xml",
            get(credit_note_pdf::download_storno_zugferd_xml),
        )
        .route(
            "/invoices/{invoice_id}/refunds",
            get(list_invoice_refunds).post(create_invoice_refund),
        )
        .route(
            "/invoices/{invoice_id}/refunds/{refund_id}/reversal",
            post(reverse_invoice_refund),
        )
        .route(
            "/invoices/{invoice_id}/credit-transfers",
            post(credit_transfers::create_credit_transfer),
        )
        .route(
            "/invoices/{invoice_id}/credit-transfers/{transfer_id}/reversal",
            post(credit_transfers::reverse_credit_transfer),
        )
        .route(
            "/invoices/{invoice_id}/visibility",
            post(update_invoice_visibility),
        )
        .route(
            "/invoices/{invoice_id}/payer",
            post(payer::update_invoice_payer),
        )
        .route(
            "/invoices/{invoice_id}/line-comments",
            post(line_comments::update_invoice_line_comments),
        )
        .route(
            "/invoices/{invoice_id}/internal-note",
            post(update_invoice_internal_note),
        )
        .route(
            "/invoices/{invoice_id}/prepayment-allocations",
            post(apply_invoice_prepayment),
        )
        .route(
            "/invoices/{invoice_id}/prepayment-allocations/{allocation_id}",
            delete(release_invoice_prepayment),
        )
        .route(
            "/invoices/{invoice_id}/advance-rest",
            post(advance_settlement::close_advance_rest),
        )
        .route(
            "/invoices/{invoice_id}/dunning",
            get(list_dunning_events).post(create_dunning_event),
        )
        .route(
            "/invoices/{invoice_id}/dunning/{dunning_event_id}/pdf",
            get(download_dunning_letter),
        )
        .route(
            "/invoices/{invoice_id}/dunning-block",
            post(dunning_blocks::set_dunning_block),
        )
        .route(
            "/invoices/{invoice_id}/dunning-block/clear",
            post(dunning_blocks::clear_dunning_block),
        )
        .route(
            "/quotes/{quote_id}/invoices",
            post(create_invoice_from_quote),
        )
        .route(
            "/quotes/{quote_id}/advance-preview",
            get(preview_prepayment_advance),
        )
        .route(
            "/quotes/{quote_id}/final-preview",
            post(final_preview::preview_final_invoice),
        )
        .route(
            "/patients/{patient_id}/billing-workspace",
            get(get_patient_billing_workspace),
        )
        .route(
            "/patients/{patient_id}/billing-invoices",
            post(create_patient_billing_invoice),
        )
}

#[derive(Deserialize)]
struct ListInvoicesQuery {
    search: Option<String>,
    scope: Option<String>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
    quote_id: Option<Uuid>,
    status: Option<String>,
    invoice_type: Option<String>,
    /// Invoices created in the last N days, drafts and cancelled ones left out:
    /// the Billing home's «invoices in 30 days» counter (QA 2026-11-12, B S3-4).
    created_within_days: Option<i32>,
    /// Released invoices with an amount still open: with `invoice_type=advance`
    /// the Billing home's «requested advances» counter (release QA
    /// 2026-11-13, C F2), the rule of `open_advance_requests`.
    open: Option<bool>,
    /// With `order_id`: also the patient invoices without an order that bill
    /// lines of that order, the invoices its economics count (the rule of
    /// `order_invoice_shares_cte!` in orders.rs; QA 2026-12-08, T2-03).
    order_lines: Option<bool>,
    page: Option<usize>,
    per_page: Option<usize>,
}

#[derive(Deserialize)]
struct ListMyInvoicesQuery {
    status: Option<String>,
}

#[derive(Deserialize)]
struct AccountingLedgerQuery {
    currency: Option<String>,
    year: Option<i32>,
    patient_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct CreateInvoiceRequest {
    invoice_type: Option<String>,
    due_date: Option<String>,
    notes: Option<String>,
    /// Staff-only note, see [`normalize_internal_note`].
    internal_note: Option<String>,
    line_items: Option<Vec<CreateInvoiceLineSelection>>,
    /// Advance invoices only: `prepayment` bills the order's required
    /// prepayment as "Anzahlung" lines; `positions` (default) bills the
    /// selected quote positions.
    advance_basis: Option<String>,
    /// Money that arrived before the invoice (Billing/CEO only).
    payment_received: Option<document_terms::ReceivedPaymentInput>,
    /// The service period, when it is not the one of the lines and order.
    service_period: Option<document_terms::ServicePeriodInput>,
    /// Final invoices only: delivered services of the order outside the
    /// quote (`final_delivery`).
    #[serde(default)]
    order_services: Vec<final_delivery::OrderServiceSelection>,
}

#[derive(Deserialize)]
struct CreatePatientBillingInvoiceRequest {
    request_id: Uuid,
    order_id: Option<Uuid>,
    quote_id: Option<Uuid>,
    currency: Option<String>,
    invoice_type: Option<String>,
    due_date: Option<String>,
    notes: Option<String>,
    /// Staff-only note, see [`normalize_internal_note`].
    internal_note: Option<String>,
    line_items: Option<Vec<CreateInvoiceLineSelection>>,
    external_invoice_ids: Vec<Uuid>,
    /// Billing's own text for the line of a re-billed receipt, by incoming
    /// invoice (QA 2026-12-08 T7-06); empty keeps the default text.
    #[serde(default)]
    external_invoice_descriptions: BTreeMap<Uuid, String>,
    /// Ready concierge services billed at their sale price (F-C8).
    #[serde(default)]
    concierge_service_ids: Vec<Uuid>,
    /// Final invoices only: delivered services of the order outside the
    /// quote (`final_delivery`).
    #[serde(default)]
    order_services: Vec<final_delivery::OrderServiceSelection>,
}

#[derive(Deserialize)]
struct UpdateInvoiceInternalNoteRequest {
    /// Required; empty or `null` clears the note. A body without the field
    /// is refused: `{}` cleared the note (QA 2026-12-08 T5-37).
    #[serde(deserialize_with = "Option::deserialize")]
    internal_note: Option<String>,
}

/// Longest staff-only note on a quote or an invoice (DB check as well).
pub(crate) const INTERNAL_NOTE_MAX_CHARS: usize = 4000;
/// Longest text Billing gives the line of a re-billed receipt.
const REBILLED_LINE_TEXT_MAX_CHARS: usize = 500;
/// Error code: the staff-only note is longer than [`INTERNAL_NOTE_MAX_CHARS`].
pub(crate) const INTERNAL_NOTE_TOO_LONG: &str = "internal_note_too_long";

/// The staff-only note of a quote or an invoice: trimmed, empty means none.
/// It is never printed, never copied into another document and never given
/// to the patient portal or a payer, so it is not part of the issued (GoBD)
/// invoice and stays editable after release.
pub(crate) fn normalize_internal_note(value: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > INTERNAL_NOTE_MAX_CHARS {
        return Err(INTERNAL_NOTE_TOO_LONG);
    }
    Ok(Some(value.to_string()))
}

pub(crate) fn internal_note_too_long() -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": INTERNAL_NOTE_TOO_LONG,
            "message": "The internal note can have at most 4000 characters",
            "max_length": INTERNAL_NOTE_MAX_CHARS,
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct CreateInvoiceLineSelection {
    line_index: usize,
    quantity: MoneyInput,
    /// Remark printed under the position, see [`line_comments`].
    comment: Option<String>,
    /// A discount above the estimate line's own (order basket, owner
    /// 2026-12-12): the patient pays less than signed, never more. It applies
    /// only to an invoice that bills the whole line at once.
    #[serde(default)]
    discount_percent: Option<Value>,
}

#[derive(Deserialize)]
struct ApplyInvoicePrepaymentRequest {
    request_id: Uuid,
    advance_invoice_id: Uuid,
    amount_gross: MoneyInput,
    // `confirm_recipient_mismatch` is gone: another person's advance is never
    // credited by hand (owner decision 2026-11-12); serde ignores the field.
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum MoneyInput {
    String(String),
    Number(JsonNumber),
}

impl MoneyInput {
    fn parse_decimal(&self) -> Option<Decimal> {
        match self {
            Self::String(value) => Decimal::from_str(value.trim()).ok(),
            Self::Number(value) => Decimal::from_str(&value.to_string()).ok(),
        }
    }
}

#[derive(Deserialize)]
struct UpdateInvoiceStatusRequest {
    status: String,
    due_date: Option<String>,
    paid_amount: Option<MoneyInput>,
    notes: Option<String>,
    /// Why a released invoice is cancelled (printed on its cancellation
    /// document), or why an overdue invoice goes back to `sent` (the reason of
    /// the dunning block that keeps it there).
    reason: Option<String>,
    /// Never applied here: lines change only in the draft editor, and an
    /// issued invoice only by credit note. Read so that a request carrying
    /// them is refused instead of answered with 200 (QA 2026-11-15, A-6).
    line_items: Option<Value>,
    /// The payment received before the release exceeds what the invoice asks:
    /// billing confirmed the excess as the patient's credit.
    #[serde(default)]
    confirm_overpayment: bool,
    /// Warnings about the recipient that billing confirmed for a release.
    #[serde(flatten)]
    confirmations: payer::ReleaseConfirmations,
}

#[derive(Deserialize)]
struct CreateInvoicePaymentRequest {
    request_id: Uuid,
    amount_gross: MoneyInput,
    payment_method: String,
    payment_reference: Option<String>,
    received_on: String,
    note: Option<String>,
    /// A receipt above the open balance is recorded only when billing
    /// confirms it; the excess becomes the patient's credit balance.
    accept_overpayment: Option<bool>,
    /// Remitter, when not the invoice recipient.
    payer_name: Option<String>,
    /// How a part payment of an advance is split over its VAT categories,
    /// set by hand (owner 2026-11-15); absent = pro rata.
    category_split: Option<Vec<PaymentCategorySplitPart>>,
    /// The GMED account that received the money, e.g. a cash box for a cash
    /// receipt (QA T5-02); absent = the default account of the currency.
    financial_account_id: Option<Uuid>,
}

/// One part of a payment split: a VAT category of the advance
/// (`taxed` with its rate, `zero_rated`, `passthrough`) and its gross.
#[derive(Deserialize)]
struct PaymentCategorySplitPart {
    kind: String,
    vat_rate: Option<MoneyInput>,
    amount_gross: MoneyInput,
}

/// Parses a requested payment split; `Err` names the first invalid part.
fn parse_payment_category_split(
    parts: &[PaymentCategorySplitPart],
) -> Result<Vec<(advance_rows::Category, Decimal)>, &'static str> {
    parts
        .iter()
        .map(|part| {
            let rate = match &part.vat_rate {
                Some(value) => value.parse_decimal().ok_or("Invalid split VAT rate")?,
                None => Decimal::ZERO,
            };
            let key = match part.kind.as_str() {
                "taxed" if rate > Decimal::ZERO => advance_rows::category_for(false, rate),
                "zero_rated" => advance_rows::category_for(false, Decimal::ZERO),
                "passthrough" => advance_rows::category_for(true, Decimal::ZERO),
                _ => return Err("Invalid split VAT category"),
            };
            let gross = part
                .amount_gross
                .parse_decimal()
                .ok_or("Invalid split amount")?;
            Ok((key, gross))
        })
        .collect()
}

/// Validates a requested split of a payment on an advance inside the
/// payment transaction: only an advance, only before its money is deducted
/// on a settlement invoice, never with an overpayment.
#[allow(clippy::too_many_arguments)]
async fn checked_payment_category_split(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    invoice_type: &str,
    amount_gross: Decimal,
    overpayment_gross: Decimal,
    parts: &[PaymentCategorySplitPart],
    exclude_payment_id: Option<Uuid>,
) -> Result<Vec<document::VatBreakdownRow>, axum::response::Response> {
    if invoice_type != "advance" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a payment on an advance invoice takes a VAT split",
        ));
    }
    if overpayment_gross > Decimal::ZERO {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A split payment cannot exceed the open amount",
        ));
    }
    let parts = parse_payment_category_split(parts)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, "validate payment VAT split");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    };
    let deducted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1)",
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(failed)?;
    if deducted {
        return Err(coded_err(
            StatusCode::CONFLICT,
            "advance_split_frozen",
            "The advance is already deducted on a final invoice; its split is fixed",
            json!({}),
        ));
    }
    let (rows, paid) =
        advance_rows::advance_paid_excluding(transaction, invoice_id, exclude_payment_id)
            .await
            .map_err(failed)?;
    advance_rows::validate_payment_split(&rows, &paid, amount_gross, &parts)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))
}

async fn store_payment_category_split(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    payment_id: Uuid,
    rows: &[document::VatBreakdownRow],
    manual: bool,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO invoice_payment_category_splits (
                payment_transaction_id, invoice_id, rows, created_by, manual
           ) VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(payment_id)
    .bind(invoice_id)
    .bind(advance_rows::rows_to_json(rows))
    .bind(actor_id)
    .bind(manual)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
struct CorrectInvoicePaymentRequest {
    request_id: Uuid,
    amount_gross: MoneyInput,
    payment_method: String,
    payment_reference: Option<String>,
    received_on: String,
    note: Option<String>,
    reason: String,
    accept_overpayment: Option<bool>,
    /// Remitter of the corrected receipt; absent keeps the original one, an
    /// empty value clears it.
    payer_name: Option<String>,
    /// VAT split of the corrected receipt on an advance; absent = pro rata.
    category_split: Option<Vec<PaymentCategorySplitPart>>,
}

/// 409 for a receipt above the open balance that billing did not confirm as
/// an overpayment; names the excess so the UI can ask.
fn payment_exceeds_balance(balance_due: Decimal, overpayment: Decimal) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "payment_exceeds_balance",
            "message": "Payment exceeds invoice balance; confirm the overpayment to record the excess as patient credit",
            "balance_due": decimal_to_string(balance_due),
            "overpayment_gross": decimal_to_string(overpayment),
            // The release of a draft with a payment received before it
            // asks for the same confirmation.
            "confirm_field": "confirm_overpayment",
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct ReverseInvoicePaymentRequest {
    reversed_on: Option<String>,
    note: String,
}

/// One invoice line to credit: in full, or with a gross amount.
#[derive(Deserialize)]
struct CreditNoteLineSelection {
    line_index: usize,
    amount_gross: Option<MoneyInput>,
}

/// A credit note credits selected invoice lines (`lines`), or `amount_gross`
/// within one `vat_rate`. A bare `amount_gross` (older clients) is accepted
/// only when the invoice has a single VAT rate.
#[derive(Deserialize)]
struct CreateInvoiceCreditNoteRequest {
    request_id: Uuid,
    amount_gross: Option<MoneyInput>,
    vat_rate: Option<MoneyInput>,
    lines: Option<Vec<CreditNoteLineSelection>>,
    reason: String,
    issued_on: String,
    portal_visible: Option<bool>,
}

impl CreateInvoiceCreditNoteRequest {
    fn selection(&self) -> Result<credit_notes::CreditSelection, &'static str> {
        let amount = match &self.amount_gross {
            Some(value) => {
                let raw = value.parse_decimal().ok_or("Invalid credit-note amount")?;
                if raw != raw.round_cents() {
                    return Err("Invalid credit-note amount");
                }
                Some(raw.round_cents())
            }
            None => None,
        };
        if let Some(lines) = &self.lines {
            if self.vat_rate.is_some() || amount.is_some() {
                return Err("Credit either invoice lines or an amount, not both");
            }
            let mut selected = Vec::with_capacity(lines.len());
            for line in lines {
                let amount = match &line.amount_gross {
                    Some(value) => {
                        let raw = value.parse_decimal().ok_or("Invalid credit-note amount")?;
                        if raw != raw.round_cents() {
                            return Err("Invalid credit-note amount");
                        }
                        let amount = raw.round_cents();
                        if amount <= Decimal::ZERO {
                            return Err("Credit-note amount must be greater than zero");
                        }
                        Some(amount)
                    }
                    None => None,
                };
                selected.push((line.line_index, amount));
            }
            return Ok(credit_notes::CreditSelection::Lines(selected));
        }
        let amount = amount.ok_or("Invalid credit-note amount")?;
        if amount <= Decimal::ZERO {
            return Err("Credit-note amount must be greater than zero");
        }
        match &self.vat_rate {
            Some(rate) => {
                let rate = rate.parse_decimal().ok_or("Invalid VAT rate")?;
                if rate < Decimal::ZERO || rate > Decimal::ONE_HUNDRED {
                    return Err("Invalid VAT rate");
                }
                Ok(credit_notes::CreditSelection::VatRate {
                    rate,
                    amount_gross: amount,
                })
            }
            None => Ok(credit_notes::CreditSelection::Amount(amount)),
        }
    }
}

#[derive(Deserialize)]
struct ReverseInvoiceCreditNoteRequest {
    reason: String,
    issued_on: Option<String>,
}

#[derive(Deserialize)]
struct CreateInvoiceRefundRequest {
    request_id: Uuid,
    amount_gross: MoneyInput,
    payment_method: String,
    payment_reference: Option<String>,
    refunded_on: String,
    reason: String,
    note: Option<String>,
}

#[derive(Deserialize)]
struct ReverseInvoiceRefundRequest {
    reversed_on: Option<String>,
    reason: String,
}

#[derive(Deserialize)]
struct UpdateInvoiceVisibilityRequest {
    portal_visible: Option<bool>,
    hide_amounts_from_patient: Option<bool>,
    line_items_visible_to_patient: Option<bool>,
    pdf_visible_to_patient: Option<bool>,
    visibility_note: Option<String>,
}

#[derive(Deserialize)]
struct CreateDunningEventRequest {
    level: String,
    note: Option<String>,
    /// CEO only: send the next level although the deadline of the previous
    /// letter is still running (3 to 1000 characters, audited).
    #[serde(default)]
    deadline_override_reason: Option<String>,
}

struct QuoteInvoiceContext {
    quote_id: Uuid,
    order_id: Uuid,
    patient_id: Uuid,
    contract_id: Option<Uuid>,
    quote_number: String,
    order_number: String,
    quote_status: String,
    total_net: Decimal,
    total_vat: Decimal,
    total_gross: Decimal,
    line_items: Value,
    notes: Option<String>,
    /// The order was stopped by framework contract termination. Its final
    /// invoice settles only what accrued, so the "every remaining quote line"
    /// rule does not apply and cancelled services can never be invoiced.
    order_contract_terminated: bool,
    cancelled_source_line_ids: BTreeSet<Uuid>,
    /// Current quantity of the order's not cancelled services: an approved
    /// report or a split planned block changes it after the quote was made.
    service_quantities: BTreeMap<Uuid, Decimal>,
    /// The order's services with their delivery state: what a final
    /// invoice proposes and accepts (`final_delivery`).
    order_service_facts: Vec<final_delivery::OrderServiceFact>,
    /// Quote lines an active final invoice settles: nothing more is billed
    /// of them beside it (`quote_line_closed_by_final`).
    final_closed_lines: BTreeSet<usize>,
    /// The draft whose lines are being rebuilt (see `drafts`): its own
    /// allocations and package overages count as open, not as billed.
    editing_invoice_id: Option<Uuid>,
}

struct InvoiceCreationSnapshot {
    total_net: Decimal,
    total_vat: Decimal,
    total_gross: Decimal,
    line_items: Value,
    allocations: Vec<InvoiceLineAllocationSnapshot>,
    consumption_ids: Vec<Uuid>,
}

struct InvoiceLineAllocationSnapshot {
    quote_line_index: i32,
    order_leistung_id: Option<Uuid>,
    quantity: Decimal,
    description: String,
    unit_price_net: Decimal,
    vat_rate: Decimal,
    discount_percent: Decimal,
    amount_net: Decimal,
    amount_vat: Decimal,
    amount_gross: Decimal,
}

struct InvoiceDunningContext {
    invoice_id: Uuid,
    patient_id: Option<Uuid>,
    status: String,
    due_date: Option<NaiveDate>,
    total_gross: Decimal,
    credited_amount: Decimal,
    paid_amount: Decimal,
    prepayment_applied_amount: Decimal,
}

struct ExternalInvoiceAccountingContext {
    external_invoice_id: Uuid,
    order_id: Uuid,
    patient_id: Uuid,
    external_invoice_number: String,
    status: String,
    paid_by: String,
    paid_at: Option<DateTime<Utc>>,
    amount_vat: Decimal,
    amount_gross: Decimal,
    currency: String,
}

struct InvoicePaymentContext {
    invoice_id: Uuid,
    order_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    invoice_number: String,
    invoice_status: String,
    total_vat: Decimal,
    total_gross: Decimal,
    credited_amount: Decimal,
    prepayment_applied_amount: Decimal,
    currency: String,
    line_items: Value,
}

struct AccountingEntryInsert<'a> {
    entry_kind: &'a str,
    direction: &'a str,
    category: &'a str,
    source_invoice_id: Option<Uuid>,
    source_external_invoice_id: Option<Uuid>,
    order_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    entry_date: NaiveDate,
    description: String,
    amount_net: Decimal,
    amount_vat: Decimal,
    amount_gross: Decimal,
    currency: &'a str,
    metadata: Value,
    created_by: Option<Uuid>,
}

struct AutoDunningCandidate {
    invoice_id: Uuid,
    status: String,
    due_date: NaiveDate,
    total_gross: Decimal,
    credited_amount: Decimal,
    paid_amount: Decimal,
    prepayment_applied_amount: Decimal,
    first_sent_at: Option<DateTime<Utc>>,
    second_sent_at: Option<DateTime<Utc>>,
    collections_sent_at: Option<DateTime<Utc>>,
    /// New payment deadlines set by the first and second letters.
    first_payment_due_date: Option<NaiveDate>,
    second_payment_due_date: Option<NaiveDate>,
    /// Debt state of the invoice's order (`order_debt_management`).
    debt_status: String,
}

/// Timing rules of the automatic dunning run.
#[derive(Clone, Copy, Debug)]
struct AutoDunningRules {
    /// Days after the due date before the first reminder.
    grace_days: i64,
    second_delay_days: i64,
    collections_delay_days: i64,
    /// Payment term of a letter, for letters stored without their deadline.
    letter_term_days: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AutoDunningRunSummary {
    pub overdue_marked: u64,
    pub dunning_events_created: u64,
}

#[derive(Clone)]
struct InvoicePdfLineItem {
    description: String,
    /// Remark printed under the description, see [`line_comments`].
    comment: Option<String>,
    /// The day (or period) the position was rendered, see [`line_dates`]:
    /// the first column of the positions table.
    service_day: Option<line_dates::ServiceDays>,
    quantity: String,
    /// The unit typed on a counterparty line («Stk», «Std.»), printed after
    /// the quantity (QA 2026-12-08, T5-10). Lines billed from an estimate
    /// carry catalogue labels (`hour`, `service`) that are not printed.
    unit: Option<String>,
    unit_price: String,
    vat_rate: String,
    vat_rate_value: Decimal,
    is_cost_passthrough: bool,
    line_gross: String,
    line_net: Decimal,
    line_vat: Decimal,
    line_gross_value: Decimal,
    /// Discount in percent and its net amount, printed under the position
    /// (owner 2026-11-18); the amounts above are after it.
    discount: Option<zugferd::LineDiscount>,
    /// The tax profile's reason of a line without VAT (QA3 B S2-2), see
    /// [`line_terms`]; `None` keeps the former classification.
    exemption_reason: Option<String>,
}

#[derive(Clone)]
struct InvoicePdfAgency {
    name: String,
    care_of: Option<String>,
    address: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    website: Option<String>,
    bank_holder: Option<String>,
    bank_name: Option<String>,
    bank_swift: Option<String>,
    bank_iban: Option<String>,
    /// USt-IdNr.; an invoice must carry it or the tax number
    /// (§ 14 Abs. 4 Nr. 2 UStG).
    vat_id: Option<String>,
    tax_number: Option<String>,
}

struct InvoicePdfContext {
    currency: String,
    invoice_id: Uuid,
    patient_id: Option<Uuid>,
    invoice_number: String,
    invoice_type: String,
    /// Issued (numbered) invoice; drafts render as marked previews.
    released: bool,
    portal_visible: bool,
    hide_amounts_from_patient: bool,
    pdf_visible_to_patient: bool,
    issued_at: DateTime<Utc>,
    due_date: Option<NaiveDate>,
    /// `invoice_payment_term_days`: a draft without a due date previews the
    /// one its release would give (invoice date plus this term).
    payment_term_days: u64,
    total_net: String,
    total_vat: String,
    total_gross: String,
    /// Advance payments credited against this invoice.
    prepayment_applied_amount: String,
    /// The credited advance invoices with net and VAT per rate.
    deducted_advances: Vec<document::DeductedAdvance>,
    /// Paid advance money no VAT category took, set off at the release as a
    /// payment (owner 2026-11-17).
    advance_rests: Vec<document::SetOffAdvanceRest>,
    /// A final invoice: the interim invoices of its quote that already
    /// billed part of the services (number, gross); not in its amount.
    previous_interims: Vec<(String, Decimal)>,
    /// An interim invoice: the paid advances of the order not set off yet,
    /// which the final invoice sets off (QA3 A S3-8).
    advance_cover_numbers: Vec<String>,
    notes: Option<String>,
    patient_pid: String,
    patient_name: String,
    patient_title: Option<String>,
    /// Rechnungsempfänger: the payer when one is set, the patient otherwise.
    recipient: document::InvoiceRecipient,
    /// Leistungszeitraum (first and last service day); of the rendered
    /// services only when the invoice also bills services still ahead.
    service_period: Option<(NaiveDate, NaiveDate)>,
    /// The invoice bills services not rendered yet (§ 14 Abs. 4 Nr. 6 UStG):
    /// all of them — printed in place of the service date — or some, printed
    /// next to the period of the rendered ones. Without either and without a
    /// period the service date is the invoice date.
    services_not_rendered: document::ServicesNotRendered,
    /// The order's planned period of an invoice whose services are all
    /// still ahead: printed as the expected period (owner 2026-11-17).
    expected_service_period: Option<(NaiveDate, NaiveDate)>,
    /// The period staff set on the invoice; it replaces `service_period`.
    stated_service_period: Option<document::StatedServicePeriod>,
    /// Money received before the invoice was issued (owner 2026-11-17).
    received_payment: Option<document::ReceivedPayment>,
    quote_number: Option<String>,
    language: String,
    /// The Mollie pay link printed as a QR code (issued invoices with money
    /// to pay while Mollie is connected; owner 2026-11-28).
    pay_link_url: Option<String>,
    line_items: Vec<InvoicePdfLineItem>,
    agency: InvoicePdfAgency,
}

#[derive(Clone, Copy)]
enum InvoicePdfColor {
    Primary,
    Body,
    Muted,
}

#[derive(Clone, Copy)]
enum InvoicePdfCellAlign {
    Left,
    Right,
}

struct InvoicePdfLayout {
    pages: Vec<PdfPage>,
    page_ops: Vec<Op>,
    y_mm: f32,
    document_reference: String,
    brand: PatientPdfBrand,
    page_label: String,
    regular_font: PdfFontHandle,
    bold_font: PdfFontHandle,
    /// Right footer column (bank details, tax registration); empty keeps the
    /// plain company footer.
    footer_side_lines: Vec<String>,
    /// Repeated automatically at the top of continuation pages when a table
    /// breaks across pages.
    active_table_header: Option<Vec<(String, f32, InvoicePdfCellAlign)>>,
    use_onest: bool,
    show_fold_marks: bool,
    is_probe: bool,
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message
        })),
    )
        .into_response()
}

/// An error with a machine-readable `error` code (mapped by the UI) and extra
/// fields, e.g. which confirmation flag lets the request through.
fn coded_err(
    status: StatusCode,
    code: &str,
    message: &str,
    extra: Value,
) -> axum::response::Response {
    let mut body = serde_json::json!({ "error": code, "message": message });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            body.insert(key.clone(), value.clone());
        }
    }
    (status, Json(body)).into_response()
}

/// Error code: a released invoice was to be cancelled without a reason of 3
/// to 1000 characters for its cancellation document (QA T4-14).
const STORNO_REASON_REQUIRED: &str = "storno_reason_required";

/// Error code: an interim invoice was asked to bill the estimated outlays or
/// a pass-through cost not incurred yet (QA3 C S1-1).
const INTERIM_UNDELIVERED_PASS_THROUGH: &str = "interim_undelivered_pass_through";

/// Error code: an estimate line's service changed its price, discount or
/// VAT after the estimate; what is billed is the signed estimate, so a new
/// KV/EA version comes first (QA3 D S2-2).
const ESTIMATE_TERMS_OUTDATED: &str = "estimate_terms_outdated";
const ESTIMATE_DISCOUNT_BELOW_QUOTE: &str = "estimate_discount_below_quote";
const ESTIMATE_DISCOUNT_WHOLE_LINE: &str = "estimate_discount_whole_line";

/// The amounts of an estimate line billed with a discount above the quote's:
/// only the whole line at once, so a later part can never take back the
/// extra discount from the line total.
#[allow(clippy::too_many_arguments)]
fn raised_discount_part(
    discount: Option<Decimal>,
    line_index: usize,
    already_allocated: Decimal,
    billed_net: Decimal,
    selected_quantity: Decimal,
    quoted_quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
) -> Result<Option<money::LineAmounts>, axum::response::Response> {
    let Some(discount) = discount else {
        return Ok(None);
    };
    if already_allocated > Decimal::ZERO
        || billed_net != Decimal::ZERO
        || selected_quantity < quoted_quantity
    {
        return Err(coded_err(
            StatusCode::CONFLICT,
            ESTIMATE_DISCOUNT_WHOLE_LINE,
            "A discount above the estimate applies only when the whole estimate line is billed at once",
            json!({ "line_index": line_index }),
        ));
    }
    Ok(Some(money::line_amounts(
        selected_quantity,
        unit_price,
        vat_rate,
        discount,
    )))
}

/// Error code: the quantities asked for are reserved by an unreleased draft
/// of the order (QA3 D S3-9).
const QUANTITIES_HELD_BY_DRAFT: &str = "quote_quantities_held_by_draft";

/// A 409 about quote quantities that an unreleased draft of the order holds
/// says so (and names the draft) instead of «fully invoiced» (QA3 D S3-9).
async fn quantities_held_by_draft(
    state: &AppState,
    order_id: Uuid,
    response: axum::response::Response,
) -> axum::response::Response {
    if response.status() != StatusCode::CONFLICT {
        return response;
    }
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 64 * 1024)
        .await
        .unwrap_or_default();
    let quantity_conflict = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .is_some_and(|message| {
            matches!(
                message.as_str(),
                "A selected quote line has already been fully invoiced"
                    | "Selected quantity exceeds the remaining quote line quantity"
                    | "This quote has no remaining quantities to invoice"
            )
        });
    if !quantity_conflict {
        return axum::response::Response::from_parts(parts, axum::body::Body::from(bytes));
    }
    let draft = sqlx::query(
        r#"SELECT id, invoice_type FROM invoices
           WHERE order_id = $1 AND status = 'draft'
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await;
    match draft {
        Ok(Some(row)) => coded_err(
            StatusCode::CONFLICT,
            QUANTITIES_HELD_BY_DRAFT,
            "An unreleased draft invoice of this order reserves these quantities; release or delete the draft first",
            json!({
                "draft_invoice_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "draft_invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
            }),
        ),
        _ => axum::response::Response::from_parts(parts, axum::body::Body::from(bytes)),
    }
}

/// Error code: an invoice line contradicts its tax profile (rate or category;
/// guard trigger `validate_invoice_line_tax_profiles`, QA3 D S2-2).
pub(crate) const INVOICE_LINE_PROFILE_MISMATCH: &str = "invoice_line_tax_profile_mismatch";

/// The guard's refusal as a 422 instead of a server error.
pub(crate) fn invoice_line_profile_conflict(
    error: &sqlx::Error,
) -> Option<axum::response::Response> {
    let sqlx::Error::Database(db_error) = error else {
        return None;
    };
    (db_error.constraint() == Some("invoice_line_tax_profile_consistent")).then(|| {
        coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            INVOICE_LINE_PROFILE_MISMATCH,
            "An invoice line's VAT rate or category contradicts its tax profile; create a new version of the cost estimate",
            json!({}),
        )
    })
}

/// Error code of an invoice whose positions add up to less than nothing: the
/// credit for what an earlier invoice billed and the order never delivered
/// is larger than what the invoice bills.
const INVOICE_TOTAL_NEGATIVE: &str = "invoice_total_negative";

/// An invoice never has a negative amount: money billed too much on an
/// earlier invoice is given back with a credit note on that invoice. Checked
/// once the services outside the estimate have joined the positions — they
/// may outweigh the credit (hours paid ahead and fewer worked, owner
/// 2026-11-29).
fn ensure_invoice_total_not_negative(
    snapshot: &InvoiceCreationSnapshot,
) -> Result<(), axum::response::Response> {
    if snapshot.total_gross >= Decimal::ZERO {
        return Ok(());
    }
    Err(coded_err(
        StatusCode::CONFLICT,
        INVOICE_TOTAL_NEGATIVE,
        "The positions add up to a negative amount: more was billed before than was delivered. Credit the difference with a credit note on the earlier invoice",
        json!({ "credit_gross": money::money_string(-snapshot.total_gross) }),
    ))
}

fn estimate_terms_outdated(line_index: usize) -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        ESTIMATE_TERMS_OUTDATED,
        "The estimate is outdated: the terms of a position changed. Create a new version of the cost estimate and the single order first",
        json!({ "line_index": line_index }),
    )
}

fn can_read_invoices(role: Role) -> bool {
    role.can(Capability::InvoicesView)
}

fn can_create_invoices(role: Role) -> bool {
    role.can(Capability::InvoicesCreate)
}

fn can_manage_invoice_finance(role: Role) -> bool {
    role.can(Capability::InvoicesFinance)
}

fn can_manage_invoice_visibility(role: Role) -> bool {
    role.can(Capability::InvoicesVisibility)
}

fn can_read_accounting_ledger(role: Role) -> bool {
    role.can(Capability::AccountingView)
}

fn normalize_invoice_list_page(page: Option<usize>) -> Result<usize, &'static str> {
    match page {
        Some(0) => Err("Invalid invoice page"),
        Some(value) => Ok(value),
        None => Ok(1),
    }
}

fn normalize_invoice_list_per_page(per_page: Option<usize>) -> Result<usize, &'static str> {
    match per_page {
        Some(0) => Err("Invalid invoice page size"),
        Some(value) => Ok(value.min(50)),
        None => Ok(12),
    }
}

fn is_valid_invoice_type(value: &str) -> bool {
    matches!(value, "advance" | "interim" | "final")
}

fn is_valid_invoice_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "sent" | "partially_paid" | "paid" | "overdue" | "cancelled"
    )
}

/// Manual invoice status moves. `paid` and `partially_paid` are derived from
/// the payment journal, so asking for `sent` on a settled invoice only
/// re-normalises it through `recompute_invoice_settlement_status`. A released
/// invoice never returns to draft: it is corrected by cancelling it.
/// Status filters of the invoice lists: the stored statuses and `credited`,
/// the display status of a fully credited invoice.
fn is_valid_invoice_status_filter(value: &str) -> bool {
    is_valid_invoice_status(value)
        || value == INVOICE_DISPLAY_CREDITED
        || value == INVOICE_FILTER_ADVANCE_COVERED
}

/// List filter «Покрывается авансом» (QA2 S3): an open settlement invoice
/// the order's paid advances, not set off yet, cover in full.
const INVOICE_FILTER_ADVANCE_COVERED: &str = "advance_covered";

/// Display status of a released invoice whose credit notes cover its whole
/// total (RU "Закрыт кредит-нотой", DE "Gutgeschrieben"); SQL `invoice_display_status`.
pub(crate) const INVOICE_DISPLAY_CREDITED: &str = "credited";

/// The status shown to users: `credited` for a released invoice fully
/// covered by credit notes (it is settled by the correction, not paid), else
/// the stored status. A partly credited invoice keeps its paid/open status.
pub(crate) fn invoice_display_status(
    status: &str,
    total_gross: Decimal,
    credited_amount: Decimal,
) -> &str {
    if !matches!(status, "draft" | "cancelled")
        && total_gross > Decimal::ZERO
        && credited_amount >= total_gross
    {
        INVOICE_DISPLAY_CREDITED
    } else {
        status
    }
}

fn is_valid_invoice_status_transition(from: &str, to: &str) -> bool {
    if from == to {
        return true;
    }
    match from {
        "draft" => matches!(to, "sent" | "cancelled"),
        "sent" => matches!(to, "overdue" | "cancelled"),
        "partially_paid" => matches!(to, "sent" | "overdue" | "cancelled"),
        "paid" => matches!(to, "sent"),
        "overdue" => matches!(to, "sent" | "cancelled"),
        _ => false,
    }
}

fn is_valid_dunning_level(value: &str) -> bool {
    matches!(value, "first" | "second" | "collections")
}

fn is_valid_invoice_payment_method(value: &str) -> bool {
    matches!(
        value,
        "bank_transfer" | "card" | "cash" | "direct_debit" | "cheque" | "other"
    )
}

/// Methods accepted when recording a manual refund; includes `mollie` so
/// billing can mirror refunds issued in the Mollie Dashboard.
fn is_valid_invoice_refund_method(value: &str) -> bool {
    is_valid_invoice_payment_method(value) || value == "mollie"
}

fn invoice_is_patient_visible(status: &str) -> bool {
    status != "draft"
}

fn invoice_portal_visibility_payload(
    portal_visible: bool,
    hide_amounts_from_patient: bool,
    line_items_visible_to_patient: bool,
    pdf_visible_to_patient: bool,
) -> Value {
    let visible_to_patient = portal_visible;
    let amounts_visible_to_patient = visible_to_patient && !hide_amounts_from_patient;
    let line_items_visible_to_patient = amounts_visible_to_patient && line_items_visible_to_patient;
    let pdf_visible_to_patient =
        visible_to_patient && amounts_visible_to_patient && pdf_visible_to_patient;

    let redaction_reason = if !visible_to_patient {
        Some("invoice_hidden_from_patient")
    } else if !amounts_visible_to_patient {
        Some("amounts_hidden_from_patient")
    } else if !line_items_visible_to_patient {
        Some("line_items_hidden_from_patient")
    } else {
        None
    };

    serde_json::json!({
        "visible_to_patient": visible_to_patient,
        "amounts_visible_to_patient": amounts_visible_to_patient,
        "line_items_visible_to_patient": line_items_visible_to_patient,
        "pdf_visible_to_patient": pdf_visible_to_patient,
        "redaction_reason": redaction_reason,
    })
}

fn row_invoice_portal_visibility(row: &sqlx::postgres::PgRow) -> Value {
    invoice_portal_visibility_payload(
        row.try_get::<bool, _>("portal_visible").unwrap_or(true),
        row.try_get::<bool, _>("hide_amounts_from_patient")
            .unwrap_or(false),
        row.try_get::<bool, _>("line_items_visible_to_patient")
            .unwrap_or(true),
        row.try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(true),
    )
}

/// Staff working context in the invoice detail that the patient portal must
/// not receive: internal visibility notes, the staff-only internal note,
/// advances available for crediting, the supporting documents list, the
/// contract link, the credit-note form data, credit transfers (internal
/// notes, other invoices), the patient's relatives offered as payers and the
/// order a counterparty invoice is linked to.
const STAFF_ONLY_INVOICE_KEYS: [&str; 22] = [
    "related_order_id",
    "related_order_number",
    "related_order_patient_id",
    "related_order_patient_pid",
    "advance_categories",
    "expected_prepayment_gross",
    "release_advance_rest_gross",
    "dunning_block",
    "visibility_note",
    "internal_note",
    "available_prepayments",
    "supporting_documents",
    "contract_id",
    "creditable_lines",
    "credit_note_limit_gross",
    "credit_transfers",
    "credit_transfer_targets",
    "payer_relation_options",
    "advance_settlement",
    "payment_proofs",
    "supplier_cost_allocated_gross",
    "mollie_issues",
];

/// Internal pricing and sourcing fields of an invoice line (VAT source
/// explanation, tax profile, provider/doctor and source record ids).
const STAFF_ONLY_INVOICE_LINE_KEYS: [&str; 15] = [
    "vat_source",
    "vat_source_explanation",
    "tax_profile_id",
    "tax_profile_key",
    "tax_profile_name",
    "tax_profile_vat_rate",
    "doctor_id",
    "provider_id",
    "source_order_leistung_id",
    "source_order_id",
    "source_document_id",
    "source_external_invoice_id",
    "external_document_id",
    "quote_line_index",
    "quoted_quantity",
];

fn redact_patient_invoice_payload(invoice: &mut Value) {
    if let Some(map) = invoice.as_object_mut() {
        for key in STAFF_ONLY_INVOICE_KEYS {
            map.remove(key);
        }
        if let Some(payer) = map.get_mut("payer").and_then(Value::as_object_mut) {
            payer.remove("notes");
        }
        if let Some(items) = map.get_mut("line_items").and_then(Value::as_array_mut) {
            for item in items.iter_mut().filter_map(Value::as_object_mut) {
                for key in STAFF_ONLY_INVOICE_LINE_KEYS {
                    item.remove(key);
                }
            }
        }
    }
    let Some(visibility) = invoice.get("portal_visibility").cloned() else {
        return;
    };
    let amounts_visible = visibility
        .get("amounts_visible_to_patient")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let line_items_visible = visibility
        .get("line_items_visible_to_patient")
        .and_then(Value::as_bool)
        .unwrap_or(amounts_visible);

    let Some(map) = invoice.as_object_mut() else {
        return;
    };

    if !amounts_visible {
        for key in [
            "total_net",
            "total_vat",
            "total_gross",
            "credited_amount",
            "adjusted_total_gross",
            "paid_amount",
            "prepayment_applied_amount",
            "balance_due",
            "advance_credit_available",
            "amount_to_pay",
            "reminder_amount",
            "recipient_credit_available",
            "credit_balance",
            "refundable_cash_amount",
        ] {
            map.insert(key.to_string(), Value::Null);
        }
        // Each credited advance carries its amount.
        map.insert("prepayment_allocations".to_string(), serde_json::json!([]));
        // Money received before the invoice repeats an amount (Portal-3).
        if let Some(received) = map
            .get_mut("payment_received")
            .and_then(Value::as_object_mut)
        {
            received.insert("amount_gross".to_string(), Value::Null);
        }
        // The cancellation document repeats the invoice's amounts (QA 2026-10-31).
        if let Some(storno) = map
            .get_mut("storno_document")
            .and_then(Value::as_object_mut)
        {
            for key in ["amount_net", "amount_vat", "amount_gross"] {
                storno.insert(key.to_string(), Value::Null);
            }
            storno.insert("vat_breakdown".to_string(), serde_json::json!([]));
        }
    }

    if !line_items_visible {
        map.insert("line_items".to_string(), serde_json::json!([]));
    }
}

/// An invoice or a quote in the patient's own Art. 15 download, as the portal
/// shows it (QA 2026-10-31): `row` carries the portal visibility columns. The
/// download leaves the visibility itself out.
pub(crate) fn redact_row_for_patient_export(item: &mut Value, row: &sqlx::postgres::PgRow) {
    let visibility = row_invoice_portal_visibility(row);
    if let Some(map) = item.as_object_mut() {
        map.insert("portal_visibility".to_string(), visibility);
    }
    redact_patient_invoice_payload(item);
    if let Some(map) = item.as_object_mut() {
        map.remove("portal_visibility");
    }
}

/// Invoice number assigned at release: the invoice date and the next value
/// of the gapless counter (see `release`).
fn gen_invoice_number(invoice_date: NaiveDate, seq: i64) -> String {
    format!("INV-{}-{:04}", invoice_date.format("%Y%m%d"), seq)
}

fn parse_optional_date(value: Option<&str>) -> Result<Option<NaiveDate>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| "Invalid date (YYYY-MM-DD)"),
        _ => Ok(None),
    }
}

fn normalize_optional(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Whether `requested` would change the stored remark of a released invoice.
/// No remark in the request leaves the stored one as it is.
fn changes_released_notes(requested: Option<&str>, stored: Option<&str>) -> bool {
    normalize_optional(requested)
        .is_some_and(|requested| Some(requested.as_str()) != stored.map(str::trim))
}

fn decimal_to_string(value: Decimal) -> String {
    money::money_string(value)
}

/// Amount still owed on an invoice. A cancelled invoice owes nothing, whatever
/// its stored totals: the portal and the staff lists showed its full total as
/// open.
fn invoice_balance_due(
    status: &str,
    total_gross: Decimal,
    credited_amount: Decimal,
    paid_amount: Decimal,
    prepayment_applied_amount: Decimal,
) -> Decimal {
    if status == "cancelled" {
        return Decimal::ZERO;
    }
    (total_gross - credited_amount - paid_amount - prepayment_applied_amount).max(Decimal::ZERO)
}

fn round_accounting_money(value: Decimal) -> Decimal {
    money::round_cents(value)
}

fn value_to_decimal(value: &Value) -> Decimal {
    match value {
        Value::String(text) => Decimal::from_str(text).unwrap_or(Decimal::ZERO),
        Value::Number(number) => Decimal::from_str(&number.to_string()).unwrap_or(Decimal::ZERO),
        _ => Decimal::ZERO,
    }
}

fn compute_invoice_line_parts(
    quantity: Decimal,
    unit_price_net: Decimal,
    vat_rate: Decimal,
    discount_percent: Decimal,
) -> (Decimal, Decimal, Decimal) {
    let amounts = money::line_amounts(quantity, unit_price_net, vat_rate, discount_percent);
    (amounts.net, amounts.vat, amounts.gross)
}

fn proportional_share(amount: Decimal, part: Decimal, total: Decimal) -> Decimal {
    if amount == Decimal::ZERO || part == Decimal::ZERO || total == Decimal::ZERO {
        Decimal::ZERO
    } else {
        round_accounting_money(amount * part / total)
    }
}

fn invoice_passthrough_totals(line_items: &Value) -> (Decimal, Decimal, Decimal) {
    let Some(items) = line_items.as_array() else {
        return (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    };

    items.iter().fold(
        (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO),
        |(net, vat, gross), item| {
            let is_cost_passthrough = crate::money::json_line_pass_through(&item);
            if !is_cost_passthrough {
                return (net, vat, gross);
            }
            (
                net + value_to_decimal(item.get("line_net").unwrap_or(&Value::Null)),
                vat + value_to_decimal(item.get("line_vat").unwrap_or(&Value::Null)),
                gross + value_to_decimal(item.get("line_gross").unwrap_or(&Value::Null)),
            )
        },
    )
}

async fn write_invoice_audit(
    state: &AppState,
    user_id: Uuid,
    action: &str,
    invoice_id: Uuid,
    context: Value,
) {
    state.audit_sender.try_send(audit::domain_event(
        action.to_string(),
        Some(user_id),
        "invoice",
        Some(invoice_id),
        context,
    ));
}

/// Audit row of an invoice change written in the changing transaction: it
/// commits or rolls back with the change and cannot be lost to a full queue.
async fn write_invoice_audit_tx(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    action: &str,
    invoice_id: Uuid,
    context: Value,
) -> Result<(), sqlx::Error> {
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            action.to_string(),
            Some(user_id),
            "invoice",
            Some(invoice_id),
            context,
        ),
    )
    .await
}

async fn insert_accounting_entry(
    conn: &mut sqlx::PgConnection,
    entry: AccountingEntryInsert<'_>,
) -> Result<(), sqlx::Error> {
    if entry.amount_gross == Decimal::ZERO
        && entry.amount_net == Decimal::ZERO
        && entry.amount_vat == Decimal::ZERO
    {
        return Ok(());
    }

    sqlx::query(
        r#"INSERT INTO accounting_entries (
                entry_kind, direction, category, source_invoice_id, source_external_invoice_id,
                order_id, patient_id, entry_date, description,
                amount_net, amount_vat, amount_gross, currency, metadata, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9,
                $10, $11, $12, $13, $14, $15
           )"#,
    )
    .bind(entry.entry_kind)
    .bind(entry.direction)
    .bind(entry.category)
    .bind(entry.source_invoice_id)
    .bind(entry.source_external_invoice_id)
    .bind(entry.order_id)
    .bind(entry.patient_id)
    .bind(entry.entry_date)
    .bind(entry.description)
    .bind(round_accounting_money(entry.amount_net))
    .bind(round_accounting_money(entry.amount_vat))
    .bind(round_accounting_money(entry.amount_gross))
    .bind(entry.currency)
    .bind(entry.metadata)
    .bind(entry.created_by)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

async fn load_external_invoice_accounting_context(
    conn: &mut sqlx::PgConnection,
    external_invoice_id: Uuid,
) -> Result<Option<ExternalInvoiceAccountingContext>, sqlx::Error> {
    sqlx::query(
        r#"SELECT id, order_id, patient_id, external_invoice_number, status, paid_by, paid_at,
                  amount_vat, amount_gross, currency
           FROM external_invoices
           WHERE id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_optional(&mut *conn)
    .await
    .map(|row| {
        row.map(|row| ExternalInvoiceAccountingContext {
            external_invoice_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
            order_id: row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
            patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            external_invoice_number: row
                .try_get::<String, _>("external_invoice_number")
                .unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            paid_by: row
                .try_get::<String, _>("paid_by")
                .unwrap_or_else(|_| "unpaid".to_string()),
            paid_at: row
                .try_get::<Option<DateTime<Utc>>, _>("paid_at")
                .unwrap_or_default(),
            amount_vat: row
                .try_get::<Decimal, _>("amount_vat")
                .unwrap_or(Decimal::ZERO),
            amount_gross: row
                .try_get::<Decimal, _>("amount_gross")
                .unwrap_or(Decimal::ZERO),
            currency: row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
        })
    })
}

async fn total_accounted_external_invoice_gross(
    conn: &mut sqlx::PgConnection,
    external_invoice_id: Uuid,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(amount_gross), 0)
           FROM accounting_entries
           WHERE source_external_invoice_id = $1
             AND entry_kind = 'external_invoice_payment'"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *conn)
    .await
}

async fn provider_payment_journal_target_gross(
    conn: &mut sqlx::PgConnection,
    external_invoice_id: Uuid,
) -> Result<Option<Decimal>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT COUNT(*)::bigint AS transaction_count,
                  COALESCE(SUM(
                      CASE WHEN transaction_type = 'payment'
                           THEN amount_gross ELSE -amount_gross END
                  ), 0) AS net_paid
           FROM external_invoice_provider_payment_transactions
           WHERE external_invoice_id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *conn)
    .await?;
    let transaction_count = row.try_get::<i64, _>("transaction_count").unwrap_or(0);
    Ok((transaction_count > 0).then(|| {
        row.try_get::<Decimal, _>("net_paid")
            .unwrap_or(Decimal::ZERO)
    }))
}

/// What the advances credited against an invoice paid for, by accounting
/// category: the gross and VAT of their pass-through share and the VAT of
/// the rest. The advance invoices' own payments were booked with this split,
/// and it is the split the settlement invoice prints for them
/// (`document::DeductedAdvance`), so both come from one source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CreditedAdvanceSplit {
    passthrough_gross: Decimal,
    passthrough_vat: Decimal,
    service_vat: Decimal,
}

impl CreditedAdvanceSplit {
    fn of(advances: &[document::DeductedAdvance]) -> Self {
        let mut split = Self::default();
        for row in advances.iter().flat_map(|advance| &advance.rows) {
            // Pass-through costs carry no VAT (durchlaufende Posten); their
            // rows are the 0 % pass-through group.
            if row.kind == document::VatGroupKind::Passthrough {
                split.passthrough_gross += row.gross;
                split.passthrough_vat += row.vat;
            } else {
                split.service_vat += row.vat;
            }
        }
        split
    }
}

/// Where the cash retained on an invoice (payments minus refunds) belongs, as
/// `(category, gross, VAT)` booking targets.
///
/// The split follows the invoice after its active credit notes: a credited
/// 0 % pass-through line no longer attracts cash, a credited 19 % line no
/// longer attracts VAT. Only cash up to what the patient still has to pay in
/// cash (adjusted total minus credited advances) is revenue; anything beyond
/// it — an overpayment, or a credit note not yet refunded — is patient credit
/// without VAT until it is refunded or moved to another invoice.
///
/// Credited advances were booked on their advance invoices with their own
/// split, so the cash of this invoice pays for what remains of each category:
/// the invoice's pass-through gross and VAT less the advances' (`credited`).
/// Summed over an order, every category then matches what was invoiced; a
/// remainder may be negative when an advance paid for services another
/// invoice billed.
fn invoice_cash_targets(
    context: &InvoicePaymentContext,
    credits: &[credit_notes::ExistingCredit],
    credited: CreditedAdvanceSplit,
    retained_gross: Decimal,
) -> [(&'static str, Decimal, Decimal); 3] {
    let (_, passthrough_vat, passthrough_gross) = invoice_passthrough_totals(&context.line_items);
    let (mut credited_gross, mut credited_vat) = (Decimal::ZERO, Decimal::ZERO);
    let (mut credited_passthrough_gross, mut credited_passthrough_vat) =
        (Decimal::ZERO, Decimal::ZERO);
    for credit in credits {
        credited_gross += credit.gross;
        credited_vat += credit.vat;
        let (gross, vat) = credit_notes::credited_passthrough(
            credit,
            passthrough_gross,
            passthrough_vat,
            context.total_gross,
        );
        credited_passthrough_gross += gross;
        credited_passthrough_vat += vat;
    }
    let adjusted_gross = (context.total_gross - credited_gross).max(Decimal::ZERO);
    let adjusted_vat = (context.total_vat - credited_vat).max(Decimal::ZERO);
    let adjusted_passthrough_gross = (passthrough_gross - credited_passthrough_gross)
        .max(Decimal::ZERO)
        .min(adjusted_gross);
    let adjusted_passthrough_vat = (passthrough_vat - credited_passthrough_vat)
        .max(Decimal::ZERO)
        .min(adjusted_vat);
    let cash_capacity = (adjusted_gross - context.prepayment_applied_amount).max(Decimal::ZERO);
    let revenue_gross = retained_gross.min(cash_capacity);
    let open_passthrough_gross = adjusted_passthrough_gross - credited.passthrough_gross;
    let open_passthrough_vat = adjusted_passthrough_vat - credited.passthrough_vat;
    let open_service_vat = adjusted_vat - adjusted_passthrough_vat - credited.service_vat;
    let passthrough_target =
        proportional_share(revenue_gross, open_passthrough_gross, cash_capacity);
    [
        (
            "service_revenue",
            revenue_gross - passthrough_target,
            proportional_share(revenue_gross, open_service_vat, cash_capacity),
        ),
        (
            "cost_passthrough_revenue",
            passthrough_target,
            proportional_share(revenue_gross, open_passthrough_vat, cash_capacity),
        ),
        (
            "patient_credit",
            retained_gross - revenue_gross,
            Decimal::ZERO,
        ),
    ]
}

struct InvoiceCashLine {
    category: String,
    amount_net: Decimal,
    amount_vat: Decimal,
    amount_gross: Decimal,
    financial_account_id: Option<Uuid>,
    currency: String,
    /// The order the reversed entries were booked on (reversal lines only).
    order_id: Option<Uuid>,
}

async fn invoice_cash_lines(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    is_refund: bool,
    is_reversal: bool,
    signed_gross: Decimal,
) -> Result<Vec<InvoiceCashLine>, sqlx::Error> {
    if is_reversal {
        // A reversal mirrors the original booked amounts and account, including
        // rounding. Recalculating it against today's default account is unsafe.
        let rows = sqlx::query(
            r#"SELECT entry.category, SUM(entry.amount_net) AS amount_net,
                      SUM(entry.amount_vat) AS amount_vat,
                      SUM(entry.amount_gross) AS amount_gross,
                      entry.financial_account_id, entry.currency,
                      (ARRAY_AGG(entry.order_id) FILTER (WHERE entry.order_id IS NOT NULL))[1]
                          AS order_id
               FROM accounting_entries entry
               WHERE entry.source_invoice_id = $1 AND entry.direction = 'income'
                 AND ((NOT $3 AND (
                     entry.source_invoice_payment_transaction_id = (
                         SELECT reverses_transaction_id FROM invoice_payment_transactions WHERE id = $2
                     ) OR (
                         entry.entry_kind = 'invoice_payment'
                         AND entry.source_invoice_payment_transaction_id IS NULL
                         AND EXISTS (
                             SELECT 1 FROM invoice_payment_transactions reversal
                             JOIN invoice_payment_transactions original ON original.id = reversal.reverses_transaction_id
                             WHERE reversal.id = $2 AND original.payment_method = 'legacy_import'
                               AND NOT EXISTS (SELECT 1 FROM accounting_entries linked
                                   WHERE linked.source_invoice_payment_transaction_id = original.id)
                         )
                     )
                 )) OR ($3 AND entry.source_invoice_refund_transaction_id = (
                     SELECT reverses_transaction_id FROM invoice_refund_transactions WHERE id = $2
                 )))
               GROUP BY entry.category, entry.financial_account_id, entry.currency"#,
        )
        .bind(context.invoice_id)
        .bind(transaction_id)
        .bind(is_refund)
        .fetch_all(&mut **transaction)
        .await?;
        let lines: Vec<_> = rows
            .into_iter()
            .map(|row| {
                Ok(InvoiceCashLine {
                    category: row.try_get("category")?,
                    amount_net: -row.try_get::<Decimal, _>("amount_net")?,
                    amount_vat: -row.try_get::<Decimal, _>("amount_vat")?,
                    amount_gross: -row.try_get::<Decimal, _>("amount_gross")?,
                    financial_account_id: row.try_get("financial_account_id")?,
                    currency: row.try_get("currency")?,
                    order_id: row.try_get("order_id")?,
                })
            })
            .collect::<Result<_, sqlx::Error>>()?;
        if lines.iter().map(|line| line.amount_gross).sum::<Decimal>() != signed_gross {
            return Err(sqlx::Error::Protocol(
                "Original payment accounting must be reconciled before reversal".to_string(),
            ));
        }
        return Ok(lines);
    }

    // Allocate the change in cumulative booked cash, so splitting one receipt
    // into installments cannot lose VAT cents. Invoice rows are locked by callers.
    let rows = sqlx::query(
        r#"SELECT category, COALESCE(SUM(amount_gross), 0) AS gross,
                  COALESCE(SUM(amount_vat), 0) AS vat
           FROM accounting_entries
           WHERE source_invoice_id = $1 AND direction = 'income'
             AND entry_kind IN ('invoice_payment', 'invoice_refund')
           GROUP BY category"#,
    )
    .bind(context.invoice_id)
    .fetch_all(&mut **transaction)
    .await?;
    let mut booked = BTreeMap::new();
    let mut previous_gross = Decimal::ZERO;
    for row in rows {
        let gross: Decimal = row.try_get("gross")?;
        previous_gross += gross;
        booked.insert(
            row.try_get::<String, _>("category")?,
            (gross, row.try_get::<Decimal, _>("vat")?),
        );
    }
    let retained_gross = previous_gross + signed_gross;
    let credited = if context.prepayment_applied_amount > Decimal::ZERO {
        CreditedAdvanceSplit::of(
            &document::load_deducted_advances(transaction, context.invoice_id).await?,
        )
    } else {
        CreditedAdvanceSplit::default()
    };
    // An advance books what each VAT category received by the splits frozen
    // on its payments (owner 2026-11-15, QA 2026-11-16 S1-1); otherwise pro
    // rata as before.
    let targets = match advance_rows::advance_booking_rows(transaction, context.invoice_id).await? {
        Some(paid) => advance_rows::advance_cash_targets(&paid, retained_gross),
        None => invoice_cash_targets(
            context,
            &credit_notes::load_active_credits(transaction, context.invoice_id).await?,
            credited,
            retained_gross,
        ),
    };
    Ok(targets
        .into_iter()
        .map(|(category, target_gross, target_vat)| {
            let (old_gross, old_vat) = booked.get(category).copied().unwrap_or_default();
            let amount_gross = target_gross - old_gross;
            let amount_vat = target_vat - old_vat;
            InvoiceCashLine {
                category: category.to_string(),
                amount_gross,
                amount_vat,
                amount_net: amount_gross - amount_vat,
                financial_account_id: None,
                currency: context.currency.clone(),
                order_id: None,
            }
        })
        .filter(|line| line.amount_gross != Decimal::ZERO || line.amount_vat != Decimal::ZERO)
        .collect())
}

#[allow(clippy::too_many_arguments)]
async fn insert_invoice_cash_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    transaction_type: &str,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
    is_refund: bool,
    receipt_account_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let is_reversal = transaction_type == "reversal";
    let signed_gross = if is_refund != is_reversal {
        -amount_gross
    } else {
        amount_gross
    };
    let entry_kind = if is_refund {
        "invoice_refund"
    } else {
        "invoice_payment"
    };
    if !is_refund && !is_reversal {
        advance_rows::freeze_advance_payment(transaction, context.invoice_id, transaction_id)
            .await?;
    }
    let lines = invoice_cash_lines(
        transaction,
        context,
        transaction_id,
        is_refund,
        is_reversal,
        signed_gross,
    )
    .await?;
    // A reversal stays on the accounts of the entries it reverses; a new
    // receipt goes to the account billing chose (QA T5-02), else the trigger
    // books it on the default account of the currency.
    let receipt_account_id = if is_reversal {
        None
    } else {
        receipt_account_id
    };
    // A counterparty invoice has no order of its own (`invoices.order_id` is
    // empty); its cash is booked on the order it names internally, so the
    // accounting register shows that order (QA T5-11). A reversal keeps the
    // order of the entries it reverses, also when the link changed since.
    let related_order_id = if context.order_id.is_none() && !is_reversal {
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT related_order_id FROM invoices WHERE id = $1")
            .bind(context.invoice_id)
            .fetch_optional(&mut **transaction)
            .await?
            .flatten()
    } else {
        None
    };
    for line in lines {
        let order_id = context.order_id.or(if is_reversal {
            line.order_id
        } else {
            related_order_id
        });
        sqlx::query(
            r#"INSERT INTO accounting_entries (
                entry_kind, direction, category, source_invoice_id,
                source_invoice_payment_transaction_id, source_invoice_refund_transaction_id,
                order_id, patient_id, entry_date, description,
                amount_net, amount_vat, amount_gross, currency, metadata, created_by, financial_account_id
            ) VALUES ($1, 'income', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)"#,
        )
        .bind(entry_kind).bind(&line.category).bind(context.invoice_id)
        .bind((!is_refund).then_some(transaction_id)).bind(is_refund.then_some(transaction_id))
        .bind(order_id).bind(context.patient_id).bind(entry_date)
        .bind(format!("{} {} {}", entry_kind, transaction_type, context.invoice_number))
        .bind(line.amount_net).bind(line.amount_vat).bind(line.amount_gross).bind(line.currency)
        .bind(json!({
            "invoice_number": context.invoice_number,
            "invoice_payment_transaction_id": (!is_refund).then_some(transaction_id),
            "invoice_refund_transaction_id": is_refund.then_some(transaction_id),
            "payment_transaction_type": (!is_refund).then_some(transaction_type),
            "refund_transaction_type": is_refund.then_some(transaction_type),
            "payment_method": payment_method, "payment_reference": payment_reference,
        }))
        .bind(actor_id).bind(line.financial_account_id.or(receipt_account_id))
        .execute(&mut **transaction).await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn insert_invoice_payment_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    transaction_type: &str,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    insert_invoice_cash_accounting_entries(
        transaction,
        context,
        transaction_id,
        transaction_type,
        amount_gross,
        payment_method,
        payment_reference,
        entry_date,
        actor_id,
        false,
        None,
    )
    .await
}

/// A new receipt booked on the GMED account billing chose (QA T5-02);
/// `None` books it on the default account of the currency.
#[allow(clippy::too_many_arguments)]
async fn insert_invoice_receipt_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
    financial_account_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    insert_invoice_cash_accounting_entries(
        transaction,
        context,
        transaction_id,
        "payment",
        amount_gross,
        payment_method,
        payment_reference,
        entry_date,
        actor_id,
        false,
        financial_account_id,
    )
    .await
}

/// Checks the GMED account a receipt is booked on (QA T5-02): an active
/// account of the invoice currency, opened on or before the receipt day
/// (an earlier movement would fall outside its balance).
async fn check_receipt_account(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    account_id: Uuid,
    currency: &str,
    received_on: NaiveDate,
) -> Result<(), axum::response::Response> {
    let account = sqlx::query(
        r#"SELECT currency, is_active, opening_balance_on
           FROM company_financial_accounts
           WHERE id = $1"#,
    )
    .bind(account_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(%error, %account_id, "load the account of an invoice receipt");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    })?;
    let Some(account) = account else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment account not found",
        ));
    };
    if !account
        .try_get::<String, _>("currency")
        .unwrap_or_default()
        .eq_ignore_ascii_case(currency)
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Payment account currency does not match the invoice",
        ));
    }
    if !account.try_get::<bool, _>("is_active").unwrap_or(false) {
        return Err(err(StatusCode::CONFLICT, "Payment account is inactive"));
    }
    if account
        .try_get::<NaiveDate, _>("opening_balance_on")
        .is_ok_and(|opening_on| received_on < opening_on)
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Payment date precedes the opening balance of the payment account",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn insert_invoice_refund_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    transaction_type: &str,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    insert_invoice_cash_accounting_entries(
        transaction,
        context,
        transaction_id,
        transaction_type,
        amount_gross,
        payment_method,
        payment_reference,
        entry_date,
        actor_id,
        true,
        None,
    )
    .await
}

/// Locks the GMED cash accounts an invoice cash booking may take money
/// from: the default account of the invoice currency (new payments and
/// refunds are booked there) and, for a reversal or correction, the accounts
/// the original payment was booked on. See
/// [`crate::routes::company_financial_accounts::CashAccountGuard`].
async fn lock_invoice_cash_accounts(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    original_payment_id: Option<Uuid>,
) -> Result<crate::routes::company_financial_accounts::CashAccountGuard, sqlx::Error> {
    let mut account_ids = Vec::new();
    if let Some(account_id) = crate::routes::company_financial_accounts::default_account_id(
        transaction,
        &context.currency,
    )
    .await?
    {
        account_ids.push(account_id);
    }
    account_ids.extend(
        sqlx::query_scalar::<_, Uuid>(
            r#"SELECT DISTINCT financial_account_id
               FROM accounting_entries
               WHERE financial_account_id IS NOT NULL
                 AND (
                     ($1::uuid IS NOT NULL AND source_invoice_payment_transaction_id = $1)
                     OR (
                         source_invoice_id = $2
                         AND source_invoice_payment_transaction_id IS NULL
                     )
                 )"#,
        )
        .bind(original_payment_id)
        .bind(context.invoice_id)
        .fetch_all(&mut **transaction)
        .await?,
    );
    crate::routes::company_financial_accounts::CashAccountGuard::lock(transaction, &account_ids)
        .await
}

/// Synchronises `external_invoice_payment` accounting entries for an external
/// invoice inside the caller's transaction while guarding any affected GMED
/// cash accounts (`Kasse`) against going negative.
///
/// Returns `Ok(Some(available))` when the expense booking would take a guarded
/// cash account below zero (the caller must roll back or return 422), or
/// `Ok(None)` when the sync succeeded or no delta was needed.
pub async fn sync_external_invoice_accounting_entries_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    external_invoice_id: Uuid,
    actor_id: Option<Uuid>,
) -> Result<Option<Decimal>, sqlx::Error> {
    let Some(context) =
        load_external_invoice_accounting_context(&mut *tx, external_invoice_id).await?
    else {
        return Ok(None);
    };

    let already_accounted =
        total_accounted_external_invoice_gross(&mut *tx, external_invoice_id).await?;
    let target_gross =
        match provider_payment_journal_target_gross(&mut *tx, external_invoice_id).await? {
            Some(value) => value,
            None if context.status == "paid" && context.paid_by == "agency" => context.amount_gross,
            None => Decimal::ZERO,
        };
    let delta_gross = round_accounting_money(target_gross - already_accounted);
    if delta_gross == Decimal::ZERO {
        return Ok(None);
    }

    let mut account_ids = Vec::new();
    if let Some(account_id) =
        crate::routes::company_financial_accounts::default_account_id(&mut *tx, &context.currency)
            .await?
    {
        account_ids.push(account_id);
    }
    account_ids.extend(
        sqlx::query_scalar::<_, Uuid>(
            r#"SELECT DISTINCT financial_account_id
               FROM accounting_entries
               WHERE source_external_invoice_id = $1
                 AND financial_account_id IS NOT NULL"#,
        )
        .bind(external_invoice_id)
        .fetch_all(&mut **tx)
        .await?,
    );
    let cash_guard =
        crate::routes::company_financial_accounts::CashAccountGuard::lock(&mut *tx, &account_ids)
            .await?;

    let delta_vat = proportional_share(delta_gross, context.amount_vat, context.amount_gross);
    let delta_net = delta_gross - delta_vat;
    let entry_date = crate::app_time::date_of(context.paid_at.unwrap_or_else(Utc::now));

    insert_accounting_entry(
        &mut *tx,
        AccountingEntryInsert {
            entry_kind: "external_invoice_payment",
            direction: "expense",
            category: "provider_expense",
            source_invoice_id: None,
            source_external_invoice_id: Some(context.external_invoice_id),
            order_id: Some(context.order_id),
            patient_id: Some(context.patient_id),
            entry_date,
            description: format!(
                "External invoice payment {}",
                context.external_invoice_number
            ),
            amount_net: delta_net,
            amount_vat: delta_vat,
            amount_gross: delta_gross,
            currency: &context.currency,
            metadata: serde_json::json!({
                "external_invoice_number": context.external_invoice_number,
                "payment_delta_gross": decimal_to_string(delta_gross),
                "paid_by": context.paid_by,
            }),
            created_by: actor_id,
        },
    )
    .await?;

    cash_guard.refused(&mut *tx).await
}

pub async fn sync_external_invoice_accounting_entries_from_current_state(
    state: &AppState,
    external_invoice_id: Uuid,
    actor_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    if let Some(available) =
        sync_external_invoice_accounting_entries_tx(&mut tx, external_invoice_id, actor_id).await?
    {
        return Err(sqlx::Error::Protocol(format!(
            "Cash account cannot go below zero (available: {available})"
        )));
    }
    tx.commit().await
}

fn validate_dunning_level_transition(
    existing_levels: &[String],
    level: &str,
) -> Result<(), &'static str> {
    match level {
        "first" => {
            if existing_levels.iter().any(|existing| existing == "first") {
                return Err("First reminder already exists for this invoice");
            }
        }
        "second" => {
            if !existing_levels.iter().any(|existing| existing == "first") {
                return Err("Second reminder requires a first reminder");
            }
            if existing_levels.iter().any(|existing| existing == "second") {
                return Err("Second reminder already exists for this invoice");
            }
        }
        "collections" => {
            if !existing_levels.iter().any(|existing| existing == "second") {
                return Err("Collections escalation requires a second reminder");
            }
            if existing_levels
                .iter()
                .any(|existing| existing == "collections")
            {
                return Err("Collections escalation already exists for this invoice");
            }
        }
        _ => {}
    }

    Ok(())
}

/// The order of an invoice's dunning letters: by escalation level. An invoice
/// has each level at most once (unique index `idx_invoice_dunning_unique_level`)
/// and the levels are sent in this order, so this is the sending order without
/// relying on the clock: `sent_at` / `created_at` are the `now()` of separate
/// transactions and came out of order when the database clock stepped back
/// (flaky `invoices_api` dunning test, 2026-10-12).
fn dunning_level_order(alias: &str) -> String {
    format!(
        "CASE {alias}.level WHEN 'first' THEN 1 WHEN 'second' THEN 2 WHEN 'collections' THEN 3 ELSE 4 END, {alias}.sent_at, {alias}.id"
    )
}

async fn load_existing_dunning_levels(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
        "SELECT level FROM invoice_dunning_events dunning WHERE invoice_id = $1 ORDER BY {}",
        dunning_level_order("dunning")
    )))
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
}

/// The level whose letter must have expired before `level` is sent.
fn previous_dunning_level(level: &str) -> Option<&'static str> {
    match level {
        "second" => Some("first"),
        "collections" => Some("second"),
        _ => None,
    }
}

/// A letter's deadline has passed once the day after it has begun (Berlin
/// calendar), as for the automatic run.
fn dunning_deadline_passed(deadline: NaiveDate, today: NaiveDate) -> bool {
    deadline < today
}

/// The previous level of `level` and the payment deadline its letter set,
/// when that letter was sent. Events recorded before letters existed count
/// from the day they were sent.
async fn previous_dunning_deadline(
    state: &AppState,
    invoice_id: Uuid,
    level: &str,
) -> Result<Option<(&'static str, NaiveDate)>, sqlx::Error> {
    let Some(previous) = previous_dunning_level(level) else {
        return Ok(None);
    };
    let Some(row) = sqlx::query(
        r#"SELECT payment_due_date, sent_at
           FROM invoice_dunning_events
           WHERE invoice_id = $1 AND level = $2"#,
    )
    .bind(invoice_id)
    .bind(previous)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(None);
    };
    let deadline = match row.try_get::<Option<NaiveDate>, _>("payment_due_date")? {
        Some(date) => date,
        None => {
            let mut conn = state.db.acquire().await?;
            dunning_letters::dunning_payment_due_date(
                invoice_document_date(row.try_get::<DateTime<Utc>, _>("sent_at")?),
                dunning_letters::load_dunning_payment_term_days(&mut conn).await?,
            )
        }
    };
    Ok(Some((previous, deadline)))
}

/// Automatic reminders are sent by the system, not by a person: the event
/// keeps no author (`automatic`), the audit row no actor, and the UI shows
/// "System" with a translated note (QA D2-12). Before 2026-10-12 the oldest
/// active Billing user was named instead.
const AUTO_DUNNING_TRIGGER: &str = "invoice_scheduler";

/// Released, unpaid invoices with a due date. Invoices with an active
/// dunning block (Mahnsperre) are left out entirely: neither reminders nor the
/// overdue escalation apply to them.
async fn load_auto_dunning_candidates(
    state: &AppState,
) -> Result<Vec<AutoDunningCandidate>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT i.id, i.status, i.due_date, i.total_gross, i.credited_amount, i.paid_amount,
                  i.prepayment_applied_amount,
                  COALESCE(debt.status, 'not_required') AS debt_status,
                  max(ide.sent_at) FILTER (WHERE ide.level = 'first') AS first_sent_at,
                  max(ide.sent_at) FILTER (WHERE ide.level = 'second') AS second_sent_at,
                  max(ide.sent_at) FILTER (WHERE ide.level = 'collections') AS collections_sent_at,
                  max(ide.payment_due_date) FILTER (WHERE ide.level = 'first') AS first_payment_due_date,
                  max(ide.payment_due_date) FILTER (WHERE ide.level = 'second') AS second_payment_due_date
           FROM invoices i
           LEFT JOIN invoice_dunning_events ide ON ide.invoice_id = i.id
           LEFT JOIN order_debt_management debt ON debt.order_id = i.order_id
           WHERE i.due_date IS NOT NULL
             AND i.status NOT IN ('draft', 'paid', 'cancelled')
             AND NOT EXISTS (
                 SELECT 1 FROM invoice_dunning_blocks block
                 WHERE block.invoice_id = i.id AND block.cleared_at IS NULL
             )
           GROUP BY i.id, i.status, i.due_date, i.total_gross,
                    i.credited_amount, i.paid_amount, i.prepayment_applied_amount, debt.status"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| AutoDunningCandidate {
            invoice_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            due_date: row
                .try_get::<NaiveDate, _>("due_date")
                .unwrap_or_else(|_| crate::app_time::today()),
            total_gross: row
                .try_get::<Decimal, _>("total_gross")
                .unwrap_or(Decimal::ZERO),
            credited_amount: row
                .try_get::<Decimal, _>("credited_amount")
                .unwrap_or(Decimal::ZERO),
            paid_amount: row
                .try_get::<Decimal, _>("paid_amount")
                .unwrap_or(Decimal::ZERO),
            prepayment_applied_amount: row
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO),
            first_sent_at: row
                .try_get::<Option<DateTime<Utc>>, _>("first_sent_at")
                .unwrap_or_default(),
            second_sent_at: row
                .try_get::<Option<DateTime<Utc>>, _>("second_sent_at")
                .unwrap_or_default(),
            collections_sent_at: row
                .try_get::<Option<DateTime<Utc>>, _>("collections_sent_at")
                .unwrap_or_default(),
            first_payment_due_date: row
                .try_get::<Option<NaiveDate>, _>("first_payment_due_date")
                .unwrap_or_default(),
            second_payment_due_date: row
                .try_get::<Option<NaiveDate>, _>("second_payment_due_date")
                .unwrap_or_default(),
            debt_status: row
                .try_get::<String, _>("debt_status")
                .unwrap_or_else(|_| "not_required".to_string()),
        })
        .collect())
}

/// Audit row of an automatic step, without a human actor, in the step's
/// transaction.
async fn write_system_invoice_audit_tx(
    conn: &mut sqlx::PgConnection,
    action: &str,
    invoice_id: Uuid,
    context: Value,
) -> Result<(), sqlx::Error> {
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            action.to_string(),
            None,
            "invoice",
            Some(invoice_id),
            context,
        ),
    )
    .await
}

/// Order debt states in which billing handles the debt by hand: a payment
/// plan runs or the case was escalated, so no automatic reminder is sent.
fn debt_state_stops_auto_dunning(debt_status: &str) -> bool {
    matches!(debt_status, "payment_plan" | "escalated")
}

/// The next automatic reminder level, if one is due today (Berlin calendar):
/// the first one once the grace period after the due date has passed, each
/// later one after its delay and once the previous letter's own payment
/// deadline has passed.
fn next_auto_dunning_level(
    candidate: &AutoDunningCandidate,
    today: NaiveDate,
    rules: AutoDunningRules,
) -> Option<&'static str> {
    if candidate.collections_sent_at.is_some() {
        return None;
    }
    let letter_deadline = |sent_at: DateTime<Utc>, stored: Option<NaiveDate>| {
        stored.unwrap_or_else(|| {
            dunning_letters::dunning_payment_due_date(
                crate::app_time::date_of(sent_at),
                rules.letter_term_days,
            )
        })
    };
    let Some(first_sent_at) = candidate.first_sent_at else {
        return (candidate.due_date + chrono::Duration::days(rules.grace_days.max(0)) < today)
            .then_some("first");
    };

    let Some(second_sent_at) = candidate.second_sent_at else {
        return (crate::app_time::date_of(first_sent_at)
            <= today - chrono::Duration::days(rules.second_delay_days)
            && letter_deadline(first_sent_at, candidate.first_payment_due_date) < today)
            .then_some("second");
    };

    (crate::app_time::date_of(second_sent_at)
        <= today - chrono::Duration::days(rules.collections_delay_days)
        && letter_deadline(second_sent_at, candidate.second_payment_due_date) < today)
        .then_some("collections")
}

/// `auto_dunning_grace_days` (0 to 90), else the default.
async fn load_auto_dunning_grace_days(state: &AppState) -> Result<i64, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT value #>> '{}' FROM system_settings WHERE key = 'auto_dunning_grace_days'",
    )
    .fetch_optional(&state.db)
    .await?
    .and_then(|value| value.trim().parse::<i64>().ok())
    .filter(|value| (0..=90).contains(value))
    .unwrap_or(DEFAULT_AUTO_DUNNING_GRACE_DAYS))
}

async fn load_auto_dunning_delay_days(state: &AppState) -> Result<(i64, i64), sqlx::Error> {
    let second_delay_days = sqlx::query_scalar::<_, String>(
        r#"SELECT value::text
           FROM system_settings
           WHERE key = 'auto_dunning_second_delay_days'"#,
    )
    .fetch_optional(&state.db)
    .await?
    .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
    .filter(|value| *value > 0)
    .unwrap_or(DEFAULT_AUTO_DUNNING_SECOND_DELAY_DAYS);

    let collections_delay_days = sqlx::query_scalar::<_, String>(
        r#"SELECT value::text
           FROM system_settings
           WHERE key = 'auto_dunning_collections_delay_days'"#,
    )
    .fetch_optional(&state.db)
    .await?
    .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
    .filter(|value| *value > 0)
    .unwrap_or(DEFAULT_AUTO_DUNNING_COLLECTIONS_DELAY_DAYS);

    Ok((second_delay_days, collections_delay_days))
}

pub async fn run_auto_dunning_scheduler_once(
    state: &AppState,
) -> Result<AutoDunningRunSummary, sqlx::Error> {
    let today = crate::app_time::today();
    let (second_delay_days, collections_delay_days) = load_auto_dunning_delay_days(state).await?;
    let rules = AutoDunningRules {
        grace_days: load_auto_dunning_grace_days(state).await?,
        second_delay_days,
        collections_delay_days,
        letter_term_days: {
            let mut conn = state.db.acquire().await?;
            dunning_letters::load_dunning_payment_term_days(&mut conn).await?
        },
    };
    let mut summary = AutoDunningRunSummary::default();

    for candidate in load_auto_dunning_candidates(state).await? {
        let open_balance = (candidate.total_gross
            - candidate.credited_amount
            - candidate.paid_amount
            - candidate.prepayment_applied_amount)
            .max(Decimal::ZERO);
        if open_balance <= Decimal::ZERO || candidate.due_date >= today {
            continue;
        }
        // A reminder demands what the statement and the portal show as to
        // pay: the invoice's own open amount, less a paid advance of its
        // order not credited yet (QA 2026-10-31). A credit balance on
        // another invoice is only named in the letter; Billing applies it
        // explicitly (owner decision 2026-11-12).
        let balance_due =
            advance_application::invoice_amount_to_pay(&state.db, candidate.invoice_id)
                .await?
                .unwrap_or(open_balance);
        if balance_due <= Decimal::ZERO {
            continue;
        }

        if candidate.status != "overdue" {
            // The status change and its audit row are one transaction; lock
            // the invoice first and re-verify live status, dunning block, and
            // amount to pay so a concurrent payment/credit/block cannot race.
            let mut transaction = state.db.begin().await?;
            let locked_status = sqlx::query_scalar::<_, String>(
                "SELECT status::text FROM invoices WHERE id = $1 FOR UPDATE",
            )
            .bind(candidate.invoice_id)
            .fetch_optional(&mut *transaction)
            .await?;
            let mut marked = false;
            let mut live_overdue_balance = balance_due;
            if let Some(status) = locked_status
                && !matches!(status.as_str(), "draft" | "paid" | "cancelled" | "overdue")
                && !dunning_blocks::is_blocked(&mut transaction, candidate.invoice_id).await?
            {
                let live_due = advance_application::invoice_amount_to_pay_on(
                    &mut *transaction,
                    candidate.invoice_id,
                )
                .await?
                .unwrap_or(Decimal::ZERO);
                if live_due > Decimal::ZERO {
                    live_overdue_balance = live_due;
                    let result = sqlx::query(
                        "UPDATE invoices
                         SET status = 'overdue'
                         WHERE id = $1
                           AND status NOT IN ('draft', 'paid', 'cancelled', 'overdue')",
                    )
                    .bind(candidate.invoice_id)
                    .execute(&mut *transaction)
                    .await?;
                    marked = result.rows_affected() > 0;
                    if marked {
                        write_system_invoice_audit_tx(
                            &mut transaction,
                            "auto_mark_invoice_overdue",
                            candidate.invoice_id,
                            serde_json::json!({
                                "trigger": AUTO_DUNNING_TRIGGER,
                                "due_date": candidate.due_date.to_string(),
                                "balance_due": decimal_to_string(live_overdue_balance),
                            }),
                        )
                        .await?;
                    }
                }
            }
            transaction.commit().await?;

            if marked {
                summary.overdue_marked += 1;
                crate::realtime::publish_invoice_event(
                    state,
                    None,
                    "invoice.overdue_marked",
                    candidate.invoice_id,
                    serde_json::json!({
                        "trigger": AUTO_DUNNING_TRIGGER,
                        "status": "overdue",
                        "due_date": candidate.due_date.to_string(),
                        "balance_due": decimal_to_string(live_overdue_balance),
                    }),
                )
                .await;
            }
        }

        // A payment plan or an escalated case is handled by billing itself.
        if debt_state_stops_auto_dunning(&candidate.debt_status) {
            continue;
        }
        let Some(level) = next_auto_dunning_level(&candidate, today, rules) else {
            continue;
        };

        let existing_levels = load_existing_dunning_levels(state, candidate.invoice_id).await?;
        if validate_dunning_level_transition(&existing_levels, level).is_err() {
            continue;
        }

        // The event, its letter and its audit row are written together: a
        // dunning step without the letter it sends is not recorded. Lock the
        // invoice first and re-verify live status, block, and amount to pay
        // inside the transaction.
        let mut transaction = state.db.begin().await?;
        let Some(locked_status) = sqlx::query_scalar::<_, String>(
            "SELECT status::text FROM invoices WHERE id = $1 FOR UPDATE",
        )
        .bind(candidate.invoice_id)
        .fetch_optional(&mut *transaction)
        .await?
        else {
            continue;
        };
        if matches!(locked_status.as_str(), "draft" | "paid" | "cancelled")
            || dunning_blocks::is_blocked(&mut transaction, candidate.invoice_id).await?
        {
            continue;
        }
        let live_balance_due =
            advance_application::invoice_amount_to_pay_on(&mut *transaction, candidate.invoice_id)
                .await?
                .unwrap_or(Decimal::ZERO);
        if live_balance_due <= Decimal::ZERO {
            continue;
        }
        let payment_due_date = dunning_letters::dunning_payment_due_date(
            invoice_document_date(Utc::now()),
            dunning_letters::load_dunning_payment_term_days(&mut transaction).await?,
        );
        let inserted = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO invoice_dunning_events (
                    invoice_id, level, note, due_date_snapshot, balance_due, created_by,
                    payment_due_date, automatic
               ) VALUES ($1, $2, NULL, $3, $4, NULL, $5, true)
               ON CONFLICT (invoice_id, level) DO NOTHING
               RETURNING id"#,
        )
        .bind(candidate.invoice_id)
        .bind(level)
        .bind(Some(candidate.due_date))
        .bind(live_balance_due)
        .bind(payment_due_date)
        .fetch_optional(&mut *transaction)
        .await?;
        let mut letter_blob = None;
        if let Some(dunning_event_id) = inserted {
            match dunning_letters::store_dunning_letter(
                &mut transaction,
                candidate.invoice_id,
                dunning_event_id,
                None,
            )
            .await
            {
                Ok(letter) => letter_blob = letter.and_then(|letter| letter.blob),
                Err(_) => {
                    tracing::error!(invoice_id = %candidate.invoice_id, dunning_level = level, "auto dunning letter could not be stored; retried on the next run");
                    continue;
                }
            }
            let audited = write_system_invoice_audit_tx(
                &mut transaction,
                "auto_create_invoice_dunning_event",
                candidate.invoice_id,
                serde_json::json!({
                    "trigger": AUTO_DUNNING_TRIGGER,
                    "level": level,
                    "balance_due": decimal_to_string(live_balance_due),
                    "due_date_snapshot": candidate.due_date.to_string(),
                    "payment_due_date": payment_due_date.to_string(),
                    "dunning_event_id": inserted,
                    "grace_days": rules.grace_days,
                }),
            )
            .await;
            if let Err(error) = audited {
                if let Some(blob) = letter_blob {
                    blob.discard().await;
                }
                return Err(error);
            }
        }
        if let Err(error) = transaction.commit().await {
            if let Some(blob) = letter_blob {
                blob.discard().await;
            }
            return Err(error);
        }

        if inserted.is_some() {
            summary.dunning_events_created += 1;
            crate::realtime::publish_invoice_event(
                state,
                None,
                "invoice.dunning_created",
                candidate.invoice_id,
                serde_json::json!({
                    "trigger": AUTO_DUNNING_TRIGGER,
                    "level": level,
                    "balance_due": decimal_to_string(live_balance_due),
                    "due_date_snapshot": candidate.due_date.to_string(),
                }),
            )
            .await;
        }
    }

    Ok(summary)
}

pub fn spawn_auto_dunning_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            AUTO_DUNNING_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            match run_auto_dunning_scheduler_once(&state).await {
                Ok(summary) => {
                    if summary.overdue_marked > 0 || summary.dunning_events_created > 0 {
                        tracing::info!(
                            overdue_marked = summary.overdue_marked,
                            dunning_events_created = summary.dunning_events_created,
                            "Auto dunning scheduler applied invoice updates"
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(error = %error, "Auto dunning scheduler failed");
                }
            }
        }
    });
}

fn invoice_pdf_color(kind: InvoicePdfColor) -> Color {
    match kind {
        InvoicePdfColor::Primary => Color::Rgb(Rgb::new(0.28, 0.31, 0.36, None)),
        InvoicePdfColor::Muted => Color::Rgb(Rgb::new(0.41, 0.44, 0.48, None)),
        InvoicePdfColor::Body => Color::Rgb(Rgb::new(0.08, 0.09, 0.10, None)),
    }
}

fn pt_to_mm(value: f32) -> f32 {
    value * 0.352_778
}

fn invoice_pdf_line_height_mm(size_pt: f32, multiplier: f32) -> f32 {
    pt_to_mm(size_pt * multiplier)
}

/// Height of a heading (text_block with `before_mm`) followed by one-line
/// label/value table rows, as `InvoicePdfLayout` draws them. Used to keep the
/// payment details on one page: an IBAN alone on the next page is easy to
/// miss when paying.
fn invoice_pdf_heading_with_rows_height_mm(heading_pt: f32, before_mm: f32, rows: usize) -> f32 {
    let row_mm = unicode_cap_height_mm(9.3, false) + unicode_descender_mm(9.3, false) + 4.4 + 0.4;
    before_mm + invoice_pdf_line_height_mm(heading_pt, 1.35) + rows as f32 * row_mm
}

fn invoice_pdf_mm_to_pt(value: f32) -> Pt {
    Pt(value * 2.834_646)
}

fn append_invoice_pdf_filled_rect(
    ops: &mut Vec<Op>,
    x_mm: f32,
    y_mm: f32,
    width_mm: f32,
    height_mm: f32,
    color: Color,
) {
    let rect = Rect {
        x: invoice_pdf_mm_to_pt(x_mm),
        y: invoice_pdf_mm_to_pt(y_mm),
        width: invoice_pdf_mm_to_pt(width_mm),
        height: invoice_pdf_mm_to_pt(height_mm),
        mode: Some(PaintMode::Fill),
        winding_order: Some(WindingOrder::NonZero),
    };
    ops.push(Op::SetFillColor { col: color });
    ops.push(Op::DrawPolygon {
        polygon: rect.to_polygon(),
    });
}

#[cfg(test)]
fn invoice_pdf_text_width_mm(text: &str, font_size_pt: f32) -> f32 {
    onest_text_width_mm(text, font_size_pt, false)
}

fn wrap_invoice_text(
    text: &str,
    font_size_pt: f32,
    available_width_mm: f32,
    bold: bool,
) -> Vec<String> {
    wrap_unicode_text(text, font_size_pt, available_width_mm, bold)
}

fn append_invoice_pdf_text_line(
    ops: &mut Vec<Op>,
    text: &str,
    x_mm: f32,
    y_mm: f32,
    size_pt: f32,
    font: &PdfFontHandle,
    color: InvoicePdfColor,
) {
    ops.push(Op::SetFont {
        font: font.clone(),
        size: Pt(size_pt),
    });
    ops.push(Op::StartTextSection);
    ops.push(Op::SetTextCursor {
        pos: Point::new(Mm(x_mm), Mm(y_mm)),
    });
    ops.push(Op::SetFillColor {
        col: invoice_pdf_color(color),
    });
    ops.push(unicode_show_text_op(text));
    ops.push(Op::EndTextSection);
}

fn invoice_pdf_footer_line(page_label: &str, page_number: usize, total_pages: usize) -> String {
    format!("{page_label}: {page_number}/{total_pages}")
}

impl InvoicePdfLayout {
    fn new(
        document_reference: String,
        brand: PatientPdfBrand,
        page_label: String,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
    ) -> Self {
        Self::with_typography(
            document_reference,
            brand,
            page_label,
            regular_font,
            bold_font,
            false,
            false,
        )
    }

    fn new_onest(
        document_reference: String,
        brand: PatientPdfBrand,
        page_label: String,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
    ) -> Self {
        Self::with_typography(
            document_reference,
            brand,
            page_label,
            regular_font,
            bold_font,
            true,
            true,
        )
    }

    fn with_typography(
        document_reference: String,
        brand: PatientPdfBrand,
        page_label: String,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
        use_onest: bool,
        show_fold_marks: bool,
    ) -> Self {
        Self {
            pages: Vec::new(),
            page_ops: Vec::new(),
            y_mm: INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM,
            document_reference,
            brand,
            page_label,
            regular_font,
            bold_font,
            footer_side_lines: Vec::new(),
            active_table_header: None,
            use_onest,
            show_fold_marks,
            is_probe: false,
        }
    }

    fn text_width(&self, text: &str, size_pt: f32, bold: bool) -> f32 {
        if self.use_onest {
            onest_text_width_mm(text, size_pt, bold)
        } else {
            unicode_text_width_mm(text, size_pt, bold)
        }
    }

    fn cap_height(&self, size_pt: f32, bold: bool) -> f32 {
        if self.use_onest {
            onest_cap_height_mm(size_pt, bold)
        } else {
            unicode_cap_height_mm(size_pt, bold)
        }
    }

    fn descender(&self, size_pt: f32, bold: bool) -> f32 {
        if self.use_onest {
            onest_descender_mm(size_pt, bold)
        } else {
            unicode_descender_mm(size_pt, bold)
        }
    }

    fn wrap_text(&self, text: &str, size_pt: f32, max_width_mm: f32, bold: bool) -> Vec<String> {
        if self.use_onest {
            wrap_onest_text(text, size_pt, max_width_mm, bold)
        } else {
            wrap_invoice_text(text, size_pt, max_width_mm, bold)
        }
    }

    fn set_footer_side_lines(&mut self, lines: Vec<String>) {
        self.footer_side_lines = lines;
    }

    fn set_active_table_header(&mut self, cells: &[(&str, f32, InvoicePdfCellAlign)]) {
        self.active_table_header = Some(
            cells
                .iter()
                .map(|(text, width, align)| ((*text).to_string(), *width, *align))
                .collect(),
        );
    }

    fn clear_active_table_header(&mut self) {
        self.active_table_header = None;
    }

    fn available_width(&self, indent_mm: f32) -> f32 {
        (INVOICE_PDF_CONTENT_WIDTH_MM - indent_mm).max(50.0)
    }

    fn finish_page(&mut self) {
        if self.page_ops.is_empty() {
            return;
        }

        let reference = format!("Dokument-Nr.: {}", self.document_reference);
        let reference_size_pt = 8.2;
        let reference_x_mm = (INVOICE_PDF_PAGE_WIDTH_MM
            - INVOICE_PDF_RIGHT_MARGIN_MM
            - self.text_width(&reference, reference_size_pt, self.use_onest))
        .max(INVOICE_PDF_LEFT_MARGIN_MM);
        append_invoice_pdf_text_line(
            &mut self.page_ops,
            &reference,
            reference_x_mm,
            INVOICE_PDF_HEADER_REFERENCE_Y_MM,
            reference_size_pt,
            if self.use_onest {
                &self.bold_font
            } else {
                &self.regular_font
            },
            InvoicePdfColor::Body,
        );
        if self.show_fold_marks {
            append_din5008_fold_marks(&mut self.page_ops);
        }
        // The GMED logo heads every page (client 2026-12-01).
        self.page_ops.extend(crate::pdf_logo::gmed_logo_ops(
            INVOICE_PDF_LEFT_MARGIN_MM,
            INVOICE_PDF_HEADER_LOGO_TOP_MM,
            INVOICE_PDF_HEADER_LOGO_HEIGHT_MM,
            Color::Rgb(Rgb::new(0.05, 0.06, 0.07, None)),
        ));
        if self.footer_side_lines.is_empty() {
            if self.use_onest {
                append_company_chrome_onest(
                    &mut self.page_ops,
                    &self.brand,
                    &self.regular_font,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                    INVOICE_PDF_HEADER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                );
            } else {
                append_company_chrome(
                    &mut self.page_ops,
                    &self.brand,
                    &self.regular_font,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                    INVOICE_PDF_HEADER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                );
            }
        } else if self.use_onest {
            append_company_chrome_with_side_column_onest(
                &mut self.page_ops,
                &self.brand,
                &self.regular_font,
                INVOICE_PDF_LEFT_MARGIN_MM,
                INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                INVOICE_PDF_HEADER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                INVOICE_PDF_FOOTER_SIDE_X_MM,
                &self.footer_side_lines,
            );
        } else {
            append_company_chrome_with_side_column(
                &mut self.page_ops,
                &self.brand,
                &self.regular_font,
                INVOICE_PDF_LEFT_MARGIN_MM,
                INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                INVOICE_PDF_HEADER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                INVOICE_PDF_FOOTER_SIDE_X_MM,
                &self.footer_side_lines,
            );
        }

        self.pages.push(PdfPage::new(
            Mm(INVOICE_PDF_PAGE_WIDTH_MM),
            Mm(INVOICE_PDF_PAGE_HEIGHT_MM),
            std::mem::take(&mut self.page_ops),
        ));
        self.y_mm = INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM;
    }

    fn ensure_space(&mut self, needed_mm: f32) -> bool {
        if self.y_mm - needed_mm < INVOICE_PDF_CONTENT_BOTTOM_MM {
            self.finish_page();
            return true;
        }
        false
    }

    fn spacer(&mut self, amount_mm: f32) {
        if amount_mm <= 0.0 {
            return;
        }
        self.ensure_space(amount_mm);
        self.y_mm -= amount_mm;
    }

    /// The height `render` takes, drawn on a page without an end.
    fn measured_height(&self, render: impl FnOnce(&mut Self)) -> f32 {
        const PROBE_TOP_MM: f32 = 10_000.0;
        let mut probe = Self {
            pages: Vec::new(),
            page_ops: Vec::new(),
            y_mm: PROBE_TOP_MM,
            document_reference: String::new(),
            brand: self.brand.clone(),
            page_label: String::new(),
            regular_font: self.regular_font.clone(),
            bold_font: self.bold_font.clone(),
            footer_side_lines: Vec::new(),
            active_table_header: None,
            use_onest: self.use_onest,
            show_fold_marks: false,
            is_probe: true,
        };
        render(&mut probe);
        PROBE_TOP_MM - probe.y_mm
    }

    /// Starts the next page when a block of `height_mm` does not fit below
    /// but fits on an empty page, so the block is not split.
    fn keep_together(&mut self, height_mm: f32) {
        let page_top_mm = INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM;
        // A row asks for 0.4 mm below it (see `table_row`).
        let needed_mm = height_mm + 0.4;
        if self.y_mm < page_top_mm
            && self.y_mm - needed_mm < INVOICE_PDF_CONTENT_BOTTOM_MM
            && needed_mm <= page_top_mm - INVOICE_PDF_CONTENT_BOTTOM_MM
        {
            self.finish_page();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_block(
        &mut self,
        text: &str,
        size_pt: f32,
        bold: bool,
        indent_mm: f32,
        color: InvoicePdfColor,
        before_mm: f32,
        after_mm: f32,
    ) {
        let lines = self.wrap_text(text, size_pt, self.available_width(indent_mm), bold);
        if lines.is_empty() {
            return;
        }

        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let line_height_mm = invoice_pdf_line_height_mm(size_pt, 1.35);
        let cap_mm = self.cap_height(size_pt, bold);
        let x_mm = INVOICE_PDF_LEFT_MARGIN_MM + indent_mm;
        let font = if bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };

        for line in lines {
            self.ensure_space(line_height_mm);
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                x_mm,
                self.y_mm - cap_mm,
                size_pt,
                &font,
                color,
            );
            self.y_mm -= line_height_mm;
        }

        if after_mm > 0.0 {
            self.spacer(after_mm);
        }
    }

    /// A line set at the bottom of the last page, right above the footer
    /// (owner 2026-12-13); on a full page it moves to the next one.
    fn text_above_footer(&mut self, text: &str, size_pt: f32, color: InvoicePdfColor) {
        let lines = self.wrap_text(text, size_pt, self.available_width(0.0), false);
        if lines.is_empty() {
            return;
        }
        let line_height_mm = invoice_pdf_line_height_mm(size_pt, 1.35);
        let cap_mm = self.cap_height(size_pt, false);
        let desc_mm = self.descender(size_pt, false);
        let visual_height_mm =
            (lines.len().saturating_sub(1) as f32) * line_height_mm + cap_mm + desc_mm;
        // Seat the note directly above the footer divider rule.
        let anchor_top_mm = INVOICE_PDF_FOOTER_RULE_Y_MM + 2.0 + visual_height_mm;
        if self.y_mm - 3.5 < anchor_top_mm {
            self.finish_page();
        }
        let mut cursor_top_mm = self.y_mm.min(anchor_top_mm);
        let font = self.regular_font.clone();
        for line in lines {
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                INVOICE_PDF_LEFT_MARGIN_MM,
                cursor_top_mm - cap_mm,
                size_pt,
                &font,
                color,
            );
            cursor_top_mm -= line_height_mm;
        }
        self.y_mm = cursor_top_mm;
    }

    /// Munich DIN 5008 B two-column header: left envelope-window address block
    /// (return line + recipient) and right frameless key-value metadata rows.
    fn din5008_header(
        &mut self,
        sender_line: &str,
        recipient_heading: &str,
        recipient_name: &str,
        recipient_lines: &[String],
        recipient_vat_id: Option<&str>,
        meta_cells: &[(&str, String)],
    ) {
        const LEFT_COL_WIDTH_MM: f32 = 85.0;
        const RIGHT_COL_X_MM: f32 = INVOICE_PDF_LEFT_MARGIN_MM + 90.0;
        const RIGHT_COL_WIDTH_MM: f32 = INVOICE_PDF_CONTENT_WIDTH_MM - 90.0; // 84.0 mm
        const RIGHT_COL_END_X_MM: f32 = RIGHT_COL_X_MM + RIGHT_COL_WIDTH_MM;

        let top_y_mm = self.y_mm;
        let regular = self.regular_font.clone();
        let bold = self.bold_font.clone();

        // ── Left column: return address line + hairline + recipient ──
        let mut left_y = top_y_mm;
        let sender_pt = [6.0_f32, 5.8, 5.6, 5.4]
            .into_iter()
            .find(|&pt| self.text_width(sender_line, pt, false) <= LEFT_COL_WIDTH_MM)
            .unwrap_or(5.4);
        let sender_cap = self.cap_height(sender_pt, false);
        let sender_step = invoice_pdf_line_height_mm(sender_pt, 1.32);
        for line in self.wrap_text(sender_line, sender_pt, LEFT_COL_WIDTH_MM, false) {
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                INVOICE_PDF_LEFT_MARGIN_MM,
                left_y - sender_cap,
                sender_pt,
                &regular,
                InvoicePdfColor::Muted,
            );
            left_y -= sender_step;
        }
        left_y -= 0.8;
        append_invoice_pdf_filled_rect(
            &mut self.page_ops,
            INVOICE_PDF_LEFT_MARGIN_MM,
            left_y,
            LEFT_COL_WIDTH_MM,
            0.2,
            Color::Rgb(Rgb::new(0.84, 0.86, 0.88, None)),
        );
        left_y -= 2.6;

        let label_pt = 6.6;
        let label_cap = self.cap_height(label_pt, false);
        append_invoice_pdf_text_line(
            &mut self.page_ops,
            recipient_heading,
            INVOICE_PDF_LEFT_MARGIN_MM,
            left_y - label_cap,
            label_pt,
            &regular,
            InvoicePdfColor::Muted,
        );
        left_y -= invoice_pdf_line_height_mm(label_pt, 1.35) + 0.6;

        let name_pt = 10.0;
        let name_cap = self.cap_height(name_pt, true);
        let name_step = invoice_pdf_line_height_mm(name_pt, 1.32);
        for line in self.wrap_text(recipient_name, name_pt, LEFT_COL_WIDTH_MM, true) {
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                INVOICE_PDF_LEFT_MARGIN_MM,
                left_y - name_cap,
                name_pt,
                &bold,
                InvoicePdfColor::Body,
            );
            left_y -= name_step;
        }
        left_y -= 0.4;

        let addr_pt = 9.4;
        let addr_cap = self.cap_height(addr_pt, false);
        let addr_step = invoice_pdf_line_height_mm(addr_pt, 1.38);
        for raw_line in recipient_lines {
            for line in self.wrap_text(raw_line, addr_pt, LEFT_COL_WIDTH_MM, false) {
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    &line,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    left_y - addr_cap,
                    addr_pt,
                    &regular,
                    InvoicePdfColor::Body,
                );
                left_y -= addr_step;
            }
        }
        if let Some(vat_id) = recipient_vat_id {
            left_y -= 0.8;
            let vat_pt = 8.4;
            let vat_cap = self.cap_height(vat_pt, false);
            let vat_step = invoice_pdf_line_height_mm(vat_pt, 1.32);
            for line in self.wrap_text(vat_id, vat_pt, LEFT_COL_WIDTH_MM, false) {
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    &line,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    left_y - vat_cap,
                    vat_pt,
                    &regular,
                    InvoicePdfColor::Body,
                );
                left_y -= vat_step;
            }
        }

        // ── Right column: frameless DIN 5008 key-value metadata rows ──
        let mut right_y = top_y_mm - 3.0;
        let meta_pt = 8.2;
        let meta_cap = self.cap_height(meta_pt, false);
        let meta_val_cap = self.cap_height(meta_pt, true);
        let meta_desc = self.descender(meta_pt, true);
        let meta_step = invoice_pdf_line_height_mm(meta_pt, 1.32);
        let row_pad_bottom = 1.5;
        let row_gap = 1.4;
        let hairline = Color::Rgb(Rgb::new(0.92, 0.93, 0.95, None));

        for (index, (label, value)) in meta_cells.iter().enumerate() {
            let label_w = self.text_width(label, meta_pt, false);
            let value_w = self.text_width(value, meta_pt, true);
            if label_w + value_w + 4.0 <= RIGHT_COL_WIDTH_MM {
                let baseline = right_y - meta_cap.max(meta_val_cap);
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    label,
                    RIGHT_COL_X_MM,
                    baseline,
                    meta_pt,
                    &regular,
                    InvoicePdfColor::Muted,
                );
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    value,
                    (RIGHT_COL_END_X_MM - value_w).max(RIGHT_COL_X_MM),
                    baseline,
                    meta_pt,
                    &bold,
                    InvoicePdfColor::Body,
                );
                right_y = baseline - meta_desc - row_pad_bottom;
            } else {
                // Long label or long value: stack cleanly right-aligned so nothing overlaps.
                let label_lines = self.wrap_text(label, meta_pt, RIGHT_COL_WIDTH_MM, false);
                for line in &label_lines {
                    append_invoice_pdf_text_line(
                        &mut self.page_ops,
                        line,
                        RIGHT_COL_X_MM,
                        right_y - meta_cap,
                        meta_pt,
                        &regular,
                        InvoicePdfColor::Muted,
                    );
                    right_y -= meta_step;
                }
                let value_lines = self.wrap_text(value, meta_pt, RIGHT_COL_WIDTH_MM, true);
                for line in &value_lines {
                    let w = self.text_width(line, meta_pt, true);
                    append_invoice_pdf_text_line(
                        &mut self.page_ops,
                        line,
                        (RIGHT_COL_END_X_MM - w).max(RIGHT_COL_X_MM),
                        right_y - meta_val_cap,
                        meta_pt,
                        &bold,
                        InvoicePdfColor::Body,
                    );
                    right_y -= meta_step;
                }
                right_y -= 0.4;
            }
            if index + 1 < meta_cells.len() {
                append_invoice_pdf_filled_rect(
                    &mut self.page_ops,
                    RIGHT_COL_X_MM,
                    right_y,
                    RIGHT_COL_WIDTH_MM,
                    0.16,
                    hairline.clone(),
                );
                right_y -= row_gap;
            }
        }

        self.y_mm = left_y.min(right_y) - 7.0;
    }

    /// Two-column card of labelled values. Each label sits above its value and
    /// long values wrap instead of being cut: identifiers such as the invoice
    /// or order number must be printed in full.
    fn meta_grid(&mut self, cells: &[(&str, String)]) {
        if cells.is_empty() {
            return;
        }
        const COLUMN_GAP_MM: f32 = 8.0;
        const CARD_PADDING_X_MM: f32 = 4.5;
        const CARD_PADDING_Y_MM: f32 = 3.5;
        const ROW_GAP_MM: f32 = 2.6;
        const LABEL_VALUE_GAP_MM: f32 = 1.2;
        const LABEL_SIZE_PT: f32 = 7.0;
        const VALUE_SIZE_PT: f32 = 9.5;

        let label_cap_mm = unicode_cap_height_mm(LABEL_SIZE_PT, false);
        let value_cap_mm = unicode_cap_height_mm(VALUE_SIZE_PT, true);
        let value_desc_mm = unicode_descender_mm(VALUE_SIZE_PT, true);
        let value_line_height_mm = invoice_pdf_line_height_mm(VALUE_SIZE_PT, 1.3);
        let column_width_mm =
            (INVOICE_PDF_CONTENT_WIDTH_MM - CARD_PADDING_X_MM * 2.0 - COLUMN_GAP_MM) / 2.0;
        let wrapped = cells
            .iter()
            .map(|(_, value)| {
                let lines = wrap_invoice_text(value, VALUE_SIZE_PT, column_width_mm, true);
                if lines.is_empty() {
                    vec!["—".to_string()]
                } else {
                    lines
                }
            })
            .collect::<Vec<_>>();
        let row_heights = wrapped
            .chunks(2)
            .map(|row| {
                let lines = row.iter().map(Vec::len).max().unwrap_or(1);
                label_cap_mm
                    + LABEL_VALUE_GAP_MM
                    + (lines.saturating_sub(1) as f32) * value_line_height_mm
                    + value_cap_mm
                    + value_desc_mm
            })
            .collect::<Vec<_>>();
        let card_height_mm = CARD_PADDING_Y_MM * 2.0
            + row_heights.iter().sum::<f32>()
            + ROW_GAP_MM * (row_heights.len().saturating_sub(1)) as f32;

        self.spacer(2.5);
        self.ensure_space(card_height_mm);
        let card_top_mm = self.y_mm;
        let card_bottom_mm = card_top_mm - card_height_mm;
        append_invoice_pdf_filled_rect(
            &mut self.page_ops,
            INVOICE_PDF_LEFT_MARGIN_MM,
            card_bottom_mm,
            INVOICE_PDF_CONTENT_WIDTH_MM,
            card_height_mm,
            Color::Rgb(Rgb::new(0.968, 0.970, 0.973, None)),
        );
        let border = Color::Rgb(Rgb::new(0.86, 0.87, 0.88, None));
        for (x_mm, y_mm, width_mm, height_mm) in [
            (
                INVOICE_PDF_LEFT_MARGIN_MM,
                card_top_mm - 0.2,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                0.2,
            ),
            (
                INVOICE_PDF_LEFT_MARGIN_MM,
                card_bottom_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                0.2,
            ),
            (
                INVOICE_PDF_LEFT_MARGIN_MM,
                card_bottom_mm,
                0.2,
                card_height_mm,
            ),
            (
                INVOICE_PDF_LEFT_MARGIN_MM + INVOICE_PDF_CONTENT_WIDTH_MM - 0.2,
                card_bottom_mm,
                0.2,
                card_height_mm,
            ),
        ] {
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                x_mm,
                y_mm,
                width_mm,
                height_mm,
                border.clone(),
            );
        }

        let mut row_top_mm = card_top_mm - CARD_PADDING_Y_MM;
        for (row_index, row_height_mm) in row_heights.iter().enumerate() {
            for column in 0..2 {
                let index = row_index * 2 + column;
                let (Some((label, _)), Some(lines)) = (cells.get(index), wrapped.get(index)) else {
                    continue;
                };
                let text_x_mm = INVOICE_PDF_LEFT_MARGIN_MM
                    + CARD_PADDING_X_MM
                    + column as f32 * (column_width_mm + COLUMN_GAP_MM);
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    label,
                    text_x_mm,
                    row_top_mm - label_cap_mm,
                    LABEL_SIZE_PT,
                    &self.regular_font,
                    InvoicePdfColor::Muted,
                );
                let first_value_baseline_mm =
                    row_top_mm - label_cap_mm - LABEL_VALUE_GAP_MM - value_cap_mm;
                for (line_index, line) in lines.iter().enumerate() {
                    append_invoice_pdf_text_line(
                        &mut self.page_ops,
                        line,
                        text_x_mm,
                        first_value_baseline_mm - line_index as f32 * value_line_height_mm,
                        VALUE_SIZE_PT,
                        &self.bold_font,
                        InvoicePdfColor::Body,
                    );
                }
            }
            row_top_mm -= row_height_mm + ROW_GAP_MM;
        }
        self.y_mm = card_bottom_mm;
        self.spacer(5.5);
    }

    fn table_row(
        &mut self,
        cells: &[(&str, f32, InvoicePdfCellAlign)],
        bold: bool,
        header: bool,
        emphasized: bool,
    ) {
        self.draw_table_row(cells, bold, header, emphasized, true, false);
    }

    fn position_row(&mut self, cells: &[(&str, f32, InvoicePdfCellAlign)]) {
        self.draw_table_row(cells, false, false, false, true, true);
    }

    fn draw_table_row(
        &mut self,
        cells: &[(&str, f32, InvoicePdfCellAlign)],
        bold: bool,
        header: bool,
        emphasized: bool,
        allow_repeat_header: bool,
        bold_last_column: bool,
    ) {
        if cells.is_empty() {
            return;
        }
        let total_width_mm: f32 = cells.iter().map(|(_, width_mm, _)| width_mm).sum();
        let width_scale = if total_width_mm > 0.0 {
            INVOICE_PDF_CONTENT_WIDTH_MM / total_width_mm
        } else {
            1.0
        };
        let normalized = cells
            .iter()
            .map(|(text, width_mm, align)| (*text, width_mm * width_scale, *align))
            .collect::<Vec<_>>();
        let font_size_pt = if header {
            6.9
        } else if emphasized {
            9.8
        } else if bold {
            8.9
        } else {
            8.8
        };
        let line_height_mm = invoice_pdf_line_height_mm(font_size_pt, 1.32);
        let cap_mm = self.cap_height(font_size_pt, bold);
        let desc_mm = if header {
            0.25
        } else {
            self.descender(font_size_pt, bold)
        };
        let col_count = normalized.len();
        let wrapped = normalized
            .iter()
            .enumerate()
            .map(|(idx, (text, width_mm, _))| {
                let cell_bold = bold || (bold_last_column && idx + 1 == col_count);
                let text = if header {
                    text.to_uppercase()
                } else {
                    (*text).to_string()
                };
                let inner_width_mm = (width_mm - INVOICE_PDF_CELL_PAD_X_MM * 2.0).max(6.0);
                // A line break in a cell starts a new wrapped paragraph.
                text.lines()
                    .flat_map(|paragraph| {
                        self.wrap_text(paragraph, font_size_pt, inner_width_mm, cell_bold)
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let line_count = wrapped.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let pad_y_mm = if header {
            2.2
        } else if emphasized {
            2.6
        } else {
            2.3
        };
        let top_rule_mm = if emphasized {
            0.45
        } else if header && self.use_onest {
            0.35
        } else {
            0.0
        };
        let bottom_rule_mm = if header {
            0.35
        } else if emphasized {
            0.45
        } else {
            0.18
        };
        let text_block_mm =
            (line_count.saturating_sub(1) as f32) * line_height_mm + cap_mm + desc_mm;
        let row_height_mm = top_rule_mm + pad_y_mm + text_block_mm + pad_y_mm + bottom_rule_mm;

        let broke_page = self.ensure_space(row_height_mm + 0.4);
        if broke_page
            && !header
            && allow_repeat_header
            && !self.is_probe
            && let Some(repeat) = self.active_table_header.clone()
        {
            let repeat_refs = repeat
                .iter()
                .map(|(text, width, align)| (text.as_str(), *width, *align))
                .collect::<Vec<_>>();
            self.draw_table_row(&repeat_refs, true, true, false, false, false);
        }

        let row_top_mm = self.y_mm;
        let row_bottom_mm = row_top_mm - row_height_mm;
        if emphasized {
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                INVOICE_PDF_LEFT_MARGIN_MM,
                row_top_mm - top_rule_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                top_rule_mm,
                invoice_pdf_color(InvoicePdfColor::Body),
            );
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                INVOICE_PDF_LEFT_MARGIN_MM,
                row_bottom_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                bottom_rule_mm,
                invoice_pdf_color(InvoicePdfColor::Body),
            );
        } else {
            if header && self.use_onest {
                // Munich DIN 5008 open header: crisp ink top and bottom rules, zero box fill.
                append_invoice_pdf_filled_rect(
                    &mut self.page_ops,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    row_top_mm - top_rule_mm,
                    INVOICE_PDF_CONTENT_WIDTH_MM,
                    top_rule_mm,
                    invoice_pdf_color(InvoicePdfColor::Body),
                );
            } else if header {
                append_invoice_pdf_filled_rect(
                    &mut self.page_ops,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    row_bottom_mm,
                    INVOICE_PDF_CONTENT_WIDTH_MM,
                    row_height_mm,
                    Color::Rgb(Rgb::new(0.955, 0.957, 0.961, None)),
                );
            }
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                INVOICE_PDF_LEFT_MARGIN_MM,
                row_bottom_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                bottom_rule_mm,
                if header {
                    invoice_pdf_color(InvoicePdfColor::Body)
                } else {
                    Color::Rgb(Rgb::new(0.89, 0.90, 0.92, None))
                },
            );
        }
        let first_baseline_mm = row_top_mm - top_rule_mm - pad_y_mm - cap_mm;
        let mut x_mm = INVOICE_PDF_LEFT_MARGIN_MM;
        for (idx, ((_, width_mm, align), lines)) in
            normalized.iter().zip(wrapped.iter()).enumerate()
        {
            let cell_bold = bold || (bold_last_column && idx + 1 == col_count);
            let font = if cell_bold {
                &self.bold_font
            } else {
                &self.regular_font
            };
            let pad_left = if idx == 0 && self.use_onest {
                0.0
            } else {
                INVOICE_PDF_CELL_PAD_X_MM
            };
            let pad_right = if idx + 1 == col_count && self.use_onest {
                0.0
            } else {
                INVOICE_PDF_CELL_PAD_X_MM
            };
            for (line_index, line) in lines.iter().enumerate() {
                let text_x_mm = match align {
                    InvoicePdfCellAlign::Left => x_mm + pad_left,
                    InvoicePdfCellAlign::Right => (x_mm + width_mm
                        - pad_right
                        - self.text_width(line, font_size_pt, cell_bold))
                    .max(x_mm + pad_left),
                };
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    line,
                    text_x_mm,
                    first_baseline_mm - line_index as f32 * line_height_mm,
                    font_size_pt,
                    font,
                    if header {
                        InvoicePdfColor::Muted
                    } else {
                        InvoicePdfColor::Body
                    },
                );
            }
            x_mm += *width_mm;
        }
        self.y_mm = row_bottom_mm;
    }

    fn summary_row(&mut self, label: &str, value: &str, bold: bool, emphasized: bool) {
        if !self.use_onest {
            self.table_row(
                &[
                    ("", 74.0, InvoicePdfCellAlign::Left),
                    (label, 66.0, InvoicePdfCellAlign::Right),
                    (value, 34.0, InvoicePdfCellAlign::Right),
                ],
                bold,
                false,
                emphasized,
            );
            return;
        }
        // Munich DIN 5008 Option A: compact right-half accounting summary block
        // (x = 104..192 mm, width = 88 mm), with double accounting underline on
        // the final payable total and zero gray/orange box fill.
        const SUMMARY_X_MM: f32 = INVOICE_PDF_LEFT_MARGIN_MM + 86.0; // 104.0 mm
        const SUMMARY_WIDTH_MM: f32 = INVOICE_PDF_CONTENT_WIDTH_MM - 86.0; // 88.0 mm
        const VALUE_COL_MM: f32 = 34.0;
        const LABEL_COL_MM: f32 = SUMMARY_WIDTH_MM - VALUE_COL_MM - 2.0; // 52.0 mm

        let font_size_pt = if emphasized { 10.6 } else { 8.9 };
        let effective_bold = bold || emphasized;
        let line_height_mm = invoice_pdf_line_height_mm(font_size_pt, 1.3);
        let cap_mm = self.cap_height(font_size_pt, effective_bold);
        let desc_mm = self.descender(font_size_pt, effective_bold);
        let label_lines = self.wrap_text(label, font_size_pt, LABEL_COL_MM, effective_bold);
        let line_count = label_lines.len().max(1);
        let pad_top_mm = if emphasized { 2.8 } else { 1.9 };
        let pad_bottom_mm = if emphasized { 2.8 } else { 1.9 };
        let top_rule_mm = if emphasized { 0.45 } else { 0.0 };
        let bottom_rule_mm = if emphasized { 1.15 } else { 0.16 };
        let text_block_mm =
            (line_count.saturating_sub(1) as f32) * line_height_mm + cap_mm + desc_mm;
        let row_height_mm =
            top_rule_mm + pad_top_mm + text_block_mm + pad_bottom_mm + bottom_rule_mm;

        if emphasized {
            self.spacer(1.2);
        }
        self.ensure_space(row_height_mm + 0.4);
        let row_top_mm = self.y_mm;
        let row_bottom_mm = row_top_mm - row_height_mm;
        let ink = invoice_pdf_color(InvoicePdfColor::Body);

        if emphasized {
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                SUMMARY_X_MM,
                row_top_mm - top_rule_mm,
                SUMMARY_WIDTH_MM,
                top_rule_mm,
                ink.clone(),
            );
            // Classic German accounting double underline below the final payable total.
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                SUMMARY_X_MM,
                row_bottom_mm + 0.85,
                SUMMARY_WIDTH_MM,
                0.28,
                ink.clone(),
            );
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                SUMMARY_X_MM,
                row_bottom_mm,
                SUMMARY_WIDTH_MM,
                0.35,
                ink,
            );
        } else {
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                SUMMARY_X_MM,
                row_bottom_mm,
                SUMMARY_WIDTH_MM,
                bottom_rule_mm,
                Color::Rgb(Rgb::new(0.92, 0.93, 0.95, None)),
            );
        }

        let font = if effective_bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };
        let label_color = if effective_bold {
            InvoicePdfColor::Body
        } else {
            InvoicePdfColor::Muted
        };
        let first_baseline = row_top_mm - top_rule_mm - pad_top_mm - cap_mm;
        for (idx, line) in label_lines.iter().enumerate() {
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                line,
                SUMMARY_X_MM,
                first_baseline - idx as f32 * line_height_mm,
                font_size_pt,
                &font,
                label_color,
            );
        }
        let val_w = self.text_width(value, font_size_pt, effective_bold);
        let val_x = (SUMMARY_X_MM + SUMMARY_WIDTH_MM - val_w).max(SUMMARY_X_MM + LABEL_COL_MM);
        append_invoice_pdf_text_line(
            &mut self.page_ops,
            value,
            val_x,
            first_baseline,
            font_size_pt,
            &font,
            InvoicePdfColor::Body,
        );
        self.y_mm = row_bottom_mm;
    }

    fn finish(mut self) -> Vec<PdfPage> {
        self.finish_page();
        let total_pages = self.pages.len();
        let page_label = self.page_label.clone();
        let regular_font = self.regular_font.clone();
        let use_onest = self.use_onest;
        for (index, page) in self.pages.iter_mut().enumerate() {
            let label = invoice_pdf_footer_line(&page_label, index + 1, total_pages);
            let label_w = if use_onest {
                onest_text_width_mm(&label, 7.2, false)
            } else {
                unicode_text_width_mm(&label, 7.2, false)
            };
            let label_x_mm = (INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM - label_w)
                .max(INVOICE_PDF_LEFT_MARGIN_MM);
            append_invoice_pdf_text_line(
                &mut page.ops,
                &label,
                label_x_mm,
                INVOICE_PDF_PAGE_COUNTER_Y_MM,
                7.2,
                &regular_font,
                InvoicePdfColor::Muted,
            );
        }
        self.pages
    }
}

/// «Rabatt 10 %: −36,00 € netto», the line printed under a discounted
/// position of an invoice or credit note.
fn invoice_pdf_discount_text(
    language: &str,
    discount: zugferd::LineDiscount,
    currency: &str,
) -> String {
    format!(
        "{} {} %: {} {}",
        invoice_pdf_label(language, "line_discount"),
        format_invoice_pdf_number(language, &discount.percent.to_string()),
        format_invoice_pdf_deduction(&discount.amount.to_string(), currency),
        invoice_pdf_label(language, "net_suffix"),
    )
}

fn invoice_pdf_label<'a>(language: &str, key: &'a str) -> &'a str {
    match (language, key) {
        ("uk", "invoice_title") => "Рахунок",
        ("ru", "invoice_title") => "Счёт",
        ("en", "invoice_title") => "Invoice",
        (_, "invoice_title") => "Rechnung",
        ("uk", "page_label") => "Сторінка",
        ("ru", "page_label") => "Страница",
        ("en", "page_label") => "Page",
        (_, "page_label") => "Seite",
        ("uk", "issued_on") => "Дата рахунку",
        ("ru", "issued_on") => "Дата счёта",
        ("en", "issued_on") => "Invoice date",
        (_, "issued_on") => "Rechnungsdatum",
        ("uk", "draft_number") => "Чернетка",
        ("ru", "draft_number") => "Черновик",
        ("en", "draft_number") => "Draft",
        (_, "draft_number") => "Entwurf",
        ("uk", "draft_notice") => {
            "ЧЕРНЕТКА — не є рахунком. Номер і дату рахунку буде присвоєно під час випуску."
        }
        ("ru", "draft_notice") => {
            "ЧЕРНОВИК — не является счётом. Номер и дата счёта присваиваются при выпуске."
        }
        ("en", "draft_notice") => {
            "DRAFT – not a valid invoice. The number and invoice date are assigned on release."
        }
        (_, "draft_notice") => {
            "ENTWURF – keine gültige Rechnung. Nummer und Rechnungsdatum werden bei der Ausstellung vergeben."
        }
        ("uk", "invoice_number") => "Номер рахунку",
        ("ru", "invoice_number") => "Номер счёта",
        ("en", "invoice_number") => "Invoice number",
        (_, "invoice_number") => "Rechnungsnummer",
        ("uk", "recipient_heading") => "Одержувач рахунку",
        ("ru", "recipient_heading") => "Получатель счёта",
        ("en", "recipient_heading") => "Bill to",
        (_, "recipient_heading") => "Rechnungsempfänger",
        ("uk", "service_period") => "Період надання послуг",
        ("ru", "service_period") => "Период оказания услуг",
        ("en", "service_period") => "Service period",
        (_, "service_period") => "Leistungszeitraum",
        ("uk", "service_date") => "Дата надання послуг",
        ("ru", "service_date") => "Дата оказания услуг",
        ("en", "service_date") => "Service date",
        (_, "service_date") => "Leistungsdatum",
        // § 14 Abs. 4 Nr. 6 UStG, UStAE 14.5 Abs. 17: an invoice for services
        // still ahead says so instead of a service date.
        ("uk", "service_not_rendered") => "послуги ще не надано (рахунок до надання послуг)",
        ("ru", "service_not_rendered") => "услуги ещё не оказаны (счёт до оказания услуг)",
        ("en", "service_not_rendered") => "not yet rendered (invoiced before the service)",
        (_, "service_not_rendered") => {
            "Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)"
        }
        // Next to the date of the rendered services: the services the same
        // invoice bills ahead of their delivery.
        ("uk", "service_remaining") => "Решта послуг",
        ("ru", "service_remaining") => "Остальные услуги",
        ("en", "service_remaining") => "Other services",
        (_, "service_remaining") => "Übrige Leistungen",
        ("uk", "service_date_is_invoice_date") => "відповідає даті рахунку",
        ("ru", "service_date_is_invoice_date") => "соответствует дате счёта",
        ("en", "service_date_is_invoice_date") => "same as the invoice date",
        (_, "service_date_is_invoice_date") => "entspricht dem Rechnungsdatum",
        ("uk", "column_net") => "Нетто",
        ("ru", "column_net") => "Нетто",
        ("en", "column_net") => "Net",
        (_, "column_net") => "Netto",
        ("uk", "column_vat") => "ПДВ",
        ("ru", "column_vat") => "НДС",
        ("en", "column_vat") => "VAT",
        (_, "column_vat") => "MwSt.",
        ("uk", "column_gross") => "Брутто",
        ("ru", "column_gross") => "Брутто",
        ("en", "column_gross") => "Gross",
        (_, "column_gross") => "Brutto",
        ("uk", "vat_group_zero_rated") => "0 % (звільнено від ПДВ)",
        ("ru", "vat_group_zero_rated") => "0 % (освобождено от НДС)",
        ("en", "vat_group_zero_rated") => "0 % (VAT exempt)",
        (_, "vat_group_zero_rated") => "0 % (steuerbefreit)",
        ("uk", "vat_group_passthrough") => "Перевиставлені витрати (0 %)",
        ("ru", "vat_group_passthrough") => "Перевыставленные расходы (0 %)",
        ("en", "vat_group_passthrough") => "Pass-through costs (0 %)",
        (_, "vat_group_passthrough") => "Durchlaufende Posten (0 %)",
        ("uk", "vat_total_row") => "Разом",
        ("ru", "vat_total_row") => "Итого",
        ("en", "vat_total_row") => "Total",
        (_, "vat_total_row") => "Summe",
        ("uk", "invoice_amount") => "Сума рахунку",
        ("ru", "invoice_amount") => "Сумма счёта",
        ("en", "invoice_amount") => "Invoice total",
        (_, "invoice_amount") => "Rechnungsbetrag",
        ("uk", "amount_payable") => "До сплати",
        ("ru", "amount_payable") => "К оплате",
        ("en", "amount_payable") => "Amount due",
        (_, "amount_payable") => "Zahlbetrag",
        ("uk", "vat_exemption_note") => "Звільнення від ПДВ",
        ("ru", "vat_exemption_note") => "Освобождение от НДС",
        ("en", "vat_exemption_note") => "VAT exemption",
        (_, "vat_exemption_note") => "Steuerbefreiung",
        // Owner 2026-11-16: issue date and «payable by» date are two rows.
        ("uk", "due_date") => "Сплатити до",
        ("ru", "due_date") => "Оплатить до",
        ("en", "due_date") => "Payable by",
        (_, "due_date") => "Zahlbar bis",
        // The invoice names the client «Kunde» (owner 2026-12-13).
        ("uk", "patient_id") => "ID клієнта",
        ("ru", "patient_id") => "ID клиента",
        ("en", "patient_id") => "Customer ID",
        (_, "patient_id") => "Kunden-ID",
        ("uk", "patient_name") => "Клієнт",
        ("ru", "patient_name") => "Клиент",
        ("en", "patient_name") => "Customer",
        (_, "patient_name") => "Kunde",
        // Owner 2026-12-13: the line above the positions, the note under
        // the totals and the label of the bank details, on every invoice.
        ("uk", "items_intro") => "За наші послуги дозвольте виставити:",
        ("ru", "items_intro") => "За наши услуги позвольте выставить:",
        ("en", "items_intro") => "For our services we charge:",
        (_, "items_intro") => "Für unsere Bemühungen erlauben wir uns zu berechnen:",
        ("uk", "service_date_note") => {
            "Якщо не вказано інше, дата надання послуг відповідає даті рахунку."
        }
        ("ru", "service_date_note") => {
            "Если не указано иное, дата оказания услуг соответствует дате счёта."
        }
        ("en", "service_date_note") => {
            "Unless stated otherwise, the service date is the invoice date."
        }
        (_, "service_date_note") => {
            "Wenn nicht anders angegeben entspricht das Leistungsdatum dem Rechnungsdatum."
        }
        ("uk", "bank_details") => "Банківські реквізити:",
        ("ru", "bank_details") => "Банковские реквизиты:",
        ("en", "bank_details") => "Bank details:",
        (_, "bank_details") => "Bankverbindung:",
        ("uk", "service_recipient") => "Отримувач послуг (Leistungsempfänger)",
        ("ru", "service_recipient") => "Получатель услуг (Leistungsempfänger)",
        ("en", "service_recipient") => "Service recipient (Leistungsempfänger)",
        (_, "service_recipient") => "Leistungsempfänger",
        ("uk", "order_number") => "Замовлення",
        ("ru", "order_number") => "Заказ",
        ("en", "order_number") => "Order",
        (_, "order_number") => "Auftrag",
        ("uk", "quote_number") => "Кошторис",
        ("ru", "quote_number") => "Смета",
        ("en", "quote_number") => "Quote",
        (_, "quote_number") => "Angebot",
        ("uk", "vat_id") => "ІПН ПДВ (USt-IdNr.)",
        ("ru", "vat_id") => "ИНН НДС (USt-IdNr.)",
        ("en", "vat_id") => "VAT ID",
        (_, "vat_id") => "USt-IdNr.",
        ("uk", "tax_number") => "Податковий номер",
        ("ru", "tax_number") => "Налоговый номер",
        ("en", "tax_number") => "Tax number",
        (_, "tax_number") => "Steuernummer",
        ("uk", "invoice_type") => "Тип рахунку",
        ("ru", "invoice_type") => "Тип счёта",
        ("en", "invoice_type") => "Invoice type",
        (_, "invoice_type") => "Rechnungstyp",
        ("uk", "totals_heading") => "Підсумки",
        ("ru", "totals_heading") => "Итоги",
        ("en", "totals_heading") => "Totals",
        (_, "totals_heading") => "Summen",
        ("uk", "total_net") => "Нетто",
        ("ru", "total_net") => "Нетто",
        ("en", "total_net") => "Net total",
        (_, "total_net") => "Netto",
        ("uk", "total_vat") => "ПДВ",
        ("ru", "total_vat") => "НДС",
        ("en", "total_vat") => "VAT",
        (_, "total_vat") => "MwSt.",
        ("uk", "total_gross") => "Брутто",
        ("ru", "total_gross") => "Итого",
        ("en", "total_gross") => "Gross total",
        (_, "total_gross") => "Brutto",
        ("uk", "paid_amount") => "Сплачено",
        ("ru", "paid_amount") => "Оплачено",
        ("en", "paid_amount") => "Paid amount",
        (_, "paid_amount") => "Bezahlt",
        ("uk", "credited_amount") => "Кредит-ноти",
        ("ru", "credited_amount") => "Кредит-ноты",
        ("en", "credited_amount") => "Credit notes",
        (_, "credited_amount") => "Gutschriften",
        // Short: a summary label (see `summary_row`).
        ("uk", "prepayment_applied") => "Передоплата",
        ("ru", "prepayment_applied") => "Предоплата",
        ("en", "prepayment_applied") => "Advance payments",
        (_, "prepayment_applied") => "Anzahlungen",
        // Settlement invoice: advances and the VAT they carried are deducted
        // (§ 14 Abs. 5 Satz 2 UStG).
        ("uk", "advances_heading") => "За вирахуванням отриманих передоплат",
        ("ru", "advances_heading") => "За вычетом полученных предоплат",
        ("en", "advances_heading") => "Less advance payments received",
        (_, "advances_heading") => "Abzüglich geleisteter Anzahlungen",
        ("uk", "advance_invoice") => "Авансовий рахунок",
        ("ru", "advance_invoice") => "Авансовый счёт",
        ("en", "advance_invoice") => "Advance invoice",
        (_, "advance_invoice") => "Anzahlungsrechnung",
        ("uk", "dated") => "від",
        ("ru", "dated") => "от",
        ("en", "dated") => "dated",
        (_, "dated") => "vom",
        ("uk", "advances_total") => "Разом передоплати",
        ("ru", "advances_total") => "Итого предоплаты",
        ("en", "advances_total") => "Total advance payments",
        (_, "advances_total") => "Summe Anzahlungen",
        ("uk", "remaining_amount") => "Залишок",
        ("ru", "remaining_amount") => "Остаток",
        ("en", "remaining_amount") => "Remaining amount",
        (_, "remaining_amount") => "Verbleibender Betrag",
        ("uk", "remaining_payable") => "Залишок до сплати",
        ("ru", "remaining_payable") => "Остаток к оплате",
        ("en", "remaining_payable") => "Remaining amount due",
        (_, "remaining_payable") => "Verbleibender Zahlbetrag",
        ("uk", "advance_rest_set_off") => "Залишок авансу",
        ("ru", "advance_rest_set_off") => "Остаток аванса",
        ("en", "advance_rest_set_off") => "Advance rest set off",
        (_, "advance_rest_set_off") => "Restbetrag Anzahlung",
        ("uk", "previous_interims") => "Уже виставлено проміжними рахунками (не входить у цю суму)",
        ("ru", "previous_interims") => {
            "Уже выставлено промежуточными счетами (не входит в эту сумму)"
        }
        ("en", "previous_interims") => {
            "Already billed by interim invoices (not included in this amount)"
        }
        (_, "previous_interims") => {
            "Bereits mit Zwischenrechnung abgerechnet (nicht in diesem Betrag enthalten)"
        }
        ("uk", "balance_due") => "До сплати",
        ("ru", "balance_due") => "Остаток",
        ("en", "balance_due") => "Balance due",
        (_, "balance_due") => "Offener Betrag",
        ("uk", "items_heading") => "Позиції",
        ("ru", "items_heading") => "Позиции",
        ("en", "items_heading") => "Line items",
        (_, "items_heading") => "Positionen",
        ("uk", "item_description") => "Позиція",
        ("ru", "item_description") => "Позиция",
        ("en", "item_description") => "Item",
        (_, "item_description") => "Leistung",
        ("uk", "item_date") | ("ru", "item_date") => "Дата",
        ("en", "item_date") => "Date",
        (_, "item_date") => "Datum",
        ("uk", "item_quantity") => "К-сть",
        ("ru", "item_quantity") => "Кол-во",
        ("en", "item_quantity") => "Qty",
        (_, "item_quantity") => "Menge",
        ("uk", "item_unit_price") => "Ціна нетто",
        ("ru", "item_unit_price") => "Цена нетто",
        ("en", "item_unit_price") => "Unit price net",
        (_, "item_unit_price") => "Einzelpreis netto",
        ("uk", "item_vat_rate") => "Ставка ПДВ",
        ("ru", "item_vat_rate") => "Ставка НДС",
        ("en", "item_vat_rate") => "VAT rate",
        (_, "item_vat_rate") => "MwSt.-Satz",
        ("uk", "item_total") => "Сума брутто",
        ("ru", "item_total") => "Сумма брутто",
        ("en", "item_total") => "Total gross",
        (_, "item_total") => "Gesamt brutto",
        ("uk", "item_net") => "Нетто рядка",
        ("ru", "item_net") => "Нетто позиции",
        ("en", "item_net") => "Line net",
        (_, "item_net") => "Position netto",
        ("uk", "item_vat") => "ПДВ рядка",
        ("ru", "item_vat") => "НДС позиции",
        ("en", "item_vat") => "Line VAT",
        (_, "item_vat") => "Position MwSt.",
        ("uk", "line_discount") => "Знижка",
        ("ru", "line_discount") => "Скидка",
        ("en", "line_discount") => "Discount",
        (_, "line_discount") => "Rabatt",
        ("uk", "net_suffix") => "нетто",
        ("ru", "net_suffix") => "нетто",
        ("en", "net_suffix") => "net",
        (_, "net_suffix") => "netto",
        ("uk", "cost_passthrough") => "Без ПДВ як перевиставлені витрати",
        ("ru", "cost_passthrough") => "Без НДС как перевыставленные расходы",
        ("en", "cost_passthrough") => "VAT-free cost passthrough item",
        (_, "cost_passthrough") => "MwSt-freie Durchlaufkostenposition",
        ("uk", "payment_details") => "Платіжні реквізити",
        ("ru", "payment_details") => "Платёжные реквизиты",
        ("en", "payment_details") => "Payment details",
        (_, "payment_details") => "Zahlungsdaten",
        ("uk", "pay_online") => "Оплатити онлайн",
        ("ru", "pay_online") => "Оплатить онлайн",
        ("en", "pay_online") => "Pay online",
        (_, "pay_online") => "Online bezahlen",
        ("uk", "pay_online_hint") => "Скануйте QR-код або відкрийте посилання",
        ("ru", "pay_online_hint") => "Отсканируйте QR-код или откройте ссылку",
        ("en", "pay_online_hint") => "Scan the QR code or open the link",
        (_, "pay_online_hint") => "QR-Code scannen oder Link öffnen",
        ("uk", "bank_holder") => "Одержувач",
        ("ru", "bank_holder") => "Получатель",
        ("en", "bank_holder") => "Account holder",
        (_, "bank_holder") => "Kontoinhaber",
        ("uk", "bank_name") => "Банк",
        ("ru", "bank_name") => "Банк",
        ("en", "bank_name") => "Bank",
        (_, "bank_name") => "Bank",
        ("uk", "bank_swift") => "SWIFT",
        ("ru", "bank_swift") => "SWIFT",
        ("en", "bank_swift") => "SWIFT",
        (_, "bank_swift") => "SWIFT-Code",
        ("uk", "bank_iban") => "IBAN",
        ("ru", "bank_iban") => "IBAN",
        ("en", "bank_iban") => "IBAN",
        (_, "bank_iban") => "IBAN",
        ("uk", "notes_heading") => "Примітки",
        ("ru", "notes_heading") => "Примечания",
        ("en", "notes_heading") => "Notes",
        (_, "notes_heading") => "Hinweise",
        ("uk", "note_label") => "Примітка",
        ("ru", "note_label") => "Примечание",
        ("en", "note_label") => "Note",
        (_, "note_label") => "Notiz",
        ("uk", "dunning_heading") => "Нагадування про оплату",
        ("ru", "dunning_heading") => "Напоминания об оплате",
        ("en", "dunning_heading") => "Dunning history",
        (_, "dunning_heading") => "Mahnverlauf",
        ("uk", "no_items") => "Позиції ще не матеріалізовані.",
        ("ru", "no_items") => "Позиции ещё не материализованы.",
        ("en", "no_items") => "No invoice items have been materialized yet.",
        (_, "no_items") => "Es wurden noch keine Rechnungspositionen materialisiert.",
        ("uk", "generated_footer") => "Згенеровано",
        ("ru", "generated_footer") => "Сгенерировано",
        ("en", "generated_footer") => "Generated",
        (_, "generated_footer") => "Erzeugt",
        // An advance bills services still ahead: their planned period.
        ("uk", "expected_service_period") => "Очікуваний період надання послуг",
        ("ru", "expected_service_period") => "Предполагаемый период оказания услуг",
        ("en", "expected_service_period") => "Expected service period",
        (_, "expected_service_period") => "Voraussichtlicher Leistungszeitraum",
        ("uk", "expected_service_date") => "Очікувана дата надання послуг",
        ("ru", "expected_service_date") => "Предполагаемая дата оказания услуг",
        ("en", "expected_service_date") => "Expected service date",
        (_, "expected_service_date") => "Voraussichtliches Leistungsdatum",
        // A period of which only the end is known: «bis 11.2026».
        ("uk", "period_until") => "до",
        ("ru", "period_until") => "до",
        ("en", "period_until") => "until",
        (_, "period_until") => "bis",
        // Money that arrived before the invoice was issued (owner 2026-11-17).
        ("uk", "payment_received_on") => "Оплату отримано",
        ("ru", "payment_received_on") => "Оплата получена",
        ("en", "payment_received_on") => "Payment received on",
        (_, "payment_received_on") => "Zahlung erhalten am",
        ("uk", "payment_status") => "Статус оплати",
        ("ru", "payment_status") => "Статус оплаты",
        ("en", "payment_status") => "Payment status",
        (_, "payment_status") => "Zahlungsstatus",
        ("uk", "already_paid") => "Вже сплачено",
        ("ru", "already_paid") => "Уже оплачено",
        ("en", "already_paid") => "Already paid",
        (_, "already_paid") => "Bereits bezahlt",
        // Received beyond the invoice amount: kept as the patient's credit.
        ("uk", "overpayment") => "Переплата (на балансі)",
        ("ru", "overpayment") => "Переплата (на балансе)",
        ("en", "overpayment") => "Overpayment (credit)",
        (_, "overpayment") => "Überzahlung (Guthaben)",
        ("uk", "received_applied") => "зараховано на рахунок",
        ("ru", "received_applied") => "зачтено в счёт",
        ("en", "received_applied") => "applied to the invoice",
        (_, "received_applied") => "auf die Rechnung angerechnet",
        _ => key,
    }
}

/// Subtitle printed above «RECHNUNG» on the PDF: only advance invoices print
/// «Vorauszahlung»; regular/interim/final invoices simply print «RECHNUNG» so
/// a late follow-up invoice never contradicts a prior «Schlussrechnung» label
/// (client 2026-12-07).
fn invoice_pdf_type_label(language: &str, value: &str) -> Option<&'static str> {
    match (language, value) {
        ("uk", "advance") => Some("Авансовий"),
        ("ru", "advance") => Some("Авансовый"),
        ("en", "advance") => Some("Advance"),
        (_, "advance") => Some("Vorauszahlung"),
        _ => None,
    }
}

/// The language of an invoice, a correction and a dunning letter: always
/// German, whatever the patient speaks (client 2026-11-21: «Всі рахунки 100%
/// на німецькій»; another language only as a translated copy). The patient's
/// languages are kept in the signature for that copy.
fn resolve_invoice_pdf_language(_patient_languages: &[String]) -> String {
    "de".to_string()
}

/// Ukrainian is no document language any more (owner 2026-12-09, QA T9-15): a
/// `uk` recipient language saved before counts as none for every document
/// rendered from now on. An invoice issued in Ukrainian keeps its stored copy.
fn is_retired_document_language(language: &str) -> bool {
    matches!(language.trim().to_ascii_lowercase().as_str(), "uk" | "ua")
}

fn invoice_pdf_value_to_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn parse_invoice_pdf_line_items(line_items: &Value) -> Vec<InvoicePdfLineItem> {
    let Some(items) = line_items.as_array() else {
        return Vec::new();
    };

    items
        .iter()
        .map(|item| {
            let vat_rate_value = invoice_json_decimal(item, "vat_rate").unwrap_or(Decimal::ZERO);
            // Legacy lines may lack stored amounts; derive them the way new
            // lines are computed.
            let (net, vat, gross) = compute_invoice_line_parts(
                invoice_json_decimal(item, "quantity").unwrap_or(Decimal::ONE),
                invoice_json_decimal(item, "unit_price").unwrap_or(Decimal::ZERO),
                vat_rate_value,
                money::json_discount_percent(item),
            );
            let line_net = invoice_json_decimal(item, "line_net").unwrap_or(net);
            let line_vat = invoice_json_decimal(item, "line_vat").unwrap_or(vat);
            let line_gross_value = invoice_json_decimal(item, "line_gross").unwrap_or(gross);
            InvoicePdfLineItem {
                description: invoice_pdf_value_to_string(item.get("description")),
                comment: line_comments::line_comment(item),
                service_day: None,
                quantity: invoice_pdf_value_to_string(item.get("quantity")),
                unit: (item.get("source").and_then(Value::as_str)
                    == Some(counterparty::COUNTERPARTY_LINE_SOURCE))
                .then(|| item.get("unit").and_then(Value::as_str))
                .flatten()
                .map(str::trim)
                .filter(|unit| !unit.is_empty())
                .map(str::to_string),
                unit_price: invoice_pdf_value_to_string(item.get("unit_price")),
                vat_rate: invoice_pdf_value_to_string(item.get("vat_rate")),
                vat_rate_value,
                is_cost_passthrough: crate::money::json_line_pass_through(&item),
                line_gross: invoice_pdf_value_to_string(item.get("line_gross")),
                line_net,
                line_vat,
                line_gross_value,
                discount: zugferd::stored_line_discount(item),
                exemption_reason: None,
            }
        })
        .collect()
}

/// German money notation for the printed invoice: two decimals, dot-grouped
/// thousands, the symbol for euro and the ISO code for anything else.
/// An amount subtracted from the total: printed negative, and "0,00" rather
/// than "-0,00" when nothing was deducted.
fn format_invoice_pdf_deduction(raw: &str, currency: &str) -> String {
    let amount = Decimal::from_str_exact(raw.trim()).unwrap_or(Decimal::ZERO);
    format_invoice_pdf_money(&(-amount).to_string(), currency)
}

/// A quantity or rate as printed: stored values use a decimal point ("2.5",
/// "7.00"); German, Russian and Ukrainian invoices write a decimal comma and
/// no trailing zeros ("2,5", "7").
fn format_invoice_pdf_number(language: &str, raw: &str) -> String {
    let Ok(value) = Decimal::from_str_exact(raw.trim()) else {
        return raw.trim().to_string();
    };
    let plain = value.normalize().to_string();
    if language == "en" {
        plain
    } else {
        plain.replace('.', ",")
    }
}

/// Whether a stored amount prints as zero ("0,00") on the invoice.
fn invoice_pdf_amount_is_zero(raw: &str) -> bool {
    Decimal::from_str_exact(raw.trim())
        .unwrap_or(Decimal::ZERO)
        .round_cents()
        .is_zero()
}

fn format_invoice_pdf_money(raw: &str, currency: &str) -> String {
    let parsed = Decimal::from_str_exact(raw.trim()).unwrap_or(Decimal::ZERO);
    let cents = (parsed.abs().round_cents() * Decimal::from(100))
        .to_u128()
        .unwrap_or(0);
    let whole = (cents / 100).to_string();
    let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    let sign = if parsed.is_sign_negative() && cents > 0 {
        "-"
    } else {
        ""
    };
    let unit = if currency.eq_ignore_ascii_case("EUR") {
        "€"
    } else {
        currency
    };
    format!("{sign}{grouped},{:02} {unit}", cents % 100)
}

/// Calendar date of an invoice instant as printed on the document. The agency
/// invoices from Germany, so an invoice released at 00:30 local time (22:30 UTC
/// the evening before) carries the local day.
fn invoice_document_date(value: DateTime<Utc>) -> NaiveDate {
    value.with_timezone(&chrono_tz::Europe::Berlin).date_naive()
}

fn format_invoice_pdf_date(value: Option<NaiveDate>) -> String {
    value
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "—".to_string())
}

fn invoice_pdf_brand(agency: &InvoicePdfAgency) -> PatientPdfBrand {
    PatientPdfBrand {
        name: agency.name.clone(),
        responsible_person: agency.care_of.clone().unwrap_or_default(),
        address: agency.address.clone(),
        phone: agency.phone.clone(),
        email: agency.email.clone(),
        website: agency.website.clone(),
    }
}

fn invoice_pdf_bank_cells(
    language: &str,
    agency: &InvoicePdfAgency,
) -> Vec<(&'static str, String)> {
    let mut cells = Vec::new();
    for (key, value) in [
        ("bank_holder", agency.bank_holder.as_deref()),
        ("bank_name", agency.bank_name.as_deref()),
        ("bank_swift", agency.bank_swift.as_deref()),
        ("bank_iban", agency.bank_iban.as_deref()),
    ] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            cells.push((invoice_pdf_label(language, key), value.to_string()));
        }
    }
    cells
}

/// The right footer column of an invoice (client 2026-12-01): account
/// holder and bank, IBAN and BIC, the issuer's USt-IdNr. and Steuernummer.
fn invoice_pdf_footer_side_lines(language: &str, agency: &InvoicePdfAgency) -> Vec<String> {
    let clean = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let join = |parts: Vec<Option<String>>| {
        let parts = parts.into_iter().flatten().collect::<Vec<_>>();
        (!parts.is_empty()).then(|| parts.join(" · "))
    };
    let labelled = |key: &str, value: Option<&str>| {
        clean(value).map(|value| format!("{} {value}", invoice_pdf_label(language, key)))
    };
    [
        join(vec![
            clean(agency.bank_holder.as_deref()),
            clean(agency.bank_name.as_deref()),
        ])
        .map(|account| format!("{} {account}", invoice_pdf_label(language, "bank_details"))),
        labelled("bank_iban", agency.bank_iban.as_deref()),
        clean(agency.bank_swift.as_deref()).map(|swift| format!("BIC {swift}")),
        join(vec![
            labelled("vat_id", agency.vat_id.as_deref()),
            labelled("tax_number", agency.tax_number.as_deref()),
        ]),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn invoice_pdf_filename(context: &InvoicePdfContext) -> String {
    if !context.released {
        let id = context.invoice_id.simple().to_string();
        return format!("RECHNUNG-ENTWURF-{}.pdf", &id[..8]);
    }
    let base = context
        .invoice_number
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => ch,
        })
        .collect::<String>();
    format!("RECHNUNG-{}.pdf", base.trim())
}

fn extract_source_line_ids(line_items: &Value) -> Vec<Uuid> {
    let mut ids = Vec::new();
    let Some(items) = line_items.as_array() else {
        return ids;
    };

    for item in items {
        let Some(raw) = item.get("source_order_leistung_id").and_then(Value::as_str) else {
            continue;
        };
        if let Ok(id) = Uuid::parse_str(raw) {
            ids.push(id);
        }
    }

    ids
}

fn extract_external_document_ids(line_items: &Value) -> Vec<Uuid> {
    let mut ids = Vec::new();
    let Some(items) = line_items.as_array() else {
        return ids;
    };

    // Order service lines carry `external_document_id`; supplier invoices billed
    // on to the patient (patient billing constructor) carry the original as
    // `source_document_id`. Both are the line's supporting document.
    for item in items {
        for key in ["external_document_id", "source_document_id"] {
            if let Some(id) = item
                .get(key)
                .and_then(Value::as_str)
                .and_then(|raw| Uuid::parse_str(raw).ok())
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
    }

    ids
}

async fn sync_reimbursed_financial_documents_for_paid_invoice(
    state: &AppState,
    invoice_id: Uuid,
    actor_user_id: Uuid,
    paid_at: DateTime<Utc>,
) -> Result<Vec<Uuid>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT order_id, patient_id, status, total_gross, credited_amount, paid_amount,
                  prepayment_applied_amount, line_items
           FROM invoices
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "load paid invoice document sync context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to sync invoice document status",
        )
    })?;

    let Some(row) = row else {
        return Ok(Vec::new());
    };

    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let total_gross = row
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    let paid_amount = row
        .try_get::<Decimal, _>("paid_amount")
        .unwrap_or(Decimal::ZERO);
    let credited_amount = row
        .try_get::<Decimal, _>("credited_amount")
        .unwrap_or(Decimal::ZERO);
    let prepayment_applied_amount = row
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO);
    if status != "paid"
        || total_gross <= Decimal::ZERO
        || paid_amount + prepayment_applied_amount < total_gross - credited_amount
    {
        return Ok(Vec::new());
    }

    let order_id = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let patient_id = row.try_get::<Uuid, _>("patient_id").unwrap_or_default();
    let line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    let direct_document_ids = extract_external_document_ids(&line_items);
    let source_line_ids = extract_source_line_ids(&line_items);
    let payment_date = crate::app_time::date_of(paid_at);

    // Only the documents the invoice's lines name: paying one invoice says
    // nothing about the other documents of the order (QA 2026-10-31). What a
    // document said before is kept for `undo_reimbursed_documents_tx`.
    let updated_rows = sqlx::query(
        r#"WITH explicit_documents AS (
                SELECT unnest($1::uuid[]) AS document_id
                UNION
                SELECT ol.external_document_id AS document_id
                FROM order_leistungen ol
                WHERE ol.external_document_id IS NOT NULL
                  AND ol.id = ANY($2)
           ), marked AS (
                SELECT d.id, d.financial_status, d.payment_date, d.payment_method
                FROM documents d
                WHERE d.patient_id = $3
                  AND d.status <> 'archived'
                  AND COALESCE(d.financial_status, '') <> 'reimbursed'
                  AND d.id IN (
                      SELECT document_id
                      FROM explicit_documents
                      WHERE document_id IS NOT NULL
                  )
                FOR UPDATE
           ), recorded AS (
                INSERT INTO invoice_document_reimbursements (
                    invoice_id, document_id, previous_financial_status,
                    previous_payment_date, previous_payment_method
                )
                SELECT $4::uuid, marked.id, marked.financial_status,
                       marked.payment_date, marked.payment_method
                FROM marked
           )
           UPDATE documents d
           SET financial_status = 'reimbursed',
               access_category = COALESCE(d.access_category, 'financial'),
               payment_date = COALESCE(d.payment_date, $5),
               payment_method = COALESCE(d.payment_method, 'bank_transfer')
           FROM marked
           WHERE d.id = marked.id
           RETURNING d.id"#,
    )
    .bind(&direct_document_ids)
    .bind(&source_line_ids)
    .bind(patient_id)
    .bind(invoice_id)
    .bind(payment_date)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "sync reimbursed financial documents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to sync invoice document status",
        )
    })?;

    let updated_document_ids = updated_rows
        .into_iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect::<Vec<_>>();

    if !updated_document_ids.is_empty() {
        state.audit_sender.try_send(audit::domain_event(
            "sync_reimbursed_financial_documents",
            Some(actor_user_id),
            "invoice",
            Some(invoice_id),
            serde_json::json!({
                "order_id": order_id,
                "patient_id": patient_id,
                "document_ids": updated_document_ids,
                "payment_date": payment_date.to_string(),
            }),
        ));

        for document_id in &updated_document_ids {
            crate::realtime::publish_document_event(
                state,
                Some(actor_user_id),
                "document.updated",
                *document_id,
                serde_json::json!({
                    "patient_id": patient_id,
                    "order_id": order_id,
                    "financial_status": "reimbursed",
                    "source_invoice_id": invoice_id,
                }),
            )
            .await;
        }
    }

    Ok(updated_document_ids)
}

fn vat_source_explanation(
    vat_source: &str,
    tax_profile_name: Option<&str>,
    tax_profile_key: Option<&str>,
    vat_rate: Option<&str>,
) -> String {
    let profile_label = tax_profile_name
        .or(tax_profile_key)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("no tax profile");
    let rate_label = vat_rate
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("{value}%"))
        .unwrap_or_else(|| "the stored VAT rate".to_string());

    match vat_source {
        "tax_profile" => {
            format!("VAT comes from tax profile {profile_label} at {rate_label}.")
        }
        "catalog" => {
            format!("VAT was copied from the agency service catalog at {rate_label}.")
        }
        "manual" => {
            format!("VAT was entered manually for this service line at {rate_label}.")
        }
        "legacy" => {
            format!("VAT is a legacy snapshot on this service line at {rate_label}.")
        }
        "quote" => format!("VAT comes from the quote at {rate_label}."),
        "pass_through" => {
            format!("Pass-through cost re-billed from a receipt at {rate_label}.")
        }
        _ => format!("VAT source is not classified; invoice uses {rate_label}."),
    }
}

/// The VAT source of a line without an order service behind it: an advance
/// line or a line copied from the quote takes the quote's VAT (money QA
/// 2026-11-15, S3-2); a receipt re-billed as a pass-through cost is its own
/// source (QA 2026-11-16 B-1); only other lines are a legacy snapshot.
fn fallback_vat_source(line: &serde_json::Map<String, Value>) -> &'static str {
    if line.get("source").and_then(Value::as_str) == Some("external_invoice") {
        return "pass_through";
    }
    // A line typed on a counterparty invoice takes the VAT of the tax profile
    // picked for it, else the rate typed in; it is no legacy snapshot (QA
    // T5-19).
    if line.get("source").and_then(Value::as_str) == Some(counterparty::COUNTERPARTY_LINE_SOURCE) {
        let has_profile = line
            .get("tax_profile_id")
            .is_some_and(|value| !value.is_null());
        return if has_profile { "tax_profile" } else { "manual" };
    }
    // The closing line of a final and the credit of a never delivered
    // quantity take the VAT of the estimate line they stand for (QA3 D S3-8).
    if line_bills_quote(line) {
        "quote"
    } else {
        "legacy"
    }
}

/// A line that stands for the estimate: copied from the quote, the credit of
/// a never delivered quantity, the closing line of a final or an advance.
fn line_bills_quote(line: &serde_json::Map<String, Value>) -> bool {
    line.get("quote_id").is_some_and(|value| !value.is_null())
        || line
            .get("quote_line_index")
            .is_some_and(|value| !value.is_null())
        || line
            .get("credited_quote_line_index")
            .is_some_and(|value| !value.is_null())
        || line.get("source").and_then(Value::as_str) == Some(closing_final::CLOSING_LINE_SOURCE)
        || line
            .get("source")
            .and_then(Value::as_str)
            .is_some_and(|source| source.starts_with("advance"))
}

/// A line known to bill something outside the estimate: it names its own
/// source (a delivered order service, a concierge service, a receipt) and
/// none of the estimate. A line without any source is an older line of the
/// estimate and does not count here.
fn line_outside_quote(line: &serde_json::Map<String, Value>) -> bool {
    !line_bills_quote(line)
        && line
            .get("source")
            .and_then(Value::as_str)
            .is_some_and(|source| !source.trim().is_empty())
}

/// Whether the printed invoice names its estimate («Angebot»): every invoice
/// linked to one does, except one whose lines all bill something outside the
/// estimate, like an interim of basket items (QA 2026-12-08 T3-18).
pub(crate) fn invoice_bills_quote(invoice_type: &str, line_items: &Value) -> bool {
    if invoice_type == "advance" {
        return true;
    }
    let Some(items) = line_items.as_array().filter(|items| !items.is_empty()) else {
        return true;
    };
    !items
        .iter()
        .all(|item| item.as_object().is_some_and(line_outside_quote))
}

async fn enrich_invoice_line_items(
    state: &AppState,
    line_items: &Value,
) -> Result<Value, axum::response::Response> {
    let Some(items) = line_items.as_array() else {
        return Ok(line_items.clone());
    };
    let source_ids = extract_source_line_ids(line_items);
    if source_ids.is_empty() {
        let enriched = items
            .iter()
            .map(|item| {
                let mut item = item.clone();
                if let Some(map) = item.as_object_mut() {
                    let vat_rate = map
                        .get("vat_rate")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    let fallback = fallback_vat_source(map);
                    map.entry("vat_source".to_string())
                        .or_insert_with(|| serde_json::json!(fallback));
                    map.entry("vat_source_explanation".to_string())
                        .or_insert_with(|| {
                            serde_json::json!(vat_source_explanation(
                                fallback,
                                None,
                                None,
                                vat_rate.as_deref(),
                            ))
                        });
                }
                item
            })
            .collect::<Vec<_>>();
        return Ok(Value::Array(enriched));
    }

    let rows = sqlx::query(
        r#"SELECT ol.id, ol.vat_source, ol.tax_profile_id,
                  tp.profile_key, tp.name AS tax_profile_name, tp.vat_rate AS tax_profile_vat_rate
           FROM order_leistungen ol
           LEFT JOIN tax_profiles tp ON tp.id = ol.tax_profile_id
           WHERE ol.id = ANY($1)"#,
    )
    .bind(&source_ids)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "enrich invoice line VAT sources");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load invoice VAT sources",
        )
    })?;

    let mut meta_by_line = BTreeMap::<Uuid, Value>::new();
    for row in rows {
        let source_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let vat_source = row
            .try_get::<String, _>("vat_source")
            .unwrap_or_else(|_| "legacy".to_string());
        let tax_profile_name = row
            .try_get::<Option<String>, _>("tax_profile_name")
            .unwrap_or_default();
        let tax_profile_key = row
            .try_get::<Option<String>, _>("profile_key")
            .unwrap_or_default();
        let rate = row
            .try_get::<Option<Decimal>, _>("tax_profile_vat_rate")
            .unwrap_or_default()
            .map(decimal_to_string);
        meta_by_line.insert(source_id, serde_json::json!({
            "vat_source": vat_source,
            "tax_profile_id": row.try_get::<Option<Uuid>, _>("tax_profile_id").unwrap_or_default(),
            "tax_profile_key": tax_profile_key,
            "tax_profile_name": tax_profile_name,
            "tax_profile_vat_rate": rate,
            "vat_source_explanation": vat_source_explanation(
                &vat_source,
                tax_profile_name.as_deref(),
                tax_profile_key.as_deref(),
                rate.as_deref(),
            ),
        }));
    }

    let enriched = items
        .iter()
        .map(|item| {
            let mut item = item.clone();
            let source_id = item
                .get("source_order_leistung_id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok());
            if let Some(map) = item.as_object_mut() {
                let meta = source_id
                    .and_then(|id| meta_by_line.get(&id))
                    .and_then(Value::as_object);
                if let Some(meta) = meta {
                    // The line keeps the profile it was billed with: the
                    // service's profile of now names it only when it is the
                    // same one, or the line has none and the rates agree —
                    // never a profile with another rate (QA3 D S2-2).
                    let own_profile = map
                        .get("tax_profile_id")
                        .filter(|value| !value.is_null())
                        .cloned();
                    let line_rate = map
                        .get("vat_rate")
                        .and_then(|value| match value {
                            Value::String(text) => Decimal::from_str(text.trim()).ok(),
                            Value::Number(number) => Decimal::from_str(&number.to_string()).ok(),
                            _ => None,
                        })
                        .map(|rate| rate.round_commercial(2));
                    let meta_rate = meta
                        .get("tax_profile_vat_rate")
                        .and_then(Value::as_str)
                        .and_then(|text| Decimal::from_str(text).ok())
                        .map(|rate| rate.round_commercial(2));
                    let same_profile = match &own_profile {
                        Some(own) => meta.get("tax_profile_id") == Some(own),
                        None => meta_rate.is_none() || meta_rate == line_rate,
                    };
                    if same_profile {
                        for (key, value) in meta {
                            map.insert(key.clone(), value.clone());
                        }
                    } else {
                        let vat_rate = map
                            .get("vat_rate")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        let fallback = if own_profile.is_some() {
                            "tax_profile"
                        } else {
                            fallback_vat_source(map)
                        };
                        map.insert("vat_source".to_string(), json!(fallback));
                        map.insert(
                            "vat_source_explanation".to_string(),
                            json!(vat_source_explanation(
                                fallback,
                                map.get("tax_profile_name").and_then(Value::as_str),
                                map.get("tax_profile_key").and_then(Value::as_str),
                                vat_rate.as_deref(),
                            )),
                        );
                    }
                    // A service without a classified source, billed from the
                    // quote: the line's VAT is the quote's.
                    // A pass-through cost bills 0 %; the service's own
                    // (purchase) VAT source does not explain the line.
                    if crate::money::json_line_pass_through(&*map) {
                        let vat_rate = map
                            .get("vat_rate")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        map.insert("vat_source".to_string(), json!("pass_through"));
                        map.insert(
                            "vat_source_explanation".to_string(),
                            json!(vat_source_explanation(
                                "pass_through",
                                None,
                                None,
                                vat_rate.as_deref()
                            )),
                        );
                    } else if map.get("vat_source").and_then(Value::as_str) == Some("legacy")
                        && fallback_vat_source(map) == "quote"
                    {
                        let vat_rate = map
                            .get("vat_rate")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        map.insert("vat_source".to_string(), json!("quote"));
                        map.insert(
                            "vat_source_explanation".to_string(),
                            json!(vat_source_explanation(
                                "quote",
                                None,
                                None,
                                vat_rate.as_deref()
                            )),
                        );
                    }
                } else {
                    let vat_rate = map
                        .get("vat_rate")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    let fallback = fallback_vat_source(map);
                    map.entry("vat_source".to_string())
                        .or_insert_with(|| serde_json::json!(fallback));
                    map.entry("vat_source_explanation".to_string())
                        .or_insert_with(|| {
                            serde_json::json!(vat_source_explanation(
                                fallback,
                                None,
                                None,
                                vat_rate.as_deref(),
                            ))
                        });
                }
            }
            item
        })
        .collect::<Vec<_>>();

    Ok(Value::Array(enriched))
}

async fn can_access_patient(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    // The patient portal reads its own invoices (`/me/invoices…`, payments,
    // credit notes, Mollie) through its assignment, as before the staff rule
    // of 750d4035c: a patient has no `PatientsView`, so that rule refused it.
    if auth.role == Role::Patient {
        return crate::access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "validate own patient access");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient access",
                )
            });
    }
    super::patients::has_billing_patient_access(state, auth, patient_id).await
}

async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    match can_access_patient(state, auth, patient_id).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

async fn can_access_invoice(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    match patient_id {
        Some(patient_id) => can_access_patient(state, auth, patient_id).await,
        None => Ok(matches!(
            auth.role,
            Role::Ceo | Role::CeoAssistant | Role::Billing
        )),
    }
}

async fn ensure_invoice_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    match can_access_invoice(state, auth, patient_id).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

async fn load_quote_invoice_context(
    state: &AppState,
    quote_id: Uuid,
) -> Result<Option<QuoteInvoiceContext>, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "acquire connection for invoice quote");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load quote")
    })?;
    load_quote_invoice_context_on(&mut conn, quote_id).await
}

async fn load_quote_invoice_context_on(
    conn: &mut sqlx::PgConnection,
    quote_id: Uuid,
) -> Result<Option<QuoteInvoiceContext>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT q.id, q.order_id, q.quote_number, q.status, q.total_net, q.total_vat, q.total_gross,
                  q.line_items, q.notes, o.patient_id, o.order_number, o.contract_id,
                  (o.status = 'cancelled' AND o.cancellation_reason = 'contract_terminated')
                      AS order_contract_terminated,
                  ARRAY(SELECT service.id FROM order_leistungen service
                        WHERE service.order_id = o.id AND service.status = 'cancelled')
                      AS cancelled_source_line_ids,
                  COALESCE((
                      SELECT jsonb_object_agg(service.id::text, service.quantity)
                      FROM order_leistungen service
                      WHERE service.order_id = o.id AND service.status <> 'cancelled'
                  ), '{}'::jsonb) AS service_quantities,
                  order_service_delivery_facts(o.id) AS order_service_facts,
                  quote_final_closed_lines(q.id) AS final_closed_lines,
                  p.first_name, p.last_name, p.patient_id AS patient_pid
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           JOIN patients p ON p.id = o.patient_id
           WHERE q.id = $1"#,
    )
    .bind(quote_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load invoice quote");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load quote")
    })?;

    let Some(row) = row else {
        return Ok(None);
    };
    // Quote lines keep the wording they were created with; a new invoice
    // prints the German text of the seeded catalogue instead of its former
    // English demo texts. The quote itself is not rewritten.
    let mut line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    crate::order_document_texts::germanize_legacy_catalog_lines(&mut line_items);

    Ok(Some(QuoteInvoiceContext {
        quote_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
        order_id: row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
        patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        contract_id: row
            .try_get::<Option<Uuid>, _>("contract_id")
            .unwrap_or_default(),
        quote_number: row.try_get::<String, _>("quote_number").unwrap_or_default(),
        order_number: row.try_get::<String, _>("order_number").unwrap_or_default(),
        quote_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_net: row
            .try_get::<Decimal, _>("total_net")
            .unwrap_or(Decimal::ZERO),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        line_items,
        notes: row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default(),
        order_contract_terminated: row
            .try_get::<Option<bool>, _>("order_contract_terminated")
            .unwrap_or_default()
            .unwrap_or(false),
        cancelled_source_line_ids: row
            .try_get::<Vec<Uuid>, _>("cancelled_source_line_ids")
            .unwrap_or_default()
            .into_iter()
            .collect(),
        service_quantities: row
            .try_get::<Value, _>("service_quantities")
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(id, quantity)| {
                Some((
                    Uuid::parse_str(&id).ok()?,
                    Decimal::from_str(&quantity.to_string()).ok()?,
                ))
            })
            .collect(),
        order_service_facts: final_delivery::parse_facts(
            &row.try_get::<Value, _>("order_service_facts")
                .unwrap_or_else(|_| serde_json::json!([])),
        ),
        final_closed_lines: row
            .try_get::<Vec<i32>, _>("final_closed_lines")
            .unwrap_or_default()
            .into_iter()
            .filter_map(|index| usize::try_from(index).ok())
            .collect(),
        editing_invoice_id: None,
    }))
}

fn invoice_json_decimal(item: &Value, key: &str) -> Option<Decimal> {
    match item.get(key) {
        Some(Value::String(value)) => Decimal::from_str(value.trim()).ok(),
        Some(Value::Number(value)) => Decimal::from_str(&value.to_string()).ok(),
        _ => None,
    }
}

/// What invoices already bill of one quote line: the quantity and the amounts
/// of their allocations (same reading as `quote_line_invoiced_quantities`).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct BilledQuoteLine {
    pub(super) quantity: Decimal,
    pub(super) net: Decimal,
    pub(super) gross: Decimal,
}

/// Net, VAT and gross of a whole quote line as the quote states them; a line
/// without stored amounts is computed from quantity and unit price.
pub(super) fn quote_line_amounts(line: &Value) -> money::LineAmounts {
    let quantity = invoice_json_decimal(line, "quantity")
        .unwrap_or(Decimal::ZERO)
        .round_commercial(2);
    let unit_price = invoice_json_decimal(line, "unit_price")
        .unwrap_or(Decimal::ZERO)
        .round_cents();
    let vat_rate = invoice_json_decimal(line, "vat_rate")
        .unwrap_or(Decimal::ZERO)
        .round_commercial(2);
    let computed = money::line_amounts(
        quantity,
        unit_price,
        vat_rate,
        money::json_discount_percent(line),
    );
    match (
        invoice_json_decimal(line, "line_net"),
        invoice_json_decimal(line, "line_gross"),
    ) {
        (Some(net), Some(gross)) if net >= Decimal::ZERO && gross >= net => money::LineAmounts {
            net: net.round_cents(),
            vat: gross.round_cents() - net.round_cents(),
            gross: gross.round_cents(),
        },
        _ => computed,
    }
}

/// The gross of a quote line that no invoice bills yet: the line gross minus
/// what invoices bill of it, so it agrees to the cent with the parts billed
/// (QA 2026-11-15, A-1).
fn unbilled_line_gross(line: &Value, billed: Option<&BilledQuoteLine>) -> Decimal {
    let amounts = quote_line_amounts(line);
    let quoted = invoice_json_decimal(line, "quantity").unwrap_or(Decimal::ZERO);
    match billed {
        Some(billed) if billed.quantity > Decimal::ZERO && quoted > Decimal::ZERO => {
            if billed.quantity >= quoted {
                Decimal::ZERO
            } else {
                // The rest is billed as a line of its own: its net plus the
                // VAT of that net (QA 2026-11-19, D S1-1).
                let rest_net = (amounts.net - billed.net).max(Decimal::ZERO);
                let vat_rate = invoice_json_decimal(line, "vat_rate")
                    .unwrap_or(Decimal::ZERO)
                    .round_commercial(2);
                rest_net + money::vat_amount(rest_net, vat_rate)
            }
        }
        _ => amounts.gross,
    }
    .round_cents()
}

/// Checked inside the transaction that stores new allocations, under the quote
/// lock: the parts of every quote line the new invoice bills stay within the
/// line total. Two parts priced at the same time from the same state would
/// each round on their own and together pass the line (QA 2026-11-15, A-1).
pub(super) async fn ensure_quote_line_parts_within_totals(
    conn: &mut sqlx::PgConnection,
    quote_id: Uuid,
    quote_lines: &Value,
    touched_lines: &[i32],
) -> Result<(), axum::response::Response> {
    if touched_lines.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query(
        r#"SELECT allocation.quote_line_index,
                  SUM(allocation.amount_net_snapshot)::NUMERIC AS net,
                  SUM(allocation.amount_gross_snapshot)::NUMERIC AS gross
           FROM invoice_order_line_allocations allocation
           JOIN invoices invoice ON invoice.id = allocation.invoice_id
           WHERE allocation.quote_id = $1
             AND allocation.quote_line_index = ANY($2)
             AND invoice.status <> 'cancelled'
             AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
           GROUP BY allocation.quote_line_index
           -- A final invoice bills the delivered quantity, also above the
           -- quote line (owner 2026-11-17).
           HAVING NOT bool_or(invoice.invoice_type = 'final')"#,
    )
    .bind(quote_id)
    .bind(touched_lines)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, %quote_id, "check billed quote line totals");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save invoice line allocation",
        )
    })?;
    for row in rows {
        let Some(line) = row
            .try_get::<i32, _>("quote_line_index")
            .ok()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| quote_lines.get(index))
        else {
            continue;
        };
        // Nets add up to the line; each part's VAT is rounded on its own net
        // (QA 2026-11-19, D S1-1), so the grosses may pass it by cents.
        let totals = quote_line_amounts(line);
        let net = row.try_get::<Decimal, _>("net").unwrap_or(Decimal::ZERO);
        if net > totals.net {
            return Err(err(
                StatusCode::CONFLICT,
                "Invoice quantity changed; reload the quote and try again",
            ));
        }
    }
    Ok(())
}

/// Quantity and amounts invoices bill per quote line: allocations of the line
/// itself plus allocations of the same order service from other quotes of the
/// order, on invoices not cancelled and lines not credited in full. The
/// allocations of `excluded_invoice` (a draft being rebuilt) are left out.
pub(super) async fn load_billed_quote_lines<'e, E>(
    executor: E,
    quote_id: Uuid,
    excluded_invoice: Option<Uuid>,
) -> Result<BTreeMap<usize, BilledQuoteLine>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let rows = sqlx::query(
        r#"SELECT line.quote_line_index,
                  COALESCE(SUM(allocation.quantity), 0)::NUMERIC AS quantity,
                  COALESCE(SUM(allocation.amount_net_snapshot), 0)::NUMERIC AS net,
                  COALESCE(SUM(allocation.amount_gross_snapshot), 0)::NUMERIC AS gross
           FROM (
               SELECT (item.ordinality - 1)::INTEGER AS quote_line_index,
                      CASE
                          WHEN COALESCE(item.value ->> 'source_order_leistung_id', '')
                               ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                              THEN (item.value ->> 'source_order_leistung_id')::UUID
                      END AS order_leistung_id
               FROM quotes quote
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(quote.line_items) = 'array'
                        THEN quote.line_items ELSE '[]'::jsonb END
               ) WITH ORDINALITY AS item(value, ordinality)
               WHERE quote.id = $1
           ) line
           JOIN invoice_order_line_allocations allocation
             ON (allocation.quote_id = $1
                 AND allocation.quote_line_index = line.quote_line_index)
             OR (allocation.quote_id <> $1
                 AND line.order_leistung_id IS NOT NULL
                 AND allocation.order_leistung_id = line.order_leistung_id)
           JOIN invoices invoice ON invoice.id = allocation.invoice_id
           WHERE invoice.status <> 'cancelled'
             AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
             AND ($2::UUID IS NULL OR allocation.invoice_id <> $2)
           GROUP BY line.quote_line_index
           HAVING COALESCE(SUM(allocation.quantity), 0) > 0"#,
    )
    .bind(quote_id)
    .bind(excluded_invoice)
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let index = usize::try_from(row.try_get::<i32, _>("quote_line_index").ok()?).ok()?;
            Some((
                index,
                BilledQuoteLine {
                    quantity: row.try_get("quantity").unwrap_or(Decimal::ZERO),
                    net: row.try_get("net").unwrap_or(Decimal::ZERO),
                    gross: row.try_get("gross").unwrap_or(Decimal::ZERO),
                },
            ))
        })
        .collect())
}

async fn load_allocated_quote_quantities(
    state: &AppState,
    quote_id: Uuid,
) -> Result<BTreeMap<usize, Decimal>, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "acquire connection for allocated invoice quantities");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;
    load_allocated_quote_quantities_on(&mut conn, quote_id).await
}

async fn load_allocated_quote_quantities_on(
    conn: &mut sqlx::PgConnection,
    quote_id: Uuid,
) -> Result<BTreeMap<usize, Decimal>, axum::response::Response> {
    // Includes what other quotes of the order (e.g. one this quote superseded)
    // already invoiced for the same order service.
    let rows = sqlx::query(
        r#"SELECT quote_line_index, quantity
           FROM quote_line_invoiced_quantities($1)
           WHERE quantity > 0"#,
    )
    .bind(quote_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load allocated invoice quantities");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let index = row.try_get::<i32, _>("quote_line_index").ok()?;
            let quantity = row
                .try_get::<Decimal, _>("quantity")
                .unwrap_or(Decimal::ZERO);
            usize::try_from(index).ok().map(|index| (index, quantity))
        })
        .collect())
}

fn quote_line_service_cancelled(
    source_item: &Value,
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> bool {
    source_item
        .get("source_order_leistung_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .is_some_and(|service_id| cancelled_source_line_ids.contains(&service_id))
}

fn check_cancelled_quote_line_request(
    source_item: &Value,
    line_index: usize,
    requested: &BTreeMap<usize, Decimal>,
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> Result<bool, &'static str> {
    if !quote_line_service_cancelled(source_item, cancelled_source_line_ids) {
        return Ok(false);
    }
    if requested.contains_key(&line_index) {
        return Err("A cancelled service cannot be invoiced");
    }
    Ok(true)
}

async fn ensure_allocated_services_not_cancelled_tx(
    conn: &mut sqlx::PgConnection,
    allocations: &[InvoiceLineAllocationSnapshot],
) -> Result<(), axum::response::Response> {
    let mut service_ids = allocations
        .iter()
        .filter_map(|allocation| allocation.order_leistung_id)
        .collect::<Vec<_>>();
    service_ids.sort();
    service_ids.dedup();
    if service_ids.is_empty() {
        return Ok(());
    }
    let statuses: Vec<String> = sqlx::query_scalar(
        r#"SELECT status
           FROM order_leistungen
           WHERE id = ANY($1)
           ORDER BY id
           FOR SHARE"#,
    )
    .bind(&service_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, "check allocated order services not cancelled");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        )
    })?;
    if statuses.iter().any(|status| status == "cancelled") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancelled service cannot be invoiced",
        ));
    }
    Ok(())
}

async fn build_selected_invoice_snapshot(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
    invoice_type: &str,
    requested_items: Option<&[CreateInvoiceLineSelection]>,
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %ctx.quote_id, "acquire connection for invoice snapshot");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;
    build_selected_invoice_snapshot_on(&mut conn, ctx, invoice_type, requested_items).await
}

async fn build_selected_invoice_snapshot_on(
    conn: &mut sqlx::PgConnection,
    ctx: &QuoteInvoiceContext,
    invoice_type: &str,
    requested_items: Option<&[CreateInvoiceLineSelection]>,
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let quote_items = ctx.line_items.as_array().ok_or_else(|| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Quote has no invoiceable line items",
        )
    })?;
    if quote_items.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Quote has no invoiceable line items",
        ));
    }

    let allocated = load_allocated_quote_quantities_on(&mut *conn, ctx.quote_id).await?;
    let allocated = drafts::without_own_allocations_on(&mut *conn, ctx, allocated).await?;
    let billed_amounts = load_billed_quote_lines(&mut *conn, ctx.quote_id, ctx.editing_invoice_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, quote_id = %ctx.quote_id, "load billed quote line amounts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load remaining invoice quantities",
            )
        })?;
    // A final invoice bills what was actually delivered (owner 2026-11-17):
    // any quantity above or below the quote, a line left out or at 0 is not
    // billed. A termination settlement keeps its own rules.
    let actual_final = invoice_type == "final" && !ctx.order_contract_terminated;
    let delivery = final_delivery::delivery_plan(
        quote_items,
        &ctx.order_service_facts,
        ctx.editing_invoice_id,
    );
    let mut requested = BTreeMap::<usize, Decimal>::new();
    let mut requested_comments = BTreeMap::<usize, String>::new();
    let mut requested_discounts = BTreeMap::<usize, Decimal>::new();
    let mut dropped_lines = BTreeSet::<usize>::new();
    if let Some(items) = requested_items {
        if items.is_empty() && !actual_final {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "At least one invoice line must be selected",
            ));
        }
        for item in items {
            if item.line_index >= quote_items.len() {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected invoice line does not exist",
                ));
            }
            let Some(quantity) = item.quantity.parse_decimal() else {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid invoice line quantity",
                ));
            };
            let quantity = quantity.round_commercial(2);
            if actual_final && quantity == Decimal::ZERO {
                if !dropped_lines.insert(item.line_index)
                    || requested.contains_key(&item.line_index)
                {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invoice line was selected more than once",
                    ));
                }
                continue;
            }
            if quantity <= Decimal::ZERO {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invoice line quantity must be greater than zero",
                ));
            }
            // «Erfasst, nicht berechnen» (order basket, 2026-12-01): the
            // service the estimate line links is never billed.
            let linked_service = quote_items
                .get(item.line_index)
                .and_then(|line| line.get("source_order_leistung_id"))
                .and_then(Value::as_str)
                .and_then(|raw| Uuid::parse_str(raw).ok());
            if let Some(service_id) = linked_service
                && ctx
                    .order_service_facts
                    .iter()
                    .any(|fact| fact.id == service_id && !fact.patient_billable)
            {
                return Err(coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    final_delivery::ORDER_SERVICE_NOT_PATIENT_BILLABLE,
                    "The service is recorded as not billed to the patient",
                    json!({ "order_leistung_id": service_id, "line_index": item.line_index }),
                ));
            }
            if dropped_lines.contains(&item.line_index)
                || requested.insert(item.line_index, quantity).is_some()
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invoice line was selected more than once",
                ));
            }
            match line_comments::normalize_line_comment(item.comment.as_deref()) {
                Ok(Some(comment)) => {
                    requested_comments.insert(item.line_index, comment);
                }
                Ok(None) => {}
                Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
            }
            if item.discount_percent.is_some() {
                let discount = money::discount_percent_input(item.discount_percent.as_ref())
                    .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
                let source = &quote_items[item.line_index];
                let quoted_discount = money::json_discount_percent(source);
                if discount < quoted_discount {
                    return Err(coded_err(
                        StatusCode::CONFLICT,
                        ESTIMATE_DISCOUNT_BELOW_QUOTE,
                        "The discount of an estimate line can only be raised on the invoice",
                        json!({ "line_index": item.line_index }),
                    ));
                }
                if discount > quoted_discount {
                    if money::json_line_pass_through(source) {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "A pass-through cost cannot have a discount",
                        ));
                    }
                    requested_discounts.insert(item.line_index, discount);
                }
            }
        }
    }

    let mut total_net = Decimal::ZERO;
    let mut total_vat = Decimal::ZERO;
    let mut total_gross = Decimal::ZERO;
    let mut selected_items = Vec::new();
    let mut allocations = Vec::new();
    let mut incomplete_final_lines = BTreeSet::new();
    let mut consumed_requested_lines = BTreeSet::new();
    let mut skipped_cancelled_lines = false;
    let mut leaves_quantities_open = false;
    let mut billed_below_quote = false;

    for (line_index, source_item) in quote_items.iter().enumerate() {
        let quoted_quantity = invoice_json_decimal(source_item, "quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if quoted_quantity <= Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote contains an invalid line quantity",
            ));
        }
        // A cancelled service (by staff, an order cancellation or a contract
        // termination) is never billed, even from an older open quote.
        match check_cancelled_quote_line_request(
            source_item,
            line_index,
            &requested,
            &ctx.cancelled_source_line_ids,
        ) {
            Ok(true) => {
                skipped_cancelled_lines = true;
                continue;
            }
            Ok(false) => {}
            Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
        }
        // An interim invoice bills what was actually delivered (doc 2.4):
        // 3,5 approved hours of a line quoted with 4 are billed as 3,5, never
        // more than the quote (QA 2026-10-31, R3-1). The final invoice bills
        // the delivered quantity, above or below the quote (owner 2026-11-17).
        let service_quantity = source_item
            .get("source_order_leistung_id")
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
            .and_then(|service_id| ctx.service_quantities.get(&service_id).copied())
            .map(|quantity| quantity.round_commercial(2));
        let billable_quantity = if actual_final {
            delivery
                .lines
                .get(line_index)
                .map_or(quoted_quantity, |line| line.final_total(quoted_quantity))
        } else {
            service_quantity.map_or(quoted_quantity, |quantity| quantity.min(quoted_quantity))
        };
        let already_allocated = allocated
            .get(&line_index)
            .copied()
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        // An advance consumes no quantity, yet a line an interim invoice already
        // bills is billed twice by it (QA 2026-11-01, Y2 B1). Beside an
        // active final invoice only a line credited on it in full is open.
        let remaining = if invoice_type == "advance" {
            (quoted_quantity - already_allocated).max(Decimal::ZERO)
        } else if invoice_type == "interim" && ctx.final_closed_lines.contains(&line_index) {
            Decimal::ZERO
        } else {
            billed_below_quote |= billable_quantity != quoted_quantity;
            (billable_quantity - already_allocated).max(Decimal::ZERO)
        };
        if actual_final {
            // The final settles what was delivered against everything billed
            // before: a quantity an interim billed ahead and never delivered
            // (the estimated outlays, QA3 C S1-1) is credited back on a line
            // of its own, unless staff bill the line with a quantity.
            let tracked_by_service = delivery
                .lines
                .get(line_index)
                .is_some_and(|line| line.linked_quantity.is_some() || line.tracked_by_siblings);
            if tracked_by_service
                && already_allocated > billable_quantity
                && !requested
                    .get(&line_index)
                    .is_some_and(|quantity| *quantity > Decimal::ZERO)
            {
                let billed = billed_amounts.get(&line_index).copied().unwrap_or_default();
                let credit = final_delivery::not_delivered_credit_line(
                    source_item,
                    line_index,
                    already_allocated,
                    already_allocated - billable_quantity,
                    money::LineAmounts {
                        net: billed.net,
                        vat: billed.gross - billed.net,
                        gross: billed.gross,
                    },
                );
                if let Some((mut line, amounts)) = credit {
                    // Hours paid ahead, fewer worked: the credit names the
                    // days and hours that were worked.
                    if let Some(remark) = delivery
                        .lines
                        .get(line_index)
                        .and_then(|line| final_delivery::reported_days_remark(&line.reported_days))
                        && let Some(map) = line.as_object_mut()
                    {
                        map.insert("comment".to_string(), json!(remark));
                    }
                    total_net = (total_net + amounts.net).round_cents();
                    total_vat = (total_vat + amounts.vat).round_cents();
                    total_gross = (total_gross + amounts.gross).round_cents();
                    selected_items.push(line);
                    billed_below_quote = true;
                }
                continue;
            }
            // The delivered quantity is a proposal: staff bill what they type.
            let selected_quantity = match requested_items {
                Some(_) => requested.get(&line_index).copied(),
                None => Some(remaining).filter(|quantity| *quantity > Decimal::ZERO),
            };
            let Some(selected_quantity) = selected_quantity else {
                continue;
            };
            if delivery
                .lines
                .get(line_index)
                .is_some_and(|line| line.terms_changed)
            {
                return Err(estimate_terms_outdated(line_index));
            }
            consumed_requested_lines.insert(line_index);
            billed_below_quote |= already_allocated + selected_quantity != quoted_quantity;
            let unit_price = invoice_json_decimal(source_item, "unit_price")
                .unwrap_or(Decimal::ZERO)
                .round_cents();
            let vat_rate = invoice_json_decimal(source_item, "vat_rate")
                .unwrap_or(Decimal::ZERO)
                .round_commercial(2);
            if unit_price < Decimal::ZERO || vat_rate < Decimal::ZERO {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Quote contains invalid price or VAT data",
                ));
            }
            let billed = billed_amounts.get(&line_index).copied().unwrap_or_default();
            let raised_discount = requested_discounts.get(&line_index).copied();
            let discount_percent =
                raised_discount.unwrap_or_else(|| money::json_discount_percent(source_item));
            let raised = raised_discount_part(
                raised_discount,
                line_index,
                already_allocated,
                billed.net,
                selected_quantity,
                quoted_quantity,
                unit_price,
                vat_rate,
            )?;
            let part = raised.unwrap_or_else(|| {
                money::final_line_part_amounts(
                    selected_quantity,
                    already_allocated,
                    quoted_quantity,
                    unit_price,
                    vat_rate,
                    discount_percent,
                    quote_line_amounts(source_item),
                    money::LineAmounts {
                        net: billed.net,
                        vat: billed.gross - billed.net,
                        gross: billed.gross,
                    },
                )
            });
            let mut selected_item = source_item.clone();
            if let Some(map) = selected_item.as_object_mut() {
                if raised_discount.is_some() {
                    map.insert(
                        "discount_percent".to_string(),
                        Value::String(decimal_to_string(discount_percent)),
                    );
                }
                for (field, value) in [
                    ("quantity", selected_quantity),
                    ("line_net", part.net),
                    ("line_vat", part.vat),
                    ("line_gross", part.gross),
                    ("quoted_quantity", quoted_quantity),
                ] {
                    map.insert(field.to_string(), Value::String(decimal_to_string(value)));
                }
                map.insert("quote_line_index".to_string(), json!(line_index));
            }
            money::store_line_discount_amount(
                &mut selected_item,
                selected_quantity,
                unit_price,
                part.net,
            );
            if let Some(comment) = requested_comments.remove(&line_index) {
                line_comments::set_line_comment(&mut selected_item, Some(comment));
            }
            total_net = (total_net + part.net).round_cents();
            total_vat = (total_vat + part.vat).round_cents();
            total_gross = (total_gross + part.gross).round_cents();
            selected_items.push(selected_item);
            allocations.push(InvoiceLineAllocationSnapshot {
                quote_line_index: i32::try_from(line_index).unwrap_or(i32::MAX),
                order_leistung_id: source_item
                    .get("source_order_leistung_id")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok()),
                quantity: selected_quantity,
                description: source_item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("Invoice line")
                    .to_string(),
                unit_price_net: unit_price,
                vat_rate,
                discount_percent,
                amount_net: part.net,
                amount_vat: part.vat,
                amount_gross: part.gross,
            });
            continue;
        }
        // An interim invoice bills pass-through costs only once they are
        // incurred, and never the estimated outlays placeholder: the advance
        // covers prepayments (QA3 C S1-1).
        if invoice_type == "interim" {
            let placeholder = final_delivery::is_estimated_outlays_line(source_item);
            let undelivered_pass_through = money::json_line_pass_through(source_item)
                && delivery.lines.get(line_index).is_some_and(|line| {
                    line.linked_quantity.is_some() && line.linked_actual.is_none()
                });
            if placeholder || undelivered_pass_through {
                if requested.contains_key(&line_index) {
                    return Err(coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        INTERIM_UNDELIVERED_PASS_THROUGH,
                        if placeholder {
                            "Estimated outlays are not billed on an interim invoice; the advance covers them"
                        } else {
                            "A pass-through cost is billed on an interim invoice only once it is incurred"
                        },
                        json!({ "line_index": line_index }),
                    ));
                }
                continue;
            }
        }
        if remaining <= Decimal::ZERO {
            continue;
        }

        let selected_quantity = match requested_items {
            Some(_) => requested.get(&line_index).copied(),
            None => Some(remaining),
        };
        let Some(selected_quantity) = selected_quantity else {
            if invoice_type == "final" && !ctx.order_contract_terminated {
                incomplete_final_lines.insert(line_index);
            }
            leaves_quantities_open = true;
            continue;
        };
        if invoice_type != "advance"
            && delivery
                .lines
                .get(line_index)
                .is_some_and(|line| line.terms_changed)
        {
            return Err(estimate_terms_outdated(line_index));
        }
        consumed_requested_lines.insert(line_index);
        if selected_quantity > remaining {
            return Err(err(
                StatusCode::CONFLICT,
                "Selected quantity exceeds the remaining quote line quantity",
            ));
        }
        leaves_quantities_open |= selected_quantity < remaining;
        if invoice_type == "final"
            && !ctx.order_contract_terminated
            && selected_quantity < remaining
        {
            incomplete_final_lines.insert(line_index);
        }

        let unit_price = invoice_json_decimal(source_item, "unit_price")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let vat_rate = invoice_json_decimal(source_item, "vat_rate")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if unit_price < Decimal::ZERO || vat_rate < Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote contains invalid price or VAT data",
            ));
        }
        // The part completing the line bills exactly what is left of the line
        // total; no split bills more than the quote line (QA 2026-11-15, A-1).
        let billed = billed_amounts.get(&line_index).copied().unwrap_or_default();
        let raised_discount = requested_discounts.get(&line_index).copied();
        let discount_percent =
            raised_discount.unwrap_or_else(|| money::json_discount_percent(source_item));
        let raised = raised_discount_part(
            raised_discount,
            line_index,
            already_allocated,
            billed.net,
            selected_quantity,
            quoted_quantity,
            unit_price,
            vat_rate,
        )?;
        let part = raised.unwrap_or_else(|| {
            money::line_part_amounts(
                selected_quantity,
                already_allocated,
                quoted_quantity,
                unit_price,
                vat_rate,
                discount_percent,
                quote_line_amounts(source_item),
                money::LineAmounts {
                    net: billed.net,
                    vat: billed.gross - billed.net,
                    gross: billed.gross,
                },
            )
        });
        let (line_net, line_vat, line_gross) = (part.net, part.vat, part.gross);
        let mut selected_item = source_item.clone();
        if let Some(map) = selected_item.as_object_mut() {
            if raised_discount.is_some() {
                map.insert(
                    "discount_percent".to_string(),
                    Value::String(decimal_to_string(discount_percent)),
                );
            }
            map.insert(
                "quantity".to_string(),
                Value::String(decimal_to_string(selected_quantity)),
            );
            map.insert(
                "line_net".to_string(),
                Value::String(decimal_to_string(line_net)),
            );
            map.insert(
                "line_vat".to_string(),
                Value::String(decimal_to_string(line_vat)),
            );
            map.insert(
                "line_gross".to_string(),
                Value::String(decimal_to_string(line_gross)),
            );
            map.insert(
                "quote_line_index".to_string(),
                serde_json::json!(line_index),
            );
            map.insert(
                "quoted_quantity".to_string(),
                Value::String(decimal_to_string(quoted_quantity)),
            );
        }
        money::store_line_discount_amount(
            &mut selected_item,
            selected_quantity,
            unit_price,
            line_net,
        );
        if let Some(comment) = requested_comments.remove(&line_index) {
            line_comments::set_line_comment(&mut selected_item, Some(comment));
        }

        total_net = (total_net + line_net).round_cents();
        total_vat = (total_vat + line_vat).round_cents();
        total_gross = (total_gross + line_gross).round_cents();
        selected_items.push(selected_item);

        if invoice_type != "advance" {
            allocations.push(InvoiceLineAllocationSnapshot {
                quote_line_index: i32::try_from(line_index).unwrap_or(i32::MAX),
                order_leistung_id: source_item
                    .get("source_order_leistung_id")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok()),
                quantity: selected_quantity,
                description: source_item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("Invoice line")
                    .to_string(),
                unit_price_net: unit_price,
                vat_rate,
                discount_percent,
                amount_net: line_net,
                amount_vat: line_vat,
                amount_gross: line_gross,
            });
        }
    }

    if !incomplete_final_lines.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A final invoice must include every remaining quote line quantity",
        ));
    }
    if requested_items.is_some() && consumed_requested_lines.len() != requested.len() {
        return Err(err(
            StatusCode::CONFLICT,
            "A selected quote line has already been fully invoiced",
        ));
    }
    // A final invoice may bill only services outside the quote; the caller
    // refuses one without any line.
    if selected_items.is_empty() && !actual_final {
        // Overage approved after the quote was billed in full has no invoice
        // to land on: an interim invoice without lines bills it alone (QA
        // 2026-11-01, X3 NEW-1).
        if invoice_type == "interim" && requested_items.is_none() {
            let snapshot = build_invoice_snapshot_with_approved_package_overages_on(
                &mut *conn,
                ctx.patient_id,
                ctx.order_id,
                ctx.editing_invoice_id,
                (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO, Vec::new()),
            )
            .await?;
            if invoice_snapshot_has_package_overage(&snapshot) {
                return Ok(snapshot);
            }
        }
        return Err(err(
            StatusCode::CONFLICT,
            "This quote has no remaining quantities to invoice",
        ));
    }

    let first_settlement = allocated.is_empty();
    let selected_all_lines = requested_items.is_none();
    // Approved package overages go on the invoice that bills the last open
    // quantities of the quote, however they were picked: both billing dialogs
    // always send their lines, and nothing is invoiced from the quote after
    // it (QA 2026-10-31).
    if invoice_type != "advance" && !leaves_quantities_open && !ctx.order_contract_terminated {
        // The whole quote is billed as stored, unless a cancelled service
        // was left out, or lines were picked (with their comments): then the
        // recomputed lines and totals are the base.
        let base = if skipped_cancelled_lines
            || billed_below_quote
            || !first_settlement
            || !selected_all_lines
        {
            (total_net, total_vat, total_gross, selected_items)
        } else {
            // Every quote line is billed here, in quote order. The stored
            // lines keep their amounts and need the index a line credit note
            // gives the quantity back through (QA 2026-11-01, X3 NEW-4).
            let mut stored_lines = ctx.line_items.as_array().cloned().unwrap_or_default();
            for (line_index, line) in stored_lines.iter_mut().enumerate() {
                let quantity = line.get("quantity").cloned();
                if let Some(map) = line.as_object_mut() {
                    map.insert("quote_line_index".to_string(), json!(line_index));
                    if let Some(quantity) = quantity {
                        map.insert("quoted_quantity".to_string(), quantity);
                    }
                }
            }
            (ctx.total_net, ctx.total_vat, ctx.total_gross, stored_lines)
        };
        let mut snapshot = build_invoice_snapshot_with_approved_package_overages_on(
            &mut *conn,
            ctx.patient_id,
            ctx.order_id,
            ctx.editing_invoice_id,
            base,
        )
        .await?;
        snapshot.allocations = allocations;
        return Ok(snapshot);
    }

    Ok(InvoiceCreationSnapshot {
        total_net,
        total_vat,
        total_gross,
        line_items: Value::Array(selected_items),
        allocations,
        consumption_ids: Vec::new(),
    })
}

/// Advance invoice for the order's required prepayment (e.g. 500 EUR of a
/// 550 EUR quote) instead of the quote positions; without a configured
/// prepayment the whole quote is billed. It is taxed like a positions
/// advance: the amount is split over the quote's VAT groups (rate, and
/// pass-through costs without VAT), one "Anzahlung" line per group
/// referencing the quote, so the VAT of the prepayment matches the services
/// it pays for. GMED's own services are covered first, in full with their
/// VAT; only what is left goes to the expected pass-through costs (owner
/// decision 2026-11-14, see `drafts::own_services_first`). Staff can set the
/// split by hand on the draft. A single-rate quote gets a single line.
/// Advances consume no quote quantities.
/// Error code of an advance draft whose VAT share exceeds its group's open
/// gross at the release.
const ADVANCE_SHARE_OVER_OPEN: &str = "advance_share_over_open_group";

/// Whether a prepayment advance draft asks more in a VAT group than the
/// group has open (quote less interim invoices and the order's other
/// advances), with the quote row locked so a parallel draft change waits.
async fn advance_shares_exceed_open_groups(
    _state: &AppState,
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, "check advance shares at release");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        )
    };
    let Some(row) = sqlx::query("SELECT quote_id, line_items FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(failed)?
    else {
        return Ok(false);
    };
    let Some(quote_id) = row.try_get::<Option<Uuid>, _>("quote_id").map_err(failed)? else {
        return Ok(false);
    };
    let lines = row.try_get::<Value, _>("line_items").map_err(failed)?;
    let shares = lines
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|line| line.get("source").and_then(Value::as_str) == Some("advance_prepayment"))
        .map(|line| {
            let passthrough = crate::money::json_line_pass_through(&line);
            let rate = invoice_json_decimal(line, "vat_rate").unwrap_or(Decimal::ZERO);
            let gross = invoice_json_decimal(line, "line_gross").unwrap_or(Decimal::ZERO);
            (advance_rows::category_for(passthrough, rate), gross)
        })
        .collect::<Vec<_>>();
    if shares.is_empty() {
        return Ok(false);
    }
    sqlx::query("SELECT 1 FROM quotes WHERE id = $1 FOR UPDATE")
        .bind(quote_id)
        .execute(&mut **transaction)
        .await
        .map_err(failed)?;
    let Some(mut ctx) = load_quote_invoice_context_on(transaction, quote_id).await? else {
        return Ok(false);
    };
    ctx.editing_invoice_id = Some(invoice_id);
    let groups = match load_prepayment_advance_groups_on(transaction, &ctx).await {
        Ok((groups, _)) => groups,
        Err(response) if response.status() == StatusCode::CONFLICT => return Ok(true),
        Err(response) => return Err(response),
    };
    Ok(shares.iter().any(|(key, gross)| {
        let open: Decimal = groups
            .iter()
            .filter(|group| {
                advance_rows::category_for(group.is_cost_passthrough, group.vat_rate) == *key
            })
            .map(|group| group.open_gross)
            .sum();
        *gross > open
    }))
}

/// Error code of an advance refused because the order's prepayment is billed
/// in full by its advances already.
const ADVANCE_ALREADY_BILLED: &str = "advance_prepayment_already_billed";

/// What the order's active advances bill (after their credit notes),
/// `except` a draft being rebuilt.
async fn order_advances_billed(
    state: &AppState,
    order_id: Uuid,
    except: Option<Uuid>,
) -> Result<Decimal, axum::response::Response> {
    sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(total_gross - credited_amount), 0)
           FROM invoices
           WHERE order_id = $1
             AND invoice_type = 'advance'
             AND status <> 'cancelled'
             AND ($2::uuid IS NULL OR id <> $2)"#,
    )
    .bind(order_id)
    .bind(except)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %order_id, "load billed order advances");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the required prepayment",
        )
    })
}

/// What the order's other active advances still hold per VAT category
/// (their rows after credit notes, less what they already deducted on
/// settlement invoices): a further advance covers the rest (own services
/// first) and never bills own services twice (money QA 2026-11-15, S1-1).
async fn order_advances_pending_rows_on(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
    except: Option<Uuid>,
) -> Result<Vec<document::VatBreakdownRow>, sqlx::Error> {
    let advance_ids = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM invoices
           WHERE order_id = $1
             AND invoice_type = 'advance'
             AND status <> 'cancelled'
             AND ($2::uuid IS NULL OR id <> $2)
           ORDER BY created_at, id"#,
    )
    .bind(order_id)
    .bind(except)
    .fetch_all(&mut *conn)
    .await?;
    let mut pending = Vec::new();
    for advance_id in advance_ids {
        let rows = advance_rows::advance_rows(&mut *conn, advance_id).await?;
        let mut deducted = Vec::new();
        for allocation in advance_rows::allocation_rows(&mut *conn, advance_id, true).await? {
            advance_rows::add_rows(&mut deducted, &allocation.rows);
        }
        advance_rows::add_rows(&mut pending, &advance_rows::subtract_rows(&rows, &deducted));
    }
    Ok(pending)
}

async fn build_prepayment_advance_snapshot(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let required = sqlx::query_scalar::<_, Option<Decimal>>(
        "SELECT NULLIF(prepayment_amount, 0) FROM orders WHERE id = $1",
    )
    .bind(ctx.order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %ctx.order_id, "load required order prepayment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the required prepayment",
        )
    })?;

    let (groups, part_billed) = load_prepayment_advance_groups(state, ctx).await?;
    let quote_gross: Decimal = groups.iter().map(|group| group.open_gross).sum();
    // Advances already billed for the order count (money QA 2026-11-15,
    // S1-1/S2-2): a raised prepayment is billed as the difference only, on
    // this quote or on a new one.
    let billed = order_advances_billed(state, ctx.order_id, ctx.editing_invoice_id).await?;
    let amount = match required {
        Some(required) => (required - billed).round_cents(),
        None => quote_gross.round_cents(),
    };
    if amount <= Decimal::ZERO && billed > Decimal::ZERO {
        return Err(coded_err(
            StatusCode::CONFLICT,
            ADVANCE_ALREADY_BILLED,
            "The required prepayment is already billed",
            json!({ "billed_gross": decimal_to_string(billed) }),
        ));
    }
    if amount <= Decimal::ZERO {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The required prepayment must be greater than zero",
        ));
    }
    if amount > quote_gross && part_billed {
        return Err(coded_err(
            StatusCode::CONFLICT,
            release::ADVANCE_OVER_BILLED,
            "The advance exceeds what this quote has left to bill",
            json!({}),
        ));
    }
    if amount > quote_gross {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The required prepayment exceeds the quote total",
        ));
    }
    let shares = drafts::own_services_first(amount, &groups);
    Ok(prepayment_advance_snapshot(ctx, &groups, &shares, false))
}

/// The VAT groups of the quote with the gross no invoice bills yet, own
/// services first (pass-through costs last), and whether part of the quote is
/// billed already.
async fn load_prepayment_advance_groups(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
) -> Result<(Vec<drafts::AdvanceGroup>, bool), axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %ctx.quote_id, "acquire connection for prepayment advance groups");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;
    load_prepayment_advance_groups_on(&mut conn, ctx).await
}

async fn load_prepayment_advance_groups_on(
    conn: &mut sqlx::PgConnection,
    ctx: &QuoteInvoiceContext,
) -> Result<(Vec<drafts::AdvanceGroup>, bool), axum::response::Response> {
    // The prepayment is measured against what no invoice bills yet: beside an
    // interim invoice the whole quote would be billed twice (QA 2026-11-01, Y2 B1).
    let allocated = load_billed_quote_lines(&mut *conn, ctx.quote_id, None)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, quote_id = %ctx.quote_id, "load billed quote line amounts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load remaining invoice quantities",
            )
        })?;
    let quote_items = ctx.line_items.as_array().cloned().unwrap_or_default();
    let mut groups = BTreeMap::<(bool, Decimal), Decimal>::new();
    for (line_index, item) in quote_items.iter().enumerate() {
        if quote_line_service_cancelled(item, &ctx.cancelled_source_line_ids) {
            continue;
        }
        let gross = unbilled_line_gross(item, allocated.get(&line_index));
        if gross <= Decimal::ZERO {
            continue;
        }
        let is_cost_passthrough = crate::money::json_line_pass_through(&item);
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            invoice_json_decimal(item, "vat_rate")
                .unwrap_or(Decimal::ZERO)
                .round_commercial(2)
        };
        if vat_rate < Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote contains invalid price or VAT data",
            ));
        }
        *groups
            .entry((is_cost_passthrough, vat_rate.normalize()))
            .or_insert(Decimal::ZERO) += gross;
    }
    let quote_gross: Decimal = groups.values().copied().sum();
    let part_billed = allocated
        .values()
        .any(|billed| billed.quantity > Decimal::ZERO);
    if quote_gross <= Decimal::ZERO && part_billed {
        return Err(err(
            StatusCode::CONFLICT,
            "This quote has no remaining quantities to invoice",
        ));
    }
    if quote_gross <= Decimal::ZERO {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Quote has no invoiceable line items",
        ));
    }
    // What the order's other advances still hold per category is no longer
    // open for a further advance (money QA 2026-11-15, S1-1).
    let pending = order_advances_pending_rows_on(&mut *conn, ctx.order_id, ctx.editing_invoice_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, quote_id = %ctx.quote_id, "load pending order advances");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the required prepayment",
            )
        })?;
    // BTreeMap order: `false` (own services) before `true` (pass-through).
    let groups: Vec<drafts::AdvanceGroup> = groups
        .into_iter()
        .map(|((is_cost_passthrough, vat_rate), open_gross)| {
            let key = advance_rows::category_for(is_cost_passthrough, vat_rate);
            let held: Decimal = pending
                .iter()
                .filter(|row| advance_rows::category_of(row) == key)
                .map(|row| row.gross)
                .sum();
            drafts::AdvanceGroup {
                is_cost_passthrough,
                vat_rate,
                open_gross: (open_gross - held).max(Decimal::ZERO),
            }
        })
        .collect();
    Ok((groups, part_billed))
}

/// The "Anzahlung" lines of a prepayment advance from the gross share of
/// each VAT group (`shares[i]` belongs to `groups[i]`); a group without a
/// share gets no line.
fn prepayment_advance_snapshot(
    ctx: &QuoteInvoiceContext,
    groups: &[drafts::AdvanceGroup],
    shares: &[Decimal],
    manual: bool,
) -> InvoiceCreationSnapshot {
    let group_count = groups.len();
    let mut total_net = Decimal::ZERO;
    let mut total_vat = Decimal::ZERO;
    let mut total_gross = Decimal::ZERO;
    let mut line_items = Vec::with_capacity(group_count);
    for (group, share) in groups.iter().zip(shares.iter().copied()) {
        let is_cost_passthrough = group.is_cost_passthrough;
        let vat_rate = group.vat_rate;
        let group_gross = group.open_gross;
        if share <= Decimal::ZERO {
            continue;
        }
        // The share is the amount asked for: the net is worked back from it
        // and never rebuilds it a cent off, or the client pays what was
        // required and the advance stays part paid (QA 2026-11-01, W1 B1).
        let money::LineAmounts {
            net: line_net,
            vat: line_vat,
            gross: line_gross,
        } = money::line_amounts_for_gross(share, vat_rate);
        let unit_price = line_net;
        let description = if group_count == 1 {
            format!("Anzahlung gemäß Angebot {}", ctx.quote_number)
        } else if is_cost_passthrough {
            format!(
                "Anzahlung gemäß Angebot {} – Anteil Auslagen",
                ctx.quote_number
            )
        } else {
            format!(
                "Anzahlung gemäß Angebot {} – Anteil {} % USt.",
                ctx.quote_number,
                decimal_to_string(vat_rate)
            )
        };
        total_net += line_net;
        total_vat += line_vat;
        total_gross += line_gross;
        line_items.push(json!({
            "description": description,
            "quantity": "1",
            "unit_price": decimal_to_string(unit_price),
            "vat_rate": decimal_to_string(vat_rate),
            "is_cost_passthrough": is_cost_passthrough,
            "line_net": decimal_to_string(line_net),
            "line_vat": decimal_to_string(line_vat),
            "line_gross": decimal_to_string(line_gross),
            "source": "advance_prepayment",
            "quote_id": ctx.quote_id,
            "quote_number": ctx.quote_number,
            "quote_group_gross": decimal_to_string(group_gross),
            "advance_allocation": if manual { "manual" } else { "own_services_first" },
        }));
    }

    InvoiceCreationSnapshot {
        total_net: total_net.round_cents(),
        total_vat: total_vat.round_cents(),
        total_gross: total_gross.round_cents(),
        line_items: Value::Array(line_items),
        allocations: Vec::new(),
        consumption_ids: Vec::new(),
    }
}

/// The printed line of an approved package overage: German like the invoice's
/// other lines (R3-9).
fn package_overage_description(package_name: &str, item_description: &str) -> String {
    format!("Mehrverbrauch Paket {package_name}: {item_description}")
}

/// An overage recorded without an order belongs to the order of its tariff
/// (`COALESCE(spc.order_id, psp.order_id)`): it was approved and then billed by
/// nothing (QA 2026-11-01, T3-4).
async fn build_invoice_snapshot_with_approved_package_overages_on(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    order_id: Uuid,
    // A draft being rebuilt takes back the overages it already holds.
    editing_invoice_id: Option<Uuid>,
    (mut total_net, mut total_vat, mut total_gross, mut line_items): (
        Decimal,
        Decimal,
        Decimal,
        Vec<Value>,
    ),
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let overage_rows = sqlx::query(
        r#"SELECT spc.id AS consumption_id,
                  spc.patient_service_package_id,
                  spc.package_item_id,
                  COALESCE(spc.order_id, psp.order_id) AS order_id,
                  spc.order_leistung_id,
                  spc.overage_quantity,
                  sp.name AS package_name,
                  spi.agency_service_id,
                  COALESCE(NULLIF(spi.description, ''), c.service_name, sp.name, 'Mehrverbrauch') AS item_description,
                  COALESCE(NULLIF(spi.unit_label, ''), 'unit') AS unit_label,
                  spc.unit_price_net_snapshot AS unit_price_net,
                  spc.vat_rate_snapshot AS vat_rate,
                  snapshot_tp.id AS tax_profile_id,
                  snapshot_tp.profile_key AS tax_profile_key,
                  snapshot_tp.name AS tax_profile_name
           FROM service_package_consumptions spc
           JOIN patient_service_packages psp ON psp.id = spc.patient_service_package_id
           JOIN service_packages sp ON sp.id = psp.package_id
           LEFT JOIN service_package_items spi ON spi.id = spc.package_item_id
           LEFT JOIN agency_service_catalog c ON c.id = spi.agency_service_id
           LEFT JOIN tax_profiles snapshot_tp ON snapshot_tp.id = spc.tax_profile_id_snapshot
           WHERE psp.patient_id = $1
             AND COALESCE(spc.order_id, psp.order_id) = $2
             AND (spc.invoice_id IS NULL OR spc.invoice_id = $3::uuid)
             AND spc.overage_quantity > 0
             AND spc.approval_status = 'approved'
           ORDER BY spc.created_at, spc.id
           FOR UPDATE OF spc"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(editing_invoice_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %order_id, "load approved package overages for invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load approved package overages",
        )
    })?;

    let mut consumption_ids = Vec::with_capacity(overage_rows.len());
    for row in overage_rows {
        let quantity = row
            .try_get::<Decimal, _>("overage_quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if quantity <= Decimal::ZERO {
            continue;
        }

        let unit_price_net = row
            .try_get::<Decimal, _>("unit_price_net")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        if unit_price_net <= Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Approved package overage is missing a charge price",
            ));
        }

        let vat_rate = row
            .try_get::<Decimal, _>("vat_rate")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        let (line_net, line_vat, line_gross) =
            compute_invoice_line_parts(quantity, unit_price_net, vat_rate, Decimal::ZERO);
        let package_name = row.try_get::<String, _>("package_name").unwrap_or_default();
        let item_description = row
            .try_get::<String, _>("item_description")
            .unwrap_or_else(|_| "Mehrverbrauch".to_string());
        let tax_profile_id = row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default();
        let tax_profile_key = row
            .try_get::<Option<String>, _>("tax_profile_key")
            .unwrap_or_default();
        let tax_profile_name = row
            .try_get::<Option<String>, _>("tax_profile_name")
            .unwrap_or_default();
        let agency_service_id = row
            .try_get::<Option<Uuid>, _>("agency_service_id")
            .unwrap_or_default();
        let vat_source = if tax_profile_id.is_some() {
            "tax_profile"
        } else if agency_service_id.is_some() {
            "catalog"
        } else {
            "manual"
        };
        let vat_rate_label = decimal_to_string(vat_rate);

        total_net = (total_net + line_net).round_cents();
        total_vat = (total_vat + line_vat).round_cents();
        total_gross = (total_gross + line_gross).round_cents();

        let consumption_id = row.try_get::<Uuid, _>("consumption_id").unwrap_or_default();
        consumption_ids.push(consumption_id);

        line_items.push(json!({
            "description": package_overage_description(&package_name, &item_description),
            "quantity": decimal_to_string(quantity),
            "unit": row.try_get::<String, _>("unit_label").unwrap_or_else(|_| "unit".to_string()),
            "unit_price": decimal_to_string(unit_price_net),
            "vat_rate": vat_rate_label,
            "line_net": decimal_to_string(line_net),
            "line_vat": decimal_to_string(line_vat),
            "line_gross": decimal_to_string(line_gross),
            "is_cost_passthrough": false,
            "source": "service_package_overage",
            "source_package_consumption_id": consumption_id,
            "patient_service_package_id": row.try_get::<Uuid, _>("patient_service_package_id").unwrap_or_default(),
            "package_item_id": row.try_get::<Option<Uuid>, _>("package_item_id").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_leistung_id": row.try_get::<Option<Uuid>, _>("order_leistung_id").unwrap_or_default(),
            "vat_source": vat_source,
            "tax_profile_id": tax_profile_id,
            "tax_profile_key": tax_profile_key,
            "tax_profile_name": tax_profile_name,
            "tax_profile_vat_rate": tax_profile_id.map(|_| vat_rate_label.clone()),
            "vat_source_explanation": vat_source_explanation(
                vat_source,
                tax_profile_name.as_deref(),
                tax_profile_key.as_deref(),
                Some(&vat_rate_label),
            ),
        }));
    }

    Ok(InvoiceCreationSnapshot {
        total_net,
        total_vat,
        total_gross,
        line_items: Value::Array(line_items),
        allocations: Vec::new(),
        consumption_ids,
    })
}

async fn load_invoice_dunning_context(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Option<InvoiceDunningContext>, axum::response::Response> {
    let row = sqlx::query(
        "SELECT id, patient_id, status, due_date, total_gross, credited_amount, paid_amount,
                prepayment_applied_amount
         FROM invoices
         WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice dunning context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load invoice dunning context",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(InvoiceDunningContext {
        invoice_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
        patient_id: row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        status: row.try_get::<String, _>("status").unwrap_or_default(),
        due_date: row
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default(),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        paid_amount: row
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
    }))
}

/// Why nothing can be invoiced from a quote in this status any more, if so.
/// A quote is superseded when a newer quote of the same order was created;
/// invoices already issued from it stay valid.
fn closed_quote_invoice_message(quote_status: &str) -> Option<&'static str> {
    match quote_status {
        "rejected" | "expired" => Some("Cannot invoice a rejected or expired quote"),
        "superseded" => {
            Some("Cannot invoice a superseded quote; invoice the quote that replaced it")
        }
        _ => None,
    }
}

/// Re-checks the quote inside the invoice transaction under a row lock. A
/// newer quote created concurrently closes this one in its own transaction,
/// so the check made before the transaction alone could let an invoice from a
/// just-superseded quote through.
async fn lock_invoiceable_quote_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    quote_id: Uuid,
) -> Result<(), axum::response::Response> {
    let status =
        sqlx::query_scalar::<_, String>("SELECT status FROM quotes WHERE id = $1 FOR UPDATE")
            .bind(quote_id)
            .fetch_optional(&mut **transaction)
            .await
            .map_err(|error| {
                tracing::error!(%error, %quote_id, "lock quote for invoice creation");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                )
            })?;
    let Some(status) = status else {
        return Err(err(StatusCode::NOT_FOUND, "Quote not found"));
    };
    if let Some(message) = closed_quote_invoice_message(&status) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }
    Ok(())
}

/// An active advance or final invoice of the quote; a final invoice credited
/// in full no longer bills anything (doc 3.3).
const ADVANCE_BLOCKED_BY_QUOTE_INVOICE_SQL: &str = "SELECT EXISTS(
    SELECT 1
    FROM invoices
    WHERE quote_id = $1
      AND status <> 'cancelled'
      AND (invoice_type = 'advance'
           OR (invoice_type = 'final'
               AND (total_gross <= 0 OR credited_amount < total_gross)))
)";

/// What keeps a further prepayment advance off the quote: an active final
/// invoice, an advance draft not released yet, or an advance billing quote
/// positions (it would overlap).
const SUPPLEMENTARY_ADVANCE_BLOCKED_SQL: &str = "SELECT EXISTS(
    SELECT 1
    FROM invoices
    WHERE quote_id = $1
      AND status <> 'cancelled'
      AND ((invoice_type = 'final'
            AND (total_gross <= 0 OR credited_amount < total_gross))
           OR (invoice_type = 'advance'
               AND (released_at IS NULL
                    OR jsonb_typeof(line_items) <> 'array'
                    OR jsonb_array_length(line_items) = 0
                    OR EXISTS (
                        SELECT 1 FROM jsonb_array_elements(line_items) AS line
                        WHERE line ->> 'source' IS DISTINCT FROM 'advance_prepayment'
                    ))))
)";

fn interim_over_open_advance() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        release::INTERIM_OVER_OPEN_ADVANCE,
        "An unpaid advance already asks for what this interim invoice bills",
        json!({}),
    )
}

/// Refuses an interim invoice over an unpaid advance, inside the transaction
/// that stored its allocations; the caller's return rolls them back.
async fn ensure_interim_leaves_open_advance(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_type: &str,
    invoice_id: Uuid,
) -> Result<(), axum::response::Response> {
    if invoice_type != "interim" {
        return Ok(());
    }
    match release::interim_exceeds_open_advance(transaction, invoice_id).await {
        Ok(false) => Ok(()),
        Ok(true) => Err(interim_over_open_advance()),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "check the open advance beside an interim invoice");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            ))
        }
    }
}

async fn validate_invoice_creation_for_quote(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
    invoice_type: &str,
    prepayment_basis: bool,
) -> Result<(), axum::response::Response> {
    if let Some(message) = closed_quote_invoice_message(&ctx.quote_status) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }

    let duplicate_exists: bool = if invoice_type == "advance" {
        // Beside a final invoice an advance bills the same amount a second
        // time: its quantity consumes nothing (QA 2026-11-01, X1 N1). A
        // raised prepayment is billed beside issued prepayment advances as
        // the difference (money QA 2026-11-15, S2-2); the amount rule is in
        // `build_prepayment_advance_snapshot`.
        let blocked: bool = sqlx::query_scalar(if prepayment_basis {
            SUPPLEMENTARY_ADVANCE_BLOCKED_SQL
        } else {
            ADVANCE_BLOCKED_BY_QUOTE_INVOICE_SQL
        })
            .bind(ctx.quote_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, quote_id = %ctx.quote_id, "check duplicate advance invoice");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate invoice duplication",
                )
            })?;
        // The same when interim invoices already bill every line.
        let allocated = load_allocated_quote_quantities(state, ctx.quote_id).await?;
        let fully_billed = ctx.line_items.as_array().is_some_and(|lines| {
            !lines.is_empty()
                && lines.iter().enumerate().all(|(line_index, line)| {
                    let quantity = invoice_json_decimal(line, "quantity").unwrap_or(Decimal::ZERO);
                    allocated
                        .get(&line_index)
                        .is_some_and(|billed| *billed >= quantity)
                })
        });
        blocked || fully_billed
    } else if invoice_type == "interim" {
        // Beside an active final invoice an interim invoice can only take the
        // quantity of a line credited in full, the quantity check guards the
        // rest; it was refused here, so that quantity had no way back onto an
        // invoice (QA 2026-11-01, R3 BUG-2).
        false
    } else {
        sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1
                FROM invoices
                WHERE quote_id = $1
                  AND invoice_type = 'final'
                  AND status <> 'cancelled'
                  -- A fully credited final invoice no longer bills anything
                  -- (doc 3.3): the quote can be invoiced again (R3-7).
                  AND (total_gross <= 0 OR credited_amount < total_gross)
            )",
        )
        .bind(ctx.quote_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, quote_id = %ctx.quote_id, "check duplicate invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate invoice duplication",
            )
        })?
    };

    if duplicate_exists {
        return Err(err(
            StatusCode::CONFLICT,
            "An active invoice already exists for this quote scope",
        ));
    }

    Ok(())
}

/// Links the exact package consumptions captured in an invoice snapshot to the
/// invoice that bills their overage; cancelling the invoice clears the link.
/// Refuses with 409 Conflict if any overage was claimed by another invoice or
/// unapproved concurrently, so the caller's transaction rolls back cleanly.
pub(super) async fn link_package_consumptions_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    consumption_ids: &[Uuid],
) -> Result<(), axum::response::Response> {
    if consumption_ids.is_empty() {
        return Ok(());
    }
    let mut unique_ids = consumption_ids.to_vec();
    unique_ids.sort_unstable();
    unique_ids.dedup();
    let result = sqlx::query(
        r#"UPDATE service_package_consumptions
           SET invoice_id = $1
           WHERE id = ANY($2)
             AND invoice_id IS NULL
             AND approval_status = 'approved'
             AND overage_quantity > 0"#,
    )
    .bind(invoice_id)
    .bind(&unique_ids)
    .execute(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "link package consumption to invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link package consumption to invoice",
        )
    })?;
    if result.rows_affected() as usize != unique_ids.len() {
        return Err(err(
            StatusCode::CONFLICT,
            "Package overage was already billed by another invoice or changed; reload and try again",
        ));
    }
    Ok(())
}

fn invoice_snapshot_has_package_overage(snapshot: &InvoiceCreationSnapshot) -> bool {
    snapshot
        .line_items
        .as_array()
        .into_iter()
        .flatten()
        .any(|item| item.get("source").and_then(Value::as_str) == Some("service_package_overage"))
}

/// Staff figures of the invoice detail (money QA 2026-11-15):
///
/// * for an issued advance, its VAT categories with what is paid and open
///   in each, and whether a payment split can still be set (the payment
///   dialog's «Распределить вручную»);
/// * for a final-invoice draft, the advance money its release would deduct,
///   planned per VAT category as the release does.
async fn advance_detail_figures(
    state: &AppState,
    invoice_id: Uuid,
    row: &sqlx::postgres::PgRow,
) -> Result<(Value, Option<Decimal>), axum::response::Response> {
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, "load advance figures");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    if invoice_type == "advance" && !matches!(status.as_str(), "draft" | "cancelled") {
        let (rows, paid) = advance_rows::advance_paid(&mut conn, invoice_id)
            .await
            .map_err(failed)?;
        let frozen: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1)",
        )
        .bind(invoice_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(failed)?;
        let categories = rows
            .iter()
            .map(|row| {
                let key = advance_rows::category_of(row);
                let paid_gross: Decimal = paid
                    .iter()
                    .filter(|item| advance_rows::category_of(item) == key)
                    .map(|item| item.gross)
                    .sum();
                json!({
                    "kind": advance_rows::kind_key(key.0),
                    "vat_rate": decimal_to_string(key.1),
                    "gross": decimal_to_string(row.gross),
                    "paid_gross": decimal_to_string(paid_gross),
                    "open_gross": decimal_to_string((row.gross - paid_gross).max(Decimal::ZERO)),
                })
            })
            .collect::<Vec<_>>();
        return Ok((
            json!({ "split_frozen": frozen, "categories": categories }),
            None,
        ));
    }
    if invoice_type == "final" && status == "draft" {
        let order_id = row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default();
        let Some(order_id) = order_id else {
            return Ok((Value::Null, None));
        };
        let sql = format!(
            r#"SELECT advance.id,
                      invoice_recipient_identity(advance.recipient_snapshot) AS advance_identity,
                      advance.recipient_snapshot ->> 'name' AS advance_name,
                      advance.recipient_snapshot ->> 'payer_role' AS advance_role,
                      invoice_recipient_identity(resolved_final.recipient) AS final_identity,
                      resolved_final.recipient ->> 'name' AS final_name,
                      COALESCE(final_invoice.payer_role, resolved_final.recipient ->> 'payer_role') AS final_role
               FROM invoices final_invoice
               CROSS JOIN LATERAL (
                   SELECT COALESCE(final_invoice.recipient_snapshot, invoice_recipient_resolve(
                       final_invoice.patient_id, final_invoice.payer_patient_id,
                       final_invoice.payer_patient_relation_id,
                       final_invoice.payer_contact_name, final_invoice.payer_contact_email,
                       final_invoice.payer_address_street, final_invoice.payer_address_zip,
                       final_invoice.payer_address_city, final_invoice.payer_address_country,
                       final_invoice.payer_address_supplement)) AS recipient
               ) resolved_final
               JOIN invoices advance
                 ON advance.order_id = final_invoice.order_id
                AND advance.patient_id = final_invoice.patient_id
                AND advance.invoice_type = 'advance'
                AND advance.status NOT IN ('draft', 'cancelled')
                AND advance.paid_amount > 0
                AND {covers}
               WHERE final_invoice.id = $1 AND advance.order_id = $2
               ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
            covers = advance_settlement::FINAL_QUOTE_COVERS_ADVANCE,
        );
        let candidate_rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(invoice_id)
            .bind(order_id)
            .fetch_all(&mut *conn)
            .await
            .map_err(failed)?;
        let advance_ids: Vec<Uuid> = candidate_rows
            .into_iter()
            .filter_map(|candidate| {
                let adv_id: Uuid = candidate.try_get("id").ok()?;
                let adv_ident: Option<String> =
                    candidate.try_get("advance_identity").unwrap_or_default();
                let final_ident: Option<String> =
                    candidate.try_get("final_identity").unwrap_or_default();
                let same_ident = adv_ident == final_ident;
                let same_person = if same_ident {
                    true
                } else {
                    let adv_name: Option<String> =
                        candidate.try_get("advance_name").unwrap_or_default();
                    let adv_role: Option<String> =
                        candidate.try_get("advance_role").unwrap_or_default();
                    let final_name: String = candidate
                        .try_get::<Option<String>, _>("final_name")
                        .unwrap_or_default()
                        .unwrap_or_default();
                    let final_role: Option<String> =
                        candidate.try_get("final_role").unwrap_or_default();
                    payer::advance_names_same_person(
                        adv_name.as_deref(),
                        adv_role.as_deref(),
                        &final_name,
                        final_role.as_deref(),
                    )
                };
                same_person.then_some(adv_id)
            })
            .collect();
        let Some(target_open) = advance_rows::target_open_rows(&mut conn, invoice_id)
            .await
            .map_err(failed)?
        else {
            return Ok((Value::Null, None));
        };
        let total: Decimal = target_open.iter().map(|row| row.gross).sum();
        let mut advances = Vec::with_capacity(advance_ids.len());
        for advance_id in advance_ids {
            let available = advance_rows::advance_available_rows(&mut conn, advance_id)
                .await
                .map_err(failed)?;
            advances.push(advance_rows::SetOffAdvance {
                available_gross: available.iter().map(|row| row.gross).sum(),
                available_rows: Some(available),
                rest_allowed: true,
            });
        }
        // The release's plan: deductions per category, then the paid rests
        // set off as payments (owner 2026-11-17).
        let expected = advance_rows::plan_final_set_off(&target_open, total, &advances)
            .iter()
            .map(|plan| plan.deduction + plan.rest_applied)
            .sum();
        return Ok((Value::Null, Some(expected)));
    }
    Ok((Value::Null, None))
}

async fn load_invoice_detail(
    state: &AppState,
    invoice_id: Uuid,
    auth: &AuthUser,
) -> Result<Option<Value>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT i.id, i.invoice_scope, i.quote_id, i.order_id, i.patient_id, i.invoice_number, i.invoice_type,
                  i.status, i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.paid_amount, i.credited_amount, i.prepayment_applied_amount, i.paid_at, i.line_items, i.notes,
                  i.internal_note, i.payment_received_on, i.payment_received_amount,
                  i.payment_received_method, i.service_period_from, i.service_period_to,
                  (SELECT value #>> '{}' FROM system_settings WHERE key = 'invoice_payment_term_days') AS payment_term_days_setting,
                  i.created_at, i.updated_at, i.released_at,
                  i.portal_visible, i.hide_amounts_from_patient, i.line_items_visible_to_patient,
                  i.pdf_visible_to_patient, i.visibility_note, i.visibility_updated_at,
                  i.payer_patient_relation_id, i.payer_contact_name, i.payer_contact_email,
                  i.payer_contact_phone, i.payer_contact_relationship, i.payer_notes,
                  i.payer_address_supplement, i.payer_address_street, i.payer_address_zip,
                  i.payer_address_city, i.payer_address_country,
                  i.payer_updated_at, i.payer_patient_id, i.payer_role,
                  i.payer_contact_is_organisation,
                  i.recipient_provider_id, i.recipient_provider_doctor_id,
                  i.recipient_entity_type, i.recipient_entity_id,
                  i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference,
                  i.recipient_language,
                  rprov.name AS recipient_provider_name,
                  COALESCE(NULLIF(trim(rdoc.display_name), ''), rdoc.name) AS recipient_provider_doctor_name,
                  NULLIF(trim(concat_ws(' ', payer_person.first_name, payer_person.last_name)), '') AS payer_patient_name,
                  payer_person.patient_id AS payer_patient_pid,
                  o.order_number, i.currency, o.contract_id, q.quote_number,
                  o.payer_contact_name AS order_payer_contact_name,
                  p.first_name, p.last_name, p.patient_id AS patient_pid,
                  pr.relation_type AS payer_relation_type,
                  COALESCE(NULLIF(trim(concat_ws(' ', rp.first_name, rp.last_name)), ''), pr.related_name) AS payer_relation_patient_name,
                  rp.patient_id AS payer_relation_patient_pid,
                  i.related_order_id, related_order.order_number AS related_order_number,
                  related_order.patient_id AS related_order_patient_id,
                  related_patient.patient_id AS related_order_patient_pid
           FROM invoices i
           LEFT JOIN orders related_order ON related_order.id = i.related_order_id
           LEFT JOIN patients related_patient ON related_patient.id = related_order.patient_id
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN providers rprov ON rprov.id = i.recipient_provider_id
           LEFT JOIN provider_doctors rdoc ON rdoc.id = i.recipient_provider_doctor_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           LEFT JOIN patient_relations pr ON pr.id = i.payer_patient_relation_id
           LEFT JOIN patients rp ON rp.id = pr.related_patient_id
           LEFT JOIN patients payer_person ON payer_person.id = i.payer_patient_id
           WHERE i.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice detail");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    ensure_invoice_access(state, auth, patient_id).await?;

    let total_gross = row
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    let paid_amount = row
        .try_get::<Decimal, _>("paid_amount")
        .unwrap_or(Decimal::ZERO);
    let credited_amount = row
        .try_get::<Decimal, _>("credited_amount")
        .unwrap_or(Decimal::ZERO);
    let prepayment_applied_amount = row
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO);
    let raw_line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    // What each line can still be credited, for the credit-note form.
    let creditable_lines = {
        let mut connection = state.db.acquire().await.map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for creditable lines");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        let credits = credit_notes::load_active_credits(&mut connection, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice credit notes");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
        credit_notes::creditable_lines_for_invoice(&raw_line_items, &credits, total_gross)
            .iter()
            .map(credit_notes::CreditableLine::to_json)
            .collect::<Vec<_>>()
    };
    // The most a credit note may still take (QA D2-01): an advance cannot be
    // credited below the money already credited from it into a settlement
    // invoice (`credit_note_below_applied_advance`), any other invoice down
    // to zero.
    let credit_note_limit_gross = {
        let applied_from_advance = if row.try_get::<String, _>("invoice_type").unwrap_or_default()
            == "advance"
        {
            sqlx::query_scalar::<_, Decimal>(
                    r#"SELECT COALESCE(SUM(amount_gross), 0)
                       FROM invoice_prepayment_allocations
                       WHERE advance_invoice_id = $1"#,
                )
                .bind(invoice_id)
                .fetch_one(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load advance allocations for credit limit");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
                })?
        } else {
            Decimal::ZERO
        };
        (total_gross - credited_amount - applied_from_advance).max(Decimal::ZERO)
    };
    let direct_document_ids = extract_external_document_ids(&raw_line_items);
    let source_line_ids = extract_source_line_ids(&raw_line_items);
    let mut line_items = enrich_invoice_line_items(state, &raw_line_items).await?;

    let supporting_documents = if direct_document_ids.is_empty() && source_line_ids.is_empty() {
        Vec::new()
    } else {
        // A medical document linked to a service line stays medical data: a
        // reader without `patients.medical.view` (billing) does not learn its
        // name here either (docs/backlog/02_rbac-matrix_ua.md).
        sqlx::query(
            r#"SELECT DISTINCT d.id, d.auto_name, d.original_filename, d.art, d.category
               FROM documents d
               WHERE d.status <> 'archived'
                 AND d.file_deleted_at IS NULL
                 AND (
                        d.id = ANY($1)
                     OR d.id IN (
                            SELECT ol.external_document_id
                            FROM order_leistungen ol
                            WHERE ol.external_document_id IS NOT NULL
                              AND ol.id = ANY($2)
                        )
                 )
                 AND (
                        $3::boolean
                     OR NOT (
                            COALESCE(d.is_medical, false)
                         OR d.access_category IS NOT DISTINCT FROM 'medical'
                        )
                 )
               ORDER BY d.auto_name, d.id DESC"#,
        )
        .bind(&direct_document_ids)
        .bind(&source_line_ids)
        .bind(auth.can(Capability::PatientsMedicalView))
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice supporting documents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice supporting documents",
            )
        })?
        .into_iter()
        .map(|doc| {
            serde_json::json!({
                "id": doc.try_get::<Uuid, _>("id").unwrap_or_default(),
                "auto_name": doc.try_get::<String, _>("auto_name").unwrap_or_default(),
                "original_filename": doc.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
                "art": doc.try_get::<String, _>("art").unwrap_or_default(),
                "category": doc.try_get::<Option<String>, _>("category").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>()
    };

    let invoice_order_id = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let invoice_status = row.try_get::<String, _>("status").unwrap_or_default();
    // Advances are credited only against released invoices (see
    // `apply_invoice_prepayment`), so a draft offers none.
    let available_prepayments = if row.try_get::<String, _>("invoice_type").unwrap_or_default()
        == "advance"
        || invoice_order_id.is_none()
        || matches!(invoice_status.as_str(), "draft" | "cancelled")
    {
        Vec::new()
    } else {
        sqlx::query(
            r#"SELECT advance.id, advance.invoice_number, advance.total_gross,
                      advance.credited_amount, advance.paid_amount,
                      COALESCE(SUM(allocation.amount_gross), 0) AS allocated_amount,
                      GREATEST(
                          LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                          - COALESCE(SUM(allocation.amount_gross), 0),
                          0
                      ) AS available_amount,
                      advance.recipient_snapshot ->> 'name' AS recipient_name,
                      advance.payer_role AS advance_payer_role,
                      target.recipient_snapshot ->> 'name' AS target_recipient_name,
                      target.payer_role AS target_payer_role,
                      (invoice_recipient_identity(advance.recipient_snapshot)
                          IS NOT DISTINCT FROM invoice_recipient_identity(target.recipient_snapshot)
                       OR COALESCE(
                              target.recipient_snapshot -> 'confirmations'
                                  -> 'advance_recipient_mismatch' -> 'advance_invoice_numbers',
                              '[]'::jsonb
                          ) ? COALESCE(advance.invoice_number, '')) AS same_recipient
               FROM invoices advance
               JOIN invoices target ON target.id = $3
               LEFT JOIN invoice_prepayment_allocations allocation
                 ON allocation.advance_invoice_id = advance.id
               WHERE advance.order_id = $1
                 AND advance.patient_id = $2
                 AND advance.invoice_type = 'advance'
                 AND advance.status <> 'cancelled'
                 AND advance.paid_amount > 0
               GROUP BY advance.id, target.id
               HAVING LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                      - COALESCE(SUM(allocation.amount_gross), 0) > 0
               ORDER BY advance.issued_at, advance.id"#,
        )
        .bind(invoice_order_id)
        .bind(patient_id)
        .bind(invoice_id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load available invoice prepayments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice prepayments",
            )
        })?
        .into_iter()
        // Only the same recipient person's advances are offered (owner
        // decision 2026-11-12; the patient's own name at another address
        // counts as the same person).
        .filter(|advance| {
            advance
                .try_get::<Option<bool>, _>("same_recipient")
                .unwrap_or_default()
                .unwrap_or(false)
                || payer::advance_names_same_person(
                    advance
                        .try_get::<Option<String>, _>("recipient_name")
                        .unwrap_or_default()
                        .as_deref(),
                    advance
                        .try_get::<Option<String>, _>("advance_payer_role")
                        .unwrap_or_default()
                        .as_deref(),
                    advance
                        .try_get::<Option<String>, _>("target_recipient_name")
                        .unwrap_or_default()
                        .as_deref()
                        .unwrap_or_default(),
                    advance
                        .try_get::<Option<String>, _>("target_payer_role")
                        .unwrap_or_default()
                        .as_deref(),
                )
        })
        .map(|advance| {
            serde_json::json!({
                "invoice_id": advance.try_get::<Uuid, _>("id").unwrap_or_default(),
                "invoice_number": advance.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "total_gross": decimal_to_string(advance.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
                "credited_amount": decimal_to_string(advance.try_get::<Decimal, _>("credited_amount").unwrap_or(Decimal::ZERO)),
                "paid_amount": decimal_to_string(advance.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
                "allocated_amount": decimal_to_string(advance.try_get::<Decimal, _>("allocated_amount").unwrap_or(Decimal::ZERO)),
                "available_amount": decimal_to_string(advance.try_get::<Decimal, _>("available_amount").unwrap_or(Decimal::ZERO)),
                "recipient_name": advance.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
                "same_recipient": true,
            })
        })
        .collect::<Vec<_>>()
    };
    // Offer only what the set-off accepts: per VAT category within what the
    // invoice still bills there (verify2-A S2-1: an offer the server
    // refuses with `prepayment_exceeds_vat_category` is gone).
    let available_prepayments = if available_prepayments.is_empty() {
        available_prepayments
    } else {
        let mut conn = state.db.acquire().await.map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for prepayment offers");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        let mut offers = Vec::with_capacity(available_prepayments.len());
        for mut offer in available_prepayments {
            let advance_id = offer
                .get("invoice_id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
                .unwrap_or_default();
            let available = offer
                .get("available_amount")
                .and_then(Value::as_str)
                .and_then(|value| Decimal::from_str_exact(value).ok())
                .unwrap_or(Decimal::ZERO);
            let planned = advance_rows::plan_allocation(
                &mut conn, advance_id, invoice_id, available,
            )
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "plan prepayment offer");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
            if let Some(rows) = planned {
                let capped: Decimal = rows.iter().map(|row| row.gross).sum();
                if capped <= Decimal::ZERO {
                    continue;
                }
                offer["available_amount"] = json!(decimal_to_string(capped.min(available)));
            }
            offers.push(offer);
        }
        offers
    };
    // An advance invoice that a released final invoice settles: where to
    // record further payments and what rest a credit note still closes.
    let advance_settlement_state = if row.try_get::<String, _>("invoice_type").unwrap_or_default()
        == "advance"
        && !matches!(invoice_status.as_str(), "draft" | "cancelled")
    {
        let mut conn = state.db.acquire().await.map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for advance settlement");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        advance_settlement::advance_settlement_json(
            &mut conn,
            invoice_id,
            total_gross,
            credited_amount,
            paid_amount,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load advance settlement");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?
    } else {
        Value::Null
    };
    // Re-billed supplier costs this invoice bills: a credit note below them
    // unbills the credited part (shown in the credit-note form).
    let supplier_cost_allocated_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN external_invoices external ON external.id = allocation.external_invoice_id
           WHERE allocation.patient_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND external.status <> 'cancelled'"#,
    )
    .bind(invoice_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice supplier cost allocations");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?;
    // Payment proofs the patient uploaded in the portal for this invoice
    // (matched like the portal does: invoice number or id in name or note).
    let payment_proofs = match row
        .try_get::<Option<String>, _>("invoice_number")
        .unwrap_or_default()
    {
        Some(number) if !number.trim().is_empty() => sqlx::query(
            r#"SELECT d.id, d.auto_name, d.original_filename, d.notes, d.created_at,
                      d.financial_status
               FROM documents d
               WHERE d.patient_id = $1
                 AND d.order_id IS NOT DISTINCT FROM $2
                 AND d.art = 'payment_proof'
                 AND d.status <> 'archived'
                 AND (
                      d.auto_name ILIKE '%' || $3 || '%'
                   OR COALESCE(d.notes, '') ILIKE '%' || $3 || '%'
                   OR COALESCE(d.notes, '') ILIKE '%' || $4::text || '%'
                 )
               ORDER BY d.created_at DESC"#,
        )
        .bind(patient_id)
        .bind(invoice_order_id)
        .bind(number.trim())
        .bind(invoice_id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payment proofs");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?
        .into_iter()
        .map(|document| {
            json!({
                "id": document.try_get::<Uuid, _>("id").unwrap_or_default(),
                "auto_name": document.try_get::<String, _>("auto_name").unwrap_or_default(),
                "original_filename": document.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
                "notes": document.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                "financial_status": document.try_get::<Option<String>, _>("financial_status").unwrap_or_default(),
                "uploaded_at": document.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>(),
        _ => Vec::new(),
    };

    // Advances credited automatically on release share one transaction
    // timestamp; within it they are listed in the order they were applied
    // (oldest advance first), not by the random allocation id.
    let prepayment_allocations = sqlx::query(
        r#"SELECT allocation.id, allocation.advance_invoice_id,
                  allocation.amount_gross, allocation.created_at,
                  advance.invoice_number AS advance_invoice_number
           FROM invoice_prepayment_allocations allocation
           JOIN invoices advance ON advance.id = allocation.advance_invoice_id
           WHERE allocation.target_invoice_id = $1
           ORDER BY allocation.created_at, advance.issued_at, advance.id, allocation.id"#,
    )
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice prepayment allocations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load invoice prepayment allocations",
        )
    })?
    .into_iter()
    .map(|allocation| {
        serde_json::json!({
            "id": allocation.try_get::<Uuid, _>("id").unwrap_or_default(),
            "advance_invoice_id": allocation.try_get::<Uuid, _>("advance_invoice_id").unwrap_or_default(),
            "advance_invoice_number": allocation.try_get::<String, _>("advance_invoice_number").unwrap_or_default(),
            "amount_gross": decimal_to_string(allocation.try_get::<Decimal, _>("amount_gross").unwrap_or(Decimal::ZERO)),
            "created_at": allocation.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })
    })
    .collect::<Vec<_>>();

    let invoice_currency = row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let balance_due = invoice_balance_due(
        &invoice_status,
        total_gross,
        credited_amount,
        paid_amount,
        prepayment_applied_amount,
    );
    let credit_balance = (paid_amount + prepayment_applied_amount
        - (total_gross - credited_amount))
        .max(Decimal::ZERO);
    let refundable_cash_amount = (paid_amount
        - (total_gross - credited_amount - prepayment_applied_amount).max(Decimal::ZERO))
    .max(Decimal::ZERO);
    // Paid advances of the order not applied yet reduce what this invoice
    // still needs from the patient (same rule as the account statement).
    let advance_credit_available = if balance_due > Decimal::ZERO {
        advance_application::advance_credit_shares(&state.db, &[invoice_id])
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice advance credit");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
            .get(&invoice_id)
            .copied()
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };
    // What a reminder may demand: the own open amount, less an unapplied paid
    // advance of the order. The dialog says so before submit (QA 2026-11-01,
    // R4-4). Credit on the recipient's other invoices is not netted; it is
    // named as available for Billing's credit transfer (owner decision
    // 2026-11-12).
    let reminder_amount = advance_application::invoice_amount_to_pay(&state.db, invoice_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice amount to pay");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?
        .unwrap_or(balance_due);
    let recipient_credit_available = if balance_due > Decimal::ZERO {
        advance_application::recipient_credit_available(&state.db, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load recipient credit available");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
    } else {
        Decimal::ZERO
    };
    let credit_transfers_history = credit_transfers::load_invoice_credit_transfers(
        state, invoice_id,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice credit transfers");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?;
    let credit_transfer_targets = if refundable_cash_amount > Decimal::ZERO
        && !matches!(invoice_status.as_str(), "draft" | "cancelled")
    {
        credit_transfers::load_credit_transfer_targets(
            state,
            invoice_id,
            patient_id,
            &invoice_currency,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load credit transfer targets");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?
    } else {
        Vec::new()
    };
    let recipient = match state.db.acquire().await {
        Ok(mut conn) => document::load_invoice_recipient(&mut conn, invoice_id).await,
        Err(error) => Err(error),
    }
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice recipient");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?;
    // The day each position was rendered, exactly as the printed invoice
    // dates it: the invoice of a third-party payer carries no visit days.
    if !recipient
        .as_ref()
        .is_some_and(|recipient| recipient.is_third_party_payer())
        && let Err(e) = line_dates::attach_invoice_line_days(&state.db, &mut line_items).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load the service days of invoice positions");
    }
    let recipient = recipient.map(|recipient| recipient.to_json());
    // A draft shows what its release will check about the recipient (missing
    // address, minor patient, recipient other than the contracting party).
    let release_checks = if row
        .try_get::<Option<DateTime<Utc>>, _>("released_at")
        .unwrap_or_default()
        .is_none()
    {
        match state.db.acquire().await {
            Ok(mut conn) => payer::draft_release_checks(&mut conn, invoice_id, auth.user_id).await,
            Err(error) => Err(error),
        }
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice release checks");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?
    } else {
        Value::Null
    };
    // The archived document of an issued invoice (GoBD), when stored.
    let stored_document = match state.db.acquire().await {
        Ok(mut conn) => stored_documents::load(&mut conn, invoice_id, None).await,
        Err(error) => Err(error),
    }
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load stored invoice document");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?
    .map(|document| {
        json!({
            "file_name": document.file_name,
            "sha256": document.sha256,
            "generation_trigger": document.generation_trigger,
            "generated_at": document.generated_at.to_rfc3339(),
        })
    });
    let (storno_document, dunning_block) = {
        let mut conn = state.db.acquire().await.map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for invoice corrections");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        let storno = storno::load_storno_summary(&mut conn, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load cancellation document");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
        let block = dunning_blocks::load_dunning_block_state(&mut conn, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load dunning block");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
        (storno, block)
    };
    // Relatives of the patient the payer can be picked from (staff only).
    let payer_relation_options = if let Some(pid) = patient_id {
        sqlx::query(
            r#"SELECT relation.id, relation.related_name, relation.relation_type,
                      relative.patient_id AS related_patient_pid,
                      NULLIF(btrim(concat_ws(' ', relative.first_name, relative.last_name)), '')
                          AS related_patient_name,
                      (COALESCE(btrim(relation.address_street), '') <> ''
                       OR COALESCE(btrim(relative.address_street), '') <> '') AS has_address,
                      relation.is_default_payer
               FROM patient_relations relation
               LEFT JOIN patients relative ON relative.id = relation.related_patient_id
               WHERE relation.patient_id = $1
               ORDER BY relation.is_default_payer DESC, relation.is_emergency_contact DESC,
                        relation.created_at, relation.id"#,
        )
        .bind(pid)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payer relations");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?
        .into_iter()
        .map(|relation| {
            json!({
                "id": relation.try_get::<Uuid, _>("id").unwrap_or_default(),
                "related_name": relation.try_get::<String, _>("related_name").unwrap_or_default(),
                "relation_type": relation.try_get::<String, _>("relation_type").unwrap_or_default(),
                "related_patient_pid": relation.try_get::<Option<String>, _>("related_patient_pid").unwrap_or_default(),
                "related_patient_name": relation.try_get::<Option<String>, _>("related_patient_name").unwrap_or_default(),
                "has_address": relation.try_get::<bool, _>("has_address").unwrap_or(false),
                "is_default_payer": relation.try_get::<bool, _>("is_default_payer").unwrap_or(false),
            })
        })
        .collect::<Vec<_>>()
    } else {
        Vec::new()
    };

    let (advance_categories, expected_prepayment) =
        advance_detail_figures(state, invoice_id, &row).await?;
    let release_advance_rest = {
        let mut conn = state.db.acquire().await.map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for release rests");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        advance_settlement::release_rest_transfers_gross(&mut conn, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load release rests");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
    };

    let mollie_issues = sqlx::query(
        r#"SELECT id, mollie_id, status, amount_gross, currency,
                  booking_problem, amount_refunded, amount_charged_back, updated_at
           FROM mollie_payments
           WHERE invoice_id = $1
             AND (booking_problem IS NOT NULL
                  OR amount_refunded > 0
                  OR amount_charged_back > 0)
           ORDER BY updated_at DESC"#,
    )
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice mollie issues");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?
    .into_iter()
    .map(|issue| {
        json!({
            "id": issue.try_get::<Uuid, _>("id").unwrap_or_default(),
            "mollie_id": issue.try_get::<String, _>("mollie_id").unwrap_or_default(),
            "status": issue.try_get::<String, _>("status").unwrap_or_default(),
            "amount_gross": decimal_to_string(issue.try_get::<Decimal, _>("amount_gross").unwrap_or(Decimal::ZERO)),
            "currency": issue.try_get::<String, _>("currency").unwrap_or_else(|_| invoice_currency.clone()),
            "booking_problem": issue.try_get::<Option<String>, _>("booking_problem").unwrap_or_default(),
            "amount_refunded": decimal_to_string(issue.try_get::<Decimal, _>("amount_refunded").unwrap_or(Decimal::ZERO)),
            "amount_charged_back": decimal_to_string(issue.try_get::<Decimal, _>("amount_charged_back").unwrap_or(Decimal::ZERO)),
            "updated_at": issue.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })
    })
    .collect::<Vec<_>>();

    let patient_name_opt = patient_id.map(|_| {
        format!(
            "{} {}",
            row.try_get::<Option<String>, _>("first_name")
                .unwrap_or_default()
                .unwrap_or_default(),
            row.try_get::<Option<String>, _>("last_name")
                .unwrap_or_default()
                .unwrap_or_default()
        )
        .trim()
        .to_string()
    });
    let patient_pid_opt = row
        .try_get::<Option<String>, _>("patient_pid")
        .unwrap_or_default();

    let payer_json = serde_json::json!({
        "patient_id": row.try_get::<Option<Uuid>, _>("payer_patient_id").unwrap_or_default(),
        "patient_name": row.try_get::<Option<String>, _>("payer_patient_name").unwrap_or_default(),
        "patient_pid": row.try_get::<Option<String>, _>("payer_patient_pid").unwrap_or_default(),
        "role": row.try_get::<Option<String>, _>("payer_role").unwrap_or_default(),
        "patient_relation_id": row.try_get::<Option<Uuid>, _>("payer_patient_relation_id").unwrap_or_default(),
        "contact_name": row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
        // Who pays by the order: a parent may only receive the invoice
        // while the other pays and contracts (QA 2026-11-01, V3).
        "order_contact_name": row.try_get::<Option<String>, _>("order_payer_contact_name").unwrap_or_default(),
        // The box "Организация" of the payer dialog: the stored answer,
        // else how the screening takes the name (legal form).
        "contact_is_organisation": payer::contact_organisation_shown(
            row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
            row.try_get::<Option<bool>, _>("payer_contact_is_organisation").unwrap_or_default(),
        ),
        "contact_email": row.try_get::<Option<String>, _>("payer_contact_email").unwrap_or_default(),
        "contact_phone": row.try_get::<Option<String>, _>("payer_contact_phone").unwrap_or_default(),
        "contact_relationship": row.try_get::<Option<String>, _>("payer_contact_relationship").unwrap_or_default(),
        "relation_type": row.try_get::<Option<String>, _>("payer_relation_type").unwrap_or_default(),
        "relation_patient_name": row.try_get::<Option<String>, _>("payer_relation_patient_name").unwrap_or_default(),
        "relation_patient_pid": row.try_get::<Option<String>, _>("payer_relation_patient_pid").unwrap_or_default(),
        "address_supplement": row.try_get::<Option<String>, _>("payer_address_supplement").unwrap_or_default(),
        "address_street": row.try_get::<Option<String>, _>("payer_address_street").unwrap_or_default(),
        "address_zip": row.try_get::<Option<String>, _>("payer_address_zip").unwrap_or_default(),
        "address_city": row.try_get::<Option<String>, _>("payer_address_city").unwrap_or_default(),
        "address_country": row.try_get::<Option<String>, _>("payer_address_country").unwrap_or_default(),
        "vat_id": row.try_get::<Option<String>, _>("payer_vat_id").unwrap_or_default(),
        "tax_number": row.try_get::<Option<String>, _>("payer_tax_number").unwrap_or_default(),
        "buyer_reference": row.try_get::<Option<String>, _>("payer_buyer_reference").unwrap_or_default(),
        "provider_id": row.try_get::<Option<Uuid>, _>("recipient_provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("recipient_provider_name").unwrap_or_default(),
        "provider_doctor_id": row.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id").unwrap_or_default(),
        "provider_doctor_name": row.try_get::<Option<String>, _>("recipient_provider_doctor_name").unwrap_or_default(),
        "entity_type": row.try_get::<Option<String>, _>("recipient_entity_type").unwrap_or_default(),
        "entity_id": row.try_get::<Option<Uuid>, _>("recipient_entity_id").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("payer_notes").unwrap_or_default(),
        "updated_at": row.try_get::<Option<DateTime<Utc>>, _>("payer_updated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
    });

    let detail_invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let mut detail = serde_json::json!({
        "advance_categories": advance_categories,
        "expected_prepayment_gross": expected_prepayment.map(decimal_to_string),
        "release_advance_rest_gross": decimal_to_string(release_advance_rest),
        "mollie_issues": mollie_issues,
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
        "quote_number": row
            .try_get::<Option<String>, _>("quote_number")
            .unwrap_or_default()
            .filter(|_| invoice_bills_quote(&detail_invoice_type, &line_items)),
        "recipient": recipient,
        "release_checks": release_checks,
        "stored_document": stored_document,
        "storno_document": storno_document,
        "dunning_block": dunning_block,
        "payer_relation_options": payer_relation_options,
        "order_id": invoice_order_id,
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "contract_id": row.try_get::<Option<Uuid>, _>("contract_id").unwrap_or_default(),
        "patient_id": patient_id,
        "patient_name": patient_name_opt,
        "patient_pid": patient_pid_opt,
        "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
        "released_at": row.try_get::<Option<DateTime<Utc>>, _>("released_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "invoice_type": detail_invoice_type,
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "display_status": invoice_display_status(&invoice_status, total_gross, credited_amount),
        "issued_at": row.try_get::<DateTime<Utc>, _>("issued_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|v| v.to_string()),
        // The term a release without a due date gives (invoice date + days).
        "payment_term_days": payment_term_days_from(row.try_get::<Option<String>, _>("payment_term_days_setting").unwrap_or_default().as_deref()),
        // Noted on the draft, recorded and printed with the release.
        "payment_received": row
            .try_get::<Option<NaiveDate>, _>("payment_received_on")
            .unwrap_or_default()
            .map(|received_on| json!({
                "received_on": received_on.to_string(),
                "amount_gross": row
                    .try_get::<Option<Decimal>, _>("payment_received_amount")
                    .unwrap_or_default()
                    .map(decimal_to_string),
                "payment_method": row
                    .try_get::<Option<String>, _>("payment_received_method")
                    .unwrap_or_default(),
            })),
        "service_period": row
            .try_get::<Option<NaiveDate>, _>("service_period_to")
            .unwrap_or_default()
            .map(|to| json!({
                "from": row
                    .try_get::<Option<NaiveDate>, _>("service_period_from")
                    .unwrap_or_default()
                    .map(|from| from.to_string()),
                "to": to.to_string(),
            })),
        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
        "total_gross": decimal_to_string(total_gross),
        "credited_amount": decimal_to_string(credited_amount),
        "adjusted_total_gross": decimal_to_string((total_gross - credited_amount).max(Decimal::ZERO)),
        "paid_amount": decimal_to_string(paid_amount),
        "prepayment_applied_amount": decimal_to_string(prepayment_applied_amount),
        "balance_due": decimal_to_string(balance_due),
        "advance_credit_available": decimal_to_string(advance_credit_available),
        "amount_to_pay": decimal_to_string((balance_due - advance_credit_available).max(Decimal::ZERO)),
        "reminder_amount": decimal_to_string(reminder_amount),
        "credit_balance": decimal_to_string(credit_balance),
        "refundable_cash_amount": decimal_to_string(refundable_cash_amount),
        "credit_transfers": credit_transfers_history,
        "credit_transfer_targets": credit_transfer_targets,
        "available_prepayments": available_prepayments,
        "prepayment_allocations": prepayment_allocations,
        "advance_settlement": advance_settlement_state,
        "payment_proofs": payment_proofs,
        "supplier_cost_allocated_gross": decimal_to_string(supplier_cost_allocated_gross),
        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "line_items": line_items,
        "creditable_lines": creditable_lines,
        "credit_note_limit_gross": decimal_to_string(credit_note_limit_gross),
        "supporting_documents": supporting_documents,
        "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(true),
        "hide_amounts_from_patient": row.try_get::<bool, _>("hide_amounts_from_patient").unwrap_or(false),
        "line_items_visible_to_patient": row.try_get::<bool, _>("line_items_visible_to_patient").unwrap_or(true),
        "pdf_visible_to_patient": row.try_get::<bool, _>("pdf_visible_to_patient").unwrap_or(true),
        "portal_visibility": row_invoice_portal_visibility(&row),
        "visibility_note": row.try_get::<Option<String>, _>("visibility_note").unwrap_or_default(),
        "visibility_updated_at": row.try_get::<Option<DateTime<Utc>>, _>("visibility_updated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "payer": payer_json,
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        // Staff only (removed for the portal, see STAFF_ONLY_INVOICE_KEYS).
        "internal_note": row.try_get::<Option<String>, _>("internal_note").unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
    });
    // Credit on the recipient's other invoices: named, not netted (owner
    // decision 2026-11-12). Set here to keep the long json! object above
    // within the macro recursion limit.
    detail["recipient_credit_available"] =
        serde_json::json!(decimal_to_string(recipient_credit_available));
    detail["invoice_scope"] = json!(
        row.try_get::<String, _>("invoice_scope")
            .unwrap_or_else(|_| "patient".to_string())
    );
    // The order a counterparty invoice was earned on: internal, staff only
    // (see STAFF_ONLY_INVOICE_KEYS).
    detail["related_order_id"] = json!(
        row.try_get::<Option<Uuid>, _>("related_order_id")
            .unwrap_or_default()
    );
    detail["related_order_number"] = json!(
        row.try_get::<Option<String>, _>("related_order_number")
            .unwrap_or_default()
    );
    detail["related_order_patient_id"] = json!(
        row.try_get::<Option<Uuid>, _>("related_order_patient_id")
            .unwrap_or_default()
    );
    detail["related_order_patient_pid"] = json!(
        row.try_get::<Option<String>, _>("related_order_patient_pid")
            .unwrap_or_default()
    );
    detail["recipient_language"] = json!(
        row.try_get::<Option<String>, _>("recipient_language")
            .unwrap_or_default()
    );
    detail["recipient_provider_id"] = json!(
        row.try_get::<Option<Uuid>, _>("recipient_provider_id")
            .unwrap_or_default()
    );
    detail["recipient_provider_name"] = json!(
        row.try_get::<Option<String>, _>("recipient_provider_name")
            .unwrap_or_default()
    );
    detail["recipient_provider_doctor_id"] = json!(
        row.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id")
            .unwrap_or_default()
    );
    detail["recipient_provider_doctor_name"] = json!(
        row.try_get::<Option<String>, _>("recipient_provider_doctor_name")
            .unwrap_or_default()
    );
    detail["recipient_entity_type"] = json!(
        row.try_get::<Option<String>, _>("recipient_entity_type")
            .unwrap_or_default()
    );
    detail["recipient_entity_id"] = json!(
        row.try_get::<Option<Uuid>, _>("recipient_entity_id")
            .unwrap_or_default()
    );
    detail["payer_vat_id"] = json!(
        row.try_get::<Option<String>, _>("payer_vat_id")
            .unwrap_or_default()
    );
    detail["payer_tax_number"] = json!(
        row.try_get::<Option<String>, _>("payer_tax_number")
            .unwrap_or_default()
    );
    detail["payer_buyer_reference"] = json!(
        row.try_get::<Option<String>, _>("payer_buyer_reference")
            .unwrap_or_default()
    );
    Ok(Some(detail))
}

async fn load_invoice_pdf_context(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Option<InvoicePdfContext>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "load invoice pdf context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load invoice PDF context",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    load_invoice_pdf_context_on(&mut conn, invoice_id)
        .await
        .map_err(failed)
}

/// The issued interim invoices of a final invoice's quote (number, gross
/// less credits): they billed part of the services, the final bills the rest
/// only. Printed on the final and noted in its e-invoice, so the document
/// and the dialog's «Фактически − Zwischenrechnung» agree (QA 2026-11-19,
/// C F10). Empty for any other invoice.
async fn load_previous_interims(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<(String, Decimal)>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT COALESCE(interim.invoice_number, '') AS invoice_number,
                  interim.total_gross - interim.credited_amount AS gross
           FROM invoices final_invoice
           -- Interims of the order: a new estimate version supersedes the quote
           -- they were issued from (QA3 A S2-1).
           JOIN invoices interim ON interim.order_id = final_invoice.order_id
                                AND interim.quote_id IS NOT NULL
           WHERE final_invoice.id = $1
             AND final_invoice.invoice_type = 'final'
             AND interim.invoice_type = 'interim'
             AND interim.id <> final_invoice.id
             AND interim.released_at IS NOT NULL
             -- An interim issued after the final (a line credited on it
             -- billed again) is not part of what the final states.
             AND (final_invoice.released_at IS NULL
                  OR interim.released_at <= final_invoice.released_at)
             AND interim.status <> 'cancelled'
             AND interim.total_gross - interim.credited_amount > 0
           ORDER BY interim.release_sequence NULLS FIRST, interim.issued_at, interim.id"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.try_get::<String, _>("invoice_number")
                    .unwrap_or_default(),
                row.try_get::<Decimal, _>("gross").unwrap_or(Decimal::ZERO),
            )
        })
        .collect())
}

/// «Bereits mit Zwischenrechnung abgerechnet: INV-1 (101,75 €), …».
fn previous_interims_text(
    language: &str,
    interims: &[(String, Decimal)],
    currency: &str,
) -> Option<String> {
    if interims.is_empty() {
        return None;
    }
    let list = interims
        .iter()
        .map(|(number, gross)| {
            format!(
                "{} ({})",
                number.trim(),
                format_invoice_pdf_money(&gross.to_string(), currency)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "{}: {list}",
        invoice_pdf_label(language, "previous_interims")
    ))
}

/// Everything printed on the invoice, read through one connection so a
/// release can render the document inside its own transaction.
async fn load_invoice_pdf_context_on(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
) -> Result<Option<InvoicePdfContext>, sqlx::Error> {
    let sql = format!(
        r#"SELECT i.id, i.patient_id, i.order_id, i.invoice_number, i.invoice_type, i.status,
                  i.released_at IS NOT NULL AS released,
                  i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.prepayment_applied_amount, i.line_items, i.notes,
                  i.portal_visible, i.hide_amounts_from_patient, i.pdf_visible_to_patient,
                  i.service_period_from, i.service_period_to,
                  i.payment_received_on, i.payment_received_amount,
                  i.recipient_language,
                  o.order_number, i.currency, q.quote_number,
                  p.patient_id AS patient_pid, p.title, p.first_name, p.last_name,
                  p.languages,
                  {recipient_columns},
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_name') AS agency_name,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_care_of') AS agency_care_of,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_address') AS agency_address,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_phone') AS agency_phone,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_email') AS agency_email,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_website') AS agency_website,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_holder') AS agency_bank_holder,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_name') AS agency_bank_name,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_swift') AS agency_bank_swift,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_iban') AS agency_bank_iban,
                  {vat_id} AS agency_vat_id,
                  {tax_number} AS agency_tax_number
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           WHERE i.id = $1"#,
        recipient_columns = document::RECIPIENT_COLUMNS,
        // The registration of the release, not of today (QA D2-09).
        vat_id = release::issued_tax_registration_sql("i", "vat_id"),
        tax_number = release::issued_tax_registration_sql("i", "tax_number"),
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };

    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let mut line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    // A draft previews the German catalogue texts its release will store
    // (`release::refresh_draft_catalog_texts`); an issued invoice prints what
    // it was issued with.
    if !row.try_get::<bool, _>("released").unwrap_or(false) {
        crate::order_document_texts::germanize_legacy_catalog_lines(&mut line_items);
    }
    let languages = row
        .try_get::<Option<Vec<String>>, _>("languages")
        .unwrap_or_default()
        .unwrap_or_default();
    // One answer for the printed invoice, the e-invoice and the warning
    // before the release (QA 2026-11-10, D-01).
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let (service_period, services_not_rendered) = document::load_invoice_service_timing(
        conn,
        &invoice_type,
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        &line_items,
    )
    .await?;
    // Nothing rendered yet: the order's planned period is printed as the
    // expected one, next to the statement (owner 2026-11-17).
    let expected_service_period = match (
        services_not_rendered,
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
    ) {
        (document::ServicesNotRendered::All, Some(order_id)) => {
            document::order_planned_period(conn, order_id).await?
        }
        _ => None,
    };
    let mut deducted_advances = document::load_deducted_advances(conn, invoice_id).await?;
    let mut advance_rests = document::load_set_off_advance_rests(conn, invoice_id).await?;
    // A draft final previews the deductions and the advance rests its
    // release will set off (QA3 D S3-3).
    if deducted_advances.is_empty() && advance_rests.is_empty() {
        (deducted_advances, advance_rests) =
            final_preview::planned_draft_deductions(conn, invoice_id).await?;
    }
    let previous_interims = load_previous_interims(&mut *conn, invoice_id).await?;
    // An interim names the paid advances of its order the final sets off
    // («Покрывается авансом», QA3 A S3-8).
    let advance_cover_numbers = sqlx::query_scalar::<_, String>(
        r#"SELECT advance.invoice_number
           FROM invoices interim
           JOIN invoices advance ON advance.order_id = interim.order_id
           WHERE interim.id = $1
             AND interim.invoice_type = 'interim'
             AND advance.invoice_type = 'advance'
             AND advance.status NOT IN ('draft', 'cancelled')
             AND advance.invoice_number IS NOT NULL
             AND LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                 > COALESCE((
                     SELECT SUM(allocation.amount_gross)
                     FROM invoice_prepayment_allocations allocation
                     WHERE allocation.advance_invoice_id = advance.id
                 ), 0)
           ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?;
    let payment_term_days = if row.try_get::<bool, _>("released").unwrap_or(false) {
        release::DEFAULT_INVOICE_PAYMENT_TERM_DAYS
    } else {
        release::load_invoice_payment_term_days(&mut *conn).await?
    };
    // A draft previews the recipient its release will freeze: the
    // Leistungsempfänger line, the declared e-mail and tax numbers.
    let recipient = document::read_recipient(
        conn,
        &row,
        patient_id,
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
    )
    .await?;
    let setting = |key: &str| {
        row.try_get::<Option<String>, _>(key)
            .unwrap_or_default()
            .filter(|value| !value.trim().is_empty())
    };
    let third_party_payer = recipient.is_third_party_payer();
    let mut pdf_lines = parse_invoice_pdf_line_items(&line_items);
    // The day each position was rendered (owner 2026-11-28). A third-party
    // payer reads categories and amounts only, no visit days.
    if !third_party_payer {
        for (line, day) in pdf_lines
            .iter_mut()
            .zip(line_dates::invoice_line_days(&mut *conn, &line_items).await?)
        {
            line.service_day = day;
        }
    }
    for (line, terms) in pdf_lines
        .iter_mut()
        .zip(line_terms::invoice_line_terms(&mut *conn, &line_items).await?)
    {
        line.exemption_reason = terms.exemption.map(|exemption| exemption.reason);
        if let Some(description) = terms.german_description {
            line.description = description;
        }
    }
    if third_party_payer {
        let catalog = crate::routes::documents::payer_estimate_catalog_rows(&mut *conn).await?;
        for line in &mut pdf_lines {
            line.description = crate::routes::documents::payer_invoice_line_label(
                &line.description,
                line.is_cost_passthrough,
                line.vat_rate_value,
                &catalog,
            );
            line.comment = None;
        }
    }

    Ok(Some(InvoicePdfContext {
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        invoice_id,
        patient_id,
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default(),
        invoice_type: row.try_get::<String, _>("invoice_type").unwrap_or_default(),
        released: row.try_get::<bool, _>("released").unwrap_or(false),
        portal_visible: row.try_get::<bool, _>("portal_visible").unwrap_or(true),
        hide_amounts_from_patient: row
            .try_get::<bool, _>("hide_amounts_from_patient")
            .unwrap_or(false),
        pdf_visible_to_patient: row
            .try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(true),
        issued_at: row
            .try_get::<DateTime<Utc>, _>("issued_at")
            .unwrap_or_else(|_| Utc::now()),
        due_date: row
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default(),
        payment_term_days,
        total_net: decimal_to_string(
            row.try_get::<Decimal, _>("total_net")
                .unwrap_or(Decimal::ZERO),
        ),
        total_vat: decimal_to_string(
            row.try_get::<Decimal, _>("total_vat")
                .unwrap_or(Decimal::ZERO),
        ),
        total_gross: decimal_to_string(
            row.try_get::<Decimal, _>("total_gross")
                .unwrap_or(Decimal::ZERO),
        ),
        prepayment_applied_amount: {
            let stored = row
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO);
            let released = row.try_get::<bool, _>("released").unwrap_or(false);
            let effective = if !released && stored == Decimal::ZERO && !deducted_advances.is_empty()
            {
                deducted_advances
                    .iter()
                    .flat_map(|advance| advance.rows.iter().map(|row| row.gross))
                    .sum::<Decimal>()
                    .round_cents()
            } else {
                stored
            };
            decimal_to_string(effective)
        },
        deducted_advances,
        advance_rests,
        previous_interims,
        advance_cover_numbers,
        notes: row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty() && !third_party_payer),
        patient_pid: row
            .try_get::<Option<String>, _>("patient_pid")
            .unwrap_or_default()
            .unwrap_or_default(),
        patient_name: format!(
            "{} {}",
            row.try_get::<Option<String>, _>("first_name")
                .unwrap_or_default()
                .unwrap_or_default(),
            row.try_get::<Option<String>, _>("last_name")
                .unwrap_or_default()
                .unwrap_or_default()
        )
        .trim()
        .to_string(),
        patient_title: row
            .try_get::<Option<String>, _>("title")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        recipient,
        service_period,
        services_not_rendered,
        expected_service_period,
        stated_service_period: document::StatedServicePeriod::from_columns(
            row.try_get("service_period_from").unwrap_or_default(),
            row.try_get("service_period_to").unwrap_or_default(),
        ),
        received_payment: document::ReceivedPayment::from_columns(
            row.try_get("payment_received_on").unwrap_or_default(),
            row.try_get("payment_received_amount").unwrap_or_default(),
        ),
        quote_number: row
            .try_get::<Option<String>, _>("quote_number")
            .unwrap_or_default()
            .filter(|_| invoice_bills_quote(&invoice_type, &line_items)),
        language: row
            .try_get::<Option<String>, _>("recipient_language")
            .unwrap_or_default()
            .filter(|lang| !lang.trim().is_empty() && !is_retired_document_language(lang))
            .unwrap_or_else(|| resolve_invoice_pdf_language(&languages)),
        pay_link_url: None,
        line_items: pdf_lines,
        agency: InvoicePdfAgency {
            name: setting("agency_name")
                .unwrap_or_else(|| "GMED – Agentur für Patientenbetreuung".to_string()),
            care_of: setting("agency_care_of"),
            address: setting("agency_address"),
            phone: setting("agency_phone"),
            email: setting("agency_email"),
            website: setting("agency_website"),
            bank_holder: setting("agency_bank_holder"),
            bank_name: setting("agency_bank_name"),
            bank_swift: setting("agency_bank_swift"),
            bank_iban: setting("agency_bank_iban"),
            vat_id: setting("agency_vat_id"),
            tax_number: setting("agency_tax_number"),
        },
    }))
}

/// The agency's name and address on one line, printed small above the
/// recipient like the return address of a letter.
fn invoice_pdf_sender_line(agency: &InvoicePdfAgency) -> String {
    let mut parts = vec![agency.name.trim().to_string()];
    if let Some(address) = agency.address.as_deref() {
        parts.extend(
            address
                .replace('\r', "\n")
                .split(['\n', ','])
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(ToOwned::to_owned),
        );
    }
    parts.join(" · ")
}

/// The service period row: one day as «Leistungsdatum», a range as
/// «Leistungszeitraum», only the end as «bis MM.YYYY»; services still ahead
/// (an advance) as the expected ones.
fn format_invoice_pdf_period(
    language: &str,
    first: Option<NaiveDate>,
    last: NaiveDate,
    expected: bool,
) -> (&'static str, String) {
    let period_label = if expected {
        "expected_service_period"
    } else {
        "service_period"
    };
    match first {
        Some(first) if first == last => (
            invoice_pdf_label(
                language,
                if expected {
                    "expected_service_date"
                } else {
                    "service_date"
                },
            ),
            format_invoice_pdf_date(Some(first)),
        ),
        Some(first) => (
            invoice_pdf_label(language, period_label),
            format!(
                "{} – {}",
                format_invoice_pdf_date(Some(first)),
                format_invoice_pdf_date(Some(last))
            ),
        ),
        None => (
            invoice_pdf_label(language, period_label),
            format!(
                "{} {}",
                invoice_pdf_label(language, "period_until"),
                last.format("%m.%Y")
            ),
        ),
    }
}

/// Money received before the invoice, split as the books carry it: the part
/// the invoice takes (at most what was payable after the credited advances),
/// the excess kept as the patient's credit, and what is left to pay.
struct ReceivedFigures {
    received: document::ReceivedPayment,
    applied: Decimal,
    overpayment: Decimal,
    remaining: Decimal,
}

fn invoice_pdf_received_figures(context: &InvoicePdfContext) -> Option<ReceivedFigures> {
    let received = context.received_payment?;
    // Payable after the credited advances and the advance rests set off at
    // the release (fix-103).
    let payable = invoice_pdf_payable_after_advances(context).round_cents();
    let applied = received.amount.min(payable).max(Decimal::ZERO);
    Some(ReceivedFigures {
        received,
        applied,
        overpayment: (received.amount - applied).max(Decimal::ZERO),
        remaining: payable - applied,
    })
}

/// The text the e-invoice carries for money received before the invoice
/// (§ 14 Abs. 4 Nr. 6 UStG: its day), as the PDF prints it: the day, the
/// amount the invoice takes and an excess kept as credit.
fn einvoice_received_note(
    received: document::ReceivedPayment,
    applied: Decimal,
    currency: &str,
) -> String {
    let money = |value: Decimal| format_invoice_pdf_money(&value.to_string(), currency);
    let mut note = format!(
        "{} {}: {}",
        invoice_pdf_label("de", "payment_received_on"),
        format_invoice_pdf_date(Some(received.received_on)),
        money(received.amount)
    );
    let overpayment = (received.amount - applied).max(Decimal::ZERO);
    if overpayment > Decimal::ZERO {
        note.push_str(&format!(
            "; {} {}; {} {}",
            invoice_pdf_label("de", "received_applied"),
            money(applied),
            invoice_pdf_label("de", "overpayment"),
            money(overpayment)
        ));
    }
    note
}

/// What the invoice asks after its credited advances and the advance rests
/// set off at its release.
fn invoice_pdf_payable_after_advances(context: &InvoicePdfContext) -> Decimal {
    let gross = Decimal::from_str_exact(context.total_gross.trim()).unwrap_or(Decimal::ZERO);
    let prepayment =
        Decimal::from_str_exact(context.prepayment_applied_amount.trim()).unwrap_or(Decimal::ZERO);
    let rests: Decimal = context.advance_rests.iter().map(|rest| rest.amount).sum();
    (gross - prepayment - rests).max(Decimal::ZERO)
}

/// One summary row per advance rest set off at the release:
/// "Restbetrag Anzahlung −87,77 €".
fn render_invoice_pdf_advance_rests(layout: &mut InvoicePdfLayout, context: &InvoicePdfContext) {
    let language = context.language.as_str();
    // The advance is named in the deduction table above; the label stays on
    // one line of the summary column.
    for rest in &context.advance_rests {
        layout.summary_row(
            invoice_pdf_label(language, "advance_rest_set_off"),
            &format_invoice_pdf_deduction(&rest.amount.to_string(), &context.currency),
            false,
            false,
        );
    }
}

/// The totals of an invoice paid (in part) before it was issued: the invoice
/// amount, the credited advances, the received payment with its day and what
/// is still to pay.
fn render_invoice_pdf_received_payment(
    layout: &mut InvoicePdfLayout,
    context: &InvoicePdfContext,
    total_gross: &str,
) {
    let language = context.language.as_str();
    let Some(figures) = invoice_pdf_received_figures(context) else {
        return;
    };
    let received = figures.received;
    layout.summary_row(
        invoice_pdf_label(language, "invoice_amount"),
        total_gross,
        true,
        false,
    );
    if !invoice_pdf_amount_is_zero(&context.prepayment_applied_amount) {
        layout.summary_row(
            invoice_pdf_label(language, "prepayment_applied"),
            &format_invoice_pdf_deduction(&context.prepayment_applied_amount, &context.currency),
            false,
            false,
        );
    }
    render_invoice_pdf_advance_rests(layout, context);
    layout.summary_row(
        &format!(
            "{} {}",
            invoice_pdf_label(language, "payment_received_on"),
            format_invoice_pdf_date(Some(received.received_on))
        ),
        &format_invoice_pdf_deduction(&figures.applied.to_string(), &context.currency),
        false,
        false,
    );
    layout.summary_row(
        invoice_pdf_label(language, "amount_payable"),
        &format_invoice_pdf_money(&figures.remaining.to_string(), &context.currency),
        true,
        true,
    );
    // More received than the invoice asks (QA verify2 B-1): the invoice takes
    // its amount, the excess stays as the patient's credit.
    if figures.overpayment > Decimal::ZERO {
        layout.summary_row(
            invoice_pdf_label(language, "overpayment"),
            &format_invoice_pdf_money(&figures.overpayment.to_string(), &context.currency),
            false,
            false,
        );
    }
}

fn invoice_pdf_vat_group_label(language: &str, row: &document::VatBreakdownRow) -> String {
    match row.kind {
        document::VatGroupKind::Taxed => format!(
            "{} %",
            format_invoice_pdf_number(language, &row.rate.to_string())
        ),
        document::VatGroupKind::ZeroRated => {
            invoice_pdf_label(language, "vat_group_zero_rated").to_string()
        }
        document::VatGroupKind::Passthrough => {
            invoice_pdf_label(language, "vat_group_passthrough").to_string()
        }
    }
}

/// "Anzahlungsrechnung INV-… vom 28.09.2026".
fn invoice_pdf_advance_reference(language: &str, advance: &document::DeductedAdvance) -> String {
    format!(
        "{} {} {} {}",
        invoice_pdf_label(language, "advance_invoice"),
        advance.invoice_number.trim(),
        invoice_pdf_label(language, "dated"),
        format_invoice_pdf_date(Some(advance.issue_date))
    )
}

/// Settlement invoice (§ 14 Abs. 5 Satz 2 UStG): below the totals per rate,
/// every credited advance invoice with its number and date and the net, VAT
/// and gross it credits per rate, then what remains of the invoice. The rows
/// share the columns of the VAT breakdown above.
fn render_invoice_pdf_deducted_advances(
    layout: &mut InvoicePdfLayout,
    context: &InvoicePdfContext,
) {
    if context.deducted_advances.is_empty() {
        return;
    }
    fn amount_row(
        layout: &mut InvoicePdfLayout,
        currency: &str,
        label: &str,
        (net, vat, gross): (Decimal, Decimal, Decimal),
        bold: bool,
    ) {
        let money = |value: Decimal| format_invoice_pdf_money(&value.to_string(), currency);
        let (net, vat, gross) = (money(net), money(vat), money(gross));
        layout.table_row(
            &[
                (label, 72.0, InvoicePdfCellAlign::Left),
                (&net, 34.0, InvoicePdfCellAlign::Right),
                (&vat, 34.0, InvoicePdfCellAlign::Right),
                (&gross, 34.0, InvoicePdfCellAlign::Right),
            ],
            bold,
            false,
            false,
        );
    }

    let language = context.language.as_str();
    let currency = context.currency.as_str();
    layout.spacer(3.0);
    layout.table_row(
        &[
            (
                invoice_pdf_label(language, "advances_heading"),
                72.0,
                InvoicePdfCellAlign::Left,
            ),
            (
                invoice_pdf_label(language, "column_net"),
                34.0,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "column_vat"),
                34.0,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "column_gross"),
                34.0,
                InvoicePdfCellAlign::Right,
            ),
        ],
        true,
        true,
        false,
    );
    let mut deducted = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    for advance in &context.deducted_advances {
        let reference = invoice_pdf_advance_reference(language, advance);
        layout.table_row(
            &[(reference.as_str(), 174.0, InvoicePdfCellAlign::Left)],
            false,
            false,
            false,
        );
        for row in &advance.rows {
            amount_row(
                layout,
                currency,
                invoice_pdf_vat_group_label(language, row).as_str(),
                (-row.net, -row.vat, -row.gross),
                false,
            );
            deducted.0 += row.net;
            deducted.1 += row.vat;
            deducted.2 += row.gross;
        }
    }
    if context.deducted_advances.len() > 1 {
        amount_row(
            layout,
            currency,
            invoice_pdf_label(language, "advances_total"),
            (-deducted.0, -deducted.1, -deducted.2),
            true,
        );
    }
    let total = |raw: &str| Decimal::from_str_exact(raw.trim()).unwrap_or(Decimal::ZERO);
    amount_row(
        layout,
        currency,
        invoice_pdf_label(language, "remaining_amount"),
        (
            total(&context.total_net) - deducted.0,
            total(&context.total_vat) - deducted.1,
            total(&context.total_gross) - deducted.2,
        ),
        true,
    );
}

/// The invoice date and the due date printed on the invoice. An issued
/// invoice prints its own; a draft the ones its release today would give it
/// (see `release::release_due_date`).
fn invoice_pdf_issue_and_due_dates(context: &InvoicePdfContext) -> (NaiveDate, Option<NaiveDate>) {
    if context.released {
        return (invoice_document_date(context.issued_at), context.due_date);
    }
    let today = invoice_document_date(Utc::now());
    let due_date = context
        .due_date
        .or_else(|| today.checked_add_days(chrono::Days::new(context.payment_term_days)));
    (today, due_date)
}

/// Splits a long URL (no spaces) into lines that fit within `max_width_mm`.
fn wrap_invoice_url_lines(url: &str, font_size_pt: f32, max_width_mm: f32) -> Vec<String> {
    wrap_onest_chars(url, font_size_pt, max_width_mm, false)
}

/// Draws the Mollie pay link as a crisply framed 22 mm QR code with caption
/// and wrapped link inside a left column (`x = 18..98 mm`, width `80 mm`)
/// alongside the right-aligned accounting summary (Option A Munich DIN 5008).
/// Returns the bottom y-coordinate reached by the QR block.
fn render_invoice_pdf_pay_qr_in_column(
    layout: &mut InvoicePdfLayout,
    language: &str,
    url: &str,
    top_mm: f32,
    column_width_mm: f32,
) -> f32 {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(url.as_bytes(), qrcode::EcLevel::M)
    else {
        tracing::warn!("pay link does not fit a QR code");
        return top_mm;
    };
    const QR_BOX_MM: f32 = 22.0;
    const QR_PAD_MM: f32 = 1.1;
    const GAP_MM: f32 = 3.5;
    const TITLE_FONT_PT: f32 = 8.8;
    const HINT_FONT_PT: f32 = 7.6;
    const URL_FONT_PT: f32 = 6.9;
    const HINT_LINE_STEP_MM: f32 = 3.4;
    const URL_LINE_STEP_MM: f32 = 3.1;
    let text_width_mm = (column_width_mm - QR_BOX_MM - GAP_MM).max(36.0);
    let hint_lines = layout.wrap_text(
        invoice_pdf_label(language, "pay_online_hint"),
        HINT_FONT_PT,
        text_width_mm,
        false,
    );
    let url_lines = wrap_invoice_url_lines(url, URL_FONT_PT, text_width_mm);
    let title_cap = layout.cap_height(TITLE_FONT_PT, true);
    let title_baseline = top_mm - 1.2 - title_cap;
    let hint_start_y = title_baseline - 3.8;
    let url_start_y = hint_start_y - (hint_lines.len().max(1) as f32) * HINT_LINE_STEP_MM - 0.8;
    let text_bottom_y =
        url_start_y - (url_lines.len().saturating_sub(1) as f32) * URL_LINE_STEP_MM - 1.5;
    let qr_bottom_y = top_mm - QR_BOX_MM;

    let left_mm = INVOICE_PDF_LEFT_MARGIN_MM;
    let frame = Color::Rgb(Rgb::new(0.84, 0.86, 0.88, None));
    let border = 0.2;
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm,
        top_mm - border,
        QR_BOX_MM,
        border,
        frame.clone(),
    );
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm,
        qr_bottom_y,
        QR_BOX_MM,
        border,
        frame.clone(),
    );
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm,
        qr_bottom_y,
        border,
        QR_BOX_MM,
        frame.clone(),
    );
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm + QR_BOX_MM - border,
        qr_bottom_y,
        border,
        QR_BOX_MM,
        frame,
    );

    // The quiet zone scanners need: 2 modules each side inside the framed box.
    let inner_mm = QR_BOX_MM - QR_PAD_MM * 2.0;
    let modules = code.width();
    let module_mm = inner_mm / (modules as f32 + 4.0);
    let dark = Color::Rgb(Rgb::new(0.05, 0.06, 0.07, None));
    for (index, color) in code.to_colors().into_iter().enumerate() {
        if color != qrcode::Color::Dark {
            continue;
        }
        let column = (index % modules) as f32 + 2.0;
        let row = (index / modules) as f32 + 2.0;
        append_invoice_pdf_filled_rect(
            &mut layout.page_ops,
            left_mm + QR_PAD_MM + column * module_mm,
            top_mm - QR_PAD_MM - (row + 1.0) * module_mm,
            module_mm,
            module_mm,
            dark.clone(),
        );
    }

    let text_left_mm = left_mm + QR_BOX_MM + GAP_MM;
    let regular = layout.regular_font.clone();
    let bold = layout.bold_font.clone();
    append_invoice_pdf_text_line(
        &mut layout.page_ops,
        invoice_pdf_label(language, "pay_online"),
        text_left_mm,
        title_baseline,
        TITLE_FONT_PT,
        &bold,
        InvoicePdfColor::Body,
    );
    for (index, line) in hint_lines.iter().enumerate() {
        append_invoice_pdf_text_line(
            &mut layout.page_ops,
            line,
            text_left_mm,
            hint_start_y - (index as f32) * HINT_LINE_STEP_MM,
            HINT_FONT_PT,
            &regular,
            InvoicePdfColor::Muted,
        );
    }
    for (index, line) in url_lines.iter().enumerate() {
        append_invoice_pdf_text_line(
            &mut layout.page_ops,
            line,
            text_left_mm,
            url_start_y - (index as f32) * URL_LINE_STEP_MM,
            URL_FONT_PT,
            &regular,
            InvoicePdfColor::Muted,
        );
    }
    qr_bottom_y.min(text_bottom_y)
}

/// Width of «Datum» in the positions table: `dd.mm.yyyy` and `dd.mm.yyyy –` on one line.
const INVOICE_PDF_DATE_COLUMN_MM: f32 = 22.0;

/// The VAT summary per rate, the credited advances and the amount to pay.
fn render_invoice_pdf_totals(layout: &mut InvoicePdfLayout, context: &InvoicePdfContext) {
    let language = context.language.as_str();
    // Net, VAT and gross per rate (§ 14 Abs. 4 Nr. 7 und 8 UStG).
    let breakdown = document::vat_breakdown(&context.line_items);
    if !breakdown.is_empty() {
        layout.table_row(
            &[
                (
                    invoice_pdf_label(language, "item_vat_rate"),
                    72.0,
                    InvoicePdfCellAlign::Left,
                ),
                (
                    invoice_pdf_label(language, "column_net"),
                    34.0,
                    InvoicePdfCellAlign::Right,
                ),
                (
                    invoice_pdf_label(language, "column_vat"),
                    34.0,
                    InvoicePdfCellAlign::Right,
                ),
                (
                    invoice_pdf_label(language, "column_gross"),
                    34.0,
                    InvoicePdfCellAlign::Right,
                ),
            ],
            true,
            true,
            false,
        );
        for row in &breakdown {
            let label = invoice_pdf_vat_group_label(language, row);
            let net = format_invoice_pdf_money(&row.net.to_string(), &context.currency);
            let vat = format_invoice_pdf_money(&row.vat.to_string(), &context.currency);
            let gross = format_invoice_pdf_money(&row.gross.to_string(), &context.currency);
            layout.table_row(
                &[
                    (&label, 72.0, InvoicePdfCellAlign::Left),
                    (&net, 34.0, InvoicePdfCellAlign::Right),
                    (&vat, 34.0, InvoicePdfCellAlign::Right),
                    (&gross, 34.0, InvoicePdfCellAlign::Right),
                ],
                false,
                false,
                false,
            );
        }
    }
    let total_net = format_invoice_pdf_money(&context.total_net, &context.currency);
    let total_vat = format_invoice_pdf_money(&context.total_vat, &context.currency);
    let total_gross = format_invoice_pdf_money(&context.total_gross, &context.currency);
    layout.table_row(
        &[
            (
                invoice_pdf_label(language, "vat_total_row"),
                72.0,
                InvoicePdfCellAlign::Left,
            ),
            (&total_net, 34.0, InvoicePdfCellAlign::Right),
            (&total_vat, 34.0, InvoicePdfCellAlign::Right),
            (&total_gross, 34.0, InvoicePdfCellAlign::Right),
        ],
        true,
        false,
        false,
    );
    render_invoice_pdf_deducted_advances(layout, context);
    layout.spacer(4.0);

    // Side-by-side Option A closing band: framed payment QR on the left
    // (x = 18..98 mm) and compact accounting summary on the right (x = 104..192 mm).
    // Reserve space for the QR box upfront if the closing band itself would
    // otherwise cross a page boundary (e.g. a very long settlement advance list).
    if context.pay_link_url.is_some() {
        layout.ensure_space(32.0);
    }
    let page_before_summary = layout.pages.len();
    let summary_band_top = layout.y_mm;

    // Credited advances reduce what is still to pay (§ 14 Abs. 5 UStG), so
    // the document shows them for the arithmetic to add up. Payments and
    // credit notes recorded later are not part of the issued invoice; money
    // received before the release is (owner 2026-11-17).
    if context.received_payment.is_some() {
        render_invoice_pdf_received_payment(layout, context, &total_gross);
    } else if invoice_pdf_amount_is_zero(&context.prepayment_applied_amount)
        && context.advance_rests.is_empty()
    {
        layout.summary_row(
            invoice_pdf_label(language, "invoice_amount"),
            &total_gross,
            true,
            true,
        );
    } else {
        layout.summary_row(
            invoice_pdf_label(language, "invoice_amount"),
            &total_gross,
            true,
            false,
        );
        if !invoice_pdf_amount_is_zero(&context.prepayment_applied_amount) {
            layout.summary_row(
                invoice_pdf_label(language, "prepayment_applied"),
                &format_invoice_pdf_deduction(
                    &context.prepayment_applied_amount,
                    &context.currency,
                ),
                false,
                false,
            );
        }
        // The paid advance money no VAT category took is set off as a
        // payment: one amount to pay (owner 2026-11-17).
        render_invoice_pdf_advance_rests(layout, context);
        layout.summary_row(
            invoice_pdf_label(
                language,
                if context.deducted_advances.is_empty() {
                    "amount_payable"
                } else {
                    "remaining_payable"
                },
            ),
            &format_invoice_pdf_money(
                &invoice_pdf_payable_after_advances(context).to_string(),
                &context.currency,
            ),
            true,
            true,
        );
    }

    if let Some(url) = context.pay_link_url.as_deref() {
        let qr_top = if layout.pages.len() == page_before_summary {
            summary_band_top
        } else {
            INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM
        };
        let qr_bottom = render_invoice_pdf_pay_qr_in_column(layout, language, url, qr_top, 80.0);
        layout.y_mm = layout.y_mm.min(qr_bottom);
    }
}

fn build_invoice_pdf(context: &InvoicePdfContext) -> Result<Vec<u8>, &'static str> {
    let language = context.language.as_str();
    // A draft has no number and no invoice date yet: it is printed as a
    // marked preview, never as an invoice.
    let document_number = if context.released {
        context.invoice_number.clone()
    } else {
        invoice_pdf_label(language, "draft_number").to_uppercase()
    };
    let mut document = PdfDocument::new(&document_number);
    let (regular_handle, bold_handle) = add_onest_pdf_fonts(&mut document)?;

    let patient_line = match context
        .patient_title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(title) => format!("{title} {}", context.patient_name),
        None => context.patient_name.clone(),
    };

    let mut layout = InvoicePdfLayout::new_onest(
        document_number.clone(),
        invoice_pdf_brand(&context.agency),
        invoice_pdf_label(language, "page_label").to_string(),
        regular_handle,
        bold_handle,
    );

    let recipient_name = if context.recipient.name.trim().is_empty() {
        patient_line.clone()
    } else {
        context.recipient.name.clone()
    };
    let recipient_lines = context.recipient.address_lines();
    let recipient_vat_id = context
        .recipient
        .vat_id
        .as_deref()
        .map(|vat_id| format!("{}: {vat_id}", invoice_pdf_label(language, "vat_id")));

    // Rechnungsdatum and Zahlbar bis are two rows (owner 2026-11-16). A
    // draft previews the dates a release today would give it; the draft
    // notice and number mark it as not issued.
    let (issue_date, due_date) = invoice_pdf_issue_and_due_dates(context);
    let mut meta_cells = vec![
        (
            invoice_pdf_label(language, "invoice_number"),
            document_number.clone(),
        ),
        (
            invoice_pdf_label(language, "issued_on"),
            format_invoice_pdf_date(Some(issue_date)),
        ),
    ];
    // An old invoice without a due date prints no empty row.
    if let Some(due_date) = due_date {
        meta_cells.push((
            invoice_pdf_label(language, "due_date"),
            format_invoice_pdf_date(Some(due_date)),
        ));
    }
    // § 14 Abs. 4 Nr. 6 UStG: never without the time of supply. An advance
    // invoice is titled as a prepayment request already.
    let settlement = context.invoice_type != "advance";
    let not_rendered = if settlement {
        context.services_not_rendered
    } else {
        document::ServicesNotRendered::None
    };
    if not_rendered == document::ServicesNotRendered::All {
        // No service is rendered: the invoice says so and claims no date
        // (UStAE 14.5 Abs. 17), whatever appointments are planned.
        meta_cells.push((
            invoice_pdf_label(language, "service_date"),
            invoice_pdf_label(language, "service_not_rendered").to_string(),
        ));
        // When these services are expected: the period staff set, else the
        // order's planned one (owner 2026-11-17).
        if let Some(stated) = context.stated_service_period {
            meta_cells.push(format_invoice_pdf_period(
                language,
                stated.from,
                stated.to,
                true,
            ));
        } else if let Some((first, last)) = context.expected_service_period {
            meta_cells.push(format_invoice_pdf_period(language, Some(first), last, true));
        }
    } else {
        if let Some(stated) = context.stated_service_period {
            meta_cells.push(format_invoice_pdf_period(
                language,
                stated.from,
                stated.to,
                !settlement,
            ));
        } else if let Some(period) = context.service_period {
            meta_cells.push(format_invoice_pdf_period(
                language,
                Some(period.0),
                period.1,
                !settlement,
            ));
        } else if settlement {
            // Without dated services the service date is the invoice date
            // (QA D-11).
            meta_cells.push((
                invoice_pdf_label(language, "service_date"),
                invoice_pdf_label(language, "service_date_is_invoice_date").to_string(),
            ));
        }
        // Rendered and planned services on one invoice: the date above is
        // the one of the rendered services, the others are named here.
        if not_rendered == document::ServicesNotRendered::Some {
            meta_cells.push((
                invoice_pdf_label(language, "service_remaining"),
                invoice_pdf_label(language, "service_not_rendered").to_string(),
            ));
        }
    }
    // Money that arrived before the invoice (owner 2026-11-17): its day, and
    // its amount when something is left to pay; nothing left, no due date.
    if let Some(ReceivedFigures {
        received,
        remaining,
        overpayment,
        ..
    }) = invoice_pdf_received_figures(context)
    {
        let day = format_invoice_pdf_date(Some(received.received_on));
        meta_cells.push((
            invoice_pdf_label(language, "payment_received_on"),
            if remaining > Decimal::ZERO || overpayment > Decimal::ZERO {
                format!(
                    "{day} · {}",
                    format_invoice_pdf_money(&received.amount.to_string(), &context.currency)
                )
            } else {
                day
            },
        ));
        if remaining.is_zero() {
            let due_label = invoice_pdf_label(language, "due_date");
            meta_cells.retain(|(label, _)| *label != due_label);
            meta_cells.push((
                invoice_pdf_label(language, "payment_status"),
                invoice_pdf_label(language, "already_paid").to_string(),
            ));
        }
    }
    // Addressed to someone other than the contracting party (e.g. a
    // Kostenübernehmer): the invoice still names the Leistungsempfänger.
    if let Some(service_recipient) = context
        .recipient
        .service_recipient_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        meta_cells.push((
            invoice_pdf_label(language, "service_recipient"),
            service_recipient.to_string(),
        ));
    }
    // Under Leistungsempfänger the same name a second time says nothing.
    if context.patient_id.is_some() {
        if !context.patient_name.is_empty()
            && context.recipient.service_recipient_name.as_deref()
                != Some(context.patient_name.as_str())
        {
            meta_cells.push((invoice_pdf_label(language, "patient_name"), patient_line));
        }
        if !context.patient_pid.is_empty() {
            meta_cells.push((
                invoice_pdf_label(language, "patient_id"),
                context.patient_pid.clone(),
            ));
        }
    }
    if let Some(buyer_reference) = context
        .recipient
        .buyer_reference
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let label = match language {
            "uk" => "Референс покупця",
            "ru" => "Референс покупателя",
            "en" => "Buyer reference",
            _ => "Leitweg-ID / Referenz",
        };
        meta_cells.push((label, buyer_reference.to_string()));
    }
    // The order number is internal and is not printed (owner 2026-12-13).
    if let Some(quote_number) = context.quote_number.as_deref() {
        meta_cells.push((
            invoice_pdf_label(language, "quote_number"),
            quote_number.to_string(),
        ));
    }
    // The issuer's tax registration (a mandatory invoice item) and the bank
    // details are printed in the footer of every page (client 2026-12-01);
    // the e-invoice XML carries them from the same settings.
    layout.set_footer_side_lines(invoice_pdf_footer_side_lines(language, &context.agency));
    layout.din5008_header(
        &invoice_pdf_sender_line(&context.agency),
        invoice_pdf_label(language, "recipient_heading"),
        &recipient_name,
        &recipient_lines,
        recipient_vat_id.as_deref(),
        &meta_cells,
    );

    // Munich DIN 5008 Option A left-aligned editorial document title block.
    if let Some(type_label) = invoice_pdf_type_label(language, &context.invoice_type) {
        layout.text_block(
            &type_label.to_uppercase(),
            7.8,
            true,
            0.0,
            InvoicePdfColor::Muted,
            0.0,
            1.2,
        );
    }
    layout.text_block(
        invoice_pdf_label(language, "invoice_title"),
        19.5,
        true,
        0.0,
        InvoicePdfColor::Body,
        0.0,
        1.2,
    );
    if !context.released {
        layout.text_block(
            invoice_pdf_label(language, "draft_notice"),
            9.0,
            true,
            0.0,
            InvoicePdfColor::Primary,
            0.4,
            1.6,
        );
    }

    layout.text_block(
        invoice_pdf_label(language, "items_heading"),
        9.8,
        true,
        0.0,
        InvoicePdfColor::Body,
        2.2,
        0.8,
    );
    layout.text_block(
        invoice_pdf_label(language, "items_intro"),
        8.9,
        false,
        0.0,
        InvoicePdfColor::Muted,
        0.0,
        2.8,
    );

    if context.line_items.is_empty() {
        layout.text_block(
            invoice_pdf_label(language, "no_items"),
            10.0,
            false,
            0.0,
            InvoicePdfColor::Muted,
            0.0,
            4.0,
        );
    } else {
        // «Datum» leads the table when a position has its day (owner
        // 2026-11-28); an invoice of undated positions (an advance) keeps
        // the table without it.
        let dated = context
            .line_items
            .iter()
            .any(|item| item.service_day.is_some());
        // Balanced column widths summing to 174 mm so neither German nor
        // Russian headers or quantities with units collide or overflow.
        let (description_width, quantity_width, vat_width) = if dated {
            (57.0, 18.0, 21.0)
        } else {
            (78.0, 20.0, 20.0)
        };
        let mut header = Vec::with_capacity(6);
        if dated {
            header.push((
                invoice_pdf_label(language, "item_date"),
                INVOICE_PDF_DATE_COLUMN_MM,
                InvoicePdfCellAlign::Left,
            ));
        }
        header.extend([
            (
                invoice_pdf_label(language, "item_description"),
                description_width,
                InvoicePdfCellAlign::Left,
            ),
            (
                invoice_pdf_label(language, "item_quantity"),
                quantity_width,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "item_unit_price"),
                27.0,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "item_vat_rate"),
                vat_width,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "item_total"),
                29.0,
                InvoicePdfCellAlign::Right,
            ),
        ]);
        layout.table_row(&header, true, true, false);
        layout.set_active_table_header(&header);
        for item in &context.line_items {
            let mut description = item.description.trim().to_string();
            if item.is_cost_passthrough {
                description.push_str(" · ");
                description.push_str(invoice_pdf_label(language, "cost_passthrough"));
            }
            // The remark starts its own line inside the description cell.
            if let Some(comment) = &item.comment {
                description.push('\n');
                description.push_str(comment);
            }
            let quantity = if item.quantity.trim().is_empty() {
                "1".to_string()
            } else {
                format_invoice_pdf_number(language, &item.quantity)
            };
            let quantity = match &item.unit {
                Some(unit) => format!("{quantity} {unit}"),
                None => quantity,
            };
            let quantity = quantity.as_str();
            let vat_rate = if item.vat_rate.trim().is_empty() {
                "—".to_string()
            } else {
                format!("{}%", format_invoice_pdf_number(language, &item.vat_rate))
            };
            let unit_price = format_invoice_pdf_money(&item.unit_price, &context.currency);
            let total = format_invoice_pdf_money(&item.line_gross, &context.currency);
            // A period breaks after its dash to stay in the narrow column.
            let service_day = item
                .service_day
                .map(|days| days.label_de().replacen('–', "–\n", 1))
                .unwrap_or_default();
            let mut cells = Vec::with_capacity(6);
            if dated {
                cells.push((
                    service_day.as_str(),
                    INVOICE_PDF_DATE_COLUMN_MM,
                    InvoicePdfCellAlign::Left,
                ));
            }
            cells.extend([
                (
                    description.as_str(),
                    description_width,
                    InvoicePdfCellAlign::Left,
                ),
                (quantity, quantity_width, InvoicePdfCellAlign::Right),
                (unit_price.as_str(), 27.0, InvoicePdfCellAlign::Right),
                (vat_rate.as_str(), vat_width, InvoicePdfCellAlign::Right),
                (total.as_str(), 29.0, InvoicePdfCellAlign::Right),
            ]);
            layout.position_row(&cells);
            // The discount on its own line under the position: the price
            // above is the list price, the total after the discount.
            if let Some(discount) = item.discount {
                let text = invoice_pdf_discount_text(language, discount, &context.currency);
                let mut cells = Vec::with_capacity(6);
                if dated {
                    cells.push(("", INVOICE_PDF_DATE_COLUMN_MM, InvoicePdfCellAlign::Left));
                }
                cells.extend([
                    (text.as_str(), description_width, InvoicePdfCellAlign::Left),
                    ("", quantity_width, InvoicePdfCellAlign::Right),
                    ("", 27.0, InvoicePdfCellAlign::Right),
                    ("", vat_width, InvoicePdfCellAlign::Right),
                    ("", 29.0, InvoicePdfCellAlign::Right),
                ]);
                layout.position_row(&cells);
            }
        }
        layout.clear_active_table_header();
        layout.spacer(5.5);
    }

    // The VAT summary and the amount to pay stay on one page: a total alone
    // on the next page reads as a separate document (QA 2026-12-08 T5-22).
    let totals_height = layout.measured_height(|probe| render_invoice_pdf_totals(probe, context));
    layout.keep_together(totals_height);
    render_invoice_pdf_totals(&mut layout, context);

    if let Some(text) =
        previous_interims_text(language, &context.previous_interims, &context.currency)
    {
        layout.text_block(&text, 8.5, false, 0.0, InvoicePdfColor::Muted, 3.5, 0.0);
    }
    if !context.advance_cover_numbers.is_empty() {
        let numbers = context.advance_cover_numbers.join(", ");
        let text = match language {
            "ru" => format!("Внесённый аванс ({numbers}) засчитывается в заключительном счёте."),
            "uk" => format!("Внесений аванс ({numbers}) зараховується в остаточному рахунку."),
            "en" => format!("The advance paid ({numbers}) is set off in the final invoice."),
            _ => format!(
                "Die geleistete Anzahlung ({numbers}) wird mit der Schlussrechnung verrechnet."
            ),
        };
        layout.text_block(&text, 8.5, false, 0.0, InvoicePdfColor::Muted, 3.5, 0.0);
    }

    if let Some(reason) = document::zero_rate_exemption_note(&context.line_items) {
        layout.text_block(
            &format!(
                "{}: {reason}",
                invoice_pdf_label(language, "vat_exemption_note")
            ),
            8.5,
            false,
            0.0,
            InvoicePdfColor::Muted,
            3.5,
            0.0,
        );
    }

    if let Some(notes) = &context.notes {
        layout.text_block(
            invoice_pdf_label(language, "notes_heading"),
            9.8,
            true,
            0.0,
            InvoicePdfColor::Body,
            4.5,
            1.2,
        );
        layout.text_block(notes, 8.9, false, 0.0, InvoicePdfColor::Muted, 0.0, 0.0);
    }

    layout.text_above_footer(
        invoice_pdf_label(language, "service_date_note"),
        7.8,
        InvoicePdfColor::Muted,
    );

    let mut warnings: Vec<PdfWarnMsg> = Vec::new();
    let save_options = pdf_text_save_options();
    let bytes = document
        .with_pages(layout.finish())
        .save(&save_options, &mut warnings);
    Ok(bytes)
}

async fn list_my_invoices(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListMyInvoicesQuery>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    if let Some(ref status) = query.status
        && !is_valid_invoice_status_filter(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice status");
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let filter_advance_covered = query.status.as_deref() == Some("advance_covered");
    let sql_status_filter = if filter_advance_covered {
        None
    } else {
        query.status.clone()
    };

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT i.id, i.quote_id, i.order_id, i.patient_id, i.invoice_number, i.invoice_type,
                  i.status, i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.paid_amount, i.credited_amount, i.prepayment_applied_amount, i.paid_at, i.notes,
                  i.created_at, i.updated_at, i.released_at,
                  i.portal_visible, i.hide_amounts_from_patient, i.line_items_visible_to_patient,
                  i.pdf_visible_to_patient, i.line_items,
                  o.order_number, i.currency, q.quote_number,
                  -- A minor's invoice to the other parent (the contracting
                  -- one): that parent pays it (owner decision 2026-11-13).
                  {other_representative} AS other_representative_payer,
                  EXISTS (
                    SELECT 1 FROM invoice_storno_documents storno WHERE storno.invoice_id = i.id
                  ) AS has_storno_document,
                  -- A third party (Kostenübernehmer) receives and pays it:
                  -- not the patient's own debt (owner decision 2026-11-12).
                  COALESCE((i.recipient_snapshot ->> 'is_payer')::boolean, false)
                  AND (CASE WHEN i.payer_patient_id IS NOT NULL
                                 OR i.payer_patient_relation_id IS NOT NULL
                                 OR NULLIF(btrim(i.payer_contact_name), '') IS NOT NULL
                            THEN i.payer_role ELSE o.payer_role END)
                      IS NOT DISTINCT FROM 'cost_bearer' AS third_party_payer,
                  i.recipient_snapshot ->> 'name' AS third_party_payer_name,
                  COALESCE((
                    SELECT count(*)::bigint
                    FROM documents d
                    WHERE d.patient_id = i.patient_id
                      AND d.order_id IS NOT DISTINCT FROM i.order_id
                      AND d.uploaded_by = $1
                      AND d.ursprung = 'patient_portal'
                      AND d.art = 'payment_proof'
                      AND (
                           d.auto_name ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.id::text || '%'
                      )
                  ), 0) AS payment_proof_count,
                  (
                    SELECT max(d.created_at)
                    FROM documents d
                    WHERE d.patient_id = i.patient_id
                      AND d.order_id IS NOT DISTINCT FROM i.order_id
                      AND d.uploaded_by = $1
                      AND d.ursprung = 'patient_portal'
                      AND d.art = 'payment_proof'
                      AND (
                           d.auto_name ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.id::text || '%'
                      )
                  ) AS last_payment_proof_at
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           WHERE i.patient_id = $2
             -- Issued invoices only: a draft, or a draft cancelled before
             -- release, never reached the patient.
             AND i.released_at IS NOT NULL
             AND i.portal_visible = true
             AND portal_item_visible(i.patient_id, 'invoice', i.id::text)
             AND ($3::text IS NULL
                  OR invoice_display_status(i.status, i.total_gross, i.credited_amount) = $3)
           ORDER BY i.issued_at DESC, i.created_at DESC"#,
        other_representative = payer::other_representative_payer_sql("i", "$1"),
    )))
    .bind(auth.user_id)
    .bind(patient_id)
    .bind(sql_status_filter)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let invoice_ids: Vec<Uuid> = rows
                .iter()
                .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
                .collect();
            let amounts_to_pay =
                advance_application::invoice_amounts_to_pay(&state.db, &invoice_ids)
                    .await
                    .unwrap_or_default();
            let mut items = rows
                .into_iter()
                .filter_map(|row| {
                    let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
                    let status_str = row.try_get::<String, _>("status").unwrap_or_default();
                    let total_gross = row
                        .try_get::<Decimal, _>("total_gross")
                        .unwrap_or(Decimal::ZERO);
                    let paid_amount = row
                        .try_get::<Decimal, _>("paid_amount")
                        .unwrap_or(Decimal::ZERO);
                    let credited_amount = row
                        .try_get::<Decimal, _>("credited_amount")
                        .unwrap_or(Decimal::ZERO);
                    let prepayment_applied_amount = row
                        .try_get::<Decimal, _>("prepayment_applied_amount")
                        .unwrap_or(Decimal::ZERO);
                    let balance_due = invoice_balance_due(
                        &status_str,
                        total_gross,
                        credited_amount,
                        paid_amount,
                        prepayment_applied_amount,
                    );
                    let amount_to_pay = amounts_to_pay
                        .get(&id)
                        .copied()
                        .unwrap_or(balance_due)
                        .clamp(Decimal::ZERO, balance_due);
                    let advance_credit_available =
                        (balance_due - amount_to_pay).max(Decimal::ZERO).round_cents();
                    if filter_advance_covered
                        && !(balance_due > Decimal::ZERO
                            && amount_to_pay == Decimal::ZERO
                            && advance_credit_available > Decimal::ZERO)
                    {
                        return None;
                    }

                    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
                    let line_items = row
                        .try_get::<Value, _>("line_items")
                        .unwrap_or_else(|_| Value::Array(Vec::new()));
                    let mut invoice = serde_json::json!({
                        "id": id,
                        "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
                        "quote_number": row
                            .try_get::<Option<String>, _>("quote_number")
                            .unwrap_or_default()
                            .filter(|_| invoice_bills_quote(&invoice_type, &line_items)),
                        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
                        "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
                        "released_at": row.try_get::<Option<DateTime<Utc>>, _>("released_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "invoice_type": invoice_type,
                        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                        "status": status_str,
                        "display_status": invoice_display_status(&status_str, total_gross, credited_amount),
                        "has_storno_document": row.try_get::<bool, _>("has_storno_document").unwrap_or(false),
                        "issued_at": row.try_get::<DateTime<Utc>, _>("issued_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
                        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                        "total_gross": decimal_to_string(total_gross),
                        "credited_amount": decimal_to_string(credited_amount),
                        "adjusted_total_gross": decimal_to_string((total_gross - credited_amount).max(Decimal::ZERO)),
                        "paid_amount": decimal_to_string(paid_amount),
                        "prepayment_applied_amount": decimal_to_string(prepayment_applied_amount),
                        "balance_due": decimal_to_string(balance_due),
                        "advance_credit_available": decimal_to_string(advance_credit_available),
                        "amount_to_pay": decimal_to_string(amount_to_pay),
                        "credit_balance": decimal_to_string((paid_amount + prepayment_applied_amount - (total_gross - credited_amount)).max(Decimal::ZERO)),
                        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "payment_proof_count": row.try_get::<i64, _>("payment_proof_count").unwrap_or(0),
                        "last_payment_proof_at": row.try_get::<Option<DateTime<Utc>>, _>("last_payment_proof_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "portal_visibility": row_invoice_portal_visibility(&row),
                    });
                    let cost_bearer = row.try_get::<bool, _>("third_party_payer").unwrap_or(false);
                    // The other parent's invoice is shown like a third
                    // party's: not the viewer's debt, no payment proof
                    // (owner decision 2026-11-13).
                    let other_representative = !cost_bearer
                        && row
                            .try_get::<bool, _>("other_representative_payer")
                            .unwrap_or(false);
                    let third_party = cost_bearer || other_representative;
                    invoice["third_party_payer"] = serde_json::json!(third_party);
                    invoice["payer_is_representative"] = serde_json::json!(other_representative);
                    invoice["third_party_payer_name"] = if third_party {
                        serde_json::json!(row.try_get::<Option<String>, _>("third_party_payer_name").unwrap_or_default())
                    } else {
                        Value::Null
                    };
                    redact_patient_invoice_payload(&mut invoice);
                    Some(invoice)
                })
                .collect::<Vec<_>>();
            online_payment::mark_online_payment(&state, auth.user_id, patient_id, &mut items).await;
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my invoices");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices")
        }
    }
}

async fn get_my_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let Some(mut invoice) = (match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if invoice
        .get("patient_id")
        .and_then(Value::as_str)
        .map(|value| value != patient_id.to_string())
        .unwrap_or(true)
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    // Only issued invoices reach the patient; a draft cancelled before its
    // release was never issued.
    if invoice.get("released_at").is_none_or(Value::is_null) {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if !invoice
        .get("portal_visibility")
        .and_then(|value| value.get("visible_to_patient"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }

    let invoice_number = invoice
        .get("invoice_number")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let proof_row = match sqlx::query(
        r#"SELECT COALESCE(count(*)::bigint, 0) AS payment_proof_count,
                  max(created_at) AS last_payment_proof_at
           FROM documents
           WHERE patient_id = $1
             AND order_id IS NOT DISTINCT FROM $2
             AND uploaded_by = $3
             AND ursprung = 'patient_portal'
             AND art = 'payment_proof'
             AND (
                  auto_name ILIKE '%' || $4 || '%'
               OR COALESCE(notes, '') ILIKE '%' || $4 || '%'
               OR COALESCE(notes, '') ILIKE '%' || $5::text || '%'
             )"#,
    )
    .bind(patient_id)
    .bind(
        invoice
            .get("order_id")
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok()),
    )
    .bind(auth.user_id)
    .bind(invoice_number)
    .bind(invoice_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load my invoice proof summary");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice");
        }
    };

    if let Some(map) = invoice.as_object_mut() {
        let has_storno_document = map
            .get("storno_document")
            .is_some_and(|value| !value.is_null());
        map.insert(
            "has_storno_document".to_string(),
            serde_json::json!(has_storno_document),
        );
        map.insert(
            "payment_proof_count".to_string(),
            serde_json::json!(
                proof_row
                    .try_get::<i64, _>("payment_proof_count")
                    .unwrap_or(0)
            ),
        );
        map.insert(
            "last_payment_proof_at".to_string(),
            serde_json::json!(
                proof_row
                    .try_get::<Option<DateTime<Utc>>, _>("last_payment_proof_at")
                    .unwrap_or_default()
                    .map(|value| value.to_rfc3339())
            ),
        );
    }

    redact_patient_invoice_payload(&mut invoice);
    let mut single = vec![invoice];
    online_payment::mark_online_payment(&state, auth.user_id, patient_id, &mut single).await;
    let invoice = single.pop().unwrap_or(Value::Null);
    Json(invoice).into_response()
}

/// The requested year, else the current year in Berlin: around New Year the
/// UTC year would open the wrong ledger (QA 2026-10-31).
fn accounting_ledger_year(query: &AccountingLedgerQuery) -> i32 {
    query
        .year
        .unwrap_or_else(|| crate::app_time::today().year())
}

/// `GET /invoices/issuer-tax-registration`: whether GMED's Steuernummer or
/// USt-IdNr. is set, for the warning on the billing pages and the settings
/// (no values, only the flag).
async fn get_issuer_tax_registration(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if !auth.role.can_any(&[
        Capability::InvoicesView,
        Capability::CompanyFinanceView,
        Capability::AdminSettings,
    ]) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, "acquire issuer tax registration connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the issuer tax registration",
            );
        }
    };
    match release::issuer_tax_registration_configured(&mut conn).await {
        Ok(configured) => Json(json!({ "configured": configured })).into_response(),
        Err(error) => {
            tracing::error!(%error, "load issuer tax registration");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the issuer tax registration",
            )
        }
    }
}

async fn get_accounting_ledger(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AccountingLedgerQuery>,
) -> axum::response::Response {
    if !can_read_accounting_ledger(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let year = accounting_ledger_year(&query);
    let currency = query
        .currency
        .as_deref()
        .unwrap_or("EUR")
        .trim()
        .to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid currency");
    }
    if let Some(patient_id) = query.patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await
    {
        return resp;
    }
    // Explicit patient deny rules (security review F-191): the ledger and its
    // export keep every entry and total, the denied patient's identity is
    // blanked in both.
    let patient_shown =
        match crate::routes::patients::patient_not_denied_sql(&state, &auth, "ae.patient_id").await
        {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ae.id, ae.entry_date, ae.direction, ae.category, ae.description,
                  ae.entry_kind, ae.metadata,
                  ae.amount_net, ae.amount_vat, ae.amount_gross, ae.currency,
                  ae.source_invoice_id, ae.source_external_invoice_id,
                  ae.order_id, CASE WHEN {patient_shown} THEN ae.patient_id END AS patient_id,
                  i.invoice_number, ei.external_invoice_number, o.order_number,
                  source_document.id AS source_document_id,
                  COALESCE(
                      NULLIF(BTRIM(source_document.original_filename), ''),
                      source_document.auto_name
                  ) AS source_document_name,
                  CASE WHEN {patient_shown} THEN p.patient_id END AS patient_pid,
                  CASE WHEN {patient_shown} THEN p.first_name END AS first_name,
                  CASE WHEN {patient_shown} THEN p.last_name END AS last_name
           FROM accounting_entries ae
           LEFT JOIN invoices i ON i.id = ae.source_invoice_id
           LEFT JOIN external_invoices ei ON ei.id = ae.source_external_invoice_id
           LEFT JOIN documents source_document
                  ON source_document.id = ei.source_document_id
                 AND source_document.file_deleted_at IS NULL
           LEFT JOIN orders o ON o.id = ae.order_id
           LEFT JOIN patients p ON p.id = ae.patient_id
           WHERE EXTRACT(YEAR FROM ae.entry_date) = $1
             AND ($2::uuid IS NULL OR ae.patient_id = $2)
             AND ae.currency = $3
           ORDER BY ae.entry_date DESC, ae.created_at DESC"#
    )))
    .bind(year)
    .bind(query.patient_id)
    .bind(&currency)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, year, "load accounting ledger");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load accounting ledger",
            );
        }
    };

    let mut income_gross = Decimal::ZERO;
    let mut expense_gross = Decimal::ZERO;
    let mut service_revenue_gross = Decimal::ZERO;
    let mut cost_passthrough_revenue_gross = Decimal::ZERO;
    let mut provider_expense_gross = Decimal::ZERO;
    let mut monthly: BTreeMap<String, (Decimal, Decimal)> = BTreeMap::new();
    let mut entries = Vec::with_capacity(rows.len());

    for row in rows {
        let entry_date: NaiveDate = row
            .try_get("entry_date")
            .unwrap_or_else(|_| crate::app_time::today());
        let direction: String = row.try_get("direction").unwrap_or_default();
        let category: String = row.try_get("category").unwrap_or_default();
        let amount_gross: Decimal = row.try_get("amount_gross").unwrap_or(Decimal::ZERO);
        let amount_net: Decimal = row.try_get("amount_net").unwrap_or(Decimal::ZERO);
        let amount_vat: Decimal = row.try_get("amount_vat").unwrap_or(Decimal::ZERO);
        let period = entry_date.format("%Y-%m").to_string();
        let month_bucket = monthly
            .entry(period)
            .or_insert((Decimal::ZERO, Decimal::ZERO));

        if direction == "income" {
            income_gross += amount_gross;
            month_bucket.0 += amount_gross;
        } else {
            expense_gross += amount_gross;
            month_bucket.1 += amount_gross;
        }

        match category.as_str() {
            "service_revenue" => service_revenue_gross += amount_gross,
            "cost_passthrough_revenue" => cost_passthrough_revenue_gross += amount_gross,
            "provider_expense" => provider_expense_gross += amount_gross,
            _ => {}
        }

        let patient_name = [
            row.try_get::<Option<String>, _>("first_name")
                .unwrap_or_default(),
            row.try_get::<Option<String>, _>("last_name")
                .unwrap_or_default(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");

        let entry_kind = row.try_get::<String, _>("entry_kind").unwrap_or_default();
        let raw_description = row.try_get::<String, _>("description").unwrap_or_default();
        let metadata = row
            .try_get::<Option<Value>, _>("metadata")
            .unwrap_or_default()
            .unwrap_or(Value::Null);
        let invoice_number = row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default();
        let external_invoice_number = row
            .try_get::<Option<String>, _>("external_invoice_number")
            .unwrap_or_default();
        let ledger_entry = ledger_text::LedgerEntry {
            entry_kind: &entry_kind,
            description: &raw_description,
            metadata: &metadata,
            invoice_number: invoice_number.as_deref(),
            external_invoice_number: external_invoice_number.as_deref(),
        };

        entries.push(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "entry_date": entry_date.to_string(),
            "direction": direction,
            "category": category,
            // A credit transfer names the other invoice, not a refund or a
            // receipt (QA D3-05); the UI words it in RU/DE.
            "description": ledger_text::display_description(&ledger_entry),
            "payment_method": ledger_text::payment_method(&ledger_entry),
            "cash_effective": ledger_text::is_cash_effective(&ledger_entry),
            "amount_net": decimal_to_string(amount_net),
            "amount_vat": decimal_to_string(amount_vat),
            "amount_gross": decimal_to_string(amount_gross),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "invoice_id": row.try_get::<Option<Uuid>, _>("source_invoice_id").unwrap_or_default(),
            "external_invoice_id": row.try_get::<Option<Uuid>, _>("source_external_invoice_id").unwrap_or_default(),
            "source_document_id": row.try_get::<Option<Uuid>, _>("source_document_id").unwrap_or_default(),
            "source_document_name": row.try_get::<Option<String>, _>("source_document_name").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            "external_invoice_number": row.try_get::<Option<String>, _>("external_invoice_number").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
            "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
            "patient_name": if patient_name.is_empty() { None::<String> } else { Some(patient_name) },
        }));
    }

    let monthly_json = monthly
        .into_iter()
        .map(|(period, (income, expense))| {
            serde_json::json!({
                "period": period,
                "income_gross": decimal_to_string(income),
                "expense_gross": decimal_to_string(expense),
                "net_surplus": decimal_to_string(income - expense),
            })
        })
        .collect::<Vec<_>>();

    let available_currencies = match sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT currency FROM accounting_entries WHERE EXTRACT(YEAR FROM entry_date) = $1 AND ($2::uuid IS NULL OR patient_id = $2) ORDER BY currency"
    ).bind(year).bind(query.patient_id).fetch_all(&state.db).await {
        Ok(values) => values,
        Err(error) => {
            tracing::error!(error = %error, "load ledger currencies");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load ledger currencies");
        }
    };
    Json(serde_json::json!({
        "year": year,
        "currency": currency,
        "available_currencies": available_currencies,
        "summary": {
            "income_gross": decimal_to_string(income_gross),
            "expense_gross": decimal_to_string(expense_gross),
            "net_surplus": decimal_to_string(income_gross - expense_gross),
            "service_revenue_gross": decimal_to_string(service_revenue_gross),
            "cost_passthrough_revenue_gross": decimal_to_string(cost_passthrough_revenue_gross),
            "provider_expense_gross": decimal_to_string(provider_expense_gross),
        },
        "monthly": monthly_json,
        "entries": entries,
    }))
    .into_response()
}

async fn export_accounting_ledger(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AccountingLedgerQuery>,
) -> axum::response::Response {
    if !can_read_accounting_ledger(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let year = accounting_ledger_year(&query);
    let currency = query
        .currency
        .as_deref()
        .unwrap_or("EUR")
        .trim()
        .to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid currency");
    }
    if let Some(patient_id) = query.patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await
    {
        return resp;
    }
    let patient_shown =
        match crate::routes::patients::patient_not_denied_sql(&state, &auth, "ae.patient_id").await
        {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ae.entry_date, ae.direction, ae.category, ae.description,
                  ae.entry_kind, ae.metadata,
                  ae.amount_net, ae.amount_vat, ae.amount_gross, ae.currency,
                  i.invoice_number, ei.external_invoice_number, o.order_number,
                  CASE WHEN {patient_shown} THEN p.patient_id END AS patient_pid,
                  CASE WHEN {patient_shown} THEN p.first_name END AS first_name,
                  CASE WHEN {patient_shown} THEN p.last_name END AS last_name,
                  CASE WHEN {patient_shown} THEN rcpt.value ->> 'name' END AS recipient_name
           FROM accounting_entries ae
           LEFT JOIN invoices i ON i.id = ae.source_invoice_id
           LEFT JOIN LATERAL (
               SELECT COALESCE(i.recipient_snapshot, invoice_recipient_resolve(
                   i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
                   i.payer_contact_name, i.payer_contact_email,
                   i.payer_address_street, i.payer_address_zip, i.payer_address_city,
                   i.payer_address_country, i.payer_address_supplement,
                   i.recipient_provider_id, i.recipient_provider_doctor_id,
                   i.recipient_entity_type, i.recipient_entity_id,
                   i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference)) AS value
               WHERE i.id IS NOT NULL
           ) rcpt ON true
           LEFT JOIN external_invoices ei ON ei.id = ae.source_external_invoice_id
           LEFT JOIN orders o ON o.id = ae.order_id
           LEFT JOIN patients p ON p.id = ae.patient_id
           WHERE EXTRACT(YEAR FROM ae.entry_date) = $1
             AND ($2::uuid IS NULL OR ae.patient_id = $2)
             AND ae.currency = $3
           ORDER BY ae.entry_date DESC, ae.created_at DESC"#
    )))
    .bind(year)
    .bind(query.patient_id)
    .bind(&currency)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, year, "export accounting ledger");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to export accounting ledger",
            );
        }
    };

    // German bookkeeping export: German column names and booking terms,
    // DD.MM.YYYY, decimal commas and `;` (German Excel opens it as is); a
    // credit transfer is a non-cash "Guthabenumbuchung", never a refund (QA
    // D3-05). The UTF-8 BOM keeps umlauts readable in Excel.
    let mut csv = String::from(
        "\u{feff}Buchungsdatum;Buchungsart;Zahlungswirksam;Einnahme/Ausgabe;Kategorie;Buchungstext;Rechnung;Gegenrechnung;Eingangsrechnung;Auftrag;Patientennummer;Patient;Netto;USt.;Brutto;Währung;Rechnungsempfänger\n",
    );

    for row in rows {
        let text = |column: &str| {
            row.try_get::<Option<String>, _>(column)
                .unwrap_or_default()
                .unwrap_or_default()
        };
        let patient_name = [text("first_name"), text("last_name")]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let entry_date: NaiveDate = row
            .try_get("entry_date")
            .unwrap_or_else(|_| crate::app_time::today());
        let amount_net: Decimal = row.try_get("amount_net").unwrap_or(Decimal::ZERO);
        let amount_vat: Decimal = row.try_get("amount_vat").unwrap_or(Decimal::ZERO);
        let amount_gross: Decimal = row.try_get("amount_gross").unwrap_or(Decimal::ZERO);
        let entry_kind = row.try_get::<String, _>("entry_kind").unwrap_or_default();
        let description = row.try_get::<String, _>("description").unwrap_or_default();
        let metadata = row
            .try_get::<Option<Value>, _>("metadata")
            .unwrap_or_default()
            .unwrap_or(Value::Null);
        let invoice_number = text("invoice_number");
        let external_invoice_number = text("external_invoice_number");
        let entry = ledger_text::LedgerEntry {
            entry_kind: &entry_kind,
            description: &description,
            metadata: &metadata,
            invoice_number: Some(invoice_number.as_str()).filter(|value| !value.is_empty()),
            external_invoice_number: Some(external_invoice_number.as_str())
                .filter(|value| !value.is_empty()),
        };
        let booking = ledger_text::german_booking(&entry);
        let counter_invoice = if ledger_text::is_credit_transfer(&entry) {
            metadata
                .get("payment_reference")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };

        let line = [
            ledger_text::german_date(entry_date),
            booking.kind,
            if ledger_text::is_cash_effective(&entry) {
                "ja".to_string()
            } else {
                "nein".to_string()
            },
            ledger_text::german_direction(
                &row.try_get::<String, _>("direction").unwrap_or_default(),
            )
            .to_string(),
            ledger_text::german_category(&row.try_get::<String, _>("category").unwrap_or_default()),
            booking.text,
            invoice_number,
            counter_invoice,
            external_invoice_number,
            text("order_number"),
            text("patient_pid"),
            patient_name,
            ledger_text::german_amount(amount_net),
            ledger_text::german_amount(amount_vat),
            ledger_text::german_amount(amount_gross),
            row.try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            text("recipient_name"),
        ]
        .iter()
        .map(|field| ledger_text::csv_field(field))
        .collect::<Vec<_>>()
        .join(";");
        csv.push_str(&line);
        csv.push('\n');
    }

    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                &format!("attachment; filename=\"accounting-ledger-{year}.csv\""),
            ),
        ],
        csv,
    )
        .into_response()
}

async fn list_invoices(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListInvoicesQuery>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(ref status) = query.status
        && !is_valid_invoice_status_filter(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice status");
    }
    if let Some(ref invoice_type) = query.invoice_type
        && !is_valid_invoice_type(invoice_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice type");
    }
    let scope_filter = match query.scope.as_deref().map(str::trim) {
        None | Some("") | Some("all") => None,
        Some("patient") => Some("patient"),
        Some("counterparty") => Some("counterparty"),
        Some(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice scope"),
    };
    let page = match normalize_invoice_list_page(query.page) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let per_page = match normalize_invoice_list_per_page(query.per_page) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let overdue_filter = query.status.as_deref() == Some("overdue");
    let advance_covered_filter = query.status.as_deref() == Some(INVOICE_FILTER_ADVANCE_COVERED);

    match sqlx::query(
        r#"SELECT i.id, i.invoice_scope, i.quote_id, i.order_id, i.patient_id, i.invoice_number, i.invoice_type,
                  i.status, i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.paid_amount, i.credited_amount, i.prepayment_applied_amount, i.paid_at, i.created_at, i.updated_at,
                  i.released_at,
                  i.portal_visible, i.hide_amounts_from_patient, i.line_items_visible_to_patient,
                  i.pdf_visible_to_patient, i.payer_contact_name, i.payer_contact_relationship,
                  i.recipient_provider_id, i.recipient_provider_doctor_id,
                  i.recipient_entity_type, i.recipient_entity_id,
                  i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference,
                  i.recipient_language, i.line_items,
                  rcpt.value ->> 'name' AS recipient_name,
                  COALESCE((rcpt.value ->> 'is_payer')::boolean, false) AS recipient_is_payer,
                  rcpt.value ->> 'kind' AS recipient_kind,
                  rcpt.value ->> 'entity_type' AS resolved_entity_type,
                  o.order_number, i.currency, q.quote_number, p.first_name, p.last_name, p.patient_id AS patient_pid,
                  block.reason AS dunning_block_reason, block.blocked_at AS dunning_blocked_at,
                  i.related_order_id, related_order.order_number AS related_order_number
           FROM invoices i
           LEFT JOIN invoice_dunning_blocks block
             ON block.invoice_id = i.id AND block.cleared_at IS NULL
           LEFT JOIN orders related_order ON related_order.id = i.related_order_id
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN providers rprov ON rprov.id = i.recipient_provider_id
           LEFT JOIN provider_doctors rdoc ON rdoc.id = i.recipient_provider_doctor_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           CROSS JOIN LATERAL (
               SELECT COALESCE(i.recipient_snapshot, invoice_recipient_resolve(
                   i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
                   i.payer_contact_name, i.payer_contact_email,
                   i.payer_address_street, i.payer_address_zip, i.payer_address_city,
                   i.payer_address_country, i.payer_address_supplement,
                   i.recipient_provider_id, i.recipient_provider_doctor_id,
                   i.recipient_entity_type, i.recipient_entity_id,
                   i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference)) AS value
           ) rcpt
           WHERE ($1::text IS NULL
                   OR de_normalize(concat_ws(' ',
                        i.invoice_number, o.order_number, related_order.order_number,
                        i.currency, q.quote_number,
                        p.patient_id, p.first_name, p.last_name,
                        p.email, p.phone_primary, p.phone_secondary,
                        rprov.name, rprov.legal_name, rdoc.name, rdoc.display_name,
                        i.payer_contact_name, i.payer_contact_email, i.payer_contact_phone,
                        i.payer_vat_id, i.payer_buyer_reference,
                        rcpt.value ->> 'name', rcpt.value ->> 'email'
                      )) LIKE de_normalize($1)
                   -- The numbers of its credit notes (CN-, CNR-) and its
                   -- cancellation document (STORNO-) find the invoice (QA T5-28).
                   OR EXISTS (
                       SELECT 1 FROM invoice_credit_note_transactions credit
                       WHERE credit.invoice_id = i.id
                         AND de_normalize(credit.document_number) LIKE de_normalize($1))
                   OR EXISTS (
                       SELECT 1 FROM invoice_storno_documents storno
                       WHERE storno.invoice_id = i.id
                         AND de_normalize(storno.document_number) LIKE de_normalize($1))
                   OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                       AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%'))
             AND ($2::uuid IS NULL OR i.patient_id = $2)
             AND ($3::uuid IS NULL OR i.order_id = $3
                  OR ($10::bool IS TRUE
                      AND i.order_id IS NULL
                      AND EXISTS (
                          SELECT 1 FROM orders lined_order
                          WHERE lined_order.id = $3
                            AND i.patient_id = lined_order.patient_id
                            AND UPPER(i.currency) = UPPER(lined_order.currency))
                      AND EXISTS (
                          SELECT 1
                          FROM jsonb_array_elements(
                              CASE WHEN jsonb_typeof(i.line_items) = 'array'
                                   THEN i.line_items ELSE '[]'::jsonb END) AS line(value)
                          WHERE line.value ->> 'source_order_id' = $3::text)))
             AND ($4::uuid IS NULL OR i.quote_id = $4)
             AND ($5::text IS NULL
                  OR invoice_display_status(i.status, i.total_gross, i.credited_amount) = $5
                  OR ($5::text = 'advance_covered'
                      AND i.invoice_type <> 'advance'
                      AND i.status IN ('sent', 'partially_paid', 'overdue')))
             AND ($6::text IS NULL OR i.invoice_type = $6)
             -- A deleted draft (cancelled before its release, see `drafts`)
             -- is left out unless cancelled invoices are asked for.
             AND (i.status <> 'cancelled' OR i.released_at IS NOT NULL
                  OR $5::text = 'cancelled')
             -- The rule of `invoices_30d` in stats.rs (load_billing_kpis).
             AND ($7::int IS NULL
                  OR (i.created_at >= now() - make_interval(days => $7::int)
                      AND i.status NOT IN ('draft', 'cancelled')))
             -- The rule of `open_advance_requests` in company_financials.rs.
             AND ($8::bool IS NOT TRUE
                  OR (i.status IN ('sent', 'partially_paid', 'overdue')
                      AND i.total_gross - i.credited_amount - i.paid_amount > 0))
             AND ($9::text IS NULL OR i.invoice_scope = $9)
           ORDER BY i.issued_at DESC, i.created_at DESC"#,
    )
    .bind(query.search.as_ref().map(|value| format!("%{}%", value.trim())))
    .bind(query.patient_id)
    .bind(query.order_id)
    .bind(query.quote_id)
    .bind(query.status)
    .bind(query.invoice_type)
    .bind(query.created_within_days.map(|days| days.clamp(1, 3660)))
    .bind(query.open)
    .bind(scope_filter)
    .bind(query.order_lines)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::new();
            for row in rows {
                let patient_id = row
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .unwrap_or_default();
                match can_access_invoice(&state, &auth, patient_id).await {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(resp) => return resp,
                }

                let total_gross = row
                    .try_get::<Decimal, _>("total_gross")
                    .unwrap_or(Decimal::ZERO);
                let paid_amount = row
                    .try_get::<Decimal, _>("paid_amount")
                    .unwrap_or(Decimal::ZERO);
                let credited_amount = row
                    .try_get::<Decimal, _>("credited_amount")
                    .unwrap_or(Decimal::ZERO);
                let prepayment_applied_amount = row
                    .try_get::<Decimal, _>("prepayment_applied_amount")
                    .unwrap_or(Decimal::ZERO);
                let patient_name_opt = patient_id.map(|_| {
                    format!(
                        "{} {}",
                        row.try_get::<Option<String>, _>("first_name")
                            .unwrap_or_default()
                            .unwrap_or_default(),
                        row.try_get::<Option<String>, _>("last_name")
                            .unwrap_or_default()
                            .unwrap_or_default()
                    )
                    .trim()
                    .to_string()
                });
                let patient_pid_opt = row
                    .try_get::<Option<String>, _>("patient_pid")
                    .unwrap_or_default();

                let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
                let line_items = row
                    .try_get::<Value, _>("line_items")
                    .unwrap_or_else(|_| Value::Array(Vec::new()));
                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "invoice_scope": row.try_get::<String, _>("invoice_scope").unwrap_or_else(|_| "patient".to_string()),
                    "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
                    "quote_number": row
                        .try_get::<Option<String>, _>("quote_number")
                        .unwrap_or_default()
                        .filter(|_| invoice_bills_quote(&invoice_type, &line_items)),
                    "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                    "related_order_id": row.try_get::<Option<Uuid>, _>("related_order_id").unwrap_or_default(),
                    "related_order_number": row.try_get::<Option<String>, _>("related_order_number").unwrap_or_default(),
                    "patient_id": patient_id,
                    "patient_name": patient_name_opt,
                    "patient_pid": patient_pid_opt,
                    "recipient_provider_id": row.try_get::<Option<Uuid>, _>("recipient_provider_id").unwrap_or_default(),
                    "recipient_provider_doctor_id": row.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id").unwrap_or_default(),
                    "recipient_entity_type": row.try_get::<Option<String>, _>("recipient_entity_type").unwrap_or_default(),
                    "recipient_entity_id": row.try_get::<Option<Uuid>, _>("recipient_entity_id").unwrap_or_default(),
                    "payer_vat_id": row.try_get::<Option<String>, _>("payer_vat_id").unwrap_or_default(),
                    "payer_tax_number": row.try_get::<Option<String>, _>("payer_tax_number").unwrap_or_default(),
                    "payer_buyer_reference": row.try_get::<Option<String>, _>("payer_buyer_reference").unwrap_or_default(),
                    "recipient_language": row.try_get::<Option<String>, _>("recipient_language").unwrap_or_default(),
                    "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
                    "released_at": row.try_get::<Option<DateTime<Utc>>, _>("released_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "invoice_type": invoice_type,
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "display_status": invoice_display_status(&row.try_get::<String, _>("status").unwrap_or_default(), total_gross, credited_amount),
                    "dunning_block": row.try_get::<Option<String>, _>("dunning_block_reason").unwrap_or_default().map(|reason| json!({
                        "reason": reason,
                        "blocked_at": row.try_get::<Option<DateTime<Utc>>, _>("dunning_blocked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    })),
                    "issued_at": row.try_get::<DateTime<Utc>, _>("issued_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|v| v.to_string()),
                    "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                    "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                    "total_gross": decimal_to_string(total_gross),
                    "credited_amount": decimal_to_string(credited_amount),
                    "adjusted_total_gross": decimal_to_string((total_gross - credited_amount).max(Decimal::ZERO)),
                    "paid_amount": decimal_to_string(paid_amount),
                    "prepayment_applied_amount": decimal_to_string(prepayment_applied_amount),
                    "balance_due": decimal_to_string(invoice_balance_due(&row.try_get::<String, _>("status").unwrap_or_default(), total_gross, credited_amount, paid_amount, prepayment_applied_amount)),
                    "credit_balance": decimal_to_string((paid_amount + prepayment_applied_amount - (total_gross - credited_amount)).max(Decimal::ZERO)),
                    "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(true),
                    "hide_amounts_from_patient": row.try_get::<bool, _>("hide_amounts_from_patient").unwrap_or(false),
                    "line_items_visible_to_patient": row.try_get::<bool, _>("line_items_visible_to_patient").unwrap_or(true),
                    "pdf_visible_to_patient": row.try_get::<bool, _>("pdf_visible_to_patient").unwrap_or(true),
                    "portal_visibility": row_invoice_portal_visibility(&row),
                    "payer": {
                        "contact_name": row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
                        "contact_relationship": row.try_get::<Option<String>, _>("payer_contact_relationship").unwrap_or_default(),
                    },
                    // Rechnungsempfänger as printed: a relative, another
                    // patient, a clinic/doctor, or a contact.
                    "recipient": {
                        "name": row.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
                        "is_payer": row.try_get::<bool, _>("recipient_is_payer").unwrap_or(false),
                        "kind": row.try_get::<Option<String>, _>("recipient_kind").unwrap_or_default(),
                        "entity_type": row.try_get::<Option<String>, _>("resolved_entity_type").unwrap_or_default(),
                    },
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                }));
            }
            // An invoice a credit balance or a paid advance covers asks for
            // nothing: the overdue list follows the statement's "to pay", as
            // the reminder does (QA 2026-11-01, R4-1).
            if overdue_filter {
                let ids = items
                    .iter()
                    .filter_map(|item| item["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
                    .collect::<Vec<_>>();
                let to_pay = match advance_application::invoice_amounts_to_pay(&state.db, &ids)
                    .await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, "load overdue invoice amounts to pay");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices");
                    }
                };
                items.retain(|item| {
                    item["id"]
                        .as_str()
                        .and_then(|id| Uuid::parse_str(id).ok())
                        .and_then(|id| to_pay.get(&id))
                        .is_none_or(|amount| *amount > Decimal::ZERO)
                });
            }
            if advance_covered_filter {
                let ids = items
                    .iter()
                    .filter_map(|item| item["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
                    .collect::<Vec<_>>();
                let shares = match advance_application::advance_credit_shares(&state.db, &ids)
                    .await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, "load invoices covered by advances");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices");
                    }
                };
                items.retain(|item| {
                    let share = item["id"]
                        .as_str()
                        .and_then(|id| Uuid::parse_str(id).ok())
                        .and_then(|id| shares.get(&id).copied())
                        .unwrap_or(Decimal::ZERO);
                    let balance = item["balance_due"]
                        .as_str()
                        .and_then(|value| Decimal::from_str(value).ok())
                        .unwrap_or(Decimal::ZERO);
                    share > Decimal::ZERO && balance > Decimal::ZERO && share >= balance
                });
            }
            let total = items.len();
            let total_pages = total.div_ceil(per_page).max(1);
            let page = page.min(total_pages);
            let offset = (page - 1) * per_page;
            let mut items = items
                .into_iter()
                .skip(offset)
                .take(per_page)
                .collect::<Vec<_>>();
            // "To pay" net of the order's paid advances not applied yet.
            let open_ids = items
                .iter()
                .filter(|item| {
                    item["invoice_type"] != "advance"
                        && item["balance_due"]
                            .as_str()
                            .and_then(|value| Decimal::from_str(value).ok())
                            .is_some_and(|value| value > Decimal::ZERO)
                })
                .filter_map(|item| item["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
                .collect::<Vec<_>>();
            let shares = match advance_application::advance_credit_shares(&state.db, &open_ids)
                .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, "load invoice advance credit");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices");
                }
            };
            for item in &mut items {
                let share = item["id"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                    .and_then(|id| shares.get(&id).copied())
                    .unwrap_or(Decimal::ZERO);
                let balance = item["balance_due"]
                    .as_str()
                    .and_then(|value| Decimal::from_str(value).ok())
                    .unwrap_or(Decimal::ZERO);
                if let Some(map) = item.as_object_mut() {
                    map.insert(
                        "advance_credit_available".to_string(),
                        json!(decimal_to_string(share)),
                    );
                    map.insert(
                        "amount_to_pay".to_string(),
                        json!(decimal_to_string((balance - share).max(Decimal::ZERO))),
                    );
                }
            }

            Json(json!({
                "items": items,
                "page": page,
                "per_page": per_page,
                "total": total,
                "total_pages": total_pages,
            }))
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list invoices");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices")
        }
    }
}

async fn get_patient_billing_workspace(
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

    let payload = sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object(
            'patient_id', patient.id,
            'patient_pid', patient.patient_id,
            'patient_name', CONCAT_WS(' ', patient.first_name, patient.last_name),
            'orders', COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'id', patient_order.id,
                    'order_number', patient_order.order_number,
                    'status', patient_order.status,
                    'phase', patient_order.phase,
                    'currency', UPPER(patient_order.currency),
                    'package_coverage_status', patient_order.package_coverage_status,
                    'cancellation_reason', patient_order.cancellation_reason,
                    'termination_settlement', (
                        SELECT jsonb_build_object(
                            'id', settlement.id,
                            'status', settlement.status,
                            'terminated_at', settlement.terminated_at,
                            'accrued_gross', settlement.accrued_gross::text,
                            'balance_gross', settlement.balance_gross::text,
                            'uninvoiced_gross', settlement.uninvoiced_gross::text,
                            'final_invoice_id', settlement.final_invoice_id
                        )
                        FROM order_termination_settlements settlement
                        WHERE settlement.order_id = patient_order.id
                    ),
                    'services', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object(
                            'id', service.id,
                            'status', service.status,
                            -- A transit line and re-billed receipts may bill the
                            -- same costs; the tab warns (owner 2026-11-12, C-2).
                            'is_cost_passthrough', service.is_cost_passthrough,
                            'name', COALESCE(service.agency_service_name_snapshot, service.description)
                        ) ORDER BY service.created_at, service.id)
                        FROM order_leistungen service
                        WHERE service.order_id = patient_order.id
                    ), '[]'::jsonb),
                    'updated_at', patient_order.updated_at
                ) ORDER BY
                    CASE patient_order.status WHEN 'active' THEN 0 WHEN 'paused' THEN 1
                         WHEN 'completed' THEN 2 ELSE 3 END,
                    patient_order.updated_at DESC)
                FROM orders patient_order
                WHERE patient_order.patient_id = patient.id
                  AND (
                      patient_order.status <> 'cancelled'
                      -- Orders stopped by contract termination stay billable
                      -- until their final settlement is closed.
                      OR EXISTS (
                          SELECT 1 FROM order_termination_settlements open_settlement
                          WHERE open_settlement.order_id = patient_order.id
                            AND open_settlement.status = 'open'
                      )
                  )
            ), '[]'::jsonb),
            'expenses', COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'id', external.id,
                    'external_invoice_number', external.external_invoice_number,
                    -- A Concierge receipt names the vendor the concierge
                    -- entered, as the expense review does, not the service's
                    -- partner (QA 2026-11-16 B-3).
                    'provider_name', COALESCE(
                        (SELECT NULLIF(BTRIM(receipt_vendor.vendor_name), '')
                         FROM concierge_expense_submissions receipt_vendor
                         WHERE receipt_vendor.id = external.source_concierge_expense_id),
                        NULLIF(BTRIM(provider.name), ''),
                        external.supplier_name),
                    'invoice_date', external.invoice_date,
                    'status', external.status,
                    'paid_by', external.paid_by,
                    'currency', UPPER(external.currency),
                    'amount_gross', external.amount_gross::text,
                    'company_paid_gross', settlement.company_paid_gross::text,
                    'remaining_provider_liability_gross', settlement.remaining_provider_liability_gross::text,
                    'patient_receivable_gross', receivable.patient_receivable_gross::text,
                    'allocated_receivable_gross', receivable.allocated_receivable_gross::text,
                    'remaining_receivable_gross', receivable.remaining_receivable_gross::text,
                    'order_service_billed', receivable.order_service_billed,
                    -- Parts GMED bears instead of re-billing (rebilling_waivers).
                    'waived_receivable_gross', receivable.waived_receivable_gross::text,
                    'rebilling_waivers', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object(
                            'id', waiver.id,
                            'amount_gross', waiver.amount_gross::text,
                            'reason', waiver.reason,
                            'created_at', waiver.created_at,
                            'created_by_name', creator.name,
                            'reversed_at', waiver.reversed_at,
                            'reversal_reason', waiver.reversal_reason
                        ) ORDER BY waiver.created_at, waiver.id)
                        FROM external_invoice_rebilling_waivers waiver
                        LEFT JOIN users creator ON creator.id = waiver.created_by
                        WHERE waiver.external_invoice_id = external.id
                    ), '[]'::jsonb),
                    'source_order_id', external.order_id,
                    'source_order_number', source_order.order_number,
                    -- The order the cost belongs to: its own, else the order of
                    -- the Concierge service of the receipt (QA 2026-11-12 C-1).
                    'proposed_order_id', COALESCE(external.order_id, concierge_link.order_id),
                    'concierge_receipt', external.source_concierge_expense_id IS NOT NULL,
                    -- The default text of its re-billing line, as the patient
                    -- invoice names it unless Billing writes its own
                    -- (QA 2026-12-08 T7-06).
                    'line_description', COALESCE(
                        (SELECT COALESCE(
                                    NULLIF(BTRIM(receipt_text_service.title), ''),
                                    NULLIF(BTRIM(receipt_text_task_service.title), ''),
                                    NULLIF(BTRIM(receipt_text_task.title), '')
                                )
                         FROM concierge_expense_submissions receipt_text
                         LEFT JOIN concierge_services receipt_text_service
                           ON receipt_text_service.id = receipt_text.concierge_service_id
                         LEFT JOIN tasks receipt_text_task
                           ON receipt_text_task.id = receipt_text.task_id
                         LEFT JOIN concierge_services receipt_text_task_service
                           ON receipt_text_task_service.id = receipt_text_task.concierge_service_id
                         WHERE receipt_text.id = external.source_concierge_expense_id),
                        COALESCE(NULLIF(BTRIM(provider.name), ''), external.supplier_name, 'Provider')
                            || ' · ' || COALESCE(external.external_invoice_number, '')
                    ),
                    -- One billing path per concierge cost (QA D-02): the
                    -- receipt's service, and the live invoice that bills it
                    -- at its sale price.
                    'concierge_service_id', concierge_sale.service_id,
                    'concierge_sale_billed', receivable.concierge_sale_billed,
                    'concierge_sale_invoice_id', concierge_sale.invoice_id,
                    'concierge_sale_invoice_number', concierge_sale.invoice_number,
                    -- A closed settlement keeps its waivers (rebilling_waivers).
                    'settlement_closed', EXISTS (
                        SELECT 1 FROM order_termination_settlements closed_settlement
                        WHERE closed_settlement.order_id = external.order_id
                          AND closed_settlement.status = 'settled'
                    ),
                    'latest_patient_invoice_id', allocation_summary.latest_invoice_id,
                    'latest_patient_invoice_number', allocation_summary.latest_invoice_number,
                    'latest_patient_invoice_status', allocation_summary.latest_invoice_status,
                    'billable', external.status = 'paid'
                        AND external.paid_by = 'agency'
                        AND settlement.remaining_provider_liability_gross = 0
                        AND receivable.remaining_receivable_gross > 0
                ) ORDER BY external.invoice_date DESC NULLS LAST, external.created_at DESC)
                FROM external_invoices external
                LEFT JOIN providers provider ON provider.id = external.provider_id
                LEFT JOIN orders source_order ON source_order.id = external.order_id
                JOIN external_invoice_provider_settlement_balances settlement
                  ON settlement.external_invoice_id = external.id
                JOIN external_invoice_receivable_balances receivable
                  ON receivable.external_invoice_id = external.id
                LEFT JOIN LATERAL (
                    SELECT invoice.id AS latest_invoice_id,
                           invoice.invoice_number AS latest_invoice_number,
                           invoice.status AS latest_invoice_status
                    FROM external_invoice_patient_invoice_allocations allocation
                    JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
                    WHERE allocation.external_invoice_id = external.id
                      AND allocation.reversed_at IS NULL
                      AND invoice.status <> 'cancelled'
                    ORDER BY allocation.created_at DESC
                    LIMIT 1
                ) allocation_summary ON true
                LEFT JOIN LATERAL (
                    SELECT COALESCE(
                               linked_service.order_id,
                               service_appointment.order_id,
                               linked_task.order_id,
                               task_appointment.order_id
                           ) AS order_id
                    FROM concierge_expense_submissions receipt
                    LEFT JOIN tasks linked_task ON linked_task.id = receipt.task_id
                    LEFT JOIN concierge_services linked_service
                      ON linked_service.id = COALESCE(receipt.concierge_service_id, linked_task.concierge_service_id)
                    LEFT JOIN appointments service_appointment
                      ON service_appointment.id = linked_service.appointment_id
                    LEFT JOIN appointments task_appointment
                      ON task_appointment.id = linked_task.appointment_id
                    WHERE receipt.id = external.source_concierge_expense_id
                ) concierge_link ON true
                LEFT JOIN LATERAL (
                    SELECT receipt_service.concierge_service_id AS service_id,
                           sale.invoice_id, sale.invoice_number
                    FROM concierge_receipt_services receipt_service
                    LEFT JOIN LATERAL (
                        SELECT invoice.id AS invoice_id, invoice.invoice_number
                        FROM invoice_concierge_service_lines link
                        JOIN invoices invoice ON invoice.id = link.invoice_id
                        WHERE link.concierge_service_id = receipt_service.concierge_service_id
                          AND invoice.status <> 'cancelled'
                          AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                        ORDER BY link.created_at DESC
                        LIMIT 1
                    ) sale ON true
                    WHERE receipt_service.external_invoice_id = external.id
                ) concierge_sale ON true
                WHERE external.patient_id = patient.id
                  AND external.invoice_scope = 'patient_order'
                  AND external.status <> 'cancelled'
            ), '[]'::jsonb),
            -- Ready concierge services billed at their sale price (F-C8):
            -- net quantity × unit price, VAT of the default tax profile. A
            -- service without a price, or one a live draft already bills, is
            -- listed but not billable.
            'concierge_vat_rate', (
                SELECT profile.vat_rate::text
                FROM tax_profiles profile
                WHERE profile.is_default AND profile.is_active
                  AND profile.valid_from <= CURRENT_DATE
                  AND (profile.valid_to IS NULL OR profile.valid_to >= CURRENT_DATE)
                ORDER BY profile.valid_from DESC
                LIMIT 1
            ),
            'concierge_services', COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'id', service.id,
                    'title', service.title,
                    'service_kind', service.service_kind,
                    'order_id', COALESCE(service.order_id, appointment.order_id),
                    'order_number', service_order.order_number,
                    'service_date', COALESCE(service.starts_at, service.completed_at),
                    'currency', UPPER(service.currency),
                    'quantity', service.quantity::text,
                    'unit_price', service.unit_price::text,
                    'sale_price_net', CASE WHEN service.unit_price > 0 AND service.quantity > 0
                        THEN ROUND(service.quantity * service.unit_price, 2)::text END,
                    'invoice_id', reservation.invoice_id,
                    'invoice_number', reservation.invoice_number,
                    -- Receipts of the service, and the live invoice that
                    -- re-bills one of them (one billing path, QA D-02).
                    'receipt_external_invoice_ids', COALESCE((
                        SELECT jsonb_agg(receipt_service.external_invoice_id)
                        FROM concierge_receipt_services receipt_service
                        JOIN external_invoices receipt_external
                          ON receipt_external.id = receipt_service.external_invoice_id
                         AND receipt_external.status <> 'cancelled'
                        WHERE receipt_service.concierge_service_id = service.id
                    ), '[]'::jsonb),
                    'receipt_invoice_id', receipt_rebilling.invoice_id,
                    'receipt_invoice_number', receipt_rebilling.invoice_number,
                    'billable', COALESCE(service.unit_price > 0 AND service.quantity > 0, FALSE)
                        AND reservation.invoice_id IS NULL
                        AND receipt_rebilling.invoice_id IS NULL
                ) ORDER BY COALESCE(service.starts_at, service.completed_at, service.created_at), service.id)
                FROM concierge_services service
                LEFT JOIN appointments appointment ON appointment.id = service.appointment_id
                LEFT JOIN orders service_order
                  ON service_order.id = COALESCE(service.order_id, appointment.order_id)
                LEFT JOIN LATERAL (
                    SELECT invoice.id AS invoice_id, invoice.invoice_number
                    FROM invoice_concierge_service_lines link
                    JOIN invoices invoice ON invoice.id = link.invoice_id
                    WHERE link.concierge_service_id = service.id
                      AND invoice.status <> 'cancelled'
                      AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                    ORDER BY link.created_at DESC
                    LIMIT 1
                ) reservation ON true
                LEFT JOIN LATERAL (
                    SELECT invoice.id AS invoice_id, invoice.invoice_number
                    FROM concierge_receipt_services receipt_service
                    JOIN external_invoices receipt_external
                      ON receipt_external.id = receipt_service.external_invoice_id
                     AND receipt_external.status <> 'cancelled'
                    JOIN external_invoice_patient_invoice_allocations allocation
                      ON allocation.external_invoice_id = receipt_service.external_invoice_id
                     AND allocation.reversed_at IS NULL
                    JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
                    WHERE receipt_service.concierge_service_id = service.id
                      AND invoice.status <> 'cancelled'
                      AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                    ORDER BY allocation.created_at DESC
                    LIMIT 1
                ) receipt_rebilling ON true
                WHERE service.patient_id = patient.id
                  AND service.billing_status = 'ready'
                  AND service.status <> 'cancelled'
            ), '[]'::jsonb)
        )
        FROM patients patient
        WHERE patient.id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await;

    match payload {
        Ok(Some(mut value)) => {
            let open_services_sql = format!(
                r#"SELECT line.id,
                          line.order_id,
                          linked_order.order_number,
                          linked_order.status AS order_status,
                          line.status,
                          line.description,
                          COALESCE(
                              NULLIF(BTRIM(line.agency_service_name_snapshot), ''),
                              catalog.service_name,
                              line.description
                          ) AS name,
                          COALESCE(
                              line.agency_service_unit_label_snapshot,
                              catalog.unit_label
                          ) AS unit,
                          line.service_date,
                          line.service_date_to,
                          line.delivered_at,
                          line.quantity,
                          COALESCE(line.unit_price_snapshot, line.unit_price) AS unit_price,
                          COALESCE(
                              CASE WHEN line.tax_profile_id IS NOT NULL THEN profile.vat_rate END,
                              line.vat_rate_snapshot,
                              line.vat_rate
                          ) AS vat_rate,
                          line.discount_percent,
                          UPPER(COALESCE(line.currency_snapshot, line.currency)) AS currency,
                          line.is_cost_passthrough,
                          line.outlay_kind,
                          line.invoice_note,
                          performer.name AS performed_by_name,
                          {billed} AS on_invoice,
                          {billed_quantity} AS billed_quantity
                   FROM order_leistungen line
                   JOIN orders linked_order ON linked_order.id = line.order_id
                   LEFT JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
                   LEFT JOIN tax_profiles profile ON profile.id = line.tax_profile_id
                   LEFT JOIN users performer ON performer.id = line.performed_by
                   WHERE linked_order.patient_id = $1
                     AND linked_order.status <> 'cancelled'
                     AND line.billing_waived_at IS NULL
                     AND COALESCE(line.patient_billable, true)
                     AND line.quantity > 0
                     AND NOT {billed}
                     AND (
                         line.status IN ('delivered', 'approved')
                         OR (
                             line.status = 'invoiced'
                             AND EXISTS (
                                 SELECT 1 FROM invoices credited
                                 WHERE (credited.order_id = line.order_id
                                        OR credited.patient_id = line.patient_id)
                                   AND credited.status <> 'cancelled'
                                   AND credited.total_gross > 0
                                   AND credited.credited_amount >= credited.total_gross
                                   AND (
                                       EXISTS (
                                           SELECT 1 FROM invoice_order_line_allocations allocation
                                           WHERE allocation.invoice_id = credited.id
                                             AND allocation.order_leistung_id = line.id
                                       )
                                       OR credited.line_items @> jsonb_build_array(
                                           jsonb_build_object('source_order_leistung_id', line.id::text)
                                       )
                                   )
                             )
                         )
                     )
                   ORDER BY COALESCE(line.service_date, (line.delivered_at AT TIME ZONE 'Europe/Berlin')::date),
                            line.created_at, line.id"#,
                billed = crate::routes::orders::basket::LINE_BILLED_SQL,
                billed_quantity = crate::routes::orders::basket::LINE_BILLED_QUANTITY_SQL,
            );
            let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&open_services_sql))
                .bind(patient_id)
                .fetch_all(&state.db)
                .await
            {
                Ok(rows) => rows,
                Err(error) => {
                    tracing::error!(%error, %patient_id, "load patient billing open services");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load patient billing workspace",
                    );
                }
            };
            let mut open_services = Vec::with_capacity(rows.len());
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
                let on_invoice = row.try_get::<bool, _>("on_invoice").unwrap_or(false);
                let billed_quantity = row
                    .try_get::<Decimal, _>("billed_quantity")
                    .unwrap_or_default();
                let open = crate::routes::orders::basket::open_quantity(
                    quantity,
                    on_invoice,
                    billed_quantity,
                );
                if open <= Decimal::ZERO {
                    continue;
                }
                let amounts = crate::routes::orders::basket::line_amounts(
                    quantity,
                    unit_price,
                    vat_rate,
                    discount,
                    pass_through,
                );
                let open_amounts = crate::routes::orders::basket::line_amounts(
                    open,
                    unit_price,
                    vat_rate,
                    discount,
                    pass_through,
                );
                let service_date = row
                    .try_get::<Option<NaiveDate>, _>("service_date")
                    .unwrap_or_default()
                    .or_else(|| {
                        row.try_get::<Option<DateTime<Utc>>, _>("delivered_at")
                            .unwrap_or_default()
                            .map(crate::app_time::date_of)
                    });
                open_services.push(json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "order_status": row.try_get::<String, _>("order_status").unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "description": row.try_get::<String, _>("description").unwrap_or_default(),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "unit": row.try_get::<Option<String>, _>("unit").unwrap_or_default(),
                    "service_date": service_date.map(|day| day.to_string()),
                    "service_date_to": row
                        .try_get::<Option<NaiveDate>, _>("service_date_to")
                        .unwrap_or_default()
                        .map(|day| day.to_string()),
                    "quantity": money::money_string(quantity.round_commercial(2)),
                    "billed_quantity": money::money_string(billed_quantity.round_commercial(2)),
                    "open_quantity": money::money_string(open.round_commercial(2)),
                    "unit_price": money::money_string(unit_price),
                    "vat_rate": money::money_string(money::billed_vat_rate(pass_through, vat_rate)),
                    "discount_percent": money::money_string(discount),
                    "currency": row
                        .try_get::<String, _>("currency")
                        .unwrap_or_else(|_| "EUR".to_string()),
                    "net": money::money_string(amounts.net),
                    "vat": money::money_string(amounts.vat),
                    "gross": money::money_string(amounts.gross),
                    "open_gross": money::money_string(open_amounts.gross),
                    "is_cost_passthrough": pass_through,
                    "outlay_kind": row.try_get::<Option<String>, _>("outlay_kind").unwrap_or_default(),
                    "invoice_note": row.try_get::<Option<String>, _>("invoice_note").unwrap_or_default(),
                    "performed_by_name": row.try_get::<Option<String>, _>("performed_by_name").unwrap_or_default(),
                }));
            }
            if let Some(map) = value.as_object_mut() {
                map.insert("open_services".to_string(), Value::Array(open_services));
            }
            Json(value).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(error) => {
            tracing::error!(%error, %patient_id, "load patient billing workspace");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient billing workspace",
            )
        }
    }
}

/// Appends open delivered/approved `order_leistungen` across any non-cancelled
/// orders of `patient_id` directly to a quote-less patient invoice (including
/// consolidated orderless patient invoices with `order_id = None`). Locks each
/// selected service `FOR UPDATE` and returns the billed service IDs for
/// [`final_delivery::ensure_order_services_unbilled_tx`].
#[allow(clippy::too_many_arguments)]
async fn append_direct_order_services_tx(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    anchor_order_id: Option<Uuid>,
    invoice_type: &str,
    currency: &mut Option<String>,
    selections: &[final_delivery::OrderServiceSelection],
    line_items: &mut Vec<Value>,
    totals: &mut (Decimal, Decimal, Decimal),
) -> Result<Vec<Uuid>, axum::response::Response> {
    if selections.is_empty() {
        return Ok(Vec::new());
    }
    if !matches!(invoice_type, "final" | "interim") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient billing invoice type",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut parsed = Vec::with_capacity(selections.len());
    for selection in selections {
        if !seen.insert(selection.order_leistung_id) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice line was selected more than once",
            ));
        }
        let Some(quantity) = selection.quantity.parse_decimal() else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid invoice line quantity",
            ));
        };
        let quantity = quantity.round_commercial(2);
        if quantity < Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice line quantity must be greater than zero",
            ));
        }
        if quantity == Decimal::ZERO {
            continue;
        }
        parsed.push((selection, quantity));
    }
    if parsed.is_empty() {
        return Ok(Vec::new());
    }
    let mut lock_ids: Vec<Uuid> = parsed.iter().map(|(s, _)| s.order_leistung_id).collect();
    lock_ids.sort_unstable();
    let rows = sqlx::query(
        r#"SELECT service.id,
                  service.order_id,
                  ord.patient_id AS order_patient_id,
                  ord.status AS order_status,
                  service.status,
                  (service.delivered_at IS NOT NULL OR service.approved_at IS NOT NULL) AS delivery_recorded,
                  service.quantity,
                  service.agency_service_id,
                  service.description,
                  COALESCE(
                      NULLIF(BTRIM(service.agency_service_name_snapshot), ''),
                      catalog.service_name,
                      service.description
                  ) AS name,
                  COALESCE(
                      service.agency_service_unit_label_snapshot,
                      catalog.unit_label
                  ) AS unit,
                  COALESCE(service.unit_price_snapshot, service.unit_price) AS unit_price,
                  COALESCE(service.vat_rate_snapshot, service.vat_rate) AS vat_rate,
                  service.discount_percent,
                  service.is_cost_passthrough,
                  service.tax_profile_id,
                  profile.vat_category,
                  profile.vat_rate AS tax_profile_vat_rate,
                  service.billing_waived_at IS NOT NULL AS waived,
                  COALESCE(service.patient_billable, true) AS patient_billable,
                  service.invoice_note,
                  UPPER(COALESCE(service.currency_snapshot, service.currency)) AS currency
           FROM order_leistungen service
           JOIN orders ord ON ord.id = service.order_id
           LEFT JOIN agency_service_catalog catalog ON catalog.id = service.agency_service_id
           LEFT JOIN tax_profiles profile ON profile.id = service.tax_profile_id
           WHERE service.id = ANY($1)
           ORDER BY service.id
           FOR UPDATE OF service"#,
    )
    .bind(&lock_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, %patient_id, "lock patient billing order services");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create invoice")
    })?;
    let by_id: BTreeMap<Uuid, sqlx::postgres::PgRow> = rows
        .into_iter()
        .map(|row| (row.try_get::<Uuid, _>("id").unwrap_or_default(), row))
        .collect();

    let mut billed = Vec::with_capacity(parsed.len());
    for (selection, quantity) in parsed {
        let Some(row) = by_id.get(&selection.order_leistung_id) else {
            return Err(coded_err(
                StatusCode::CONFLICT,
                final_delivery::ORDER_SERVICE_NOT_BILLABLE,
                "The service is not a delivered, unbilled service of this patient",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        };
        let order_patient_id = row
            .try_get::<Uuid, _>("order_patient_id")
            .unwrap_or_default();
        let service_order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
        let order_status = row.try_get::<String, _>("order_status").unwrap_or_default();
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let waived = row.try_get::<bool, _>("waived").unwrap_or(false);
        let patient_billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
        if order_patient_id != patient_id
            || anchor_order_id.is_some_and(|anchor| anchor != service_order_id)
            || order_status == "cancelled"
            || waived
            || !matches!(status.as_str(), "delivered" | "approved" | "invoiced")
        {
            return Err(coded_err(
                StatusCode::CONFLICT,
                final_delivery::ORDER_SERVICE_NOT_BILLABLE,
                "The service is not a delivered, unbilled service of this patient",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        if !patient_billable {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                final_delivery::ORDER_SERVICE_NOT_PATIENT_BILLABLE,
                "The service is recorded as not billed to the patient",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        let service_currency = row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string());
        if currency.is_none() {
            *currency = Some(service_currency.clone());
        } else if currency.as_deref() != Some(service_currency.as_str()) {
            return Err(err(
                StatusCode::CONFLICT,
                "Selected services must share one currency",
            ));
        }
        let delivered_qty = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if delivered_qty <= Decimal::ZERO {
            return Err(coded_err(
                StatusCode::CONFLICT,
                final_delivery::ORDER_SERVICE_NOT_BILLABLE,
                "The service has no open quantity to bill",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        if quantity > delivered_qty {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_service_quantity_above_delivered",
                "The billed quantity is above the delivered quantity",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        if invoice_type == "interim" && quantity != delivered_qty {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "interim_order_service_whole",
                "An interim invoice bills a service outside the estimate with its whole delivered quantity",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        let is_cost_passthrough = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let tax_profile_id = row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default();
        let vat_category = tax_profile_id.and_then(|_| {
            row.try_get::<Option<String>, _>("vat_category")
                .unwrap_or_default()
        });
        let stored_rate = tax_profile_id
            .and_then(|_| {
                row.try_get::<Option<Decimal>, _>("tax_profile_vat_rate")
                    .unwrap_or_default()
            })
            .unwrap_or_else(|| {
                row.try_get::<Decimal, _>("vat_rate")
                    .unwrap_or(Decimal::ZERO)
            })
            .round_commercial(2);
        let invoice_note = row
            .try_get::<Option<String>, _>("invoice_note")
            .unwrap_or_default();
        let comment = match selection.comment.as_deref() {
            None => invoice_note.clone(),
            Some(comment) => line_comments::normalize_line_comment(Some(comment))
                .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?,
        };
        let fact = final_delivery::OrderServiceFact {
            id: selection.order_leistung_id,
            status,
            delivery_recorded: row.try_get::<bool, _>("delivery_recorded").unwrap_or(true),
            quantity: delivered_qty,
            reported_quantity: None,
            reported_days: Vec::new(),
            agency_service_id: row
                .try_get::<Option<Uuid>, _>("agency_service_id")
                .unwrap_or_default(),
            description: row.try_get::<String, _>("description").unwrap_or_default(),
            name: row.try_get::<String, _>("name").unwrap_or_default(),
            unit: row
                .try_get::<Option<String>, _>("unit")
                .unwrap_or_default()
                .map(|unit| unit.trim().to_string())
                .filter(|unit| !unit.is_empty()),
            unit_price: row
                .try_get::<Decimal, _>("unit_price")
                .unwrap_or(Decimal::ZERO)
                .round_cents(),
            vat_rate: money::billed_vat_rate(is_cost_passthrough, stored_rate),
            discount_percent: row
                .try_get::<Decimal, _>("discount_percent")
                .unwrap_or(Decimal::ZERO),
            is_cost_passthrough,
            tax_profile_id,
            vat_category,
            billing_invoice_ids: Vec::new(),
            credited_invoice_ids: Vec::new(),
            waived: false,
            patient_billable: true,
            invoice_note,
        };
        let (mut line, amounts) = final_delivery::extra_service_line(&fact, quantity, comment);
        if let Some(map) = line.as_object_mut() {
            map.insert("source_order_id".to_string(), json!(service_order_id));
        }
        line_items.push(line);
        totals.0 = (totals.0 + amounts.net).round_cents();
        totals.1 = (totals.1 + amounts.vat).round_cents();
        totals.2 = (totals.2 + amounts.gross).round_cents();
        billed.push(fact.id);
    }
    Ok(billed)
}

async fn create_patient_billing_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    body: JsonBody<CreatePatientBillingInvoiceRequest>,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id).await {
        return response;
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    match sqlx::query_scalar::<_, Uuid>(
        "SELECT invoice_id FROM patient_billing_invoice_requests WHERE request_id = $1 AND patient_id = $2",
    )
    .bind(body.request_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(invoice_id)) => {
            return match load_invoice_detail(&state, invoice_id, &auth).await {
                Ok(Some(invoice)) => Json(invoice).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(response) => response,
            };
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(%error, %patient_id, "check patient billing request");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create invoice");
        }
    }

    let invoice_type = body
        .invoice_type
        .clone()
        .unwrap_or_else(|| "interim".to_string());
    if !is_valid_invoice_type(&invoice_type)
        || ((!body.external_invoice_ids.is_empty()
            || !body.concierge_service_ids.is_empty()
            || !body.order_services.is_empty())
            && invoice_type == "advance")
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient billing invoice type",
        );
    }
    let due_date = match parse_optional_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let internal_note = match normalize_internal_note(body.internal_note.as_deref()) {
        Ok(value) => value,
        Err(_) => return internal_note_too_long(),
    };
    if body
        .external_invoice_descriptions
        .values()
        .any(|text| text.trim().chars().count() > REBILLED_LINE_TEXT_MAX_CHARS)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The text of a re-billed receipt line is limited to 500 characters",
        );
    }

    let quote_context = if let Some(quote_id) = body.quote_id {
        let Some(context) = (match load_quote_invoice_context(&state, quote_id).await {
            Ok(value) => value,
            Err(response) => return response,
        }) else {
            return err(StatusCode::NOT_FOUND, "Quote not found");
        };
        if context.patient_id != patient_id || Some(context.order_id) != body.order_id {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote does not belong to the selected patient order",
            );
        }
        if let Some(message) = closed_quote_invoice_message(&context.quote_status) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
        Some(context)
    } else {
        if body
            .line_items
            .as_ref()
            .is_some_and(|items| !items.is_empty())
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote lines require a quote",
            );
        }
        None
    };

    let external_ids = body
        .external_invoice_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let concierge_ids = body
        .concierge_service_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut extra_service_ids = Vec::new();
    let mut snapshot = if let Some(context) = quote_context.as_ref() {
        // An interim of delivered services outside the estimate only, as the
        // quote route takes it (QA3 C S3-13): the order basket bills its
        // items this way (client requirement 2026-12-01), also a concierge
        // service or a paid receipt alone.
        let only_extra_services = invoice_type == "interim"
            && (!body.order_services.is_empty()
                || !concierge_ids.is_empty()
                || !external_ids.is_empty())
            && body
                .line_items
                .as_ref()
                .is_some_and(|items| items.is_empty());
        let selected = if only_extra_services {
            Ok(InvoiceCreationSnapshot {
                total_net: Decimal::ZERO,
                total_vat: Decimal::ZERO,
                total_gross: Decimal::ZERO,
                line_items: Value::Array(Vec::new()),
                allocations: Vec::new(),
                consumption_ids: Vec::new(),
            })
        } else {
            build_selected_invoice_snapshot(
                &state,
                context,
                &invoice_type,
                body.line_items.as_deref(),
            )
            .await
        };
        let mut value = match selected {
            Ok(value) => value,
            Err(response) => return response,
        };
        match final_delivery::append_order_service_lines(
            &mut value,
            context,
            &invoice_type,
            &body.order_services,
        ) {
            Ok(ids) => extra_service_ids = ids,
            Err(response) => return response,
        }
        if let Err(response) =
            validate_invoice_creation_for_quote(&state, context, &invoice_type, false).await
        {
            return response;
        }
        value
    } else {
        InvoiceCreationSnapshot {
            total_net: Decimal::ZERO,
            total_vat: Decimal::ZERO,
            total_gross: Decimal::ZERO,
            line_items: Value::Array(Vec::new()),
            allocations: Vec::new(),
            consumption_ids: Vec::new(),
        }
    };

    // A final invoice after interim invoices billed every estimate line
    // closes the order with one informational line at 0,00 € (QA2 D S2-2).
    if invoice_type == "final"
        && snapshot.line_items.as_array().is_none_or(Vec::is_empty)
        && external_ids.is_empty()
        && concierge_ids.is_empty()
        && body.order_services.is_empty()
        && body
            .line_items
            .as_ref()
            .is_none_or(|items| items.is_empty())
        && let Some(context) = quote_context.as_ref()
    {
        match closing_final::closing_interims(&state.db, context).await {
            Ok(Some(interims)) => {
                let quote_lines = context
                    .line_items
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                snapshot.line_items = Value::Array(vec![closing_final::closing_line(
                    quote_lines,
                    &context.order_number,
                    &interims,
                )]);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %patient_id, "check a closing final invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        }
    }
    if snapshot.line_items.as_array().is_none_or(Vec::is_empty)
        && external_ids.is_empty()
        && concierge_ids.is_empty()
        && body.order_services.is_empty()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select at least one invoice item",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %patient_id, "begin patient billing invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            );
        }
    };
    let mut currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_uppercase);
    if let Some(order_id) = body.order_id {
        let anchor = match sqlx::query(
            r#"SELECT UPPER(currency) AS currency, status, cancellation_reason
               FROM orders WHERE id = $1 AND patient_id = $2 FOR UPDATE"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected order does not belong to the patient",
                );
            }
            Err(error) => {
                tracing::error!(%error, %patient_id, %order_id, "load patient billing anchor order");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        };
        // An order stopped by framework contract termination still has to be
        // settled for what accrued, so it may anchor its final billing.
        if anchor.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
            && anchor
                .try_get::<Option<String>, _>("cancellation_reason")
                .unwrap_or_default()
                .as_deref()
                != Some(termination_settlements::CONTRACT_TERMINATED_REASON)
        {
            return err(
                StatusCode::CONFLICT,
                "Cancelled orders cannot anchor a patient invoice",
            );
        }
        currency = Some(
            anchor
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
        );
        if let Some(context) = quote_context.as_ref() {
            if let Err(response) =
                lock_invoiceable_quote_tx(&mut transaction, context.quote_id).await
            {
                return response;
            }
            if let Err(response) =
                ensure_allocated_services_not_cancelled_tx(&mut transaction, &snapshot.allocations)
                    .await
            {
                return response;
            }
        }
    } else if body.quote_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A quote requires an order",
        );
    }
    if currency.as_deref().is_some_and(|value| {
        value.len() != 3 || !value.bytes().all(|byte| byte.is_ascii_uppercase())
    }) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice currency");
    }

    let mut external_allocations = Vec::new();
    let line_items = snapshot
        .line_items
        .as_array_mut()
        .expect("invoice line array");
    if quote_context.is_none() && !body.order_services.is_empty() {
        let mut service_totals = (snapshot.total_net, snapshot.total_vat, snapshot.total_gross);
        let direct_ids = match append_direct_order_services_tx(
            &mut transaction,
            patient_id,
            body.order_id,
            &invoice_type,
            &mut currency,
            &body.order_services,
            line_items,
            &mut service_totals,
        )
        .await
        {
            Ok(ids) => ids,
            Err(response) => return response,
        };
        snapshot.total_net = service_totals.0;
        snapshot.total_vat = service_totals.1;
        snapshot.total_gross = service_totals.2;
        extra_service_ids.extend(direct_ids);
    }
    if let Err(response) = final_delivery::ensure_order_services_unbilled_tx(
        &mut transaction,
        None,
        &extra_service_ids,
    )
    .await
    {
        return response;
    }
    for external_id in external_ids.iter().copied() {
        let source = match sqlx::query(
            r#"SELECT external.patient_id, external.status, external.paid_by,
                      external.invoice_scope, UPPER(external.currency) AS currency,
                      external.external_invoice_number, external.invoice_date,
                      external.source_document_id, external.order_id AS source_order_id,
                      COALESCE(NULLIF(BTRIM(provider.name), ''), external.supplier_name, 'Provider') AS provider_name,
                      settlement.remaining_provider_liability_gross,
                      COALESCE(
                          NULLIF(BTRIM(concierge_service.title), ''),
                          NULLIF(BTRIM(task_service.title), ''),
                          NULLIF(BTRIM(concierge_task.title), '')
                      ) AS concierge_title
               FROM external_invoices external
               LEFT JOIN providers provider ON provider.id = external.provider_id
               JOIN external_invoice_provider_settlement_balances settlement
                 ON settlement.external_invoice_id = external.id
               LEFT JOIN concierge_expense_submissions concierge_expense
                 ON concierge_expense.id = external.source_concierge_expense_id
               LEFT JOIN concierge_services concierge_service
                 ON concierge_service.id = concierge_expense.concierge_service_id
               LEFT JOIN tasks concierge_task
                 ON concierge_task.id = concierge_expense.task_id
               LEFT JOIN concierge_services task_service
                 ON task_service.id = concierge_task.concierge_service_id
               WHERE external.id = $1
               FOR UPDATE OF external"#,
        )
        .bind(external_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Selected incoming invoice not found"),
            Err(error) => {
                tracing::error!(%error, %external_id, "lock patient billing source");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create invoice");
            }
        };
        let source_patient = source
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let source_status = source.try_get::<String, _>("status").unwrap_or_default();
        let source_paid_by = source.try_get::<String, _>("paid_by").unwrap_or_default();
        let source_scope = source
            .try_get::<String, _>("invoice_scope")
            .unwrap_or_default();
        let source_currency = source.try_get::<String, _>("currency").unwrap_or_default();
        let provider_remaining = source
            .try_get::<Decimal, _>("remaining_provider_liability_gross")
            .unwrap_or(Decimal::ZERO);
        if currency.is_none() {
            currency = Some(source_currency.clone());
        }
        if source_patient != Some(patient_id)
            || source_scope != "patient_order"
            || source_status != "paid"
            || source_paid_by != "agency"
            || provider_remaining != Decimal::ZERO
            || Some(source_currency.clone()) != currency
        {
            return err(
                StatusCode::CONFLICT,
                "Incoming invoice is not ready to bill to this patient",
            );
        }
        // Only a cost no billed order service covers is re-billed at cost.
        // A concierge receipt whose service a live invoice bills at its sale
        // price is not re-billed (one billing path per cost, QA D-02).
        let remaining = match sqlx::query_as::<_, (Decimal, bool, bool)>(
            r#"SELECT remaining_receivable_gross, order_service_billed, concierge_sale_billed
               FROM external_invoice_receivable_balances WHERE external_invoice_id = $1"#,
        )
        .bind(external_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some((_, _, true))) => {
                return concierge_lines::receipt_refused(
                    &source
                        .try_get::<Option<String>, _>("concierge_title")
                        .unwrap_or_default()
                        .unwrap_or_default(),
                );
            }
            Ok(Some((value, _, _))) if value > Decimal::ZERO => value.round_cents(),
            Ok(Some((_, true, _))) => {
                return err(
                    StatusCode::CONFLICT,
                    "Incoming invoice is the cost of an order service that is billed to the patient",
                );
            }
            Ok(_) => {
                return err(
                    StatusCode::CONFLICT,
                    "Incoming invoice was already included in a patient invoice",
                );
            }
            Err(error) => {
                tracing::error!(%error, %external_id, "load patient receivable balance");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        };
        let provider_name = source
            .try_get::<String, _>("provider_name")
            .unwrap_or_else(|_| "Provider".to_string());
        let source_number = source
            .try_get::<String, _>("external_invoice_number")
            .unwrap_or_default();
        // A posted Concierge receipt is named after its service on the
        // patient's invoice, not supplier + CON-<id> (QA 2026-11-12 C-4),
        // unless Billing wrote its own text for the line (QA 2026-12-08 T7-06).
        let description = match body
            .external_invoice_descriptions
            .get(&external_id)
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
        {
            Some(text) => text.to_string(),
            None => match source
                .try_get::<Option<String>, _>("concierge_title")
                .unwrap_or_default()
            {
                Some(title) => title,
                None => format!("{provider_name} · {source_number}"),
            },
        };
        line_items.push(json!({
            "description": description,
            "quantity": "1",
            "unit": "invoice",
            "unit_price": decimal_to_string(remaining),
            "vat_rate": "0",
            "line_net": decimal_to_string(remaining),
            "line_vat": "0",
            "line_gross": decimal_to_string(remaining),
            "is_cost_passthrough": true,
            // Re-billed supplier costs are «Durchlaufender Posten 0 %»
            // (owner 2026-11-19).
            "vat_category": "pass_through",
            "tax_profile_key": crate::routes::orders::line_tax::PASS_THROUGH_PROFILE_KEY,
            "source": "external_invoice",
            "source_external_invoice_id": external_id,
            "source_document_id": source.try_get::<Option<Uuid>, _>("source_document_id").unwrap_or_default(),
            "source_order_id": source.try_get::<Option<Uuid>, _>("source_order_id").unwrap_or_default(),
            "source_invoice_date": source.try_get::<Option<NaiveDate>, _>("invoice_date").unwrap_or_default(),
        }));
        snapshot.total_net = (snapshot.total_net + remaining).round_cents();
        snapshot.total_gross = (snapshot.total_gross + remaining).round_cents();
        external_allocations.push((external_id, remaining));
    }
    // Ready concierge services at their sale price (F-C8): one line each,
    // linked to the service so it is billed once and moves to `billed` with
    // the release.
    let mut concierge_totals = (snapshot.total_net, snapshot.total_vat, snapshot.total_gross);
    let concierge_links = match concierge_lines::append_lines(
        &mut transaction,
        patient_id,
        body.order_id,
        &mut currency,
        &concierge_ids,
        &external_ids,
        line_items,
        &mut concierge_totals,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    snapshot.total_net = concierge_totals.0;
    snapshot.total_vat = concierge_totals.1;
    snapshot.total_gross = concierge_totals.2;
    if line_items.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select at least one invoice item",
        );
    }
    if let Err(response) = ensure_invoice_total_not_negative(&snapshot) {
        return response;
    }
    let Some(currency) = currency else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select a currency for the patient invoice",
        );
    };

    // Drafts carry no invoice number; it is assigned when the invoice is
    // released (see `release`).
    // Invoices without an order inherit the patient's default payer (or a
    // minor's legal representatives) as well.
    let payer =
        match payer::inherited_invoice_payer(&mut transaction, body.order_id, patient_id).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, %patient_id, "load inherited invoice payer");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        };
    let notes = body.notes.clone().or_else(|| {
        quote_context
            .as_ref()
            .and_then(|context| context.notes.clone())
    });
    let invoice_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoices (
                quote_id, order_id, patient_id, invoice_type, status, currency,
                due_date, total_net, total_vat, total_gross, line_items, notes, created_by,
                internal_note
           ) VALUES ($1, $2, $3, $4, 'draft', $5, $6, $7, $8, $9, $10, $11, $12, $13)
           RETURNING id"#,
    )
    .bind(body.quote_id)
    .bind(body.order_id)
    .bind(patient_id)
    .bind(&invoice_type)
    .bind(&currency)
    .bind(due_date)
    .bind(snapshot.total_net)
    .bind(snapshot.total_vat)
    .bind(snapshot.total_gross)
    .bind(snapshot.line_items.clone())
    .bind(notes)
    .bind(auth.user_id)
    .bind(&internal_note)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            if let Some(response) = invoice_line_profile_conflict(&error) {
                return response;
            }
            tracing::error!(%error, %patient_id, "insert patient billing invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            );
        }
    };
    if let Err(error) =
        payer::store_invoice_payer(&mut transaction, invoice_id, &payer.record, None).await
    {
        tracing::error!(%error, %invoice_id, "store inherited invoice payer");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        );
    }

    if let Some(context) = quote_context.as_ref() {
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
            .bind(context.quote_id)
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
                tracing::error!(%error, %invoice_id, "insert patient billing service allocation");
                return err(
                    StatusCode::CONFLICT,
                    "Invoice quantities changed; reload and try again",
                );
            }
        }
        let touched = snapshot
            .allocations
            .iter()
            .map(|allocation| allocation.quote_line_index)
            .collect::<Vec<_>>();
        if let Err(response) = ensure_quote_line_parts_within_totals(
            &mut transaction,
            context.quote_id,
            &context.line_items,
            &touched,
        )
        .await
        {
            return response;
        }
        if let Err(response) =
            ensure_interim_leaves_open_advance(&mut transaction, &invoice_type, invoice_id).await
        {
            return response;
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
        .bind(body.request_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(%error, %invoice_id, %external_id, "reserve patient billing expense");
            if concierge_lines::is_billed_once_violation(&error) {
                return concierge_lines::billed_twice(&[]);
            }
            return err(
                StatusCode::CONFLICT,
                "An incoming invoice was selected by another draft; reload and try again",
            );
        }
    }

    if let Err(error) =
        concierge_lines::insert_links(&mut transaction, invoice_id, &concierge_links, auth.user_id)
            .await
    {
        tracing::error!(%error, %invoice_id, "link patient billing concierge services");
        if concierge_lines::is_billed_once_violation(&error) {
            return concierge_lines::billed_twice(&[]);
        }
        return err(
            StatusCode::CONFLICT,
            "A concierge service was selected by another draft; reload and try again",
        );
    }

    // The draft reserves its services through the allocations; they become
    // `invoiced` when the invoice is released.
    if !snapshot.consumption_ids.is_empty()
        && let Err(response) =
            link_package_consumptions_tx(&mut transaction, invoice_id, &snapshot.consumption_ids)
                .await
    {
        return response;
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO patient_billing_invoice_requests (request_id, patient_id, invoice_id, created_by)
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(body.request_id)
    .bind(patient_id)
    .bind(invoice_id)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %invoice_id, "persist patient billing request");
        return err(StatusCode::CONFLICT, "This billing request was already processed");
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "create_patient_billing_invoice",
        invoice_id,
        json!({
            "patient_id": patient_id,
            "order_id": body.order_id,
            "quote_id": body.quote_id,
            "external_invoice_count": external_allocations.len(),
            "concierge_service_count": concierge_links.len(),
            "concierge_service_ids": concierge_links.iter().map(|link| link.service_id).collect::<Vec<_>>(),
            "service_line_count": snapshot.allocations.len(),
            "payer_source": payer.source,
            "payer": payer.record.to_audit_json(),
            "minor_without_payer": payer.minor_without_payer,
        }),
    )
    .await
    {
        tracing::error!(%error, %invoice_id, "audit patient billing invoice");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit patient billing invoice");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        );
    }
    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.created",
        invoice_id,
        json!({"invoice_number": null, "patient_id": patient_id, "order_id": body.order_id, "status": "draft"}),
    )
    .await;
    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => (StatusCode::CREATED, Json(invoice)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

/// The prepayment advance «Создать счёт» would create from this quote, built
/// by the same code (money QA 2026-11-15, S2-1): the dialog shows exactly
/// this split. Refusals are the ones creation would answer.
async fn preview_prepayment_advance(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let Some(ctx) = (match load_quote_invoice_context(&state, quote_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Quote not found");
    };
    if let Err(resp) = ensure_patient_access(&state, &auth, ctx.patient_id).await {
        return resp;
    }
    if let Some(message) = closed_quote_invoice_message(&ctx.quote_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let snapshot = match build_prepayment_advance_snapshot(&state, &ctx).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = validate_invoice_creation_for_quote(&state, &ctx, "advance", true).await {
        return resp;
    }
    let billed = match order_advances_billed(&state, ctx.order_id, None).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    Json(json!({
        "quote_id": ctx.quote_id,
        "billed_advances_gross": decimal_to_string(billed),
        "total_net": decimal_to_string(snapshot.total_net),
        "total_vat": decimal_to_string(snapshot.total_vat),
        "total_gross": decimal_to_string(snapshot.total_gross),
        "lines": snapshot
            .line_items
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|line| json!({
                "is_cost_passthrough": crate::money::json_line_pass_through(&line),
                "vat_rate": line.get("vat_rate").cloned().unwrap_or(json!("0")),
                "net": line.get("line_net").cloned().unwrap_or(json!("0")),
                "vat": line.get("line_vat").cloned().unwrap_or(json!("0")),
                "gross": line.get("line_gross").cloned().unwrap_or(json!("0")),
            }))
            .collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn create_invoice_from_quote(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    body: JsonBody<CreateInvoiceRequest>,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    let Some(ctx) = (match load_quote_invoice_context(&state, quote_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Quote not found");
    };

    if let Err(resp) = ensure_patient_access(&state, &auth, ctx.patient_id).await {
        return resp;
    }

    let invoice_type = body
        .invoice_type
        .clone()
        .unwrap_or_else(|| "final".to_string());
    if !is_valid_invoice_type(&invoice_type) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice type");
    }
    if let Some(message) = closed_quote_invoice_message(&ctx.quote_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }

    let due_date = match parse_optional_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    // Money received before the invoice is recorded by the roles that record
    // payments (owner 2026-11-17).
    if body.payment_received.is_some() && !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut document_terms = document_terms::DraftTerms {
        received_payment: None,
        service_period: match body
            .service_period
            .as_ref()
            .map(document_terms::parse_service_period)
        {
            Some(Ok(value)) => Some(value),
            Some(Err(message)) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
            None => None,
        },
    };

    let prepayment_basis = match body
        .advance_basis
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None | Some("positions") => false,
        Some("prepayment") => true,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "advance_basis must be prepayment or positions",
            );
        }
    };
    if prepayment_basis && invoice_type != "advance" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only an advance invoice bills the required prepayment",
        );
    }
    if !matches!(invoice_type.as_str(), "final" | "interim") && !body.order_services.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a final or an interim invoice bills services outside the quote",
        );
    }
    if prepayment_basis && body.line_items.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A prepayment advance invoice takes no position selection",
        );
    }

    // An interim invoice of delivered services outside the estimate only
    // (QA3 C S3-13): no estimate line is picked.
    let only_extra_services = invoice_type == "interim"
        && !body.order_services.is_empty()
        && body
            .line_items
            .as_ref()
            .is_some_and(|items| items.is_empty());
    let invoice_snapshot = if prepayment_basis {
        build_prepayment_advance_snapshot(&state, &ctx).await
    } else if only_extra_services {
        Ok(InvoiceCreationSnapshot {
            total_net: Decimal::ZERO,
            total_vat: Decimal::ZERO,
            total_gross: Decimal::ZERO,
            line_items: Value::Array(Vec::new()),
            allocations: Vec::new(),
            consumption_ids: Vec::new(),
        })
    } else {
        build_selected_invoice_snapshot(&state, &ctx, &invoice_type, body.line_items.as_deref())
            .await
    };
    let mut invoice_snapshot = match invoice_snapshot {
        Ok(value) => value,
        Err(resp) => return quantities_held_by_draft(&state, ctx.order_id, resp).await,
    };
    let extra_service_ids = match final_delivery::append_order_service_lines(
        &mut invoice_snapshot,
        &ctx,
        &invoice_type,
        &body.order_services,
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_invoice_total_not_negative(&invoice_snapshot) {
        return resp;
    }
    if let Err(resp) =
        validate_invoice_creation_for_quote(&state, &ctx, &invoice_type, prepayment_basis).await
    {
        return resp;
    }
    // A final invoice after interim invoices billed every estimate line
    // closes the order with one informational line at 0,00 € (QA2 D S2-2).
    if invoice_type == "final"
        && invoice_snapshot
            .line_items
            .as_array()
            .is_none_or(Vec::is_empty)
        && body.order_services.is_empty()
        && body
            .line_items
            .as_ref()
            .is_none_or(|items| items.is_empty())
    {
        match closing_final::closing_interims(&state.db, &ctx).await {
            Ok(Some(interims)) => {
                let quote_lines = ctx
                    .line_items
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                invoice_snapshot.line_items = Value::Array(vec![closing_final::closing_line(
                    quote_lines,
                    &ctx.order_number,
                    &interims,
                )]);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %quote_id, "check a closing final invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        }
    }
    if invoice_snapshot
        .line_items
        .as_array()
        .is_none_or(Vec::is_empty)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select at least one invoice item",
        );
    }
    // Without an amount the money received is what is left to pay at the
    // release, after the advances it credits (QA verify2 B-2).
    if let Some(input) = body.payment_received.as_ref() {
        match document_terms::parse_received_payment(input, crate::app_time::today()) {
            Ok(value) => document_terms.received_payment = Some(value),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    }

    // Drafts carry no invoice number; it is assigned when the invoice is
    // released (see `release`). The quote's printed remark is copied, its
    // staff-only internal note is not.
    let notes = body.notes.clone().or(ctx.notes.clone());
    let internal_note = match normalize_internal_note(body.internal_note.as_deref()) {
        Ok(value) => value,
        Err(_) => return internal_note_too_long(),
    };
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "begin invoice creation transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            );
        }
    };
    if let Err(resp) = lock_invoiceable_quote_tx(&mut transaction, ctx.quote_id).await {
        return resp;
    }
    if let Err(resp) =
        ensure_allocated_services_not_cancelled_tx(&mut transaction, &invoice_snapshot.allocations)
            .await
    {
        return resp;
    }
    if let Err(resp) = final_delivery::ensure_order_services_unbilled_tx(
        &mut transaction,
        None,
        &extra_service_ids,
    )
    .await
    {
        return resp;
    }
    let payer =
        match payer::inherited_invoice_payer(&mut transaction, Some(ctx.order_id), ctx.patient_id)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, quote_id = %quote_id, "load inherited invoice payer");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        };

    match sqlx::query(
        r#"INSERT INTO invoices (
                quote_id, order_id, patient_id, invoice_type, status,
                due_date, total_net, total_vat, total_gross, line_items, notes, created_by,
                internal_note
           ) VALUES (
                $1, $2, $3, $4, 'draft', $5, $6, $7, $8, $9, $10, $11, $12
           ) RETURNING id"#,
    )
    .bind(ctx.quote_id)
    .bind(ctx.order_id)
    .bind(ctx.patient_id)
    .bind(invoice_type.clone())
    .bind(due_date)
    .bind(invoice_snapshot.total_net)
    .bind(invoice_snapshot.total_vat)
    .bind(invoice_snapshot.total_gross)
    .bind(invoice_snapshot.line_items.clone())
    .bind(notes)
    .bind(auth.user_id)
    .bind(&internal_note)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => {
            let invoice_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            if let Err(error) =
                payer::store_invoice_payer(&mut transaction, invoice_id, &payer.record, None).await
            {
                tracing::error!(%error, %invoice_id, "store inherited invoice payer");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
            if document_terms != document_terms::DraftTerms::default()
                && let Err(error) =
                    document_terms::store(&mut transaction, invoice_id, &document_terms).await
            {
                tracing::error!(%error, %invoice_id, "store the received payment and service period");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }

            for allocation in &invoice_snapshot.allocations {
                if let Err(e) = sqlx::query(
                    r#"INSERT INTO invoice_order_line_allocations (
                            invoice_id, quote_id, quote_line_index, order_leistung_id,
                            quantity, description_snapshot, unit_price_net_snapshot,
                            vat_rate_snapshot, amount_net_snapshot, amount_vat_snapshot,
                            amount_gross_snapshot, discount_percent_snapshot
                       ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
                )
                .bind(invoice_id)
                .bind(ctx.quote_id)
                .bind(allocation.quote_line_index)
                .bind(allocation.order_leistung_id)
                .bind(allocation.quantity)
                .bind(allocation.description.clone())
                .bind(allocation.unit_price_net)
                .bind(allocation.vat_rate)
                .bind(allocation.amount_net)
                .bind(allocation.amount_vat)
                .bind(allocation.amount_gross)
                .bind(allocation.discount_percent)
                .execute(&mut *transaction)
                .await
                {
                    tracing::error!(error = %e, invoice_id = %invoice_id, quote_id = %ctx.quote_id, "persist invoice line allocation");
                    return match e {
                        sqlx::Error::Database(db_error)
                            if matches!(db_error.code().as_deref(), Some("23505" | "P0001")) =>
                        {
                            err(
                                StatusCode::CONFLICT,
                                "Invoice quantity changed; reload the quote and try again",
                            )
                        }
                        _ => err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to save invoice line allocation",
                        ),
                    };
                }
            }
            let touched = invoice_snapshot
                .allocations
                .iter()
                .map(|allocation| allocation.quote_line_index)
                .collect::<Vec<_>>();
            if let Err(response) = ensure_quote_line_parts_within_totals(
                &mut transaction,
                ctx.quote_id,
                &ctx.line_items,
                &touched,
            )
            .await
            {
                return response;
            }
            if let Err(response) =
                ensure_interim_leaves_open_advance(&mut transaction, &invoice_type, invoice_id)
                    .await
            {
                return response;
            }

            // The draft reserves its services through the allocations; they
            // become `invoiced` when the invoice is released.
            if !invoice_snapshot.consumption_ids.is_empty()
                && let Err(response) = link_package_consumptions_tx(
                    &mut transaction,
                    invoice_id,
                    &invoice_snapshot.consumption_ids,
                )
                .await
            {
                return response;
            }

            if let Err(e) = write_invoice_audit_tx(
                &mut transaction,
                auth.user_id,
                "create_invoice",
                invoice_id,
                serde_json::json!({
                    "invoice_number": null,
                    "invoice_type": invoice_type,
                    "quote_id": ctx.quote_id,
                    "order_id": ctx.order_id,
                    "patient_id": ctx.patient_id,
                    "contract_id": ctx.contract_id,
                    "quote_number": ctx.quote_number,
                    "order_number": ctx.order_number,
                    "line_allocations": invoice_snapshot.allocations.len(),
                    "payment_received": document_terms
                        .received_payment
                        .as_ref()
                        .map(document_terms::ReceivedPayment::to_json),
                    "service_period": document_terms
                        .service_period
                        .map(document_terms::ServicePeriod::to_json),
                }),
            )
            .await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "audit invoice creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
            if let Err(e) = transaction.commit().await {
                tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }

            crate::realtime::publish_invoice_event(
                &state,
                Some(auth.user_id),
                "invoice.created",
                invoice_id,
                serde_json::json!({
                    "invoice_number": null,
                    "invoice_type": invoice_type,
                    "quote_id": ctx.quote_id,
                    "order_id": ctx.order_id,
                    "patient_id": ctx.patient_id,
                    "status": "draft",
                }),
            )
            .await;

            match load_invoice_detail(&state, invoice_id, &auth).await {
                Ok(Some(invoice)) => (StatusCode::CREATED, Json(invoice)).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(resp) => resp,
            }
        }
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => err(
            StatusCode::CONFLICT,
            "An active invoice already exists for this quote scope",
        ),
        Err(error) if invoice_line_profile_conflict(&error).is_some() => {
            invoice_line_profile_conflict(&error).unwrap_or_else(|| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                )
            })
        }
        // The intake gate in the database: a draft (or cancelled draft) order
        // cannot be invoiced until its preparation is confirmed.
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23514") => err(
            StatusCode::CONFLICT,
            "The order behind this quote is still a draft or was cancelled; confirm the order preparation before invoicing",
        ),
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "create invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            )
        }
    }
}

/// Marks the order services a just released invoice bills as `invoiced`
/// once released invoices bill their whole quantity (quote-line allocations
/// and termination final-invoice lines). Drafts only reserve services: the
/// allocation counts against the quantity still to invoice, the status stays.
async fn mark_released_invoice_services(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"WITH billed AS (
               SELECT allocation.order_leistung_id AS service_id
               FROM invoice_order_line_allocations allocation
               WHERE allocation.invoice_id = $1
                 AND allocation.order_leistung_id IS NOT NULL
               UNION
               SELECT (item.value ->> 'source_order_leistung_id')::UUID
               FROM invoices invoice
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                        THEN invoice.line_items ELSE '[]'::jsonb END
               ) AS item(value)
               WHERE invoice.id = $1
                 AND item.value ->> 'source' IN ('termination_order_service', 'final_order_service')
           ), released AS (
               SELECT billed.service_id,
                      COALESCE((
                          SELECT SUM(allocation.quantity)
                          FROM invoice_order_line_allocations allocation
                          JOIN invoices invoice ON invoice.id = allocation.invoice_id
                          WHERE allocation.order_leistung_id = billed.service_id
                            AND invoice.released_at IS NOT NULL
                            AND invoice.status <> 'cancelled'
                            AND invoice.invoice_type <> 'advance'
                      ), 0)
                      + COALESCE((
                          SELECT SUM(NULLIF(item.value ->> 'quantity', '')::NUMERIC)
                          FROM invoices invoice
                          CROSS JOIN LATERAL jsonb_array_elements(
                              CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                                   THEN invoice.line_items ELSE '[]'::jsonb END
                          ) AS item(value)
                          WHERE invoice.released_at IS NOT NULL
                            AND invoice.status <> 'cancelled'
                            AND item.value ->> 'source' IN ('termination_order_service', 'final_order_service')
                            AND item.value ->> 'source_order_leistung_id' = billed.service_id::text
                      ), 0) AS quantity
               FROM billed
           )
           UPDATE order_leistungen service
           SET status = 'invoiced'
           FROM released
           WHERE service.id = released.service_id
             AND service.status NOT IN ('invoiced', 'cancelled')
             AND (
                 released.quantity >= round(service.quantity, 2)
                 -- The final invoice settles what it bills, also a delivered
                 -- quantity billed lower (owner 2026-11-17).
                 OR EXISTS (
                     SELECT 1 FROM invoices final_invoice
                     WHERE final_invoice.id = $1 AND final_invoice.invoice_type = 'final'
                 )
             )"#,
    )
    .bind(invoice_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn recompute_invoice_settlement_status(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"WITH locked AS (
               SELECT id, status, due_date, total_gross, credited_amount,
                      prepayment_applied_amount, paid_at
               FROM invoices
               WHERE id = $1
               FOR UPDATE
           ), cash AS (
               SELECT COALESCE(SUM(
                          CASE
                              WHEN transaction_type = 'payment' THEN amount_gross
                              ELSE -amount_gross
                          END
                      ), 0) AS paid_amount,
                      MAX(
                          CASE
                              WHEN payment.transaction_type = 'payment'
                               AND NOT EXISTS (
                                   SELECT 1
                                   FROM invoice_payment_transactions reversal
                                   WHERE reversal.reverses_transaction_id = payment.id
                                     AND reversal.transaction_type = 'reversal'
                               )
                              THEN CASE
                                  WHEN payment.payment_method = 'legacy_import'
                                      THEN payment.created_at
                                  ELSE payment.received_on::timestamp AT TIME ZONE 'UTC'
                              END
                          END
                      ) AS latest_cash_received_at
               FROM invoice_payment_transactions payment
               WHERE payment.invoice_id = $1
           ), prepayment AS (
               SELECT MAX(allocation.created_at) AS latest_prepayment_at
               FROM invoice_prepayment_allocations allocation
                WHERE allocation.target_invoice_id = $1
           ), refund AS (
               SELECT COALESCE(SUM(
                          CASE
                              WHEN transaction_type = 'refund' THEN amount_gross
                              ELSE -amount_gross
                          END
                      ), 0) AS refunded_amount
               FROM invoice_refund_transactions
               WHERE invoice_id = $1
           ), credit AS (
               SELECT MAX(
                          credit_note.issued_on::timestamp AT TIME ZONE 'UTC'
                      ) AS latest_credit_at
               FROM invoice_credit_note_transactions credit_note
               WHERE credit_note.invoice_id = $1
                 AND credit_note.transaction_type = 'credit_note'
                 AND NOT EXISTS (
                     SELECT 1
                     FROM invoice_credit_note_transactions reversal
                     WHERE reversal.reverses_transaction_id = credit_note.id
                       AND reversal.transaction_type = 'reversal'
                 )
           ), computed AS (
               SELECT locked.id,
                      GREATEST(cash.paid_amount - refund.refunded_amount, 0) AS paid_amount,
                      GREATEST(
                           cash.latest_cash_received_at,
                           prepayment.latest_prepayment_at,
                           credit.latest_credit_at
                      ) AS settlement_at,
                      CASE
                          WHEN locked.status IN ('cancelled', 'draft') THEN locked.status
                           WHEN locked.total_gross - locked.credited_amount >= 0
                            AND cash.paid_amount - refund.refunded_amount + locked.prepayment_applied_amount
                                >= locked.total_gross - locked.credited_amount
                              THEN 'paid'
                          -- An overdue invoice keeps that flag after a partial payment;
                          -- paid_amount carries the partial settlement. Marking a late
                          -- invoice overdue in the first place stays with the dunning job.
                          WHEN locked.status = 'overdue'
                           AND (locked.due_date IS NULL OR locked.due_date < $2)
                              THEN 'overdue'
                          WHEN cash.paid_amount - refund.refunded_amount + locked.prepayment_applied_amount > 0
                              THEN 'partially_paid'
                          WHEN locked.status IN ('paid', 'partially_paid')
                           AND locked.due_date < $2
                           AND NOT EXISTS (
                               SELECT 1 FROM invoice_dunning_blocks block
                               WHERE block.invoice_id = locked.id AND block.cleared_at IS NULL
                           ) THEN 'overdue'
                          WHEN locked.status IN ('paid', 'partially_paid', 'overdue') THEN 'sent'
                          ELSE locked.status
                      END AS next_status
               FROM locked
                CROSS JOIN cash
                CROSS JOIN prepayment
                CROSS JOIN refund
                CROSS JOIN credit
           )
           UPDATE invoices invoice
           SET paid_amount = computed.paid_amount,
               status = computed.next_status,
               paid_at = CASE
                   WHEN computed.next_status = 'paid'
                       THEN COALESCE(computed.settlement_at, invoice.paid_at, now())
                   ELSE NULL
               END
           FROM computed
           WHERE invoice.id = computed.id"#,
    )
    .bind(invoice_id)
    .bind(crate::app_time::today())
    .execute(&mut **transaction)
    .await?;
    undo_reimbursed_documents_tx(transaction, invoice_id).await
}

/// An invoice that is no longer paid (payment reversed, cash refunded) gives
/// back the documents its settlement marked reimbursed: each returns to what
/// it said before, unless staff changed it since (QA 2026-10-31).
async fn undo_reimbursed_documents_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    let restored = sqlx::query_scalar::<_, Uuid>(
        r#"WITH undone AS (
               UPDATE invoice_document_reimbursements reimbursement
               SET undone_at = now()
               FROM invoices invoice
               WHERE reimbursement.invoice_id = $1
                 AND reimbursement.undone_at IS NULL
                 AND invoice.id = reimbursement.invoice_id
                 AND invoice.status <> 'paid'
               RETURNING reimbursement.document_id, reimbursement.previous_financial_status,
                         reimbursement.previous_payment_date,
                         reimbursement.previous_payment_method
           )
           UPDATE documents d
           SET financial_status = undone.previous_financial_status,
               payment_date = undone.previous_payment_date,
               payment_method = undone.previous_payment_method
           FROM undone
           WHERE d.id = undone.document_id
             AND d.financial_status = 'reimbursed'
           RETURNING d.id"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut **transaction)
    .await?;
    if restored.is_empty() {
        return Ok(());
    }
    write_system_invoice_audit_tx(
        transaction,
        "undo_reimbursed_financial_documents",
        invoice_id,
        serde_json::json!({ "document_ids": restored }),
    )
    .await
}

async fn apply_invoice_prepayment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<ApplyInvoicePrepaymentRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(raw_amount_gross) = body.amount_gross.parse_decimal() else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid prepayment amount",
        );
    };
    let amount_gross = raw_amount_gross.round_cents();
    if amount_gross != raw_amount_gross {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayment amount must have at most two decimal places",
        );
    }
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayment amount must be greater than zero",
        );
    }

    let target = match sqlx::query("SELECT patient_id, order_id FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load prepayment target invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    let patient_id = target.try_get::<Uuid, _>("patient_id").unwrap_or_default();
    if target
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
        .is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayments require an invoice linked to an order",
        );
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin prepayment transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };

    if let Some(order_id) = target
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }
    let locked_invoices = match sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT id, status
           FROM invoices
           WHERE id = $1 OR id = $2
           ORDER BY id
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .bind(body.advance_invoice_id)
    .fetch_all(&mut *transaction)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoices for prepayment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    if locked_invoices.len() != 2 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayment requires distinct existing invoices",
        );
    }
    // The database refuses allocations on drafts and cancelled invoices too;
    // answering here keeps that from surfacing as a balance conflict.
    if locked_invoices
        .iter()
        .any(|(_, status)| matches!(status.as_str(), "draft" | "cancelled"))
    {
        return err(
            StatusCode::CONFLICT,
            "Prepayments can only be applied between released invoices",
        );
    }

    let existing_request = match sqlx::query(
        r#"SELECT allocation_id, advance_invoice_id, amount_gross
           FROM invoice_prepayment_allocation_requests
           WHERE target_invoice_id = $1 AND request_id = $2"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load prepayment idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    if let Some(existing) = existing_request {
        let same_request = existing
            .try_get::<Uuid, _>("advance_invoice_id")
            .map(|value| value == body.advance_invoice_id)
            .unwrap_or(false)
            && existing
                .try_get::<Decimal, _>("amount_gross")
                .map(|value| value == amount_gross)
                .unwrap_or(false);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another prepayment allocation",
            );
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "commit prepayment replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
        return match load_invoice_detail(&state, invoice_id, &auth).await {
            Ok(Some(mut invoice)) => {
                invoice["idempotent_replay"] = serde_json::json!(true);
                Json(invoice).into_response()
            }
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }

    // Money belongs to whoever paid it (§ 14 Abs. 5 Satz 2 UStG): an advance
    // is credited only against an invoice of the same patient and the same
    // invoice recipient person (the patient's own name at another address
    // counts as the same person, `advance_names_same_person`). Owner decision
    // 2026-11-12: no confirmation overrides it any more, as for credit
    // transfers. An advance billing confirmed at the release of exactly this
    // target invoice (QA D-57, the release rule) stays creditable.
    let recipients = match sqlx::query(
        r#"SELECT invoice_recipient_identity(advance.recipient_snapshot)
                      IS NOT DISTINCT FROM invoice_recipient_identity(target.recipient_snapshot)
                  OR COALESCE(
                      target.recipient_snapshot -> 'confirmations'
                          -> 'advance_recipient_mismatch' -> 'advance_invoice_numbers',
                      '[]'::jsonb
                  ) ? COALESCE(advance.invoice_number, '') AS same_recipient,
                  advance.recipient_snapshot ->> 'name' AS advance_recipient_name,
                  advance.payer_role AS advance_payer_role,
                  advance.invoice_number AS advance_invoice_number,
                  target.recipient_snapshot ->> 'name' AS target_recipient_name,
                  target.payer_role AS target_payer_role,
                  target.invoice_number AS target_invoice_number
           FROM invoices advance, invoices target
           WHERE advance.id = $1 AND target.id = $2"#,
    )
    .bind(body.advance_invoice_id)
    .bind(invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "compare prepayment recipients");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    let advance_recipient_name = recipients
        .try_get::<Option<String>, _>("advance_recipient_name")
        .unwrap_or_default();
    let target_recipient_name = recipients
        .try_get::<Option<String>, _>("target_recipient_name")
        .unwrap_or_default();
    let same_person = recipients
        .try_get::<Option<bool>, _>("same_recipient")
        .unwrap_or_default()
        .unwrap_or(false)
        || payer::advance_names_same_person(
            advance_recipient_name.as_deref(),
            recipients
                .try_get::<Option<String>, _>("advance_payer_role")
                .unwrap_or_default()
                .as_deref(),
            target_recipient_name.as_deref().unwrap_or_default(),
            recipients
                .try_get::<Option<String>, _>("target_payer_role")
                .unwrap_or_default()
                .as_deref(),
        );
    if !same_person {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "prepayment_other_person",
            "An advance can only be credited against an invoice of the same patient and the same invoice recipient",
            serde_json::json!({
                "advance_invoice_number": recipients
                    .try_get::<Option<String>, _>("advance_invoice_number")
                    .unwrap_or_default(),
                "advance_recipient_name": advance_recipient_name,
                "target_invoice_number": recipients
                    .try_get::<Option<String>, _>("target_invoice_number")
                    .unwrap_or_default(),
                "target_recipient_name": target_recipient_name,
            }),
        );
    }

    // Per VAT category: the amount must fit what the advance holds and what
    // this invoice bills in each category (money QA 2026-11-15, S1-1).
    let plan = match advance_rows::plan_allocation_detail(
        &mut transaction,
        body.advance_invoice_id,
        invoice_id,
        amount_gross,
    )
    .await
    {
        Ok(plan) => plan,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "plan prepayment allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    if let Some(plan) = plan.as_ref() {
        let fits: Decimal = plan.rows.iter().map(|row| row.gross).sum();
        if amount_gross > plan.available_gross || amount_gross > plan.target_open_gross {
            return err(
                StatusCode::CONFLICT,
                "Prepayment exceeds the available advance or invoice balance",
            );
        }
        if fits < amount_gross {
            return coded_err(
                StatusCode::CONFLICT,
                "prepayment_exceeds_vat_category",
                "Prepayment exceeds what the invoice bills in the advance's VAT categories",
                json!({ "max_amount_gross": decimal_to_string(fits) }),
            );
        }
    }
    let rows = plan.map(|plan| plan.rows);
    let result = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_prepayment_allocations (
                request_id, advance_invoice_id, target_invoice_id, amount_gross, created_by,
                vat_rows
           ) VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(body.advance_invoice_id)
    .bind(invoice_id)
    .bind(amount_gross)
    .bind(auth.user_id)
    .bind(rows.as_deref().map(advance_rows::rows_to_json))
    .fetch_one(&mut *transaction)
    .await;

    let allocation_id = match result {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(
                StatusCode::CONFLICT,
                "Prepayment exceeds the available advance or invoice balance",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "apply invoice prepayment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO invoice_prepayment_allocation_requests (
                target_invoice_id, request_id, advance_invoice_id, amount_gross,
                allocation_id, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6)"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .bind(body.advance_invoice_id)
    .bind(amount_gross)
    .bind(allocation_id)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "persist prepayment idempotency key");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }

    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "refresh invoice status after prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }

    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "apply_invoice_prepayment",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "advance_invoice_id": body.advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit apply_invoice_prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }

    match sqlx::query("SELECT status, paid_at FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(settlement))
            if settlement
                .try_get::<String, _>("status")
                .unwrap_or_default()
                == "paid" =>
        {
            if let Some(paid_at) = settlement
                .try_get::<Option<DateTime<Utc>>, _>("paid_at")
                .unwrap_or_default()
                && let Err(resp) = sync_reimbursed_financial_documents_for_paid_invoice(
                    &state,
                    invoice_id,
                    auth.user_id,
                    paid_at,
                )
                .await
            {
                tracing::error!(
                    invoice_id = %invoice_id,
                    allocation_id = %allocation_id,
                    status = %resp.status(),
                    "prepayment committed but reimbursed document follow-up failed"
                );
                state.audit_sender.try_send(audit::domain_event(
                    "prepayment_follow_up_failed",
                    Some(auth.user_id),
                    "invoice",
                    Some(invoice_id),
                    serde_json::json!({
                        "allocation_id": allocation_id,
                        "follow_up": "reimbursed_financial_documents",
                    }),
                ));
            }
        }
        Ok(_) => {}
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, allocation_id = %allocation_id, "load settlement for prepayment follow-up");
        }
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.prepayment_applied",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "advance_invoice_id": body.advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// 409 for an advance deducted on an issued final invoice.
fn prepayment_locked_by_final() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "prepayment_locked_by_issued_final",
        "The advance is deducted on an issued final invoice; cancel the final invoice first",
        json!({}),
    )
}

async fn release_invoice_prepayment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, allocation_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let allocation = match sqlx::query(
        r#"SELECT allocation.advance_invoice_id, allocation.amount_gross,
                  target.patient_id,
                  target.invoice_type = 'final'
                      AND target.released_at IS NOT NULL
                      AND target.status <> 'cancelled' AS locked_by_final
           FROM invoice_prepayment_allocations allocation
           JOIN invoices target ON target.id = allocation.target_invoice_id
           WHERE allocation.id = $1
             AND allocation.target_invoice_id = $2"#,
    )
    .bind(allocation_id)
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Prepayment allocation not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, allocation_id = %allocation_id, "load prepayment allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release prepayment",
            );
        }
    };
    let patient_id = allocation
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }
    // The advance deducted on an issued final invoice is part of that
    // document (GoBD, § 14 Abs. 5 UStG): only its Storno releases it
    // (money QA 2026-11-15, S1-2). The database refuses it as well.
    if allocation
        .try_get::<Option<bool>, _>("locked_by_final")
        .unwrap_or_default()
        .unwrap_or(false)
    {
        return prepayment_locked_by_final();
    }
    let advance_invoice_id = allocation
        .try_get::<Uuid, _>("advance_invoice_id")
        .unwrap_or_default();
    let amount_gross = allocation
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin prepayment release transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release prepayment",
            );
        }
    };
    if let Err(error) = sqlx::query("SELECT set_config('gmed.accounting_actor_id', $1, true)")
        .bind(auth.user_id.to_string())
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(%error, "set prepayment release actor");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }
    let deleted = sqlx::query(
        r#"DELETE FROM invoice_prepayment_allocations
           WHERE id = $1
             AND target_invoice_id = $2"#,
    )
    .bind(allocation_id)
    .bind(invoice_id)
    .execute(&mut *transaction)
    .await;
    match deleted {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Prepayment allocation not found"),
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            return prepayment_locked_by_final();
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, allocation_id = %allocation_id, "delete prepayment allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release prepayment",
            );
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after prepayment release");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "release_invoice_prepayment",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "advance_invoice_id": advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit release_invoice_prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit prepayment release");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.prepayment_released",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "advance_invoice_id": advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

fn invoice_payment_row_payload(row: &sqlx::postgres::PgRow, staff_view: bool) -> Value {
    let transaction_type = row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default();
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let effective_amount_gross = if transaction_type == "reversal" {
        -amount_gross
    } else {
        amount_gross
    };
    let mut payload = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_default(),
        "transaction_type": transaction_type,
        "reverses_transaction_id": row.try_get::<Option<Uuid>, _>("reverses_transaction_id").unwrap_or_default(),
        "corrects_transaction_id": row.try_get::<Option<Uuid>, _>("corrects_transaction_id").unwrap_or_default(),
        "corrected_by_transaction_id": row.try_get::<Option<Uuid>, _>("corrected_by_transaction_id").unwrap_or_default(),
        "reversed_by_transaction_id": row.try_get::<Option<Uuid>, _>("reversed_by_transaction_id").unwrap_or_default(),
        "is_reversed": row.try_get::<bool, _>("is_reversed").unwrap_or(false),
        "amount_gross": decimal_to_string(amount_gross),
        "effective_amount_gross": decimal_to_string(effective_amount_gross),
        "payment_method": row.try_get::<String, _>("payment_method").unwrap_or_default(),
        "payment_reference": row.try_get::<Option<String>, _>("payment_reference").unwrap_or_default(),
        "received_on": row.try_get::<NaiveDate, _>("received_on").map(|value| value.to_string()).unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    if staff_view && let Some(map) = payload.as_object_mut() {
        map.insert(
            "note".to_string(),
            serde_json::json!(row.try_get::<Option<String>, _>("note").unwrap_or_default()),
        );
        map.insert(
            "payer_name".to_string(),
            serde_json::json!(
                row.try_get::<Option<String>, _>("payer_name")
                    .unwrap_or_default()
            ),
        );
        map.insert(
            "created_by".to_string(),
            serde_json::json!(row.try_get::<Uuid, _>("created_by").unwrap_or_default()),
        );
        map.insert(
            "created_by_name".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_name")
                    .unwrap_or_default()
            ),
        );
        map.insert(
            "created_by_role".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_role")
                    .unwrap_or_default()
            ),
        );
        // The VAT split staff set by hand on a payment of an advance (QA
        // 2026-11-16 S3-3); a pro rata split is not shown.
        map.insert(
            "category_split".to_string(),
            row.try_get::<Option<Value>, _>("category_split")
                .unwrap_or_default()
                .and_then(|value| advance_rows::rows_from_json(&value))
                .map(|rows| {
                    Value::Array(
                        rows.iter()
                            .map(|row| {
                                json!({
                                    "kind": advance_rows::kind_key(row.kind),
                                    "vat_rate": decimal_to_string(row.rate),
                                    "amount_gross": decimal_to_string(row.gross),
                                })
                            })
                            .collect(),
                    )
                })
                .unwrap_or(Value::Null),
        );
    }
    payload
}

async fn load_invoice_payment_history(
    state: &AppState,
    invoice_id: Uuid,
    staff_view: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query(
        r#"SELECT payment.id, payment.invoice_id, payment.transaction_type,
                  payment.reverses_transaction_id, payment.amount_gross,
                  payment.payment_method, payment.payment_reference, payment.payer_name,
                  payment.received_on, payment.note, payment.created_by,
                  payment.created_at, creator.name AS created_by_name,
                  creator.role AS created_by_role,
                  payment.corrects_transaction_id,
                  correction.id AS corrected_by_transaction_id,
                  reversal.id AS reversed_by_transaction_id,
                  (reversal.id IS NOT NULL) AS is_reversed,
                  split.rows AS category_split
           FROM invoice_payment_transactions payment
           JOIN users creator ON creator.id = payment.created_by
           LEFT JOIN invoice_payment_category_splits split
             ON split.payment_transaction_id = payment.id AND split.manual
           LEFT JOIN invoice_payment_transactions correction
             ON correction.corrects_transaction_id = payment.id
           LEFT JOIN invoice_payment_transactions reversal
             ON reversal.reverses_transaction_id = payment.id
            AND reversal.transaction_type = 'reversal'
           WHERE payment.invoice_id = $1
           ORDER BY payment.received_on DESC, payment.created_at DESC, payment.id DESC"#,
    )
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| invoice_payment_row_payload(&row, staff_view))
            .collect()
    })
}

async fn list_invoice_payments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payment access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    match load_invoice_payment_history(&state, invoice_id, true).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice payments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            )
        }
    }
}

async fn list_my_invoice_payments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };
    let invoice = match sqlx::query(
        r#"SELECT patient_id, status, released_at, portal_visible, hide_amounts_from_patient
           FROM invoices
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load portal invoice payment access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            );
        }
    };
    if invoice
        .try_get::<Uuid, _>("patient_id")
        .map(|value| value != patient_id)
        .unwrap_or(true)
        || invoice
            .try_get::<Option<DateTime<Utc>>, _>("released_at")
            .unwrap_or_default()
            .is_none()
        || !invoice
            .try_get::<bool, _>("portal_visible")
            .unwrap_or(false)
        || !invoice_is_patient_visible(&invoice.try_get::<String, _>("status").unwrap_or_default())
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if invoice
        .try_get::<bool, _>("hide_amounts_from_patient")
        .unwrap_or(true)
    {
        return err(
            StatusCode::FORBIDDEN,
            "Invoice payment amounts are hidden from patient",
        );
    }

    match load_invoice_payment_history(&state, invoice_id, false).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list portal invoice payments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            )
        }
    }
}

/// What a reader of the credit-note history may see.
#[derive(Clone, Copy)]
struct CreditNoteHistoryView {
    staff_view: bool,
    amounts_visible: bool,
    /// Credited lines name invoice lines; hidden when invoice lines are.
    lines_visible: bool,
    pdf_visible: bool,
}

impl CreditNoteHistoryView {
    fn staff() -> Self {
        Self {
            staff_view: true,
            amounts_visible: true,
            lines_visible: true,
            pdf_visible: true,
        }
    }
}

fn invoice_credit_note_row_payload(
    row: &sqlx::postgres::PgRow,
    view: CreditNoteHistoryView,
) -> Value {
    let CreditNoteHistoryView {
        staff_view,
        amounts_visible,
        lines_visible,
        pdf_visible,
    } = view;
    let transaction_type = row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default();
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let effective_amount_gross = if transaction_type == "credit_note" {
        -amount_gross
    } else {
        amount_gross
    };
    let credited_lines = credit_notes::parse_credit_note_lines(
        row.try_get::<Option<Value>, _>("line_items")
            .unwrap_or_default()
            .as_ref(),
    );
    let (line_items, vat_breakdown) = match (&credited_lines, amounts_visible && lines_visible) {
        (Some(lines), true) => (
            Value::Array(
                lines
                    .iter()
                    .map(credit_notes::CreditNoteLine::to_json)
                    .collect(),
            ),
            credit_notes::vat_breakdown_json(lines),
        ),
        _ => (Value::Null, Value::Null),
    };
    let mut payload = serde_json::json!({
        "credit_mode": row.try_get::<String, _>("credit_mode").unwrap_or_else(|_| credit_notes::CREDIT_MODE_LEGACY.to_string()),
        "line_items": line_items,
        "vat_breakdown": vat_breakdown,
        "pdf_available": pdf_visible && amounts_visible,
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_default(),
        "transaction_type": transaction_type,
        "reverses_transaction_id": row.try_get::<Option<Uuid>, _>("reverses_transaction_id").unwrap_or_default(),
        "reversed_by_transaction_id": row.try_get::<Option<Uuid>, _>("reversed_by_transaction_id").unwrap_or_default(),
        "is_reversed": row.try_get::<bool, _>("is_reversed").unwrap_or(false),
        "document_number": row.try_get::<String, _>("document_number").unwrap_or_default(),
        "reason": row.try_get::<String, _>("reason").unwrap_or_default(),
        "amounts_visible": amounts_visible,
        "amount_net": if amounts_visible { serde_json::json!(decimal_to_string(row.try_get::<Decimal, _>("amount_net").unwrap_or(Decimal::ZERO))) } else { Value::Null },
        "amount_vat": if amounts_visible { serde_json::json!(decimal_to_string(row.try_get::<Decimal, _>("amount_vat").unwrap_or(Decimal::ZERO))) } else { Value::Null },
        "amount_gross": if amounts_visible { serde_json::json!(decimal_to_string(amount_gross)) } else { Value::Null },
        "effective_amount_gross": if amounts_visible { serde_json::json!(decimal_to_string(effective_amount_gross)) } else { Value::Null },
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "issued_on": row.try_get::<NaiveDate, _>("issued_on").map(|value| value.to_string()).unwrap_or_default(),
        "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(false),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    if staff_view && let Some(map) = payload.as_object_mut() {
        map.insert(
            "created_by".to_string(),
            serde_json::json!(row.try_get::<Uuid, _>("created_by").unwrap_or_default()),
        );
        map.insert(
            "created_by_name".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_name")
                    .unwrap_or_default()
            ),
        );
        map.insert(
            "created_by_role".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_role")
                    .unwrap_or_default()
            ),
        );
    }
    payload
}

async fn load_invoice_credit_note_history(
    state: &AppState,
    invoice_id: Uuid,
    view: CreditNoteHistoryView,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query(
        r#"SELECT credit.id, credit.invoice_id, credit.transaction_type,
                  credit.reverses_transaction_id, credit.document_number,
                  credit.reason, credit.amount_net, credit.amount_vat,
                  credit.amount_gross, credit.currency, credit.issued_on,
                  credit.portal_visible, credit.created_by, credit.created_at,
                  credit.credit_mode, credit.line_items,
                  creator.name AS created_by_name, creator.role AS created_by_role,
                  reversal.id AS reversed_by_transaction_id,
                  (reversal.id IS NOT NULL) AS is_reversed
           FROM invoice_credit_note_transactions credit
           JOIN users creator ON creator.id = credit.created_by
           LEFT JOIN invoice_credit_note_transactions reversal
             ON reversal.reverses_transaction_id = credit.id
            AND reversal.transaction_type = 'reversal'
           WHERE credit.invoice_id = $1
             AND ($2::boolean = true OR credit.portal_visible = true)
           ORDER BY credit.issued_on DESC, credit.created_at DESC, credit.id DESC"#,
    )
    .bind(invoice_id)
    .bind(view.staff_view)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| invoice_credit_note_row_payload(&row, view))
            .collect()
    })
}

async fn list_invoice_credit_notes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice credit-note access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }
    match load_invoice_credit_note_history(&state, invoice_id, CreditNoteHistoryView::staff()).await
    {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice credit notes");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            )
        }
    }
}

async fn list_my_invoice_credit_notes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };
    let invoice = match sqlx::query(
        r#"SELECT patient_id, status, released_at, portal_visible, hide_amounts_from_patient,
                  line_items_visible_to_patient, pdf_visible_to_patient
           FROM invoices WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load portal credit-note access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            );
        }
    };
    if invoice
        .try_get::<Uuid, _>("patient_id")
        .map(|value| value != patient_id)
        .unwrap_or(true)
        || invoice
            .try_get::<Option<DateTime<Utc>>, _>("released_at")
            .unwrap_or_default()
            .is_none()
        || !invoice
            .try_get::<bool, _>("portal_visible")
            .unwrap_or(false)
        || !invoice_is_patient_visible(&invoice.try_get::<String, _>("status").unwrap_or_default())
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    let amounts_visible = !invoice
        .try_get::<bool, _>("hide_amounts_from_patient")
        .unwrap_or(true);
    let view = CreditNoteHistoryView {
        staff_view: false,
        amounts_visible,
        lines_visible: invoice
            .try_get::<bool, _>("line_items_visible_to_patient")
            .unwrap_or(false),
        pdf_visible: invoice
            .try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(false),
    };
    match load_invoice_credit_note_history(&state, invoice_id, view).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list portal invoice credit notes");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            )
        }
    }
}

/// Once a receipt settles the invoice, reimbursed financial documents follow.
/// The receipt is already committed, so a failure is audited, not returned.
async fn run_paid_invoice_follow_up(
    state: &AppState,
    auth: &AuthUser,
    invoice_id: Uuid,
    payment_id: Uuid,
) {
    match sqlx::query("SELECT status, paid_at FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(settlement))
            if settlement
                .try_get::<String, _>("status")
                .unwrap_or_default()
                == "paid" =>
        {
            if let Some(paid_at) = settlement
                .try_get::<Option<DateTime<Utc>>, _>("paid_at")
                .unwrap_or_default()
                && let Err(resp) = sync_reimbursed_financial_documents_for_paid_invoice(
                    state,
                    invoice_id,
                    auth.user_id,
                    paid_at,
                )
                .await
            {
                tracing::error!(
                    invoice_id = %invoice_id,
                    payment_id = %payment_id,
                    status = %resp.status(),
                    "payment committed but reimbursed document follow-up failed"
                );
                state.audit_sender.try_send(audit::domain_event(
                    "payment_follow_up_failed",
                    Some(auth.user_id),
                    "invoice",
                    Some(invoice_id),
                    serde_json::json!({
                        "payment_transaction_id": payment_id,
                        "follow_up": "reimbursed_financial_documents",
                    }),
                ));
            }
        }
        Ok(_) => {}
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load settlement for payment follow-up");
        }
    }
}

/// One receipt on an invoice, as recorded by billing or by the release of a
/// draft that notes money received before it (owner 2026-11-17).
struct PaymentReceipt<'a> {
    request_id: Uuid,
    amount_gross: Decimal,
    payment_method: &'a str,
    payment_reference: Option<String>,
    received_on: NaiveDate,
    note: Option<String>,
    accept_overpayment: bool,
    payer_name: Option<String>,
    category_split: Option<&'a [PaymentCategorySplitPart]>,
    /// The GMED account that received the money; `None` = default account.
    financial_account_id: Option<Uuid>,
}

struct RecordedPayment {
    payment_id: Uuid,
    overpayment_gross: Decimal,
    applied_advances: Vec<advance_application::AppliedAdvance>,
}

/// Records a payment on the locked, released invoice of `context` inside the
/// caller's transaction: the overpayment confirmation, the VAT split of an
/// advance, the journal and accounting entries, the settlement status, the
/// advances it lets a final invoice credit, and the audit rows. The caller
/// commits and runs the follow-ups.
async fn record_invoice_payment_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    invoice_type: &str,
    receipt: &PaymentReceipt<'_>,
    actor_id: Uuid,
) -> Result<RecordedPayment, axum::response::Response> {
    let invoice_id = context.invoice_id;
    let amount_gross = receipt.amount_gross;
    let failed = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    };
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return Err(err(
            StatusCode::CONFLICT,
            "Payments require an active released invoice",
        ));
    }
    let current_cash_paid: Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(
                  CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
               ), 0)
           FROM invoice_payment_transactions
           WHERE invoice_id = $1"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "sum invoice payments");
        failed()
    })?;
    let current_cash_refunded: Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(
                  CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END
               ), 0)
           FROM invoice_refund_transactions
           WHERE invoice_id = $1"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "sum invoice refunds");
        failed()
    })?;
    let balance_due = (context.total_gross
        - context.credited_amount
        - context.prepayment_applied_amount
        - (current_cash_paid - current_cash_refunded))
        .max(Decimal::ZERO);
    let overpayment_gross = (amount_gross - balance_due).max(Decimal::ZERO);
    if overpayment_gross > Decimal::ZERO && !receipt.accept_overpayment {
        return Err(payment_exceeds_balance(balance_due, overpayment_gross));
    }
    let category_split = match receipt.category_split {
        Some(parts) => Some(
            checked_payment_category_split(
                transaction,
                invoice_id,
                invoice_type,
                amount_gross,
                overpayment_gross,
                parts,
                None,
            )
            .await?,
        ),
        None => None,
    };

    // Who remitted the money when it was not the recipient (e.g. a grandparent
    // paying the parents' invoice); informational, not a recipient change.
    if receipt
        .payer_name
        .as_ref()
        .is_some_and(|name| name.chars().count() > 200)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payer name is too long (max 200)",
        ));
    }
    if let Some(account_id) = receipt.financial_account_id {
        check_receipt_account(
            transaction,
            account_id,
            &context.currency,
            receipt.received_on,
        )
        .await?;
    }
    let payment_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, request_id, amount_gross, payment_method,
                payment_reference, received_on, note, created_by, payer_name
           ) VALUES ($1, 'payment', $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(receipt.request_id)
    .bind(amount_gross)
    .bind(receipt.payment_method)
    .bind(receipt.payment_reference.clone())
    .bind(receipt.received_on)
    .bind(receipt.note.clone())
    .bind(actor_id)
    .bind(receipt.payer_name.clone())
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(payment_id) => payment_id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            return Err(err(
                StatusCode::CONFLICT,
                "Payments require an active released invoice",
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "insert invoice payment");
            return Err(failed());
        }
    };
    if let Some(rows) = category_split.as_deref()
        && let Err(e) =
            store_payment_category_split(transaction, invoice_id, payment_id, rows, true, actor_id)
                .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "store payment VAT split");
        return Err(failed());
    }
    if let Err(e) = insert_invoice_receipt_accounting_entries(
        transaction,
        context,
        payment_id,
        amount_gross,
        receipt.payment_method,
        receipt.payment_reference.as_deref(),
        receipt.received_on,
        actor_id,
        receipt.financial_account_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert payment accounting entries");
        return Err(failed());
    }
    if let Err(e) = recompute_invoice_settlement_status(transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after payment");
        return Err(failed());
    }
    // An advance paid after the final invoice was released settles it now.
    let applied_advances = match apply_advances_to_open_final_invoices(
        transaction,
        invoice_id,
        actor_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "apply paid advance to final invoice");
            return Err(failed());
        }
    };
    if let Err(error) = write_invoice_audit_tx(
        transaction,
        actor_id,
        "payment_recorded",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "request_id": receipt.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "overpayment_gross": decimal_to_string(overpayment_gross),
            "payment_method": receipt.payment_method,
            "payment_reference": receipt.payment_reference,
            "payer_name": receipt.payer_name,
            "received_on": receipt.received_on.to_string(),
            "patient_id": context.patient_id,
            "category_split": category_split.as_deref().map(advance_rows::rows_to_json),
            "financial_account_id": receipt.financial_account_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit payment_recorded");
        return Err(failed());
    }
    if let Err(error) = advance_application::audit_applied_advances_tx(
        transaction,
        actor_id,
        "advance_paid",
        &applied_advances,
    )
    .await
    {
        tracing::error!(%error, "audit advances applied by payment");
        return Err(failed());
    }
    Ok(RecordedPayment {
        payment_id,
        overpayment_gross,
        applied_advances,
    })
}

/// The release of a draft that notes money received before it (owner
/// 2026-11-17): the payment is recorded with that receipt day by the payment
/// path, inside the release, after the advances the release credits.
async fn record_received_payment_at_release(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    accept_overpayment: bool,
    actor_id: Uuid,
) -> Result<Option<RecordedPayment>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number, invoice.status,
                  invoice.invoice_type, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency, invoice.payment_received_on,
                  invoice.payment_received_amount, invoice.payment_received_method,
                  invoice.payment_received_transaction_id
           FROM invoices invoice
           WHERE invoice.id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "load the payment received before the invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    })?;
    let (Some(received_on), typed_amount, Some(payment_method)) = (
        row.try_get::<Option<NaiveDate>, _>("payment_received_on")
            .unwrap_or_default(),
        row.try_get::<Option<Decimal>, _>("payment_received_amount")
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("payment_received_method")
            .unwrap_or_default(),
    ) else {
        return Ok(None);
    };
    if row
        .try_get::<Option<Uuid>, _>("payment_received_transaction_id")
        .unwrap_or_default()
        .is_some()
    {
        return Ok(None);
    }
    if received_on > crate::app_time::today() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid payment date",
        ));
    }
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row.try_get("order_id").unwrap_or_default(),
        patient_id: row.try_get("patient_id").unwrap_or_default(),
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default(),
        invoice_status: row.try_get("status").unwrap_or_default(),
        total_vat: row.try_get("total_vat").unwrap_or(Decimal::ZERO),
        total_gross: row.try_get("total_gross").unwrap_or(Decimal::ZERO),
        credited_amount: row.try_get("credited_amount").unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| json!([])),
    };
    let failed = |error: sqlx::Error, what: &str| {
        tracing::error!(%error, %invoice_id, what, "resolve the payment received before the invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    };
    // No amount typed: the money received is what the invoice leaves to pay
    // now, after the advances this release credited and the advance rests it
    // set off as payments (QA verify2 B-2, fix-103: in `paid` below). It is
    // fixed on the invoice once, before the payment and the document.
    let amount_gross = match typed_amount {
        Some(amount) => amount,
        None => {
            let paid: Decimal = sqlx::query_scalar(
                r#"SELECT COALESCE(SUM(
                          CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
                       ), 0)
                   FROM invoice_payment_transactions
                   WHERE invoice_id = $1"#,
            )
            .bind(invoice_id)
            .fetch_one(&mut **transaction)
            .await
            .map_err(|error| failed(error, "sum payments"))?;
            let due = (context.total_gross
                - context.credited_amount
                - context.prepayment_applied_amount
                - paid)
                .max(Decimal::ZERO)
                .round_cents();
            if due.is_zero() {
                // Nothing left to pay: no payment, and the invoice states none.
                sqlx::query(
                    r#"UPDATE invoices
                       SET payment_received_on = NULL, payment_received_method = NULL
                       WHERE id = $1"#,
                )
                .bind(invoice_id)
                .execute(&mut **transaction)
                .await
                .map_err(|error| failed(error, "drop the note"))?;
                return Ok(None);
            }
            sqlx::query("UPDATE invoices SET payment_received_amount = $2 WHERE id = $1")
                .bind(invoice_id)
                .bind(due)
                .execute(&mut **transaction)
                .await
                .map_err(|error| failed(error, "fix the amount"))?;
            due
        }
    };
    let recorded = record_invoice_payment_tx(
        transaction,
        &context,
        &row.try_get::<String, _>("invoice_type").unwrap_or_default(),
        &PaymentReceipt {
            request_id: Uuid::new_v4(),
            amount_gross,
            payment_method: &payment_method,
            payment_reference: None,
            received_on,
            note: None,
            accept_overpayment,
            payer_name: None,
            category_split: None,
            financial_account_id: None,
        },
        actor_id,
    )
    .await?;
    sqlx::query("UPDATE invoices SET payment_received_transaction_id = $2 WHERE id = $1")
        .bind(invoice_id)
        .bind(recorded.payment_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| {
            tracing::error!(%error, %invoice_id, "link the payment received before the invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            )
        })?;
    Ok(Some(recorded))
}

async fn create_invoice_payment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateInvoicePaymentRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(amount_gross) = body.amount_gross.parse_decimal() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment amount");
    };
    // Money moves in cents: 0,005 € is a typing slip, not a payment of 0,01 €
    // (QA 2026-10-31, R3-15).
    if amount_gross != amount_gross.round_cents() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment amount");
    }
    let amount_gross = amount_gross.round_cents();
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment amount must be greater than zero",
        );
    }
    let payment_method = body.payment_method.trim();
    if !is_valid_invoice_payment_method(payment_method) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment method");
    }
    let received_on = match parse_optional_date(Some(body.received_on.as_str())) {
        Ok(Some(value)) if value <= crate::app_time::today() => value,
        _ => {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment date");
        }
    };
    let (patient_id, order_id) = match sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
        "SELECT patient_id, order_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payment context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice payment transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    // The order's advance lock before the invoice row: the release of a
    // final invoice takes them in the same order (C-S2-2).
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for payment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        );
    }
    let row = match sqlx::query(
        r#"SELECT invoice.id, invoice.order_id, invoice.patient_id,
                  invoice.invoice_number, invoice.status, invoice.invoice_type,
                  invoice.total_vat, invoice.total_gross, invoice.credited_amount,
                  invoice.prepayment_applied_amount, invoice.line_items,
                  invoice.currency
           FROM invoices invoice
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for payment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    let payment_reference = normalize_optional(body.payment_reference.as_deref());
    let note = normalize_optional(body.note.as_deref());
    let existing_request = match sqlx::query(
        r#"SELECT id, amount_gross, payment_method, payment_reference, received_on, note
           FROM invoice_payment_transactions
           WHERE invoice_id = $1
             AND request_id = $2
             AND transaction_type = 'payment'"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load payment idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    if let Some(existing) = existing_request {
        let payment_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        let same_request = existing
            .try_get::<Decimal, _>("amount_gross")
            .map(|value| value == amount_gross)
            .unwrap_or(false)
            && existing
                .try_get::<String, _>("payment_method")
                .map(|value| value == payment_method)
                .unwrap_or(false)
            && existing
                .try_get::<Option<String>, _>("payment_reference")
                .map(|value| value == payment_reference)
                .unwrap_or(false)
            && existing
                .try_get::<NaiveDate, _>("received_on")
                .map(|value| value == received_on)
                .unwrap_or(false)
            && existing
                .try_get::<Option<String>, _>("note")
                .map(|value| value == note)
                .unwrap_or(false);
        // A repeated request names the account the receipt was booked on.
        let same_account = match body.financial_account_id {
            None => true,
            Some(account_id) => match sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS (
                       SELECT 1 FROM accounting_entries
                       WHERE source_invoice_payment_transaction_id = $1
                         AND financial_account_id = $2
                   )"#,
            )
            .bind(payment_id)
            .bind(account_id)
            .fetch_one(&mut *transaction)
            .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load replayed payment account");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to record payment",
                    );
                }
            },
        };
        if !same_request || !same_account {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another payment",
            );
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "commit payment replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
        return match load_invoice_detail(&state, invoice_id, &auth).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "payment_transaction_id": payment_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }
    let payer_name = normalize_optional(body.payer_name.as_deref());
    let recorded = match record_invoice_payment_tx(
        &mut transaction,
        &context,
        &row.try_get::<String, _>("invoice_type").unwrap_or_default(),
        &PaymentReceipt {
            request_id: body.request_id,
            amount_gross,
            payment_method,
            payment_reference: payment_reference.clone(),
            received_on,
            note: note.clone(),
            accept_overpayment: body.accept_overpayment.unwrap_or(false),
            payer_name,
            category_split: body.category_split.as_deref(),
            financial_account_id: body.financial_account_id,
        },
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let RecordedPayment {
        payment_id,
        overpayment_gross,
        applied_advances,
    } = recorded;
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice payment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        );
    }

    run_paid_invoice_follow_up(&state, &auth, invoice_id, payment_id).await;
    advance_application::follow_up_applied_advances(
        &state,
        &auth,
        "advance_paid",
        &applied_advances,
    )
    .await;

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payment_recorded",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "request_id": body.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;
    // The patient learns that the money arrived (owner 2026-11-10).
    patient_notices::notify_patient(
        &state,
        invoice_id,
        patient_notices::PatientInvoiceNotice::PaymentRecorded { amount_gross },
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "payment_transaction_id": payment_id,
                "overpayment_gross": decimal_to_string(overpayment_gross),
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// After cash reaches an advance invoice: credit the order's paid advances
/// against its released final invoices that still ask for money.
async fn apply_advances_to_open_final_invoices(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    advance_invoice_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<advance_application::AppliedAdvance>, sqlx::Error> {
    let mut applied = Vec::new();
    for final_invoice_id in
        advance_application::open_final_invoices_for_advance_tx(transaction, advance_invoice_id)
            .await?
    {
        let credited = advance_application::apply_available_advances_tx(
            transaction,
            final_invoice_id,
            actor_id,
        )
        .await?;
        if !credited.is_empty() {
            recompute_invoice_settlement_status(transaction, final_invoice_id).await?;
        }
        applied.extend(credited);
    }
    Ok(applied)
}

async fn reverse_invoice_payment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, payment_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<ReverseInvoicePaymentRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let note = match normalize_optional(Some(body.note.as_str())) {
        Some(note) => note,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Reversal reason is required",
            );
        }
    };
    let reversed_on = match parse_optional_date(body.reversed_on.as_deref()) {
        Ok(Some(value)) if value <= crate::app_time::today() => value,
        Ok(None) => crate::app_time::today(),
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid reversal date"),
    };
    let (patient_id, order_id) = match sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
        "SELECT patient_id, order_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice reversal access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin payment reversal transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for payment reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    let row = match sqlx::query(
        r#"SELECT payment.amount_gross, payment.payment_method, payment.received_on,
                  payment.payment_reference, payment.transaction_type,
                  invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.issued_at, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency,
                  EXISTS (
                      SELECT 1 FROM invoice_payment_transactions reversal
                      WHERE reversal.reverses_transaction_id = payment.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed
           FROM invoice_payment_transactions payment
           JOIN invoices invoice ON invoice.id = payment.invoice_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE payment.id = $1
             AND payment.invoice_id = $2
           FOR UPDATE OF payment, invoice"#,
    )
    .bind(payment_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Payment not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock invoice payment reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if matches!(
        row.try_get::<String, _>("status")
            .unwrap_or_default()
            .as_str(),
        "draft" | "cancelled"
    ) {
        return err(
            StatusCode::CONFLICT,
            "Payment reversals require an active released invoice",
        );
    }
    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "payment"
    {
        return err(StatusCode::CONFLICT, "Only a payment can be reversed");
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return err(StatusCode::CONFLICT, "Payment was already reversed");
    }
    if row
        .try_get::<NaiveDate, _>("received_on")
        .is_ok_and(|received_on| reversed_on < received_on)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal date cannot precede the original payment",
        );
    }
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let payment_method = row
        .try_get::<String, _>("payment_method")
        .unwrap_or_else(|_| "other".to_string());
    if payment_method == credit_transfers::CREDIT_TRANSFER_METHOD {
        return err(
            StatusCode::CONFLICT,
            "This receipt is a credit transfer; reverse the transfer instead",
        );
    }
    let payment_reference = row
        .try_get::<Option<String>, _>("payment_reference")
        .unwrap_or_default();
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    let reversal_capacity = match sqlx::query(
        r#"SELECT
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_payment_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_received,
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_refund_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_refunded,
               COALESCE((
                   SELECT SUM(amount_gross)
                   FROM invoice_prepayment_allocations
                   WHERE advance_invoice_id = $1
               ), 0) AS allocated_advance"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load payment reversal capacity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to reverse payment");
        }
    };
    if reversal_capacity
        .try_get::<Decimal, _>("cash_received")
        .unwrap_or(Decimal::ZERO)
        - amount_gross
        < reversal_capacity
            .try_get::<Decimal, _>("cash_refunded")
            .unwrap_or(Decimal::ZERO)
            + reversal_capacity
                .try_get::<Decimal, _>("allocated_advance")
                .unwrap_or(Decimal::ZERO)
    {
        return err(
            StatusCode::CONFLICT,
            "Refunds and applied advances must be reversed or released before this payment can be reversed",
        );
    }
    // The reversal takes the money back out of the account it was booked on;
    // a cash account (Kasse) that spent it cannot go below zero.
    let cash_guard = match lock_invoice_cash_accounts(&mut transaction, &context, Some(payment_id))
        .await
    {
        Ok(guard) => guard,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock payment reversal cash account");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                amount_gross, payment_method, payment_reference,
                received_on, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(payment_id)
    .bind(amount_gross)
    .bind(payment_method.clone())
    .bind(payment_reference.clone())
    .bind(reversed_on)
    .bind(note.clone())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(reversal_id) => reversal_id,
        Err(sqlx::Error::Database(db_error))
            if matches!(db_error.code().as_deref(), Some("23505" | "P0001")) =>
        {
            return err(StatusCode::CONFLICT, "Payment was already reversed");
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert payment reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if let Err(e) = insert_invoice_payment_accounting_entries(
        &mut transaction,
        &context,
        reversal_id,
        "reversal",
        amount_gross,
        &payment_method,
        payment_reference.as_deref(),
        reversed_on,
        auth.user_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert reversal accounting entries");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    match cash_guard.refused(&mut transaction).await {
        Ok(None) => {}
        Ok(Some(available)) => {
            return crate::routes::company_financial_accounts::cash_account_insufficient_balance(
                available,
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "check payment reversal cash account");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "payment_reversed",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "reason": note,
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit payment_reversed");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit payment reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payment_reversed",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(serde_json::json!({
            "reversal_transaction_id": reversal_id,
            "invoice": invoice,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// Edits a recorded payment. The journal is append-only, so the original
/// receipt is reversed and the corrected receipt is appended atomically.
async fn correct_invoice_payment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, payment_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<CorrectInvoicePaymentRequest>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to correct payment";
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(raw_amount_gross) = body.amount_gross.parse_decimal() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment amount");
    };
    let amount_gross = raw_amount_gross.round_cents();
    if raw_amount_gross != amount_gross {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment amount must have at most 2 decimal places",
        );
    }
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment amount must be greater than zero",
        );
    }
    let payment_method = body.payment_method.trim();
    if !is_valid_invoice_payment_method(payment_method) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment method");
    }
    let today = crate::app_time::today();
    let received_on = match parse_optional_date(Some(body.received_on.as_str())) {
        Ok(Some(value)) if value <= today => value,
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment date"),
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(value) if value.chars().count() <= 1000 => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Correction reason is required",
            );
        }
    };
    let payment_reference = normalize_optional(body.payment_reference.as_deref());
    let note = normalize_optional(body.note.as_deref());

    let (patient_id, order_id) = match sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
        "SELECT patient_id, order_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice correction access");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin payment correction transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let row = match sqlx::query(
        r#"SELECT payment.amount_gross, payment.payment_method, payment.received_on,
                  payment.payment_reference, payment.note, payment.transaction_type,
                  payment.payer_name,
                  invoice.order_id, invoice.invoice_number, invoice.status,
                  invoice.total_vat, invoice.total_gross, invoice.credited_amount,
                  invoice.prepayment_applied_amount, invoice.line_items, invoice.currency, invoice.invoice_type,
                  EXISTS (
                      SELECT 1 FROM invoice_payment_transactions reversal
                      WHERE reversal.reverses_transaction_id = payment.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed
           FROM invoice_payment_transactions payment
           JOIN invoices invoice ON invoice.id = payment.invoice_id
           WHERE payment.id = $1
             AND payment.invoice_id = $2
           FOR UPDATE OF payment, invoice"#,
    )
    .bind(payment_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Payment not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock invoice payment correction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    let replay = match sqlx::query(
        r#"SELECT id, corrects_transaction_id, amount_gross, payment_method,
                  payment_reference, received_on, note
           FROM invoice_payment_transactions
           WHERE invoice_id = $1
             AND request_id = $2
             AND transaction_type = 'payment'"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load correction idempotency key");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some(existing) = replay {
        let same_request = existing
            .try_get::<Option<Uuid>, _>("corrects_transaction_id")
            .is_ok_and(|value| value == Some(payment_id))
            && existing
                .try_get::<Decimal, _>("amount_gross")
                .is_ok_and(|value| value == amount_gross)
            && existing
                .try_get::<String, _>("payment_method")
                .is_ok_and(|value| value == payment_method)
            && existing
                .try_get::<Option<String>, _>("payment_reference")
                .is_ok_and(|value| value == payment_reference)
            && existing
                .try_get::<NaiveDate, _>("received_on")
                .is_ok_and(|value| value == received_on)
            && existing
                .try_get::<Option<String>, _>("note")
                .is_ok_and(|value| value == note);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another payment",
            );
        }
        let corrected_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        drop(transaction);
        return match load_invoice_detail(&state, invoice_id, &auth).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "payment_transaction_id": corrected_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }

    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "payment"
    {
        return err(StatusCode::CONFLICT, "Only a payment can be corrected");
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return err(StatusCode::CONFLICT, "Payment was already reversed");
    }
    let original_amount = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let original_method = row
        .try_get::<String, _>("payment_method")
        .unwrap_or_else(|_| "other".to_string());
    let original_reference = row
        .try_get::<Option<String>, _>("payment_reference")
        .unwrap_or_default();
    let original_received_on = row.try_get::<NaiveDate, _>("received_on").unwrap_or(today);
    let original_note = row.try_get::<Option<String>, _>("note").unwrap_or_default();
    let original_payer_name = row
        .try_get::<Option<String>, _>("payer_name")
        .unwrap_or_default();
    let payer_name = match body.payer_name.as_deref() {
        Some(value) => normalize_optional(Some(value)),
        None => original_payer_name.clone(),
    };
    if payer_name
        .as_ref()
        .is_some_and(|name| name.chars().count() > 200)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payer name is too long (max 200)",
        );
    }
    if original_method == "legacy_import" {
        return err(
            StatusCode::CONFLICT,
            "Imported opening balances cannot be corrected; reverse them instead",
        );
    }
    if original_method == credit_transfers::CREDIT_TRANSFER_METHOD {
        return err(
            StatusCode::CONFLICT,
            "A credit transfer is corrected by reversing the transfer",
        );
    }
    if original_method == "mollie" {
        return err(
            StatusCode::CONFLICT,
            "Online Mollie payments cannot be edited; reverse them instead",
        );
    }
    if original_amount == amount_gross
        && original_method == payment_method
        && original_reference == payment_reference
        && original_received_on == received_on
        && original_note == note
        && original_payer_name == payer_name
        && body.category_split.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Correction does not change the payment",
        );
    }
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Payments require an active released invoice",
        );
    }

    let capacity = match sqlx::query(
        r#"SELECT
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_payment_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_received,
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_refund_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_refunded,
               COALESCE((
                   SELECT SUM(amount_gross)
                   FROM invoice_prepayment_allocations
                   WHERE advance_invoice_id = $1
               ), 0) AS allocated_advance"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load payment correction capacity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let cash_after = capacity
        .try_get::<Decimal, _>("cash_received")
        .unwrap_or(Decimal::ZERO)
        - original_amount
        + amount_gross;
    let cash_refunded = capacity
        .try_get::<Decimal, _>("cash_refunded")
        .unwrap_or(Decimal::ZERO);
    let allocated_advance = capacity
        .try_get::<Decimal, _>("allocated_advance")
        .unwrap_or(Decimal::ZERO);
    if cash_after < cash_refunded + allocated_advance {
        return err(
            StatusCode::CONFLICT,
            "Refunds and applied advances must be reversed or released before this payment can be reduced",
        );
    }
    let corrected_overpayment = (cash_after - cash_refunded + context.prepayment_applied_amount
        - (context.total_gross - context.credited_amount))
        .max(Decimal::ZERO);
    if corrected_overpayment > Decimal::ZERO && !body.accept_overpayment.unwrap_or(false) {
        return payment_exceeds_balance(
            (amount_gross - corrected_overpayment).max(Decimal::ZERO),
            corrected_overpayment,
        );
    }

    // The VAT split of the corrected receipt (owner 2026-11-15), validated
    // excluding the original payment being replaced. When `category_split` is
    // omitted on a metadata-only correction (`amount_gross == original_amount`),
    // carry forward the original payment's split (rows + manual flag) instead
    // of silently dropping it to pro rata or refusing a metadata edit on a
    // deducted advance.
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let category_split: Option<(Vec<document::VatBreakdownRow>, bool)> = match body
        .category_split
        .as_deref()
    {
        Some(parts) => match checked_payment_category_split(
            &mut transaction,
            invoice_id,
            &invoice_type,
            amount_gross,
            corrected_overpayment,
            parts,
            Some(payment_id),
        )
        .await
        {
            Ok(rows) => Some((rows, true)),
            Err(response) => return response,
        },
        None => {
            let existing_split = match sqlx::query(
                r#"SELECT rows, manual
                       FROM invoice_payment_category_splits
                       WHERE payment_transaction_id = $1"#,
            )
            .bind(payment_id)
            .fetch_optional(&mut *transaction)
            .await
            {
                Ok(row) => row,
                Err(e) => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load original payment split");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
                }
            };
            if let Some(split_row) = existing_split {
                let orig_manual = split_row.try_get::<bool, _>("manual").unwrap_or(false);
                let orig_rows = split_row
                    .try_get::<Value, _>("rows")
                    .ok()
                    .and_then(|value| advance_rows::rows_from_json(&value));
                if amount_gross == original_amount {
                    orig_rows.map(|rows| (rows, orig_manual))
                } else if orig_manual {
                    let deducted: bool = match sqlx::query_scalar(
                            "SELECT EXISTS (SELECT 1 FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1)",
                        )
                        .bind(invoice_id)
                        .fetch_one(&mut *transaction)
                        .await
                        {
                            Ok(value) => value,
                            Err(e) => {
                                tracing::error!(error = %e, invoice_id = %invoice_id, "check frozen payment split");
                                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
                            }
                        };
                    if deducted {
                        return coded_err(
                            StatusCode::CONFLICT,
                            "advance_split_frozen",
                            "The advance is already deducted on a final invoice; its split is fixed",
                            json!({}),
                        );
                    }
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "A manual VAT split must be updated when the payment amount changes",
                    );
                } else {
                    None
                }
            } else {
                None
            }
        }
    };

    // A lower corrected receipt takes money back out of the account: a cash
    // account (Kasse) that spent it cannot go below zero.
    let cash_guard = match lock_invoice_cash_accounts(&mut transaction, &context, Some(payment_id))
        .await
    {
        Ok(guard) => guard,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock payment correction cash accounts");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    // The corrected receipt stays on the account the original one was booked
    // on (QA T5-02: a cash receipt is not moved to the default bank account)
    // while that account can still take it; otherwise the default account.
    let corrected_account_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT account.id
           FROM company_financial_accounts account
           WHERE account.id IN (
                     SELECT entry.financial_account_id FROM accounting_entries entry
                     WHERE entry.source_invoice_payment_transaction_id = $1
                 )
             AND account.is_active
             AND account.opening_balance_on <= $2
             AND UPPER(account.currency) = UPPER($3)"#,
    )
    .bind(payment_id)
    .bind(received_on)
    .bind(&context.currency)
    .fetch_all(&mut *transaction)
    .await
    {
        Ok(accounts) if accounts.len() == 1 => Some(accounts[0]),
        Ok(_) => None,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load the account of the corrected payment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    // Insert the corrected payment BEFORE the reversal of the original payment:
    // `validate_invoice_payment_transaction` checks that `current_cash_paid -
    // original.amount_gross >= current_cash_refunded` on the reversal, so
    // appending the replacement first allows correcting a payment on an
    // invoice that already has a refund (as long as `cash_after >=
    // cash_refunded`, verified above).
    let corrected_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, request_id, corrects_transaction_id,
                amount_gross, payment_method, payment_reference, received_on, note, created_by,
                payer_name
           ) VALUES ($1, 'payment', $2, $3, $4, $5, $6, $7, $8, $9, $10)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .bind(payment_id)
    .bind(amount_gross)
    .bind(payment_method)
    .bind(payment_reference.clone())
    .bind(received_on)
    .bind(note.clone())
    .bind(auth.user_id)
    .bind(payer_name.clone())
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(corrected_id) => corrected_id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            return err(StatusCode::CONFLICT, db_error.message());
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert corrected payment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    // The reversal is dated today: the correction happens now, while the
    // corrected receipt keeps the real value date entered by billing.
    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                amount_gross, payment_method, payment_reference,
                received_on, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(payment_id)
    .bind(original_amount)
    .bind(original_method.clone())
    .bind(original_reference.clone())
    .bind(today)
    .bind(format!("Correction: {reason}"))
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(reversal_id) => reversal_id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Payment was already reversed");
        }
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            let msg = db_error.message();
            let user_message = if msg.to_ascii_lowercase().contains("refund") {
                "Refunds must be reversed before this payment can be reduced"
            } else if msg.to_ascii_lowercase().contains("advance")
                || msg.to_ascii_lowercase().contains("prepayment")
            {
                "Applied advances must be released before this payment can be corrected"
            } else {
                msg
            };
            return err(StatusCode::CONFLICT, user_message);
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert correction reversal");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some((rows, manual)) = category_split.as_ref()
        && let Err(e) = store_payment_category_split(
            &mut transaction,
            invoice_id,
            corrected_id,
            rows,
            *manual,
            auth.user_id,
        )
        .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %corrected_id, "store corrected payment VAT split");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(e) = insert_invoice_payment_accounting_entries(
        &mut transaction,
        &context,
        reversal_id,
        "reversal",
        original_amount,
        &original_method,
        original_reference.as_deref(),
        today,
        auth.user_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert correction reversal accounting entries");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(e) = insert_invoice_receipt_accounting_entries(
        &mut transaction,
        &context,
        corrected_id,
        amount_gross,
        payment_method,
        payment_reference.as_deref(),
        received_on,
        auth.user_id,
        corrected_account_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %corrected_id, "insert corrected payment accounting entries");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    match cash_guard.refused(&mut transaction).await {
        Ok(None) => {}
        Ok(Some(available)) => {
            return crate::routes::company_financial_accounts::cash_account_insufficient_balance(
                available,
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "check payment correction cash accounts");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let applied_advances = if invoice_type == "advance" && amount_gross > original_amount {
        match apply_advances_to_open_final_invoices(&mut transaction, invoice_id, auth.user_id)
            .await
        {
            Ok(applied) => applied,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "apply increased advance payment to open final invoices");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else {
        Vec::new()
    };
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "payment_corrected",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "reversal_transaction_id": reversal_id,
            "corrected_transaction_id": corrected_id,
            "request_id": body.request_id,
            "reason": reason,
            "before": {
                "amount_gross": decimal_to_string(original_amount),
                "payment_method": original_method,
                "payment_reference": original_reference,
                "received_on": original_received_on.to_string(),
            },
            "after": {
                "amount_gross": decimal_to_string(amount_gross),
                "payment_method": payment_method,
                "payment_reference": payment_reference,
                "received_on": received_on.to_string(),
                "category_split": category_split
                    .as_ref()
                    .map(|(rows, _)| advance_rows::rows_to_json(rows)),
                "financial_account_id": corrected_account_id,
            },
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit payment_corrected");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if !applied_advances.is_empty()
        && let Err(error) = advance_application::audit_applied_advances_tx(
            &mut transaction,
            auth.user_id,
            "advance_payment_corrected",
            &applied_advances,
        )
        .await
    {
        tracing::error!(%error, invoice_id = %invoice_id, "audit applied advances after payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    run_paid_invoice_follow_up(&state, &auth, invoice_id, corrected_id).await;
    if !applied_advances.is_empty() {
        advance_application::follow_up_applied_advances(
            &state,
            &auth,
            "advance_payment_corrected",
            &applied_advances,
        )
        .await;
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payment_corrected",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "corrected_transaction_id": corrected_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(serde_json::json!({
            "payment_transaction_id": corrected_id,
            "reversal_transaction_id": reversal_id,
            "invoice": invoice,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

async fn create_invoice_credit_note(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateInvoiceCreditNoteRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(value) if value.chars().count() <= 1000 => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Credit-note reason is required",
            );
        }
    };
    let issued_on = match parse_optional_date(Some(body.issued_on.as_str())) {
        Ok(Some(value)) if value <= crate::app_time::today() => value,
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid credit-note date"),
    };
    let selection = match body.selection() {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let request_selection = selection.to_json();
    let request_id = body.request_id;
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load credit-note access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin credit-note transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    let row = match sqlx::query(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.issued_at, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency
           FROM invoices invoice
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for credit note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Credit notes require an active released invoice",
        );
    }
    if issued_on
        < row
            .try_get::<DateTime<Utc>, _>("issued_at")
            .map(crate::app_time::date_of)
            .unwrap_or(issued_on)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Credit-note date cannot precede the invoice date",
        );
    }
    let existing_request = match sqlx::query(
        r#"SELECT id, amount_gross, reason, issued_on, portal_visible, request_selection
           FROM invoice_credit_note_transactions
           WHERE invoice_id = $1
             AND request_id = $2
             AND transaction_type = 'credit_note'"#,
    )
    .bind(invoice_id)
    .bind(request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %request_id, "load credit-note idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    if let Some(existing) = existing_request {
        // Credit notes recorded before line-level credits kept only the amount.
        let same_selection = match existing
            .try_get::<Option<Value>, _>("request_selection")
            .unwrap_or_default()
        {
            Some(stored) => stored == request_selection,
            None => match &selection {
                credit_notes::CreditSelection::Amount(amount) => existing
                    .try_get::<Decimal, _>("amount_gross")
                    .is_ok_and(|value| value == *amount),
                _ => false,
            },
        };
        let exact_replay = same_selection
            && existing
                .try_get::<String, _>("reason")
                .is_ok_and(|value| value == reason)
            && existing
                .try_get::<NaiveDate, _>("issued_on")
                .is_ok_and(|value| value == issued_on)
            && existing
                .try_get::<bool, _>("portal_visible")
                .is_ok_and(|value| value == body.portal_visible.unwrap_or(true));
        if !exact_replay {
            return err(
                StatusCode::CONFLICT,
                "Credit-note request id was already used with different data",
            );
        }
        let existing_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "finish credit-note idempotent replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
        return match load_invoice_detail(&state, invoice_id, &auth).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "credit_note_transaction_id": existing_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }
    let mut issued = match issue_credit_note_locked(
        &mut transaction,
        &context,
        &CreditNoteIssue {
            selection: &selection,
            request_selection: &request_selection,
            reason: &reason,
            issued_on,
            portal_visible: body.portal_visible.unwrap_or(true),
            request_id,
            user_id: auth.user_id,
            source_order_leistung_id: None,
            final_release_invoice_id: None,
        },
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice credit note");
        issued.discard_document().await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        );
    }
    issued.publish(&state, auth.user_id).await;
    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "credit_note_transaction_id": issued.id,
                "document_number": issued.document_number,
                "credit_mode": issued.mode,
                "amount_net": decimal_to_string(issued.net),
                "amount_vat": decimal_to_string(issued.vat),
                "amount_gross": decimal_to_string(issued.gross),
                "released_prepayment_gross": decimal_to_string(issued.released_prepayment_gross()),
                "reversed_supplier_cost_gross": decimal_to_string(issued.reversed_supplier_cost_gross()),
                "advance_credit_notes": issued.follow_ups_json(),
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// What a new credit note credits and why.
struct CreditNoteIssue<'a> {
    pub selection: &'a credit_notes::CreditSelection,
    /// Normalised selection stored for idempotent replays.
    pub request_selection: &'a Value,
    pub reason: &'a str,
    pub issued_on: NaiveDate,
    pub portal_visible: bool,
    pub request_id: Uuid,
    pub user_id: Uuid,
    /// The order service cancelled together with this credit note.
    pub source_order_leistung_id: Option<Uuid>,
    /// The final invoice whose release issued this credit note on one of its
    /// advances; the Storno of that final reverses it.
    pub final_release_invoice_id: Option<Uuid>,
}

/// A credit note issued in a transaction that has not committed yet.
struct IssuedCreditNote {
    pub id: Uuid,
    pub invoice_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub invoice_number: String,
    pub document_number: String,
    pub mode: &'static str,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
    pub currency: String,
    blob: Option<stored_documents::PendingBlob>,
    /// What the credit note released to keep the invoice's rules.
    pub room: advance_settlement::CreditRoom,
    /// Credit notes closing the rest of advances whose money this credit
    /// note released (same transaction).
    pub follow_ups: Vec<IssuedCreditNote>,
}

impl IssuedCreditNote {
    /// Removes the archived PDFs written for a transaction that did not commit.
    pub async fn discard_document(&mut self) {
        if let Some(blob) = self.blob.take() {
            blob.discard().await;
        }
        for follow_up in &mut self.follow_ups {
            if let Some(blob) = follow_up.blob.take() {
                blob.discard().await;
            }
        }
    }

    async fn publish_one(&self, state: &AppState, user_id: Uuid) {
        crate::realtime::publish_invoice_event(
            state,
            Some(user_id),
            "invoice.credit_note_created",
            self.invoice_id,
            serde_json::json!({
                "credit_note_transaction_id": self.id,
                "amount_gross": decimal_to_string(self.gross),
                "patient_id": self.patient_id,
            }),
        )
        .await;
        // A credit note shown in the portal is told to the patient (owner
        // 2026-11-10); a hidden one and a hidden invoice notify nobody.
        patient_notices::notify_patient(
            state,
            self.invoice_id,
            patient_notices::PatientInvoiceNotice::CreditNoteIssued {
                credit_note_id: self.id,
                amount_gross: self.gross,
            },
        )
        .await;
    }

    /// Realtime events after the commit.
    pub async fn publish(&self, state: &AppState, user_id: Uuid) {
        self.publish_one(state, user_id).await;
        for follow_up in &self.follow_ups {
            follow_up.publish_one(state, user_id).await;
        }
    }

    pub fn released_prepayment_gross(&self) -> Decimal {
        self.room
            .released_prepayments
            .iter()
            .map(|(_, amount)| *amount)
            .sum()
    }

    pub fn reversed_supplier_cost_gross(&self) -> Decimal {
        self.room
            .reversed_supplier_costs
            .iter()
            .map(|(_, amount)| *amount)
            .sum()
    }

    pub fn summary_json(&self) -> Value {
        serde_json::json!({
            "credit_note_transaction_id": self.id,
            "document_number": self.document_number,
            "invoice_id": self.invoice_id,
            "invoice_number": self.invoice_number,
            "amount_net": decimal_to_string(self.net),
            "amount_vat": decimal_to_string(self.vat),
            "amount_gross": decimal_to_string(self.gross),
            "currency": self.currency,
        })
    }

    pub fn follow_ups_json(&self) -> Vec<Value> {
        self.follow_ups.iter().map(Self::summary_json).collect()
    }
}

/// Issues a credit note on an invoice the transaction has locked (`context`
/// read `FOR UPDATE`): lines and VAT per rate, gapless number, balances,
/// archived PDF and the audit row, all in the caller's transaction. Advance
/// money credited into the invoice beyond its corrected total is released and
/// the rest of that advance closed (refundable), re-billed supplier costs
/// beyond it are unbilled again ([`advance_settlement`]). The caller commits
/// and, when the commit fails, discards the documents.
async fn issue_credit_note_locked(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    issue: &CreditNoteIssue<'_>,
) -> Result<IssuedCreditNote, axum::response::Response> {
    let plan = plan_credit_note_tx(transaction, context, issue.selection).await?;
    let room =
        advance_settlement::make_room_for_credit_tx(transaction, context, &plan, issue.user_id)
            .await?;
    let mut issued = store_credit_note_tx(
        transaction,
        context,
        issue,
        &plan,
        &room.released_advances,
        room.audit_json(),
    )
    .await?;
    issued.room = room;
    if let Err(error) = advance_settlement::link_reversed_allocations_to_credit_note_tx(
        transaction,
        &issued.room.reversed_allocation_ids,
        issued.id,
    )
    .await
    {
        tracing::error!(
            %error,
            invoice_id = %context.invoice_id,
            credit_note_id = %issued.id,
            "link reversed supplier allocations to credit note"
        );
        issued.discard_document().await;
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        ));
    }
    // A credit note on a final that released advance money: the money is
    // applied to what the same final still asks first (owner 2026-11-17,
    // QA3 B S1-2): the advance's unused share is VAT-corrected and moved onto
    // the final as a payment, like at the release; only the rest stays
    // refundable. The rows carry this transaction's time, so the reversal of
    // this credit note finds them (B S1-3).
    let is_final = !issued.room.released_advance_ids().is_empty()
        && sqlx::query_scalar::<_, bool>(
            "SELECT invoice_type = 'final' FROM invoices WHERE id = $1",
        )
        .bind(context.invoice_id)
        .fetch_one(&mut **transaction)
        .await
        .unwrap_or(false);
    // The advance credit notes below name this credit note as their cause,
    // not the release of the final (QA T4-11).
    let credit_note_number = issued.document_number.clone();
    if is_final {
        match advance_settlement::apply_advance_rests_tx(
            transaction,
            context.invoice_id,
            issue.user_id,
            Some(&credit_note_number),
        )
        .await
        {
            Ok(mut rests) => issued.follow_ups.append(&mut rests.credit_notes),
            Err(response) => {
                issued.discard_document().await;
                return Err(response);
            }
        }
    }
    for advance_id in issued.room.released_advance_ids() {
        // The released money is no longer needed by this invoice: the
        // advance's unused rest is closed, so the cash is refundable. On a
        // final the close names it: its Storno and the reversal of this
        // credit note give the rest back.
        match advance_settlement::close_advance_rest_tx(
            transaction,
            advance_id,
            &context.invoice_number,
            issue.user_id,
            advance_settlement::AdvanceRest::Unused,
            is_final.then_some(context.invoice_id),
            Some(&credit_note_number),
        )
        .await
        {
            Ok(Some(credit)) => issued.follow_ups.push(credit),
            Ok(None) => {}
            Err(response) => {
                issued.discard_document().await;
                return Err(response);
            }
        }
    }
    Ok(issued)
}

/// Lines, VAT and totals of a credit note on a locked invoice.
async fn plan_credit_note_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    selection: &credit_notes::CreditSelection,
) -> Result<credit_notes::CreditNotePlan, axum::response::Response> {
    let invoice_id = context.invoice_id;
    let failed = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        )
    };
    // VAT follows the credited lines: a 0 % pass-through line credits no VAT.
    let existing_credits = credit_notes::load_active_credits(transaction, invoice_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load active credit notes");
            failed()
        })?;
    // An invoice whose line snapshot carries no amounts takes credits by
    // amount, VAT as on the invoice (QA D-55/D-56).
    let creditable = credit_notes::creditable_lines_for_invoice(
        &context.line_items,
        &existing_credits,
        context.total_gross,
    );
    let planned = match (selection, creditable.is_empty()) {
        (credit_notes::CreditSelection::Amount(amount), true) => {
            Ok(credit_notes::CreditNotePlan::without_lines(
                *amount,
                context.total_vat,
                context.total_gross,
            ))
        }
        _ => credit_notes::plan_credit_note(&creditable, selection),
    };
    let plan = planned.map_err(|error| {
        err(
            if error.is_conflict() {
                StatusCode::CONFLICT
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            },
            error.message(),
        )
    })?;
    if context.credited_amount + plan.gross > context.total_gross {
        return Err(err(
            StatusCode::CONFLICT,
            "Credit note exceeds invoice total",
        ));
    }
    Ok(plan)
}

/// Stores a planned credit note: gapless number, journal row, balances,
/// archived PDF and the audit row (`extra_audit` merged into its context).
async fn store_credit_note_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    issue: &CreditNoteIssue<'_>,
    plan: &credit_notes::CreditNotePlan,
    released_advances: &[document::DeductedAdvance],
    extra_audit: Value,
) -> Result<IssuedCreditNote, axum::response::Response> {
    let invoice_id = context.invoice_id;
    let failed = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        )
    };
    // A credit note names the issuer like the invoice (§ 14 Abs. 4 Nr. 2
    // UStG): not issued while GMED's tax registration is missing (QA D2-09).
    // The document keeps the registration of this moment
    // (`issuer_tax_snapshot`, set by the database).
    release::ensure_issuer_tax_registration(transaction).await?;
    // Gapless: the counter row is locked until this transaction ends.
    let sequence = release::next_correction_number(transaction, release::SERIES_CREDIT_NOTE)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "allocate credit-note number");
            failed()
        })?;
    let document_number = release::credit_note_number("CN", issue.issued_on, sequence);
    let credit_note_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_credit_note_transactions (
                invoice_id, transaction_type, request_id, document_number, reason,
                amount_net, amount_vat, amount_gross, currency,
                issued_on, portal_visible, created_by,
                credit_mode, line_items, request_selection, source_order_leistung_id,
                released_advances, final_release_invoice_id
           ) VALUES ($1, 'credit_note', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                     $16, $17)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(issue.request_id)
    .bind(&document_number)
    .bind(issue.reason)
    .bind(plan.net)
    .bind(plan.vat)
    .bind(plan.gross)
    .bind(&context.currency)
    .bind(issue.issued_on)
    .bind(issue.portal_visible)
    .bind(issue.user_id)
    .bind(plan.mode)
    .bind(plan.line_items_json())
    .bind(issue.request_selection)
    .bind(issue.source_order_leistung_id)
    // What the document states as released: kept with it (GoBD, the PDF
    // never changes).
    .bind(
        (!released_advances.is_empty())
            .then(|| storno::deducted_advances_to_json(released_advances)),
    )
    .bind(issue.final_release_invoice_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            tracing::warn!(error = %db_error, invoice_id = %invoice_id, "credit note refused by invoice rules");
            return Err(coded_err(
                StatusCode::CONFLICT,
                "credit_note_balance_rules",
                "Credit note violates invoice balance rules",
                serde_json::json!({}),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "insert invoice credit note");
            return Err(failed());
        }
    };
    if let Err(e) = recompute_invoice_settlement_status(transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after credit note");
        return Err(failed());
    }
    // If this credit note brings credited_amount to 100% of total_gross, reopen
    // any F-C8 concierge services billed solely by this invoice back to `ready`
    // (matching full cancellation/Storno).
    let fully_credited: bool = sqlx::query_scalar(
        "SELECT total_gross > 0 AND COALESCE(credited_amount, 0) >= total_gross
         FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "check full credit after credit note");
        failed()
    })?
    .unwrap_or(false);
    if fully_credited
        && let Err(e) =
            concierge_lines::reopen_after_cancellation(transaction, invoice_id, issue.user_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "reopen concierge services after 100% credit note");
        return Err(failed());
    }
    // GoBD: the document is rendered once, at issue, and kept.
    let document = credit_note_pdf::store_issued_credit_note(
        transaction,
        invoice_id,
        credit_note_id,
        issue.user_id,
    )
    .await?;
    let mut issued = IssuedCreditNote {
        id: credit_note_id,
        invoice_id,
        patient_id: context.patient_id,
        invoice_number: context.invoice_number.clone(),
        document_number,
        mode: plan.mode,
        net: plan.net,
        vat: plan.vat,
        gross: plan.gross,
        currency: context.currency.clone(),
        blob: document.blob,
        room: advance_settlement::CreditRoom::default(),
        follow_ups: Vec::new(),
    };
    let mut audit_context = serde_json::json!({
        "document_sha256": document.sha256,
        "document_file_name": document.file_name,
        "credit_note_transaction_id": credit_note_id,
        "document_number": issued.document_number,
        "credit_mode": plan.mode,
        "credited_line_indexes": plan
            .lines
            .iter()
            .map(|line| line.invoice_line_index)
            .collect::<Vec<_>>(),
        "amount_net": decimal_to_string(plan.net),
        "amount_vat": decimal_to_string(plan.vat),
        "amount_gross": decimal_to_string(plan.gross),
        "currency": context.currency,
        "reason": issue.reason,
        "patient_id": context.patient_id,
        "source_order_leistung_id": issue.source_order_leistung_id,
    });
    if let (Some(target), Some(extra)) = (audit_context.as_object_mut(), extra_audit.as_object()) {
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
    }
    let audited = write_invoice_audit_tx(
        transaction,
        issue.user_id,
        "credit_note_created",
        invoice_id,
        audit_context,
    )
    .await;
    if let Err(e) = audited {
        tracing::error!(error = %e, invoice_id = %invoice_id, "audit invoice credit note");
        issued.discard_document().await;
        return Err(failed());
    }
    Ok(issued)
}

/// Reads what the credit-note rules need of an invoice, with its invoice
/// date; `lock` locks the invoice row for a credit note in this transaction.
async fn load_invoice_for_credit_note(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    lock: bool,
) -> Result<Option<(InvoicePaymentContext, Option<DateTime<Utc>>)>, sqlx::Error> {
    let sql = format!(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.issued_at, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency
           FROM invoices invoice
           WHERE invoice.id = $1
           {}"#,
        if lock { "FOR UPDATE OF invoice" } else { "" }
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id: row.try_get::<Option<Uuid>, _>("patient_id")?,
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    let issued_at = row
        .try_get::<Option<DateTime<Utc>>, _>("issued_at")
        .unwrap_or_default();
    Ok(Some((context, issued_at)))
}

/// A credit-note reversal written in a transaction that has not committed.
struct ReversedCreditNote {
    reversal_id: Uuid,
    amount_gross: Decimal,
    document: credit_note_pdf::IssuedCorrectionDocument,
}

/// Reverses a credit note (CNR-…, numbered, archived with its e-invoice,
/// audited) inside the caller's transaction. The caller commits, discards
/// the document when the commit fails and publishes the event.
#[allow(clippy::too_many_arguments)]
async fn reverse_credit_note_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    credit_note_id: Uuid,
    reason: &str,
    issued_on: NaiveDate,
    actor_id: Uuid,
    patient_id: Option<Uuid>,
) -> Result<ReversedCreditNote, axum::response::Response> {
    // The reversal is a numbered correction document as well (QA D2-09).
    release::ensure_issuer_tax_registration(transaction).await?;
    let row = match sqlx::query(
        r#"SELECT credit.amount_net, credit.amount_vat, credit.amount_gross,
                  credit.issued_on AS credit_issued_on,
                  credit.currency, credit.transaction_type, credit.portal_visible,
                  credit.credit_mode, credit.line_items AS credit_line_items,
                  credit.source_order_leistung_id,
                  invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency AS order_currency,
                  EXISTS (
                      SELECT 1 FROM invoice_credit_note_transactions reversal
                      WHERE reversal.reverses_transaction_id = credit.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed,
                  -- Lines this credit note gave back and another invoice billed
                  -- again: the reversal would bill them twice (R3-7). Read
                  -- from the quantities, not from which row is newer: a
                  -- clock that steps back between the credit note and the
                  -- new invoice made the reversal pass (QA 2026-11-16).
                  EXISTS (
                      SELECT 1
                      FROM invoice_order_line_allocations own
                      JOIN quotes quote ON quote.id = own.quote_id
                      CROSS JOIN LATERAL (
                          SELECT COALESCE(SUM(again.quantity), 0) AS quantity
                          FROM invoice_order_line_allocations again
                          JOIN invoices rebilling ON rebilling.id = again.invoice_id
                          WHERE again.quote_id = own.quote_id
                            AND again.quote_line_index = own.quote_line_index
                            AND again.invoice_id <> own.invoice_id
                            AND rebilling.status <> 'cancelled'
                            AND NOT invoice_quote_line_credited(
                                rebilling.id, again.quote_line_index)
                      ) rebilled
                      WHERE own.invoice_id = invoice.id
                        -- A final invoice may bill more than the quote line
                        -- (owner 2026-11-17): only billing again counts.
                        AND rebilled.quantity > 0
                        AND own.quantity + (
                            SELECT COALESCE(SUM(again.quantity), 0)
                            FROM invoice_order_line_allocations again
                            JOIN invoices rebilling ON rebilling.id = again.invoice_id
                            WHERE again.quote_id = own.quote_id
                              AND again.quote_line_index = own.quote_line_index
                              AND again.invoice_id <> own.invoice_id
                              AND rebilling.status <> 'cancelled'
                              AND NOT invoice_quote_line_credited(
                                  rebilling.id, again.quote_line_index)
                        ) > COALESCE(NULLIF(
                            quote.line_items -> own.quote_line_index ->> 'quantity', ''
                        )::NUMERIC, 0)
                  ) AS rebilled_since
           FROM invoice_credit_note_transactions credit
           JOIN invoices invoice ON invoice.id = credit.invoice_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE credit.id = $1 AND credit.invoice_id = $2
           FOR UPDATE OF credit, invoice"#,
    )
    .bind(credit_note_id)
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Err(err(StatusCode::NOT_FOUND, "Credit note not found")),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, credit_note_id = %credit_note_id, "lock credit note reversal");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    };
    if row.try_get::<bool, _>("rebilled_since").unwrap_or(false) {
        return Err(coded_err(
            StatusCode::CONFLICT,
            "credit_note_rebilled",
            "A later invoice bills these lines again; cancel or correct that invoice before reversing this credit note",
            json!({}),
        ));
    }
    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "credit_note"
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Only a credit note can be reversed",
        ));
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return Err(err(
            StatusCode::CONFLICT,
            "Credit note was already reversed",
        ));
    }
    // The credit note of a cancelled order service belongs to that
    // cancellation (owner decision 2026-09-29): reversing it alone would bill
    // a service that stays cancelled.
    if let Some(service_id) = row
        .try_get::<Option<Uuid>, _>("source_order_leistung_id")
        .unwrap_or_default()
    {
        return Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Conflict",
                "code": "credit_note_of_cancelled_order_service",
                "message": "This credit note belongs to the cancellation of an order service and cannot be reversed on its own",
                "order_leistung_id": service_id,
            })),
        )
            .into_response());
    }
    if issued_on
        < row
            .try_get::<NaiveDate, _>("credit_issued_on")
            .unwrap_or(issued_on)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal date cannot precede the credit-note date",
        ));
    }
    // If this credit note released supplier-receipt allocations back to the
    // Billing Builder pool, verify each supplier receipt is still open and
    // re-allocate the released amount so reversing the credit note cannot
    // cause double re-billing of the same receipt.
    let reversed_ext_allocations = match sqlx::query(
        r#"SELECT id, external_invoice_id,
                  COALESCE(reversed_released_gross, amount_gross) AS restore_gross
           FROM external_invoice_patient_invoice_allocations
           WHERE reversed_by_credit_note_id = $1
             AND patient_invoice_id = $2
           ORDER BY external_invoice_id, id"#,
    )
    .bind(credit_note_id)
    .bind(invoice_id)
    .fetch_all(&mut **transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(
                %error,
                invoice_id = %invoice_id,
                credit_note_id = %credit_note_id,
                "load supplier allocations released by credit note"
            );
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    };
    let mut supplier_restores: BTreeMap<Uuid, Decimal> = BTreeMap::new();
    for alloc_row in &reversed_ext_allocations {
        let external_id = alloc_row
            .try_get::<Uuid, _>("external_invoice_id")
            .unwrap_or_default();
        let restore_gross = alloc_row
            .try_get::<Decimal, _>("restore_gross")
            .unwrap_or(Decimal::ZERO);
        if restore_gross > Decimal::ZERO {
            *supplier_restores
                .entry(external_id)
                .or_insert(Decimal::ZERO) += restore_gross;
        }
    }
    if !supplier_restores.is_empty() {
        let external_ids: Vec<Uuid> = supplier_restores.keys().copied().collect();
        let locked_externals = match sqlx::query(
            r#"SELECT ei.id, ei.status,
                      COALESCE(bal.remaining_receivable_gross, 0) AS remaining_receivable_gross
               FROM external_invoices ei
               LEFT JOIN external_invoice_receivable_balances bal
                      ON bal.external_invoice_id = ei.id
               WHERE ei.id = ANY($1)
               ORDER BY ei.id
               FOR UPDATE OF ei"#,
        )
        .bind(&external_ids)
        .fetch_all(&mut **transaction)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(
                    %error,
                    invoice_id = %invoice_id,
                    credit_note_id = %credit_note_id,
                    "lock supplier receipts for credit-note reversal"
                );
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse credit note",
                ));
            }
        };
        let mut locked_by_id: std::collections::HashMap<Uuid, (String, Decimal)> =
            std::collections::HashMap::with_capacity(locked_externals.len());
        for ext_row in &locked_externals {
            let ext_id = ext_row.try_get::<Uuid, _>("id").unwrap_or_default();
            let status = ext_row.try_get::<String, _>("status").unwrap_or_default();
            let remaining = ext_row
                .try_get::<Decimal, _>("remaining_receivable_gross")
                .unwrap_or(Decimal::ZERO);
            locked_by_id.insert(ext_id, (status, remaining));
        }
        for (&ext_id, &restore_amount) in &supplier_restores {
            let ok = locked_by_id
                .get(&ext_id)
                .is_some_and(|(status, remaining)| {
                    status != "cancelled" && *remaining >= restore_amount
                });
            if !ok {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    "credit_note_external_invoice_rebilled",
                    "A supplier receipt released by this credit note was already re-billed, waived, or cancelled",
                    json!({ "external_invoice_id": ext_id }),
                ));
            }
        }
        for (&ext_id, &restore_amount) in &supplier_restores {
            if let Err(error) = sqlx::query(
                r#"INSERT INTO external_invoice_patient_invoice_allocations (
                       external_invoice_id, patient_invoice_id, amount_gross, created_by
                   ) VALUES ($1, $2, $3, $4)"#,
            )
            .bind(ext_id)
            .bind(invoice_id)
            .bind(restore_amount)
            .bind(actor_id)
            .execute(&mut **transaction)
            .await
            {
                tracing::error!(
                    %error,
                    invoice_id = %invoice_id,
                    external_invoice_id = %ext_id,
                    "restore supplier allocation on credit-note reversal"
                );
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    "credit_note_external_invoice_rebilled",
                    "A supplier receipt released by this credit note was already re-billed, waived, or cancelled",
                    json!({ "external_invoice_id": ext_id }),
                ));
            }
            if let Err(error) = audit::write_in_transaction(
                transaction,
                &audit::domain_event(
                    "restore_external_invoice_receivable_allocation",
                    Some(actor_id),
                    "external_invoice",
                    Some(ext_id),
                    json!({
                        "patient_invoice_id": invoice_id,
                        "credit_note_transaction_id": credit_note_id,
                        "amount_gross": decimal_to_string(restore_amount),
                        "automatic": true,
                        "trigger": "credit_note_reversal",
                    }),
                ),
            )
            .await
            {
                tracing::error!(%error, external_invoice_id = %ext_id, "audit restored supplier allocation");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse credit note",
                ));
            }
        }
    }
    // If this invoice bills F-C8 concierge services that were reopened by a
    // 100% credit note, lock them and refuse the reversal if any were
    // cancelled, waived, or re-billed (at sale price or via their receipt).
    match concierge_lines::conflicting_services_for_credit_note_reversal(transaction, invoice_id)
        .await
    {
        Ok(blocked) if blocked.is_empty() => {}
        Ok(blocked) => {
            return Err(coded_err(
                StatusCode::CONFLICT,
                concierge_lines::CREDIT_NOTE_CONCIERGE_REBILLED,
                "A concierge service released by this credit note was already re-billed, waived, or cancelled",
                json!({ "services_label": blocked.join(", ") }),
            ));
        }
        Err(error) => {
            tracing::error!(
                %error,
                invoice_id = %invoice_id,
                credit_note_id = %credit_note_id,
                "check concierge services for credit-note reversal"
            );
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    }
    let amount_net = row
        .try_get::<Decimal, _>("amount_net")
        .unwrap_or(Decimal::ZERO);
    let amount_vat = row
        .try_get::<Decimal, _>("amount_vat")
        .unwrap_or(Decimal::ZERO);
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let currency = row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let sequence = match release::next_correction_number(transaction, release::SERIES_CREDIT_NOTE)
        .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "allocate credit-note reversal number");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    };
    let document_number = release::credit_note_number("CNR", issued_on, sequence);
    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_credit_note_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                document_number, reason, amount_net, amount_vat, amount_gross,
                currency, issued_on, portal_visible, created_by,
                credit_mode, line_items
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(credit_note_id)
    .bind(&document_number)
    .bind(reason)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(issued_on)
    .bind(row.try_get::<bool, _>("portal_visible").unwrap_or(false))
    .bind(actor_id)
    // The reversal mirrors the credited lines, so VAT per rate reverses too.
    // `credit_line_items` are the credit note's lines; the row also carries
    // the invoice's `line_items`, which must not end up on the reversal.
    .bind(
        row.try_get::<String, _>("credit_mode")
            .unwrap_or_else(|_| credit_notes::CREDIT_MODE_LEGACY.to_string()),
    )
    .bind(
        row.try_get::<Option<Value>, _>("credit_line_items")
            .unwrap_or_default(),
    )
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            let failure = match &e {
                sqlx::Error::Database(db_error) => credit_notes::classify_reversal_insert_error(
                    db_error.code().as_deref(),
                    db_error.constraint(),
                    db_error.message(),
                ),
                _ => credit_notes::ReversalInsertFailure::Unexpected,
            };
            return Err(match failure {
                credit_notes::ReversalInsertFailure::AlreadyReversed => {
                    err(StatusCode::CONFLICT, "Credit note was already reversed")
                }
                credit_notes::ReversalInsertFailure::BusinessRule(message) => {
                    tracing::warn!(error = %e, invoice_id = %invoice_id, credit_note_id = %credit_note_id, "credit-note reversal refused by an invoice rule");
                    err(StatusCode::UNPROCESSABLE_ENTITY, &message)
                }
                credit_notes::ReversalInsertFailure::Unexpected => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, credit_note_id = %credit_note_id, "insert credit-note reversal");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to reverse credit note",
                    )
                }
            });
        }
    };
    if let Err(e) = recompute_invoice_settlement_status(transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after credit-note reversal");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        ));
    }
    // If reversing this credit note brings the invoice back below 100%
    // credited, restore any F-C8 concierge services it bills from `ready`
    // back to `billed` (mirroring `store_credit_note_tx` on full credit).
    let still_fully_credited: bool = sqlx::query_scalar(
        "SELECT total_gross > 0 AND COALESCE(credited_amount, 0) >= total_gross
         FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "check full credit after credit-note reversal");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        )
    })?
    .unwrap_or(false);
    if !still_fully_credited
        && let Err(e) = concierge_lines::mark_billed(transaction, invoice_id, actor_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "restore concierge services after credit-note reversal");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        ));
    }
    let mut document = match credit_note_pdf::store_issued_credit_note(
        transaction,
        invoice_id,
        reversal_id,
        actor_id,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let audited = write_invoice_audit_tx(
        transaction,
        actor_id,
        "credit_note_reversed",
        invoice_id,
        serde_json::json!({
            "credit_note_transaction_id": credit_note_id,
            "reversal_transaction_id": reversal_id,
            "document_number": document_number,
            "document_sha256": document.sha256,
            "amount_gross": decimal_to_string(amount_gross),
            "currency": currency,
            "reason": reason,
            "patient_id": patient_id,
        }),
    )
    .await;
    if let Err(e) = audited {
        if let Some(blob) = document.blob.take() {
            blob.discard().await;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "audit credit-note reversal");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        ));
    }
    Ok(ReversedCreditNote {
        reversal_id,
        amount_gross,
        document,
    })
}

async fn reverse_invoice_credit_note(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, credit_note_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<ReverseInvoiceCreditNoteRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(value) if value.chars().count() <= 1000 => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Reversal reason is required",
            );
        }
    };
    let issued_on = match parse_optional_date(body.issued_on.as_deref()) {
        Ok(Some(value)) if value <= crate::app_time::today() => value,
        Ok(None) => crate::app_time::today(),
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid reversal date"),
    };
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load credit-note reversal access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin credit-note reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    };
    // A credit note on a final that moved released advance money onto it
    // (QA3 B S1-2): its reversal restores the set-off as it was (B S1-3) —
    // the transfers and the advance credit notes it issued are reversed, and
    // the advances are deducted again.
    let final_credit_time = match sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"SELECT credit.created_at
           FROM invoice_credit_note_transactions credit
           JOIN invoices invoice ON invoice.id = credit.invoice_id
           WHERE credit.id = $1 AND credit.invoice_id = $2
             AND invoice.invoice_type = 'final'
             AND credit.transaction_type = 'credit_note'"#,
    )
    .bind(credit_note_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load credit note of a final");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    };
    if let Some(created_at) = final_credit_time
        && let Err(response) = advance_settlement::reverse_release_transfers_tx(
            &mut transaction,
            invoice_id,
            &reason,
            auth.user_id,
            Some(created_at),
        )
        .await
    {
        return response;
    }
    let reversed = match reverse_credit_note_tx(
        &mut transaction,
        invoice_id,
        credit_note_id,
        &reason,
        issued_on,
        auth.user_id,
        patient_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (reversal_id, amount_gross, mut document) = (
        reversed.reversal_id,
        reversed.amount_gross,
        reversed.document,
    );
    let mut reversed_advance_credits = Vec::new();
    if let Some(created_at) = final_credit_time {
        match advance_settlement::reverse_release_credit_notes_tx(
            &mut transaction,
            invoice_id,
            &reason,
            auth.user_id,
            Some(created_at),
        )
        .await
        {
            Ok(value) => reversed_advance_credits = value,
            Err(response) => {
                if let Some(blob) = document.blob.take() {
                    blob.discard().await;
                }
                return response;
            }
        }
        let reapplied = advance_application::apply_available_advances_tx(
            &mut transaction,
            invoice_id,
            auth.user_id,
        )
        .await;
        let recomputed = match reapplied {
            Ok(_) => recompute_invoice_settlement_status(&mut transaction, invoice_id).await,
            Err(error) => Err(error),
        };
        if let Err(e) = recomputed {
            tracing::error!(error = %e, invoice_id = %invoice_id, "re-apply advances after a credit-note reversal");
            if let Some(blob) = document.blob.take() {
                blob.discard().await;
            }
            for credit in &mut reversed_advance_credits {
                credit.discard_document().await;
            }
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit credit-note reversal");
        if let Some(blob) = document.blob {
            blob.discard().await;
        }
        for credit in &mut reversed_advance_credits {
            credit.discard_document().await;
        }
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        );
    }
    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.credit_note_reversed",
        invoice_id,
        serde_json::json!({
            "credit_note_transaction_id": credit_note_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;
    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(serde_json::json!({
            "reversal_transaction_id": reversal_id,
            "invoice": invoice,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

fn invoice_refund_row_payload(row: &sqlx::postgres::PgRow, staff_view: bool) -> Value {
    let transaction_type = row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default();
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let effective_amount_gross = if transaction_type == "refund" {
        -amount_gross
    } else {
        amount_gross
    };
    let mut payload = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_default(),
        "transaction_type": transaction_type,
        "reverses_transaction_id": row.try_get::<Option<Uuid>, _>("reverses_transaction_id").unwrap_or_default(),
        "reversed_by_transaction_id": row.try_get::<Option<Uuid>, _>("reversed_by_transaction_id").unwrap_or_default(),
        "is_reversed": row.try_get::<bool, _>("is_reversed").unwrap_or(false),
        "amount_gross": decimal_to_string(amount_gross),
        "effective_amount_gross": decimal_to_string(effective_amount_gross),
        "payment_method": row.try_get::<String, _>("payment_method").unwrap_or_default(),
        "payment_reference": row.try_get::<Option<String>, _>("payment_reference").unwrap_or_default(),
        "refunded_on": row.try_get::<NaiveDate, _>("refunded_on").map(|value| value.to_string()).unwrap_or_default(),
        "reason": row.try_get::<String, _>("reason").unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    if staff_view && let Some(map) = payload.as_object_mut() {
        map.insert(
            "note".to_string(),
            serde_json::json!(row.try_get::<Option<String>, _>("note").unwrap_or_default()),
        );
        map.insert(
            "created_by".to_string(),
            serde_json::json!(row.try_get::<Uuid, _>("created_by").unwrap_or_default()),
        );
        map.insert(
            "created_by_name".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_name")
                    .unwrap_or_default()
            ),
        );
        map.insert(
            "created_by_role".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_role")
                    .unwrap_or_default()
            ),
        );
    }
    payload
}

async fn load_invoice_refund_history(
    state: &AppState,
    invoice_id: Uuid,
    staff_view: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query(
        r#"SELECT refund.id, refund.invoice_id, refund.transaction_type,
                  refund.reverses_transaction_id, refund.amount_gross,
                  refund.payment_method, refund.payment_reference,
                  refund.refunded_on, refund.reason, refund.note,
                  refund.created_by, refund.created_at,
                  creator.name AS created_by_name,
                  creator.role AS created_by_role,
                  reversal.id AS reversed_by_transaction_id,
                  (reversal.id IS NOT NULL) AS is_reversed
           FROM invoice_refund_transactions refund
           JOIN users creator ON creator.id = refund.created_by
           LEFT JOIN invoice_refund_transactions reversal
             ON reversal.reverses_transaction_id = refund.id
            AND reversal.transaction_type = 'reversal'
           WHERE refund.invoice_id = $1
           ORDER BY refund.refunded_on DESC, refund.created_at DESC, refund.id DESC"#,
    )
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| invoice_refund_row_payload(&row, staff_view))
            .collect()
    })
}

async fn list_invoice_refunds(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice refund access");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds");
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }
    match load_invoice_refund_history(&state, invoice_id, true).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice refunds");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds")
        }
    }
}

async fn list_my_invoice_refunds(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };
    let invoice = match sqlx::query(
        r#"SELECT patient_id, status, released_at, portal_visible, hide_amounts_from_patient
           FROM invoices WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load portal refund access");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds");
        }
    };
    if invoice
        .try_get::<Uuid, _>("patient_id")
        .map(|value| value != patient_id)
        .unwrap_or(true)
        || invoice
            .try_get::<Option<DateTime<Utc>>, _>("released_at")
            .unwrap_or_default()
            .is_none()
        || !invoice
            .try_get::<bool, _>("portal_visible")
            .unwrap_or(false)
        || !invoice_is_patient_visible(&invoice.try_get::<String, _>("status").unwrap_or_default())
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if invoice
        .try_get::<bool, _>("hide_amounts_from_patient")
        .unwrap_or(true)
    {
        return err(
            StatusCode::FORBIDDEN,
            "Invoice refund amounts are hidden from patient",
        );
    }
    match load_invoice_refund_history(&state, invoice_id, false).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list portal invoice refunds");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds")
        }
    }
}

async fn create_invoice_refund(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateInvoiceRefundRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(raw_amount_gross) = body.amount_gross.parse_decimal() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid refund amount");
    };
    let amount_gross = raw_amount_gross.round_cents();
    if raw_amount_gross != amount_gross {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Refund amount must have at most 2 decimal places",
        );
    }
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Refund amount must be greater than zero",
        );
    }
    let payment_method = body.payment_method.trim();
    if !is_valid_invoice_refund_method(payment_method) || payment_method == "legacy_import" {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid refund method");
    }
    let refunded_on = match parse_optional_date(Some(body.refunded_on.as_str())) {
        Ok(Some(value)) if value <= crate::app_time::today() => value,
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid refund date"),
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(reason) => reason,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Refund reason is required",
            );
        }
    };
    let payment_reference = normalize_optional(body.payment_reference.as_deref());
    let note = normalize_optional(body.note.as_deref());

    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice refund context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice refund transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    let row = match sqlx::query(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.paid_amount, invoice.line_items, invoice.currency
           FROM invoices invoice
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for refund");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };

    let existing_request = match sqlx::query(
        r#"SELECT id, amount_gross, payment_method, payment_reference,
                  refunded_on, reason, note
           FROM invoice_refund_transactions
           WHERE invoice_id = $1
             AND request_id = $2
             AND transaction_type = 'refund'"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load refund idempotency key");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    if let Some(existing) = existing_request {
        let refund_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        let same_request = existing
            .try_get::<Decimal, _>("amount_gross")
            .map(|value| value == amount_gross)
            .unwrap_or(false)
            && existing
                .try_get::<String, _>("payment_method")
                .map(|value| value == payment_method)
                .unwrap_or(false)
            && existing
                .try_get::<Option<String>, _>("payment_reference")
                .map(|value| value == payment_reference)
                .unwrap_or(false)
            && existing
                .try_get::<NaiveDate, _>("refunded_on")
                .map(|value| value == refunded_on)
                .unwrap_or(false)
            && existing
                .try_get::<String, _>("reason")
                .map(|value| value == reason)
                .unwrap_or(false)
            && existing
                .try_get::<Option<String>, _>("note")
                .map(|value| value == note)
                .unwrap_or(false);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another refund",
            );
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "commit refund replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
        return match load_invoice_detail(&state, invoice_id, &auth).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "refund_transaction_id": refund_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Refunds require an active released invoice",
        );
    }
    let current_refundable = (row
        .try_get::<Decimal, _>("paid_amount")
        .unwrap_or(Decimal::ZERO)
        - (context.total_gross - context.credited_amount - context.prepayment_applied_amount)
            .max(Decimal::ZERO))
    .max(Decimal::ZERO);
    if amount_gross > current_refundable {
        return err(
            StatusCode::CONFLICT,
            "Refund exceeds the refundable cash credit",
        );
    }
    // The refund leaves the default account of the currency: a cash account
    // (Kasse) never pays out more than it holds.
    let cash_guard = match lock_invoice_cash_accounts(&mut transaction, &context, None).await {
        Ok(guard) => guard,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock refund cash account");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };

    let refund_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_refund_transactions (
                invoice_id, transaction_type, request_id, amount_gross,
                payment_method, payment_reference, refunded_on, reason,
                note, created_by
           ) VALUES ($1, 'refund', $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .bind(amount_gross)
    .bind(payment_method)
    .bind(payment_reference.clone())
    .bind(refunded_on)
    .bind(&reason)
    .bind(note.clone())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(
                StatusCode::CONFLICT,
                "Refund is no longer available; reload and try again",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "insert invoice refund");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    if let Err(e) = insert_invoice_refund_accounting_entries(
        &mut transaction,
        &context,
        refund_id,
        "refund",
        amount_gross,
        payment_method,
        payment_reference.as_deref(),
        refunded_on,
        auth.user_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "insert refund accounting entries");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }
    match cash_guard.refused(&mut transaction).await {
        Ok(None) => {}
        Ok(Some(available)) => {
            return crate::routes::company_financial_accounts::cash_account_insufficient_balance(
                available,
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "check refund cash account");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after refund");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "refund_recorded",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
            "request_id": body.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "payment_method": payment_method,
            "payment_reference": payment_reference,
            "refunded_on": refunded_on.to_string(),
            "reason": reason,
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit refund_recorded");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice refund");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.refund_recorded",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
            "request_id": body.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "refund_transaction_id": refund_id,
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

async fn reverse_invoice_refund(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, refund_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<ReverseInvoiceRefundRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(reason) => reason,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Refund reversal reason is required",
            );
        }
    };
    let reversed_on = match parse_optional_date(body.reversed_on.as_deref()) {
        Ok(Some(value)) if value <= crate::app_time::today() => value,
        Ok(None) => crate::app_time::today(),
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid reversal date"),
    };
    let (patient_id, order_id) = match sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
        "SELECT patient_id, order_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load refund reversal access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin refund reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
            );
        }
    };
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    let row = match sqlx::query(
        r#"SELECT refund.amount_gross, refund.payment_method,
                  refund.payment_reference, refund.refunded_on,
                  refund.transaction_type,
                  invoice.order_id, invoice.invoice_number, invoice.status,
                  invoice.invoice_type,
                  invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency,
                  EXISTS (
                      SELECT 1 FROM invoice_refund_transactions reversal
                      WHERE reversal.reverses_transaction_id = refund.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed
           FROM invoice_refund_transactions refund
           JOIN invoices invoice ON invoice.id = refund.invoice_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE refund.id = $1 AND refund.invoice_id = $2
           FOR UPDATE OF refund, invoice"#,
    )
    .bind(refund_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Refund not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "lock refund reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
            );
        }
    };
    if matches!(
        row.try_get::<String, _>("status")
            .unwrap_or_default()
            .as_str(),
        "draft" | "cancelled"
    ) {
        return err(
            StatusCode::CONFLICT,
            "Refund reversals require an active released invoice",
        );
    }
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "refund"
    {
        return err(StatusCode::CONFLICT, "Only a refund can be reversed");
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return err(StatusCode::CONFLICT, "Refund was already reversed");
    }
    let refunded_on = row
        .try_get::<NaiveDate, _>("refunded_on")
        .unwrap_or(reversed_on);
    if reversed_on < refunded_on {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal date cannot precede the refund date",
        );
    }
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let payment_method = row
        .try_get::<String, _>("payment_method")
        .unwrap_or_else(|_| "other".to_string());
    if payment_method == credit_transfers::CREDIT_TRANSFER_METHOD {
        return err(
            StatusCode::CONFLICT,
            "This refund is a credit transfer; reverse the transfer instead",
        );
    }
    let payment_reference = row
        .try_get::<Option<String>, _>("payment_reference")
        .unwrap_or_default();
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };

    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_refund_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                amount_gross, payment_method, payment_reference,
                refunded_on, reason, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $7, $8)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(refund_id)
    .bind(amount_gross)
    .bind(&payment_method)
    .bind(payment_reference.clone())
    .bind(reversed_on)
    .bind(&reason)
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(StatusCode::CONFLICT, "Refund was already reversed");
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "insert refund reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
            );
        }
    };
    if let Err(e) = insert_invoice_refund_accounting_entries(
        &mut transaction,
        &context,
        reversal_id,
        "reversal",
        amount_gross,
        &payment_method,
        payment_reference.as_deref(),
        reversed_on,
        auth.user_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "insert refund-reversal accounting entries");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    let applied_advances = if invoice_type == "advance" {
        match apply_advances_to_open_final_invoices(&mut transaction, invoice_id, auth.user_id)
            .await
        {
            Ok(applied) => applied,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "apply restored advance cash to open final invoices");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse refund",
                );
            }
        }
    } else {
        Vec::new()
    };
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "refund_reversed",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "reason": reason,
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit refund_reversed");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    if !applied_advances.is_empty()
        && let Err(error) = advance_application::audit_applied_advances_tx(
            &mut transaction,
            auth.user_id,
            "advance_refund_reversed",
            &applied_advances,
        )
        .await
    {
        tracing::error!(%error, invoice_id = %invoice_id, "audit applied advances after refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    if !applied_advances.is_empty() {
        advance_application::follow_up_applied_advances(
            &state,
            &auth,
            "advance_refund_reversed",
            &applied_advances,
        )
        .await;
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.refund_reversed",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(serde_json::json!({
            "reversal_transaction_id": reversal_id,
            "invoice": invoice,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

async fn get_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

async fn download_invoice_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let Some(context) = (match load_invoice_pdf_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if let Err(resp) = ensure_invoice_access(&state, &auth, context.patient_id).await {
        return resp;
    }

    let (pdf_bytes, file_name, source) =
        match invoice_pdf_for_download(&state, &context, auth.user_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    state.audit_sender.try_send(audit::domain_event(
        "download_invoice_pdf",
        Some(auth.user_id),
        "invoice",
        Some(context.invoice_id),
        serde_json::json!({
            "invoice_number": context.invoice_number,
            "source": "staff_workspace",
            "document": source,
        }),
    ));

    let disposition = crate::content_disposition::inline(&file_name);

    invoice_pdf_response(pdf_bytes, disposition, source)
}

async fn download_my_invoice_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let Some(context) = (match load_invoice_pdf_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if context.patient_id != Some(patient_id) {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if !context.released || !context.portal_visible {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if context.hide_amounts_from_patient || !context.pdf_visible_to_patient {
        return err(StatusCode::FORBIDDEN, "Invoice PDF is hidden from patient");
    }

    let (pdf_bytes, file_name, source) =
        match invoice_pdf_for_download(&state, &context, auth.user_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    state.audit_sender.try_send(audit::domain_event(
        "download_portal_invoice_pdf",
        Some(auth.user_id),
        "invoice",
        Some(context.invoice_id),
        serde_json::json!({
            "invoice_number": context.invoice_number,
            "source": "patient_portal",
            "document": source,
        }),
    ));

    let disposition = crate::content_disposition::inline(&file_name);

    invoice_pdf_response(pdf_bytes, disposition, source)
}

/// The deducted advances as the e-invoice note states them, in German like
/// the statutory texts of the XML and with the wording of the printed
/// settlement invoice: every advance invoice with its net, VAT and gross per
/// rate, then what remains of the invoice.
fn einvoice_prepayment_note(
    advances: &[document::DeductedAdvance],
    currency: &str,
    (total_net, total_vat, total_gross): (Decimal, Decimal, Decimal),
) -> Option<String> {
    if advances.is_empty() {
        return None;
    }
    let money = |value: Decimal| format_invoice_pdf_money(&value.to_string(), currency);
    let amounts = |(net, vat, gross): (Decimal, Decimal, Decimal)| {
        format!(
            "{} {}, {} {}, {} {}",
            invoice_pdf_label("de", "column_net"),
            money(net),
            invoice_pdf_label("de", "column_vat"),
            money(vat),
            invoice_pdf_label("de", "column_gross"),
            money(gross)
        )
    };
    let mut deducted = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    let mut parts = Vec::with_capacity(advances.len() + 1);
    for advance in advances {
        let rows = advance
            .rows
            .iter()
            .map(|row| {
                deducted.0 += row.net;
                deducted.1 += row.vat;
                deducted.2 += row.gross;
                format!(
                    "{}: {}",
                    invoice_pdf_vat_group_label("de", row),
                    amounts((row.net, row.vat, row.gross))
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        parts.push(format!(
            "{}: {rows}",
            invoice_pdf_advance_reference("de", advance)
        ));
    }
    parts.push(format!(
        "{}: {}",
        invoice_pdf_label("de", "remaining_amount"),
        amounts((
            total_net - deducted.0,
            total_vat - deducted.1,
            total_gross - deducted.2
        ))
    ));
    Some(format!(
        "{} (§ 14 Abs. 5 Satz 2 UStG): {}.",
        invoice_pdf_label("de", "advances_heading"),
        parts.join(". ")
    ))
}

/// What the printed invoice says about services billed ahead of their
/// delivery (§ 14 Abs. 4 Nr. 6 UStG), as the e-invoice note: EN 16931 has a
/// delivery date and an invoicing period, but no field for "not rendered
/// yet". German, like the other notes of the XML.
fn einvoice_service_note(not_rendered: document::ServicesNotRendered) -> Option<String> {
    let statement = invoice_pdf_label("de", "service_not_rendered");
    match not_rendered {
        document::ServicesNotRendered::None => None,
        document::ServicesNotRendered::All => Some(statement.to_string()),
        document::ServicesNotRendered::Some => Some(format!(
            "{}: {statement}",
            invoice_pdf_label("de", "service_remaining")
        )),
    }
}

/// Invoice data for the ZUGFeRD XML, read from the same rows the PDF uses.
async fn load_einvoice(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
) -> Result<Option<zugferd::EInvoice>, sqlx::Error> {
    let sql = format!(
        r#"SELECT i.invoice_number, i.invoice_type, i.issued_at, i.created_at, i.due_date,
                  i.currency, i.total_net, i.total_vat, i.total_gross,
                  i.prepayment_applied_amount, i.line_items, i.notes, i.order_id,
                  i.service_period_from, i.service_period_to,
                  i.payment_received_on, i.payment_received_amount,
                  i.patient_id, o.order_number,
                  {recipient_columns},
                  (SELECT jsonb_object_agg(key, value #>> '{{}}') FROM system_settings
                    WHERE key LIKE 'agency\_%') AS agency,
                  {vat_id} AS issued_vat_id,
                  {tax_number} AS issued_tax_number
           FROM invoices i
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN orders o ON o.id = i.order_id
           WHERE i.id = $1"#,
        recipient_columns = document::RECIPIENT_COLUMNS,
        // The registration of the release, not of today (QA D2-09).
        vat_id = release::issued_tax_registration_sql("i", "vat_id"),
        tax_number = release::issued_tax_registration_sql("i", "tax_number"),
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    // The buyer is the recipient printed on the invoice: the payer with the
    // payer's own address, or the patient; with the e-mail and the USt-IdNr.
    // the payer declaration gives for that recipient.
    let order_id = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let recipient = document::read_recipient(
        conn,
        &row,
        row.try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        order_id,
    )
    .await?;
    let line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| json!([]));
    // Service period, services billed ahead and deducted advances as printed
    // on the invoice.
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let (mut service_period, services_not_rendered) =
        document::load_invoice_service_timing(conn, &invoice_type, order_id, &line_items).await?;
    // The period staff set replaces the computed one, as printed; one known
    // only by its end month has no BT-73/74 days.
    if services_not_rendered != document::ServicesNotRendered::All
        && let Some(range) = document::StatedServicePeriod::from_columns(
            row.try_get("service_period_from").unwrap_or_default(),
            row.try_get("service_period_to").unwrap_or_default(),
        )
        .and_then(document::StatedServicePeriod::range)
    {
        service_period = Some(range);
    }
    let deducted_advances = document::load_deducted_advances(conn, invoice_id).await?;
    let currency = row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let total_gross = row
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    let mut prepayment_note = einvoice_prepayment_note(
        &deducted_advances,
        &currency,
        (
            row.try_get::<Decimal, _>("total_net")
                .unwrap_or(Decimal::ZERO),
            row.try_get::<Decimal, _>("total_vat")
                .unwrap_or(Decimal::ZERO),
            total_gross,
        ),
    );

    let agency = row
        .try_get::<Option<Value>, _>("agency")
        .unwrap_or_default()
        .unwrap_or_else(|| json!({}));
    let setting = |key: &str| normalize_optional(agency.get(key).and_then(Value::as_str));
    let optional = |column: &str| {
        normalize_optional(
            row.try_get::<Option<String>, _>(column)
                .unwrap_or_default()
                .as_deref(),
        )
    };
    let decimal = |value: Option<&Value>| match value {
        Some(Value::String(text)) => Decimal::from_str(text.trim()).ok(),
        Some(Value::Number(number)) => Decimal::from_str(&number.to_string()).ok(),
        _ => None,
    };

    let (seller_street, seller_postcode, seller_city) =
        zugferd::split_german_address(&setting("agency_address").unwrap_or_default());
    // The XML says what the printed invoice says: a third party who pays
    // reads the type of each service only.
    let third_party_payer = recipient.is_third_party_payer();
    let payer_catalog = if third_party_payer {
        crate::routes::documents::payer_estimate_catalog_rows(&mut *conn).await?
    } else {
        Vec::new()
    };
    // Unit and exemption reason per line (QA3, `line_terms`).
    let terms = line_terms::invoice_line_terms(&mut *conn, &line_items).await?;
    // The day of each position, as the printed row states it (XML = PDF):
    // none for a third-party payer.
    let line_days = if third_party_payer {
        Vec::new()
    } else {
        line_dates::invoice_line_days(&mut *conn, &line_items).await?
    };
    let lines = line_items
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let terms = terms.get(index).cloned().unwrap_or_default();
            let quantity = decimal(line.get("quantity")).unwrap_or(Decimal::ONE);
            let unit_net = decimal(line.get("unit_price")).unwrap_or(Decimal::ZERO);
            let vat_rate = decimal(line.get("vat_rate")).unwrap_or(Decimal::ZERO);
            let is_cost_passthrough = crate::money::json_line_pass_through(&line);
            let description = terms.german_description.as_deref().unwrap_or_else(|| {
                line.get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            });
            // The amounts the printed invoice shows: stored, or derived per
            // line for legacy lines (`invoice_pdf_line_items`).
            let (net, vat, _) = compute_invoice_line_parts(
                quantity,
                unit_net,
                vat_rate,
                money::json_discount_percent(line),
            );
            zugferd::EInvoiceLine {
                name: if third_party_payer {
                    crate::routes::documents::payer_invoice_line_label(
                        description,
                        is_cost_passthrough,
                        vat_rate,
                        &payer_catalog,
                    )
                } else {
                    description.to_string()
                },
                note: line_comments::line_comment(line).filter(|_| !third_party_payer),
                service_day: line_days.get(index).copied().flatten().map(|days| days.day),
                service_day_end: line_days
                    .get(index)
                    .copied()
                    .flatten()
                    .and_then(|days| days.until),
                quantity,
                unit_net,
                line_net: decimal(line.get("line_net")).unwrap_or(net),
                line_vat: Some(decimal(line.get("line_vat")).unwrap_or(vat)),
                vat_rate,
                is_cost_passthrough,
                unit_code: zugferd::unit_code(terms.unit.as_deref()),
                // The printed position's «Rabatt» line (XML = PDF, fix-99).
                discount: zugferd::stored_line_discount(line),
                exemption: terms.exemption,
            }
        })
        .collect();
    let issued_at = row
        .try_get::<Option<DateTime<Utc>>, _>("issued_at")
        .unwrap_or_default()
        .or(row.try_get::<DateTime<Utc>, _>("created_at").ok())
        .unwrap_or_else(Utc::now);

    // Money received before the invoice is paid already (BT-113), as the
    // printed invoice deducts it; nothing left to pay, no due date.
    // Advance rests set off at the release (owner 2026-11-17) are paid
    // already as well: the printed invoice deducts them.
    let advance_rests = document::load_set_off_advance_rests(conn, invoice_id).await?;
    if !advance_rests.is_empty() {
        let rests = advance_rests
            .iter()
            .map(|rest| {
                format!(
                    "{} {}: {}",
                    invoice_pdf_label("de", "advance_rest_set_off"),
                    rest.invoice_number.trim(),
                    format_invoice_pdf_money(&rest.amount.to_string(), &currency)
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        prepayment_note = Some(match prepayment_note {
            Some(note) => format!("{note}; {rests}"),
            None => rests,
        });
    }
    // The interim invoices that billed part of the services, as the PDF
    // names them (C F10). They are separate invoices, not prepayments: the
    // final bills only the rest, so BT-113 does not include them.
    if let Some(interims) = previous_interims_text(
        "de",
        &load_previous_interims(&mut *conn, invoice_id).await?,
        &currency,
    ) {
        prepayment_note = Some(match prepayment_note {
            Some(note) => format!("{note}; {interims}"),
            None => interims,
        });
    }
    let advances_credited = row
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO)
        + advance_rests
            .iter()
            .map(|rest| rest.amount)
            .sum::<Decimal>();
    let received_payment = document::ReceivedPayment::from_columns(
        row.try_get("payment_received_on").unwrap_or_default(),
        row.try_get("payment_received_amount").unwrap_or_default(),
    );
    let received_before = received_payment.map_or(Decimal::ZERO, |received| {
        received
            .amount
            .min((total_gross - advances_credited).max(Decimal::ZERO))
    });
    // Its day (§ 14 Abs. 4 Nr. 6 UStG) and an excess, as the PDF prints them.
    let received_note = received_payment
        .map(|received| einvoice_received_note(received, received_before, &currency));
    let prepaid_amount = advances_credited + received_before;
    let due_date = if received_before > Decimal::ZERO && prepaid_amount >= total_gross {
        None
    } else {
        row.try_get("due_date").unwrap_or_default()
    };

    Ok(Some(zugferd::EInvoice {
        number: row.try_get("invoice_number").unwrap_or_default(),
        invoice_type,
        issue_date: invoice_document_date(issued_at),
        due_date,
        service_period,
        service_note: einvoice_service_note(services_not_rendered),
        currency,
        order_number: optional("order_number"),
        buyer_reference: recipient.buyer_reference.clone(),
        note: optional("notes").filter(|_| !third_party_payer),
        seller: zugferd::EInvoiceParty {
            name: setting("agency_name").unwrap_or_default(),
            address_line: seller_street,
            address_line_two: None,
            postcode: seller_postcode,
            city: seller_city,
            country_code: setting("agency_country_code").map(|code| code.to_uppercase()),
            email: setting("agency_email"),
            vat_id: optional("issued_vat_id"),
            tax_number: optional("issued_tax_number"),
        },
        buyer: {
            let (buyer_line_one, buyer_line_two) =
                zugferd::party_address_lines(recipient.street, recipient.address_supplement);
            zugferd::EInvoiceParty {
                name: recipient.name,
                address_line: buyer_line_one,
                address_line_two: buyer_line_two,
                postcode: recipient.zip,
                city: recipient.city,
                country_code: recipient.country_code,
                email: recipient.email,
                // BT-48; EN 16931 has no tax number of the buyer, so the
                // Steuernummer stays in the snapshot and out of the XML.
                vat_id: zugferd::buyer_vat_identifier(recipient.vat_id.as_deref()),
                tax_number: None,
            }
        },
        lines,
        total_gross,
        prepaid_amount,
        prepaid_invoices: deducted_advances
            .iter()
            .map(|advance| zugferd::EInvoiceReference {
                number: advance.invoice_number.clone(),
                issue_date: advance.issue_date,
            })
            .collect(),
        prepayment_note,
        received_note,
        bank_iban: setting("agency_bank_iban"),
        bank_bic: setting("agency_bank_swift"),
        bank_holder: setting("agency_bank_holder"),
        payment_terms: None,
    }))
}

/// The printed invoice, as a ZUGFeRD hybrid when the e-invoice can be built.
async fn render_invoice_pdf_on(
    conn: &mut sqlx::PgConnection,
    context: &InvoicePdfContext,
) -> Result<Vec<u8>, &'static str> {
    let pdf = build_invoice_pdf(context)?;
    Ok(attach_zugferd_xml(conn, context, pdf).await)
}

async fn render_invoice_pdf(
    state: &AppState,
    context: &InvoicePdfContext,
) -> Result<Vec<u8>, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|error| {
        tracing::error!(%error, invoice_id = %context.invoice_id, "acquire invoice pdf connection");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build invoice PDF",
        )
    })?;
    render_invoice_pdf_on(&mut conn, context)
        .await
        .map_err(|message| err(StatusCode::INTERNAL_SERVER_ERROR, message))
}

/// Turns the rendered PDF into a ZUGFeRD hybrid when the invoice is released
/// and every mandatory EN 16931 field is known; otherwise the PDF stays as is.
async fn attach_zugferd_xml(
    conn: &mut sqlx::PgConnection,
    context: &InvoicePdfContext,
    pdf: Vec<u8>,
) -> Vec<u8> {
    if !context.released {
        return pdf;
    }
    let invoice = match load_einvoice(conn, context.invoice_id).await {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return pdf,
        Err(error) => {
            tracing::error!(%error, invoice_id = %context.invoice_id, "load zugferd invoice");
            return pdf;
        }
    };
    let missing = zugferd::missing_requirements(&invoice);
    if !missing.is_empty() {
        tracing::warn!(invoice_id = %context.invoice_id, ?missing, "released invoice pdf served without zugferd xml");
        return pdf;
    }
    let xml = zugferd::build_cii_xml(&invoice);
    match zugferd::embed_xml_in_pdf(&pdf, &xml, &context.invoice_number, context.issued_at) {
        Ok(hybrid) => hybrid,
        Err(error) => {
            tracing::error!(%error, invoice_id = %context.invoice_id, "embed zugferd xml");
            pdf
        }
    }
}

async fn download_invoice_zugferd_xml(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let row =
        match sqlx::query("SELECT patient_id, released_at, status FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "load zugferd access context");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to build e-invoice",
                );
            }
        };
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }
    let released_at = row
        .try_get::<Option<DateTime<Utc>>, _>("released_at")
        .unwrap_or_default();
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if released_at.is_none() || status == "draft" {
        return err(
            StatusCode::CONFLICT,
            "E-invoice is available only for released invoices",
        );
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "acquire zugferd connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    let invoice = match load_einvoice(&mut conn, invoice_id).await {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load zugferd invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    // An issued invoice's e-invoice is the XML embedded in its stored
    // document, so it cannot drift from the archived PDF.
    let stored_xml = match stored_documents::load(&mut conn, invoice_id, None).await {
        Ok(Some(document)) => match stored_documents::read_bytes(&document).await {
            Ok(bytes) => zugferd::extract_xml_from_pdf(&bytes),
            Err(resp) => return resp,
        },
        Ok(None) => None,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load stored invoice document for zugferd");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    let (xml, source) = match stored_xml {
        Some(xml) => (xml, "stored"),
        None => {
            let missing = zugferd::missing_requirements(&invoice);
            if !missing.is_empty() {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({
                        "message": format!("E-invoice is missing mandatory data: {}", missing.join(", ")),
                        "missing": missing,
                    })),
                )
                    .into_response();
            }
            (zugferd::build_cii_xml(&invoice), "live")
        }
    };
    state.audit_sender.try_send(audit::domain_event(
        "download_invoice_zugferd_xml",
        Some(auth.user_id),
        "invoice",
        Some(invoice_id),
        json!({ "invoice_number": invoice.number, "document": source }),
    ));
    let filename = invoice
        .number
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect::<String>();
    match axum::response::Response::builder()
        .header("content-type", "application/xml; charset=utf-8")
        .header(
            "content-disposition",
            format!(
                "attachment; filename=\"{filename}-{}\"",
                zugferd::ZUGFERD_XML_FILENAME
            ),
        )
        .header(INVOICE_DOCUMENT_SOURCE_HEADER, source)
        .body(Body::from(xml))
    {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(%error, "build zugferd xml response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            )
        }
    }
}

/// Response header naming where a served invoice document came from:
/// `stored`, `stored-on-first-download` or `draft-preview`.
const INVOICE_DOCUMENT_SOURCE_HEADER: &str = "x-gmed-invoice-document";

/// The PDF a download serves: the stored document of a released invoice
/// (stored now when it was released before documents were kept), or a live
/// preview of a draft that is marked as such and never stored.
async fn invoice_pdf_for_download(
    state: &AppState,
    context: &InvoicePdfContext,
    actor: Uuid,
) -> Result<(Vec<u8>, String, &'static str), axum::response::Response> {
    if !context.released {
        let bytes = render_invoice_pdf(state, context).await?;
        return Ok((bytes, invoice_pdf_filename(context), "draft-preview"));
    }
    let mut conn = state.db.acquire().await.map_err(|error| {
        tracing::error!(%error, invoice_id = %context.invoice_id, "acquire invoice document connection");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the invoice document",
        )
    })?;
    let (bytes, file_name, source) =
        stored_documents::released_invoice_pdf(&mut conn, context.invoice_id, actor).await?;
    if source == stored_documents::InvoicePdfSource::StoredOnFirstDownload {
        write_invoice_audit(
            state,
            actor,
            "store_invoice_document",
            context.invoice_id,
            json!({
                "trigger": stored_documents::TRIGGER_FIRST_DOWNLOAD,
                "sha256": stored_documents::sha256_hex(&bytes),
                "file_name": file_name,
            }),
        )
        .await;
    }
    Ok((bytes, file_name, source.header_value()))
}

fn invoice_pdf_response(
    pdf_bytes: Vec<u8>,
    disposition: String,
    source: &'static str,
) -> axum::response::Response {
    match axum::response::Response::builder()
        .header("content-type", "application/pdf")
        .header("content-disposition", disposition)
        .header(INVOICE_DOCUMENT_SOURCE_HEADER, source)
        .body(Body::from(pdf_bytes))
    {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(error = %error, "build invoice pdf response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build invoice PDF response",
            )
        }
    }
}

/// Dunning events of an invoice with their letters. Events recorded before
/// letters existed show the deadline their letter will carry.
async fn load_dunning_event_rows(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let term_days = dunning_letters::load_dunning_payment_term_days(&mut conn).await?;
    let order = dunning_level_order("ide");
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ide.id, ide.level, ide.note, ide.due_date_snapshot, ide.balance_due,
                  ide.sent_at, ide.created_at, ide.payment_due_date, ide.automatic,
                  u.name AS created_by_name, u.role AS created_by_role,
                  letter.file_name AS letter_file_name,
                  letter.generated_at AS letter_generated_at
           FROM invoice_dunning_events ide
           LEFT JOIN users u ON u.id = ide.created_by
           LEFT JOIN invoice_documents letter ON letter.dunning_event_id = ide.id
           WHERE ide.invoice_id = $1
           ORDER BY {order}"#
    )))
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let sent_at = row
                .try_get::<DateTime<Utc>, _>("sent_at")
                .unwrap_or_else(|_| Utc::now());
            let payment_due_date = row
                .try_get::<Option<NaiveDate>, _>("payment_due_date")
                .unwrap_or_default()
                .unwrap_or_else(|| {
                    dunning_letters::dunning_payment_due_date(
                        invoice_document_date(sent_at),
                        term_days,
                    )
                });
            let letter = row
                .try_get::<Option<String>, _>("letter_file_name")
                .unwrap_or_default()
                .map(|file_name| {
                    json!({
                        "file_name": file_name,
                        "generated_at": row
                            .try_get::<Option<DateTime<Utc>>, _>("letter_generated_at")
                            .unwrap_or_default()
                            .map(|value| value.to_rfc3339()),
                    })
                });
            // A step of the automatic run is the system's: no author, and
            // its note is worded by the UI (older rows kept an English text
            // and the oldest Billing user, QA D2-12).
            let automatic = row.try_get::<bool, _>("automatic").unwrap_or(false);
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "invoice_id": invoice_id,
                "level": row.try_get::<String, _>("level").unwrap_or_default(),
                "automatic": automatic,
                "note": if automatic {
                    None
                } else {
                    row.try_get::<Option<String>, _>("note").unwrap_or_default()
                },
                "due_date_snapshot": row.try_get::<Option<NaiveDate>, _>("due_date_snapshot").unwrap_or_default().map(|value| value.to_string()),
                "payment_due_date": payment_due_date.to_string(),
                "balance_due": decimal_to_string(row.try_get::<Decimal, _>("balance_due").unwrap_or(Decimal::ZERO)),
                "sent_at": sent_at.to_rfc3339(),
                "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "created_by_name": if automatic {
                    None
                } else {
                    row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default()
                },
                "created_by_role": if automatic {
                    None
                } else {
                    row.try_get::<Option<String>, _>("created_by_role").unwrap_or_default()
                },
                "letter": letter,
            })
        })
        .collect())
}

async fn list_dunning_events(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let Some(ctx) = (match load_invoice_dunning_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if let Err(resp) = ensure_invoice_access(&state, &auth, ctx.patient_id).await {
        return resp;
    }

    match load_dunning_event_rows(&state, ctx.invoice_id).await {
        Ok(items) => Json(items).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice dunning");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list invoice dunning events",
            )
        }
    }
}

async fn create_dunning_event(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateDunningEventRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if !is_valid_dunning_level(&body.level) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid dunning level");
    }

    let Some(ctx) = (match load_invoice_dunning_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if let Err(resp) = ensure_invoice_access(&state, &auth, ctx.patient_id).await {
        return resp;
    }

    let open_balance =
        (ctx.total_gross - ctx.credited_amount - ctx.paid_amount - ctx.prepayment_applied_amount)
            .max(Decimal::ZERO);
    // As the automatic run: money GMED already holds is not demanded.
    let balance_due = match advance_application::invoice_amount_to_pay(&state.db, invoice_id).await
    {
        Ok(value) => value.unwrap_or(open_balance),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load invoice amount to pay for dunning");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice dunning event",
            );
        }
    };
    if balance_due <= Decimal::ZERO || matches!(ctx.status.as_str(), "paid" | "cancelled") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice is not eligible for dunning",
        );
    }
    if ctx.status == "draft" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice must be sent before dunning starts",
        );
    }

    let today = crate::app_time::today();
    let Some(due_date) = ctx.due_date else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice due date is required for dunning",
        );
    };
    if due_date >= today {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice is not overdue yet",
        );
    }

    let existing_levels = match load_existing_dunning_levels(&state, invoice_id).await {
        Ok(levels) => levels,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load existing dunning levels");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate dunning sequence",
            );
        }
    };

    if let Err(message) = validate_dunning_level_transition(&existing_levels, &body.level) {
        let status = if message.contains("already exists") {
            StatusCode::CONFLICT
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        return err(status, message);
    }

    // The next letter only after the deadline of the previous one has passed
    // (as the automatic run, QA D2-06): "trotz unserer Zahlungserinnerung"
    // is true only then. The CEO may send it earlier with a reason.
    let deadline_override = match previous_dunning_deadline(&state, invoice_id, &body.level).await {
        Ok(Some((previous_level, deadline))) if !dunning_deadline_passed(deadline, today) => {
            let reason = body
                .deadline_override_reason
                .as_deref()
                .map(str::trim)
                .filter(|reason| !reason.is_empty());
            match reason {
                Some(reason) if auth.role == Role::Ceo => {
                    if !(3..=1000).contains(&reason.chars().count()) {
                        return err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "The reason for sending the next dunning level early needs 3 to 1000 characters",
                        );
                    }
                    Some(json!({
                        "reason": reason,
                        "previous_level": previous_level,
                        "previous_payment_due_date": deadline.to_string(),
                    }))
                }
                _ => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        "dunning_previous_deadline_running",
                        "The payment deadline of the previous dunning letter has not passed yet",
                        json!({
                            "previous_level": previous_level,
                            "payment_due_date": deadline.to_string(),
                            "next_level_from": (deadline + chrono::Duration::days(1)).to_string(),
                            "override_allowed": auth.role == Role::Ceo,
                        }),
                    );
                }
            }
        }
        Ok(_) => None,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load previous dunning deadline");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate dunning sequence",
            );
        }
    };

    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "create invoice dunning");
        match &error {
            sqlx::Error::Database(db_error) if db_error.code().as_deref() == Some("23505") => err(
                StatusCode::CONFLICT,
                "This dunning level already exists for this invoice",
            ),
            _ => err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice dunning event",
            ),
        }
    };
    // The event, the overdue status, the letter it sends and the audit row
    // are one step. Re-lock the invoice row and re-check live balance inside
    // the transaction so a concurrent payment/storno/credit note cannot race
    // with dunning creation.
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => return failed(error),
    };
    let locked = match sqlx::query(
        r#"SELECT status, due_date, total_gross, credited_amount,
                  paid_amount, prepayment_applied_amount
           FROM invoices
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => return failed(error),
    };
    let locked_status = locked.try_get::<String, _>("status").unwrap_or_default();
    if matches!(locked_status.as_str(), "draft" | "paid" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Invoice is no longer eligible for dunning",
        );
    }
    let Some(locked_due_date) = locked
        .try_get::<Option<NaiveDate>, _>("due_date")
        .unwrap_or_default()
        .filter(|value| *value < today)
    else {
        return err(
            StatusCode::CONFLICT,
            "Invoice is no longer overdue for dunning",
        );
    };
    let locked_open_balance = (locked
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO)
        - locked
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO)
        - locked
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO)
        - locked
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO))
    .max(Decimal::ZERO);
    let live_balance_due =
        match advance_application::invoice_amount_to_pay_on(&mut *transaction, invoice_id).await {
            Ok(value) => value.unwrap_or(locked_open_balance),
            Err(error) => return failed(error),
        };
    if live_balance_due <= Decimal::ZERO {
        return err(
            StatusCode::CONFLICT,
            "Invoice has no remaining unpaid balance for dunning",
        );
    }
    match dunning_blocks::is_blocked(&mut transaction, invoice_id).await {
        Ok(false) => {}
        Ok(true) => {
            return err(
                StatusCode::CONFLICT,
                "Dunning is blocked for this invoice; clear the dunning block first",
            );
        }
        Err(error) => return failed(error),
    }
    let payment_term_days =
        match dunning_letters::load_dunning_payment_term_days(&mut transaction).await {
            Ok(days) => days,
            Err(error) => return failed(error),
        };
    let payment_due_date = dunning_letters::dunning_payment_due_date(
        invoice_document_date(Utc::now()),
        payment_term_days,
    );
    let dunning_event_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_dunning_events (
                invoice_id, level, note, due_date_snapshot, balance_due, created_by,
                payment_due_date
           ) VALUES ($1, $2, $3, $4, $5, $6, $7)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(body.level.clone())
    .bind(body.note.clone())
    .bind(Some(locked_due_date))
    .bind(live_balance_due)
    .bind(auth.user_id)
    .bind(payment_due_date)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(error) => return failed(error),
    };
    if let Err(error) = sqlx::query(
        "UPDATE invoices
         SET status = CASE
             WHEN status IN ('paid', 'cancelled', 'overdue') THEN status
             ELSE 'overdue'
         END
         WHERE id = $1",
    )
    .bind(invoice_id)
    .execute(&mut *transaction)
    .await
    {
        return failed(error);
    }
    let letter = match dunning_letters::store_dunning_letter(
        &mut transaction,
        invoice_id,
        dunning_event_id,
        Some(auth.user_id),
    )
    .await
    {
        Ok(Some(letter)) => letter,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => return resp,
    };
    let letter_sha256 = stored_documents::sha256_hex(&letter.bytes);
    let audited = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "create_invoice_dunning_event",
        invoice_id,
        serde_json::json!({
            "level": body.level,
            "dunning_event_id": dunning_event_id,
            "balance_due": decimal_to_string(live_balance_due),
            "due_date_snapshot": locked_due_date.to_string(),
            "payment_due_date": payment_due_date.to_string(),
            "letter_file_name": letter.file_name,
            "letter_sha256": letter_sha256,
            "deadline_override": deadline_override,
        }),
    )
    .await;
    let committed = match audited {
        Ok(()) => transaction.commit().await,
        Err(error) => Err(error),
    };
    if let Err(error) = committed {
        if let Some(blob) = letter.blob {
            blob.discard().await;
        }
        return failed(error);
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.dunning_created",
        invoice_id,
        serde_json::json!({
            "dunning_event_id": dunning_event_id,
            "level": body.level,
            "status": "overdue",
            "balance_due": decimal_to_string(live_balance_due),
            "due_date_snapshot": locked_due_date.to_string(),
            "payment_due_date": payment_due_date.to_string(),
        }),
    )
    .await;

    match load_dunning_event_rows(&state, invoice_id).await {
        Ok(items) => items
            .into_iter()
            .find(|item| item["id"] == json!(dunning_event_id))
            .map(|item| Json(item).into_response())
            .unwrap_or_else(|| err(StatusCode::NOT_FOUND, "Dunning event not found")),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load created dunning event");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice dunning event",
            )
        }
    }
}

fn dunning_letter_response(
    bytes: Vec<u8>,
    file_name: &str,
    source: &'static str,
) -> axum::response::Response {
    invoice_pdf_response(bytes, crate::content_disposition::inline(file_name), source)
}

async fn download_dunning_letter(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, dunning_event_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let Some(ctx) = (match load_invoice_dunning_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, ctx.patient_id).await {
        return resp;
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "acquire dunning letter connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the dunning letter",
            );
        }
    };
    let (bytes, file_name, source) = match dunning_letters::dunning_letter_pdf(
        &mut conn,
        invoice_id,
        dunning_event_id,
        auth.user_id,
    )
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Dunning event not found"),
        Err(resp) => return resp,
    };
    write_invoice_audit(
        &state,
        auth.user_id,
        "download_dunning_letter",
        invoice_id,
        json!({
            "dunning_event_id": dunning_event_id,
            "document": source,
            "source": "staff_workspace",
        }),
    )
    .await;
    dunning_letter_response(bytes, &file_name, source)
}

/// The patient's own invoice whose PDF the patient may see, if so.
async fn portal_invoice_with_documents(
    state: &AppState,
    auth: &AuthUser,
    invoice_id: Uuid,
) -> Result<(Uuid, String), axum::response::Response> {
    auth.require_any_role(&[Role::Patient])?;
    let patient_id = resolve_self_patient_id(state, auth).await?;
    let row = sqlx::query(
        r#"SELECT i.patient_id, i.released_at IS NOT NULL AS released, i.portal_visible,
                  i.hide_amounts_from_patient, i.pdf_visible_to_patient, p.languages
           FROM invoices i
           JOIN patients p ON p.id = i.patient_id
           WHERE i.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "load portal dunning access");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Invoice not found"))?;
    if row.try_get::<Uuid, _>("patient_id").ok() != Some(patient_id)
        || !row.try_get::<bool, _>("released").unwrap_or(false)
        || !row.try_get::<bool, _>("portal_visible").unwrap_or(false)
    {
        return Err(err(StatusCode::NOT_FOUND, "Invoice not found"));
    }
    if row
        .try_get::<bool, _>("hide_amounts_from_patient")
        .unwrap_or(true)
        || !row
            .try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(false)
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Invoice documents are hidden from patient",
        ));
    }
    let language = resolve_invoice_pdf_language(
        &row.try_get::<Vec<String>, _>("languages")
            .unwrap_or_default(),
    );
    Ok((patient_id, language))
}

async fn list_my_dunning_letters(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    let (_, language) = match portal_invoice_with_documents(&state, &auth, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let invoice_number = sqlx::query_scalar::<_, Option<String>>(
        "SELECT invoice_number FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_default()
    .unwrap_or_default();
    match load_dunning_event_rows(&state, invoice_id).await {
        Ok(rows) => {
            let items = rows
                .into_iter()
                .map(|row| {
                    let level = row["level"].as_str().unwrap_or_default().to_string();
                    let file_name = row["letter"]["file_name"]
                        .as_str()
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| {
                            dunning_letters::dunning_letter_filename(&level, &invoice_number)
                        });
                    json!({
                        "id": row["id"],
                        "level": level,
                        "title": dunning_letters::dunning_letter_title(&language, &level),
                        "sent_at": row["sent_at"],
                        "payment_due_date": row["payment_due_date"],
                        "balance_due": row["balance_due"],
                        "file_name": file_name,
                    })
                })
                .collect::<Vec<_>>();
            Json(json!({ "items": items })).into_response()
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "list portal dunning letters");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list dunning letters",
            )
        }
    }
}

async fn download_my_dunning_letter(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, dunning_event_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(resp) = portal_invoice_with_documents(&state, &auth, invoice_id).await {
        return resp;
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "acquire portal dunning letter connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the dunning letter",
            );
        }
    };
    let (bytes, file_name, source) = match dunning_letters::dunning_letter_pdf(
        &mut conn,
        invoice_id,
        dunning_event_id,
        auth.user_id,
    )
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Dunning event not found"),
        Err(resp) => return resp,
    };
    write_invoice_audit(
        &state,
        auth.user_id,
        "download_dunning_letter",
        invoice_id,
        json!({
            "dunning_event_id": dunning_event_id,
            "document": source,
            "source": "patient_portal",
        }),
    )
    .await;
    dunning_letter_response(bytes, &file_name, source)
}

/// Staff-only internal note of an invoice (`POST /invoices/{id}/internal-note`).
/// Not part of the issued document, so it is editable in every status,
/// including released and cancelled invoices; the old and new text are
/// audited in the same transaction. Who prepares or settles invoices (CEO,
/// Billing, patient managers) may write it.
async fn update_invoice_internal_note(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<UpdateInvoiceInternalNoteRequest>,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) && !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let internal_note = match normalize_internal_note(body.internal_note.as_deref()) {
        Ok(value) => value,
        Err(_) => return internal_note_too_long(),
    };

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin invoice internal note update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    let current = match sqlx::query(
        "SELECT patient_id, invoice_number, internal_note FROM invoices WHERE id = $1 FOR UPDATE",
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "lock invoice for internal note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(response) = ensure_invoice_access(&state, &auth, patient_id).await {
        return response;
    }
    let previous = current
        .try_get::<Option<String>, _>("internal_note")
        .unwrap_or_default();
    if previous != internal_note {
        if let Err(error) = sqlx::query("UPDATE invoices SET internal_note = $2 WHERE id = $1")
            .bind(invoice_id)
            .bind(&internal_note)
            .execute(&mut *transaction)
            .await
        {
            tracing::error!(%error, %invoice_id, "update invoice internal note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
        let event = audit::AuditEvent {
            user_id: Some(auth.user_id),
            action: "update_invoice_internal_note".to_string(),
            entity_type: "invoice".to_string(),
            entity_id: Some(invoice_id),
            context: json!({
                "patient_id": patient_id,
                "invoice_number": current.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            }),
            old_value: Some(json!({ "internal_note": previous })),
            new_value: Some(json!({ "internal_note": internal_note })),
            ip_hash: None,
        };
        if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
            tracing::error!(%error, %invoice_id, "audit invoice internal note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit invoice internal note");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        );
    }
    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

async fn update_invoice_visibility(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<UpdateInvoiceVisibilityRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_visibility(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice visibility update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice visibility",
            );
        }
    };
    let current = match sqlx::query(
        r#"SELECT patient_id, portal_visible, hide_amounts_from_patient,
                  line_items_visible_to_patient, pdf_visible_to_patient
           FROM invoices
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice visibility context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice visibility",
            );
        }
    };

    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }
    if patient_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Portal visibility is only available for patient invoices",
        );
    }

    let portal_visible = body
        .portal_visible
        .unwrap_or_else(|| current.try_get::<bool, _>("portal_visible").unwrap_or(true));
    let hide_amounts = body.hide_amounts_from_patient.unwrap_or_else(|| {
        current
            .try_get::<bool, _>("hide_amounts_from_patient")
            .unwrap_or(false)
    });
    let line_items_visible = if !portal_visible || hide_amounts {
        false
    } else {
        body.line_items_visible_to_patient.unwrap_or_else(|| {
            current
                .try_get::<bool, _>("line_items_visible_to_patient")
                .unwrap_or(true)
        })
    };
    let pdf_visible = if !portal_visible || hide_amounts {
        false
    } else {
        body.pdf_visible_to_patient.unwrap_or_else(|| {
            current
                .try_get::<bool, _>("pdf_visible_to_patient")
                .unwrap_or(true)
        })
    };
    let visibility_note = normalize_optional(body.visibility_note.as_deref());

    match sqlx::query(
        r#"UPDATE invoices
           SET portal_visible = $2,
               hide_amounts_from_patient = $3,
               line_items_visible_to_patient = $4,
               pdf_visible_to_patient = $5,
               visibility_note = $6,
               visibility_updated_by = $7,
               visibility_updated_at = now()
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(portal_visible)
    .bind(hide_amounts)
    .bind(line_items_visible)
    .bind(pdf_visible)
    .bind(visibility_note.clone())
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            if let Err(e) = write_invoice_audit_tx(
                &mut transaction,
                auth.user_id,
                "invoice_visibility_changed",
                invoice_id,
                serde_json::json!({
                    "patient_id": patient_id,
                    "portal_visible": portal_visible,
                    "hide_amounts_from_patient": hide_amounts,
                    "line_items_visible_to_patient": line_items_visible,
                    "pdf_visible_to_patient": pdf_visible,
                    "visibility_note": visibility_note,
                }),
            )
            .await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "audit invoice visibility change");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice visibility",
                );
            }
            if let Err(e) = transaction.commit().await {
                tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice visibility change");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice visibility",
                );
            }

            crate::realtime::publish_invoice_event(
                &state,
                Some(auth.user_id),
                "invoice.visibility_changed",
                invoice_id,
                serde_json::json!({
                    "patient_id": patient_id,
                    "portal_visibility": invoice_portal_visibility_payload(
                        portal_visible,
                        hide_amounts,
                        line_items_visible,
                        pdf_visible,
                    ),
                }),
            )
            .await;

            match load_invoice_detail(&state, invoice_id, &auth).await {
                Ok(Some(invoice)) => Json(invoice).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "update invoice visibility");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice visibility",
            )
        }
    }
}

async fn update_invoice_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<UpdateInvoiceStatusRequest>,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if !is_valid_invoice_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice status");
    }
    let current = match sqlx::query(
        r#"SELECT invoice.patient_id, invoice.invoice_type, invoice.status, invoice.order_id,
                  invoice.released_at IS NOT NULL AS released,
                  COALESCE((
                      SELECT SUM(
                          CASE
                              WHEN payment.transaction_type = 'payment' THEN payment.amount_gross
                              ELSE -payment.amount_gross
                          END
                      )
                      FROM invoice_payment_transactions payment
                      WHERE payment.invoice_id = invoice.id
                  ), 0) - COALESCE((
                      SELECT SUM(
                          CASE
                              WHEN refund.transaction_type = 'refund' THEN refund.amount_gross
                              ELSE -refund.amount_gross
                          END
                      )
                      FROM invoice_refund_transactions refund
                      WHERE refund.invoice_id = invoice.id
                  ), 0) AS journal_paid_amount
           FROM invoices invoice
           WHERE invoice.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice update context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };

    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_invoice_access(&state, &auth, patient_id).await {
        return resp;
    }
    if body
        .line_items
        .as_ref()
        .is_some_and(|lines| !lines.is_null())
    {
        return if current.try_get::<bool, _>("released").unwrap_or(false) {
            err(
                StatusCode::CONFLICT,
                "The lines of a released invoice cannot change; issue a credit note",
            )
        } else {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The lines of a draft change in the draft editor",
            )
        };
    }

    let due_date = match parse_optional_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let existing_paid_amount = current
        .try_get::<Decimal, _>("journal_paid_amount")
        .unwrap_or(Decimal::ZERO);
    let requested_paid_amount = match body.paid_amount.as_ref() {
        Some(value) => match value.parse_decimal() {
            Some(value) if value >= existing_paid_amount => Some(value.round_cents()),
            Some(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Recorded payments can only be reduced through reversals",
                );
            }
            None => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid paid_amount"),
        },
        None => None,
    };
    let current_status = current.try_get::<String, _>("status").unwrap_or_default();
    if body.paid_amount.is_none()
        && matches!(body.status.as_str(), "paid" | "partially_paid")
        && body.status != current_status
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment status is derived from payment transactions and prepayments",
        );
    }
    let requested_status = body.status.clone();
    // Advance money the release of a final moved onto it is given back by
    // its Storno (verify2-A S2-3): it is no payment the patient made here.
    let release_rest_paid = if requested_status == "cancelled" {
        match state.db.acquire().await {
            Ok(mut conn) => {
                match advance_settlement::release_rest_transfers_gross(&mut conn, invoice_id).await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "load release rest transfers");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                }
            }
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load release rest transfers");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
    } else {
        Decimal::ZERO
    };
    if requested_status == "cancelled"
        && requested_paid_amount.unwrap_or(existing_paid_amount) - release_rest_paid > Decimal::ZERO
    {
        return err(
            StatusCode::CONFLICT,
            "Recorded payments must be reversed before cancellation",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice status transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    // The order's advance lock before the invoice row, as the payment of an
    // advance takes it (C-S2-2): the release of a final invoice and that
    // payment never miss each other's money and never deadlock.
    if let Some(order_id) = current
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for status");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        );
    }

    let locked_invoice = match sqlx::query(
        r#"SELECT invoice.status, invoice.invoice_type, invoice.due_date, invoice.notes,
                  invoice.invoice_number, invoice.released_at IS NOT NULL AS released,
                  invoice.prepayment_applied_amount, invoice.credited_amount,
                  invoice.invoice_scope = 'counterparty' AS counterparty, invoice.total_gross,
                  COALESCE((
                      SELECT SUM(
                          CASE WHEN payment.transaction_type = 'payment'
                               THEN payment.amount_gross ELSE -payment.amount_gross END
                      )
                      FROM invoice_payment_transactions payment
                      WHERE payment.invoice_id = invoice.id
                  ), 0) - COALESCE((
                      SELECT SUM(
                          CASE WHEN refund.transaction_type = 'refund'
                               THEN refund.amount_gross ELSE -refund.amount_gross END
                      )
                      FROM invoice_refund_transactions refund
                      WHERE refund.invoice_id = invoice.id
                  ), 0) AS journal_paid_amount
           FROM invoices invoice
           WHERE invoice.id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice status update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    let locked_status = locked_invoice
        .try_get::<String, _>("status")
        .unwrap_or_default();
    let locked_invoice_type = locked_invoice
        .try_get::<String, _>("invoice_type")
        .unwrap_or_default();
    let locked_paid_amount = locked_invoice
        .try_get::<Decimal, _>("journal_paid_amount")
        .unwrap_or(Decimal::ZERO);
    let locked_prepayment_amount = locked_invoice
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO);
    let locked_credited_amount = locked_invoice
        .try_get::<Decimal, _>("credited_amount")
        .unwrap_or(Decimal::ZERO);
    let locked_due_date = locked_invoice
        .try_get::<Option<NaiveDate>, _>("due_date")
        .unwrap_or_default();
    let locked_invoice_number = locked_invoice
        .try_get::<Option<String>, _>("invoice_number")
        .unwrap_or_default();
    let locked_released = locked_invoice
        .try_get::<bool, _>("released")
        .unwrap_or(false);
    let locked_notes = locked_invoice
        .try_get::<Option<String>, _>("notes")
        .unwrap_or_default();
    let locked_counterparty = locked_invoice
        .try_get::<bool, _>("counterparty")
        .unwrap_or(false);
    let locked_total_gross = locked_invoice
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    // Cancelling a released invoice issues its cancellation document
    // (Stornorechnung); a draft cancelled before release gets none. The
    // document prints why: like every other reversal it needs a reason of 3
    // to 1000 characters, checked before anything is written (QA T4-14); the
    // invoice's own remark is no «Grund» (QA 2026-10-31).
    let cancelling_released =
        requested_status == "cancelled" && locked_status != "cancelled" && locked_released;
    let storno_reason = if cancelling_released {
        match dunning_blocks::normalize_block_reason(body.reason.as_deref()) {
            Some(reason) => Some(reason),
            None => {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    STORNO_REASON_REQUIRED,
                    "A reason of 3 to 1000 characters is required to cancel a released invoice",
                    json!({}),
                );
            }
        }
    } else {
        None
    };
    // The Storno of a released final first gives back the advance money its
    // release moved onto it (verify2-A S2-3); real payments still block.
    let mut locked_paid_amount = locked_paid_amount;
    let mut storno_reversed_transfers: Vec<Value> = Vec::new();
    let reverses_release_rests = requested_status == "cancelled"
        && locked_status != "cancelled"
        && locked_released
        && locked_invoice_type == "final"
        && release_rest_paid > Decimal::ZERO;
    if reverses_release_rests {
        let reason = format!(
            "Stornierung der Rechnung {}",
            locked_invoice_number.clone().unwrap_or_default()
        );
        storno_reversed_transfers = match advance_settlement::reverse_release_transfers_tx(
            &mut transaction,
            invoice_id,
            &reason,
            auth.user_id,
            None,
        )
        .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        locked_paid_amount = match sqlx::query_scalar::<_, Decimal>(
            r#"SELECT COALESCE((
                       SELECT SUM(CASE WHEN payment.transaction_type = 'payment'
                                       THEN payment.amount_gross ELSE -payment.amount_gross END)
                       FROM invoice_payment_transactions payment
                       WHERE payment.invoice_id = $1
                   ), 0) - COALESCE((
                       SELECT SUM(CASE WHEN refund.transaction_type = 'refund'
                                       THEN refund.amount_gross ELSE -refund.amount_gross END)
                       FROM invoice_refund_transactions refund
                       WHERE refund.invoice_id = $1
                   ), 0)"#,
        )
        .bind(invoice_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "reload paid amount after release transfers");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        };
    }
    if locked_status == "cancelled" && requested_status != "cancelled" {
        return err(
            StatusCode::CONFLICT,
            "Cancelled invoices cannot be reactivated",
        );
    }
    // The cancellation document is final: a second request, with or without a
    // reason, changes nothing and must not read as done (QA 2026-11-01).
    if locked_status == "cancelled" {
        return err(StatusCode::CONFLICT, "The invoice is already cancelled");
    }
    // A draft becomes an invoice only by being released (sent).
    if locked_status == "draft"
        && !matches!(requested_status.as_str(), "draft" | "sent" | "cancelled")
    {
        return err(
            StatusCode::CONFLICT,
            "A draft invoice must be released before it can be settled",
        );
    }
    let settles_through_payment = requested_paid_amount.is_some()
        || matches!(requested_status.as_str(), "paid" | "partially_paid");
    // The Storno of an issued final invoice releases the advances deducted
    // on it (they cannot be released alone, money QA 2026-11-15 S1-2); a
    // final settled by advances alone may therefore be cancelled from
    // `paid`. Cash and credit notes still have to be reversed first.
    let storno_releases_advances = requested_status == "cancelled"
        && locked_invoice_type == "final"
        && locked_released
        && (locked_prepayment_amount > Decimal::ZERO || reverses_release_rests);
    if !settles_through_payment
        && !is_valid_invoice_status_transition(&locked_status, &requested_status)
        && !(storno_releases_advances && locked_status == "paid")
    {
        return err(
            StatusCode::CONFLICT,
            "Invoice status cannot move from the current status to the requested one",
        );
    }
    if requested_status == "draft" && (locked_status != "draft" || locked_released) {
        return err(
            StatusCode::CONFLICT,
            "A released invoice cannot return to draft; cancel it and issue a new invoice",
        );
    }
    // The due date is part of the issued invoice; a dunning letter sets a new
    // payment deadline instead. Released invoices without one may get it.
    if locked_released
        && locked_due_date.is_some()
        && due_date.is_some()
        && due_date != locked_due_date
    {
        return err(
            StatusCode::CONFLICT,
            "The due date of a released invoice cannot change; a payment reminder sets a new deadline",
        );
    }
    // The printed remark is part of the issued document (§ 14 UStG, GoBD,
    // QA 2026-10-31); the same text, e.g. a form's prefill, is no change.
    if locked_released && changes_released_notes(body.notes.as_deref(), locked_notes.as_deref()) {
        return err(
            StatusCode::CONFLICT,
            "The remark of a released invoice cannot change; cancel the invoice and issue a new one",
        );
    }
    let releasing = locked_status == "draft" && requested_status == "sent";
    // An overdue invoice goes back to `sent` only under a dunning block
    // (Mahnsperre) with its reason; otherwise the hourly scheduler would mark
    // it overdue again at once. The printed remark is no reason (QA 2026-10-31).
    let unblocking_overdue =
        locked_status == "overdue" && requested_status == "sent" && !settles_through_payment;
    let block_reason = if unblocking_overdue {
        match dunning_blocks::normalize_block_reason(body.reason.as_deref()) {
            Some(reason) => Some(reason),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "A reason of 3 to 1000 characters is required to move an overdue invoice back to sent; it blocks automatic dunning",
                );
            }
        }
    } else {
        None
    };
    // The cancellation document names the issuer like the invoice (QA D2-09).
    if cancelling_released
        && let Err(response) = release::ensure_issuer_tax_registration(&mut transaction).await
    {
        return response;
    }
    let invoice_date = invoice_document_date(Utc::now());
    if locked_released && due_date.is_some_and(|value| Some(value) != locked_due_date) {
        return err(
            StatusCode::CONFLICT,
            "Due date cannot be changed after the invoice is released",
        );
    }
    let release_due_date = if releasing {
        let payment_term_days =
            match release::load_invoice_payment_term_days(&mut transaction).await {
                Ok(days) => days,
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "load invoice payment term");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            };
        match release::release_due_date(invoice_date, due_date, locked_due_date, payment_term_days)
        {
            Ok(value) => Some(value),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    } else {
        None
    };
    if requested_status == "overdue" && locked_status != "overdue" {
        let effective_due_date = due_date.or(locked_invoice
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default());
        if effective_due_date.is_some_and(|value| value >= crate::app_time::today()) {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice is not past its due date",
            );
        }
    }
    if let Some(requested_paid_amount) = requested_paid_amount
        && requested_paid_amount < locked_paid_amount
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Recorded payments can only be reduced through reversals",
        );
    }
    if requested_status == "cancelled"
        && (requested_paid_amount.unwrap_or(locked_paid_amount) > Decimal::ZERO
            || (locked_prepayment_amount > Decimal::ZERO && !storno_releases_advances)
            || locked_credited_amount > Decimal::ZERO)
    {
        return err(
            StatusCode::CONFLICT,
            "Payments, prepayments and credit notes must be reversed or released before cancellation",
        );
    }

    // A repeated request (double click, parallel issue calls) waits for the
    // row lock above and then finds nothing to change: it answers with the
    // invoice as it is and writes no second audit row (QA 2026-11-15, A-6).
    let changes_notes = !locked_released
        && body
            .notes
            .as_deref()
            .is_some_and(|notes| Some(notes) != locked_notes.as_deref());
    if requested_status == locked_status
        && requested_paid_amount.is_none_or(|amount| amount == locked_paid_amount)
        && due_date.is_none_or(|value| Some(value) == locked_due_date)
        && !changes_notes
    {
        // A reason explains a status change; sent with the status the
        // invoice already has, nothing would be done and a 200 read as done
        // (QA 2026-11-19, S2-2: a Storno form reset by a reload).
        if body
            .reason
            .as_deref()
            .is_some_and(|reason| !reason.trim().is_empty())
        {
            return coded_err(
                StatusCode::CONFLICT,
                "invoice_status_unchanged",
                "The invoice already has this status; nothing was changed",
                json!({ "status": locked_status }),
            );
        }
        drop(transaction);
        return match load_invoice_detail(&state, invoice_id, &auth).await {
            Ok(Some(invoice)) => Json(invoice).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }

    let mut legacy_payment_transaction_id = None;
    if let Some(requested_paid_amount) = requested_paid_amount
        && requested_paid_amount > existing_paid_amount
    {
        let payment_row = match sqlx::query(
            r#"SELECT invoices.order_id, invoices.patient_id, invoices.invoice_number,
                      invoices.status, invoices.total_vat, invoices.total_gross,
                      invoices.credited_amount, invoices.prepayment_applied_amount,
                      invoices.line_items, invoices.currency,
                      COALESCE((
                          SELECT SUM(
                              CASE
                                  WHEN payment.transaction_type = 'payment' THEN payment.amount_gross
                                  ELSE -payment.amount_gross
                              END
                          )
                          FROM invoice_payment_transactions payment
                          WHERE payment.invoice_id = invoices.id
                      ), 0) - COALESCE((
                          SELECT SUM(
                              CASE
                                  WHEN refund.transaction_type = 'refund' THEN refund.amount_gross
                                  ELSE -refund.amount_gross
                              END
                          )
                          FROM invoice_refund_transactions refund
                          WHERE refund.invoice_id = invoices.id
                      ), 0) AS journal_paid_amount
               FROM invoices
               LEFT JOIN orders ON orders.id = invoices.order_id
               WHERE invoices.id = $1
               FOR UPDATE OF invoices"#,
        )
        .bind(invoice_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for legacy payment status update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        };
        let locked_paid_amount = payment_row
            .try_get::<Decimal, _>("journal_paid_amount")
            .unwrap_or(Decimal::ZERO);
        if locked_paid_amount != existing_paid_amount {
            return err(
                StatusCode::CONFLICT,
                "Invoice payment state changed; reload and try again",
            );
        }
        let payment_context = InvoicePaymentContext {
            invoice_id,
            order_id: payment_row
                .try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
            patient_id,
            invoice_number: payment_row
                .try_get::<String, _>("invoice_number")
                .unwrap_or_default(),
            invoice_status: payment_row
                .try_get::<String, _>("status")
                .unwrap_or_default(),
            total_vat: payment_row
                .try_get::<Decimal, _>("total_vat")
                .unwrap_or(Decimal::ZERO),
            total_gross: payment_row
                .try_get::<Decimal, _>("total_gross")
                .unwrap_or(Decimal::ZERO),
            credited_amount: payment_row
                .try_get::<Decimal, _>("credited_amount")
                .unwrap_or(Decimal::ZERO),
            prepayment_applied_amount: payment_row
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO),
            currency: payment_row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            line_items: payment_row
                .try_get::<Value, _>("line_items")
                .unwrap_or_else(|_| serde_json::json!([])),
        };
        if matches!(
            payment_context.invoice_status.as_str(),
            "draft" | "cancelled"
        ) {
            return err(
                StatusCode::CONFLICT,
                "Payments require an active released invoice",
            );
        }
        // The deprecated paid_amount field never records an overpayment:
        // receipts above the balance go through the payment journal.
        if requested_paid_amount + payment_context.prepayment_applied_amount
            > payment_context.total_gross - payment_context.credited_amount
        {
            return err(StatusCode::CONFLICT, "Payment exceeds invoice balance");
        }
        let payment_delta = requested_paid_amount - existing_paid_amount;
        let payment_id = match sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO invoice_payment_transactions (
                    invoice_id, transaction_type, amount_gross, payment_method,
                    payment_reference, received_on, note, created_by
               ) VALUES (
                    $1, 'payment', $2, 'legacy_import', 'legacy-status-api',
                    $4, 'Imported from deprecated invoice status payment field', $3
               )
               RETURNING id"#,
        )
        .bind(invoice_id)
        .bind(payment_delta)
        .bind(auth.user_id)
        .bind(crate::app_time::today())
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(payment_id) => payment_id,
            Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
                return err(StatusCode::CONFLICT, "Payment exceeds invoice balance");
            }
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "record legacy status payment transaction");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        };
        if let Err(e) = insert_invoice_payment_accounting_entries(
            &mut transaction,
            &payment_context,
            payment_id,
            "payment",
            payment_delta,
            "legacy_import",
            Some("legacy-status-api"),
            crate::app_time::today(),
            auth.user_id,
        )
        .await
        {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "record legacy status payment accounting");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
        legacy_payment_transaction_id = Some(payment_id);
    }

    if requested_status == "cancelled" && locked_invoice_type == "advance" {
        let allocation_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM invoice_prepayment_allocations
                WHERE advance_invoice_id = $1
            )",
        )
        .bind(invoice_id)
        .fetch_one(&mut *transaction)
        .await
        .unwrap_or(true);
        if allocation_exists {
            return err(
                StatusCode::CONFLICT,
                "Applied advance payment must be released before cancellation",
            );
        }
    }

    if requested_status == "cancelled"
        && let Err(error) = sqlx::query(
            "SELECT set_config('gmed.accounting_actor_id', $1, true),
                    set_config('gmed.prepayment_release_context', 'storno', true)",
        )
        .bind(auth.user_id.to_string())
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(%error, "set cancelled invoice allocation release actor");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release invoice prepayment",
        );
    }
    // The cancellation document states the advances the final deducted (the
    // Storno releases them), read before they are released (QA 2026-11-16
    // S2-3).
    let storno_deducted_advances = if cancelling_released
        && locked_prepayment_amount > Decimal::ZERO
    {
        match document::load_deducted_advances(&mut transaction, invoice_id).await {
            Ok(advances) => advances,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load advances deducted on the cancelled invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to release invoice prepayment",
                );
            }
        }
    } else {
        Vec::new()
    };
    if requested_status == "cancelled"
        && let Err(e) =
            sqlx::query("DELETE FROM invoice_prepayment_allocations WHERE target_invoice_id = $1")
                .bind(invoice_id)
                .execute(&mut *transaction)
                .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "release invoice prepayment allocations");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release invoice prepayment",
        );
    }

    // The issuer's own tax registration (§ 14 Abs. 4 Nr. 2 UStG) must be on
    // the invoice; a released invoice is immutable, so it is never numbered
    // without it.
    if releasing {
        // A counterparty invoice without an amount is no invoice: it took a
        // number and read «Оплачен» at once (QA 2026-12-08 T5-27). Only the
        // counterparty scope: a patient final whose advances cover it all
        // bills nothing more and stays releasable.
        if locked_counterparty && locked_total_gross <= Decimal::ZERO {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                counterparty::ZERO_TOTAL_RELEASE,
                "A counterparty invoice without an amount cannot be released",
                json!({}),
            );
        }
        if locked_invoice_type == "advance" {
            match release::advance_on_closed_order(&mut transaction, invoice_id).await {
                Ok(false) => {}
                Ok(true) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        release::ADVANCE_ON_CLOSED_ORDER,
                        "The order is already cancelled or completed; cancel this advance draft",
                        json!({}),
                    );
                }
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "check the order status of an advance");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
            // A draft advance left behind when the final invoice was made
            // would bill the amount twice (QA 2026-11-01, X1 N1).
            match release::active_final_invoice_on_quote(&mut transaction, invoice_id).await {
                Ok(false) => {}
                Ok(true) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        release::ADVANCE_BESIDE_FINAL,
                        "A final invoice already bills this quote; cancel this advance draft",
                        json!({}),
                    );
                }
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "check the final invoice beside an advance");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
            // Each VAT share of a prepayment advance (also a manual split)
            // within what its group has open now, beside interim invoices
            // and the order's other advances (money QA 2026-11-15, C-S3-2).
            match advance_shares_exceed_open_groups(&state, &mut transaction, invoice_id).await {
                Ok(false) => {}
                Ok(true) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        ADVANCE_SHARE_OVER_OPEN,
                        "A share exceeds what its VAT group has left to bill",
                        json!({}),
                    );
                }
                Err(response) => return response,
            }
            // The same for an interim invoice made after the draft.
            match release::advance_exceeds_unbilled_quote(&mut transaction, invoice_id).await {
                Ok(false) => {}
                Ok(true) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        release::ADVANCE_OVER_BILLED,
                        "The advance exceeds what this quote has left to bill",
                        json!({}),
                    );
                }
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "check the unbilled quote of an advance");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
        }
        if locked_invoice_type == "interim" {
            // An advance released after the draft was made asks for the same lines.
            match release::interim_exceeds_open_advance(&mut transaction, invoice_id).await {
                Ok(false) => {}
                Ok(true) => return interim_over_open_advance(),
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "check the open advance beside an interim invoice");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
        }
        match release::passthrough_lines_with_vat(&mut transaction, invoice_id).await {
            Ok(lines) if lines.is_empty() => {}
            Ok(lines) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    release::PASSTHROUGH_WITH_VAT,
                    "A pass-through cost is billed with VAT; cancel the draft and make a new invoice",
                    json!({ "services_label": lines.join(", ") }),
                );
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the pass-through lines of a draft");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
        if locked_invoice_type != "advance" {
            match release::cancelled_services_on_draft(&mut transaction, invoice_id).await {
                Ok(services) if services.is_empty() => {}
                Ok(services) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        release::BILLS_CANCELLED_SERVICE,
                        "The draft bills cancelled services; cancel the draft and make a new invoice",
                        json!({ "cancelled_services_label": services.join(", ") }),
                    );
                }
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "check the services of a draft");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
            match release::services_billed_above_actuals(&mut transaction, invoice_id).await {
                Ok(services) if services.is_empty() => {}
                Ok(services) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        release::BILLS_ABOVE_ACTUALS,
                        "The draft bills more than was actually delivered; cancel the draft and make a new invoice",
                        json!({ "services_label": services.join(", ") }),
                    );
                }
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "check the quantities of a draft");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
        }
        // Every allocated external invoice / concierge expense on this draft
        // must still be active (never reversed or cancelled after draft creation).
        match sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN external_invoices external ON external.id = allocation.external_invoice_id
               WHERE allocation.patient_invoice_id = $1
                 AND allocation.reversed_at IS NULL
                 AND external.status = 'cancelled'"#,
        )
        .bind(invoice_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(0) => {}
            Ok(_) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "draft_has_cancelled_external_invoice",
                    "An allocated expense or partner invoice on this draft was cancelled; cancel the draft and make a new invoice",
                    json!({}),
                );
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check allocated external invoices before draft release");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
        // A concierge service the draft bills must still be ready at the price
        // of the draft (F-C8); the rows stay locked until the release commits.
        match concierge_lines::changed_services_on_draft(&mut transaction, invoice_id).await {
            Ok(services) if services.is_empty() => {}
            Ok(services) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    concierge_lines::RELEASE_BLOCKED,
                    "A concierge service of the draft changed after the draft was made; cancel the draft and make a new invoice",
                    json!({ "services_label": services.join(", ") }),
                );
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the concierge services of a draft");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
        // One billing path per concierge cost (QA D-02): no sale price next
        // to a re-billed receipt of the same service, here or elsewhere.
        match concierge_lines::billed_twice_on_draft(&mut transaction, invoice_id).await {
            Ok(services) if services.is_empty() => {}
            Ok(services) => return concierge_lines::billed_twice(&services),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check concierge services billed twice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
        match release::issuer_tax_registration_configured(&mut transaction).await {
            Ok(true) => {}
            Ok(false) => {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    release::ISSUER_TAX_REGISTRATION_MISSING,
                    "GMED's tax number or VAT ID is missing; set it in the system settings before releasing invoices",
                    json!({}),
                );
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "load issuer tax registration");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
        // A draft built from lines with the former English catalogue texts
        // is issued with the German ones.
        if let Err(error) = release::refresh_draft_catalog_texts(&mut transaction, invoice_id).await
        {
            if let Some(response) = invoice_line_profile_conflict(&error) {
                return response;
            }
            tracing::error!(%error, %invoice_id, "refresh draft catalogue texts");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    }

    // The recipient is checked and frozen with the release (§ 14 Abs. 4
    // UStG, GoBD): full postal address, minor patient, contracting party,
    // advances of another recipient.
    let release_recipient = if releasing {
        match payer::release_recipient_snapshot(
            &mut transaction,
            invoice_id,
            body.confirmations,
            auth.user_id,
        )
        .await
        {
            Ok(snapshot) => Some(snapshot),
            Err(block) => return block.into_response(invoice_id),
        }
    } else {
        None
    };

    // The number is taken last, right before the release is written, so the
    // counter row stays locked only briefly. Drafts numbered before numbers
    // moved to release keep theirs.
    let release_number = if releasing && locked_invoice_number.is_none() {
        match release::next_invoice_number(&mut transaction, invoice_date).await {
            Ok(number) => Some(number),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "assign invoice number");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
    } else {
        None
    };

    match sqlx::query(
        // A draft is not issued yet: the invoice date is the day it is
        // released, not the day the draft was prepared, and it is numbered
        // then.
        r#"UPDATE invoices
           SET status = $2,
               issued_at = CASE
                   WHEN status = 'draft' AND $2 = 'sent' THEN now()
                   ELSE issued_at
               END,
               released_at = CASE
                   WHEN status = 'draft' AND $2 = 'sent' THEN now()
                   ELSE released_at
               END,
               invoice_number = COALESCE(invoice_number, $5),
               due_date = COALESCE($3, due_date),
               notes = COALESCE($4, notes),
               recipient_snapshot = COALESCE(recipient_snapshot, $6)
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(requested_status.clone())
    .bind(release_due_date.or(due_date))
    .bind(body.notes.clone().filter(|_| !locked_released))
    .bind(release_number.clone())
    .bind(release_recipient.clone())
    .execute(&mut *transaction)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            if requested_status == "cancelled"
                && let Err(e) = sqlx::query(
                    // A service billed ahead of delivery (e.g. an advance)
                    // returns to the stage it had really reached, not to
                    // `approved`: otherwise it would count as owed work.
                    r#"UPDATE order_leistungen service
                       SET status = CASE
                               WHEN service.approved_at IS NOT NULL
                                    OR service.approved_by IS NOT NULL THEN 'approved'
                               WHEN service.delivered_at IS NOT NULL THEN 'delivered'
                               ELSE 'planned'
                           END
                       WHERE service.status = 'invoiced'
                         AND service.id IN (
                             SELECT order_leistung_id
                             FROM invoice_order_line_allocations
                             WHERE invoice_id = $1
                               AND order_leistung_id IS NOT NULL
                             UNION
                             -- Termination final invoices and orderless patient
                             -- invoices bill services outside any quote directly
                             -- from the order line.
                             SELECT (item.value ->> 'source_order_leistung_id')::UUID
                             FROM invoices cancelled_invoice
                             CROSS JOIN LATERAL jsonb_array_elements(
                                 CASE WHEN jsonb_typeof(cancelled_invoice.line_items) = 'array'
                                      THEN cancelled_invoice.line_items ELSE '[]'::jsonb END
                             ) AS item(value)
                             WHERE cancelled_invoice.id = $1
                               AND item.value ->> 'source' IN ('termination_order_service', 'final_order_service')
                               AND COALESCE(item.value ->> 'source_order_leistung_id', '')
                                   ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                         )
                         AND NOT EXISTS (
                             SELECT 1
                             FROM invoice_order_line_allocations allocation
                             JOIN invoices active_invoice ON active_invoice.id = allocation.invoice_id
                             JOIN quotes quote ON quote.id = allocation.quote_id
                             WHERE allocation.order_leistung_id = service.id
                               AND active_invoice.status <> 'cancelled'
                               AND active_invoice.released_at IS NOT NULL
                               AND active_invoice.invoice_type <> 'advance'
                               AND NOT invoice_quote_line_credited(
                                   active_invoice.id,
                                   allocation.quote_line_index
                               )
                             GROUP BY allocation.quote_id, allocation.quote_line_index,
                                      quote.line_items
                             HAVING SUM(allocation.quantity) >= COALESCE(
                                 NULLIF(quote.line_items -> allocation.quote_line_index ->> 'quantity', '')::NUMERIC,
                                 0
                             )
                         )
                         AND NOT EXISTS (
                             SELECT 1
                             FROM invoice_service_billings billing
                             JOIN invoices active_invoice ON active_invoice.id = billing.invoice_id
                             WHERE billing.order_leistung_id = service.id
                               AND billing.quote_line_index IS NULL
                               AND billing.quantity > 0
                               AND active_invoice.id <> $1
                               AND active_invoice.status <> 'cancelled'
                               AND active_invoice.released_at IS NOT NULL
                               AND active_invoice.invoice_type <> 'advance'
                               AND (active_invoice.total_gross <= 0
                                    OR active_invoice.credited_amount < active_invoice.total_gross)
                             GROUP BY billing.order_leistung_id
                             HAVING SUM(billing.quantity) >= round(service.quantity, 2)
                         )"#,
                )
                .bind(invoice_id)
                .execute(&mut *transaction)
                .await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "release cancelled invoice services");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to release cancelled invoice services",
                );
            }

            // Package overages the cancelled invoice billed are open again:
            // the next closing invoice takes only unlinked ones (QA 2026-10-31).
            if requested_status == "cancelled"
                && let Err(e) = sqlx::query(
                    "UPDATE service_package_consumptions SET invoice_id = NULL WHERE invoice_id = $1",
                )
                .bind(invoice_id)
                .execute(&mut *transaction)
                .await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "release cancelled invoice package consumption");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to release cancelled invoice services",
                );
            }

            // Order services become `invoiced` when the invoice billing them
            // is released; the draft only reserved them.
            if releasing
                && locked_invoice_type != "advance"
                && let Err(e) = mark_released_invoice_services(&mut transaction, invoice_id).await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "mark released invoice services");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            // A released final invoice settles the order's leftovers: not
            // billed planned estimate lines are cancelled, not billed
            // delivered services are waived (owner 2026-11-17).
            if releasing && locked_invoice_type == "final" {
                let settled = match final_delivery::settle_leftovers_tx(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "settle final invoice leftovers");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                };
                if (!settled.cancelled.is_empty() || !settled.waived.is_empty())
                    && let Err(e) = write_invoice_audit_tx(
                        &mut transaction,
                        auth.user_id,
                        "settle_final_invoice_leftovers",
                        invoice_id,
                        json!({
                            "cancelled_order_leistung_ids": settled.cancelled,
                            "waived_order_leistung_ids": settled.waived,
                        }),
                    )
                    .await
                {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "audit final invoice leftovers");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
            if requested_status == "cancelled" {
                let reopened = match final_delivery::reopen_leftovers_tx(
                    &mut transaction,
                    invoice_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "reopen final invoice leftovers");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                };
                if (!reopened.cancelled.is_empty() || !reopened.waived.is_empty())
                    && let Err(e) = write_invoice_audit_tx(
                        &mut transaction,
                        auth.user_id,
                        "reopen_final_invoice_leftovers",
                        invoice_id,
                        json!({
                            "replanned_order_leistung_ids": reopened.cancelled,
                            "unwaived_order_leistung_ids": reopened.waived,
                        }),
                    )
                    .await
                {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "audit reopened final invoice leftovers");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
            // The release or Storno of a final invoice changes which services
            // the order sum counts (settled leftovers, basket items): keep the
            // stored estimate in step (QA 2026-12-11).
            if locked_invoice_type == "final" && (releasing || requested_status == "cancelled") {
                let order_id = match sqlx::query_scalar::<_, Option<Uuid>>(
                    "SELECT order_id FROM invoices WHERE id = $1",
                )
                .bind(invoice_id)
                .fetch_one(&mut *transaction)
                .await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "load final invoice order");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                };
                if let Some(order_id) = order_id
                    && let Err(e) = crate::routes::orders::sync_order_total_estimated(
                        &mut transaction,
                        order_id,
                    )
                    .await
                {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "sync order total after a final invoice");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            }
            // Concierge services move to `billed` with the release and back
            // to `ready` when a released invoice is cancelled (F-C8).
            if releasing
                && let Err(e) =
                    concierge_lines::mark_billed(&mut transaction, invoice_id, auth.user_id).await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "mark released concierge services");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            if requested_status == "cancelled"
                && let Err(e) = concierge_lines::reopen_after_cancellation(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "reopen concierge services of a cancelled invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to release cancelled invoice services",
                );
            }

            let dunning_block_id = match &block_reason {
                Some(reason) => {
                    match dunning_blocks::set_block_tx(
                        &mut transaction,
                        invoice_id,
                        reason,
                        auth.user_id,
                    )
                    .await
                    {
                        Ok(value) => value,
                        Err(e) => {
                            tracing::error!(error = %e, invoice_id = %invoice_id, "set dunning block for overdue invoice");
                            return err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to update invoice",
                            );
                        }
                    }
                }
                None => None,
            };

            if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after status update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            let legacy_applied_advances = if legacy_payment_transaction_id.is_some()
                && locked_invoice_type == "advance"
            {
                match apply_advances_to_open_final_invoices(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(applied) => applied,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "apply legacy advance payment to open final invoices");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                }
            } else {
                Vec::new()
            };

            // With the final cancelled and its deductions released, the
            // Storno reverses the credit notes its release issued on its
            // advances (unpaid rest, unused rest): each advance asks again
            // for what it asked before the final (verify2-A S2-3).
            let mut storno_reversed_credits =
                if cancelling_released && locked_invoice_type == "final" {
                    match advance_settlement::reverse_release_credit_notes_tx(
                        &mut transaction,
                        invoice_id,
                        &format!(
                            "Stornierung der Schlussrechnung {}",
                            locked_invoice_number.clone().unwrap_or_default()
                        ),
                        auth.user_id,
                        None,
                    )
                    .await
                    {
                        Ok(value) => value,
                        Err(response) => return response,
                    }
                } else {
                    Vec::new()
                };

            let issued_storno = match &storno_reason {
                Some(reason) => {
                    match storno::issue_storno_tx(
                        &mut transaction,
                        invoice_id,
                        reason,
                        &storno_deducted_advances,
                        auth.user_id,
                    )
                    .await
                    {
                        Ok(value) => Some(value),
                        Err(e) => {
                            tracing::error!(error = %e, invoice_id = %invoice_id, "issue cancellation document");
                            return err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to issue the cancellation document",
                            );
                        }
                    }
                }
                None => None,
            };
            let storno_document = match &issued_storno {
                Some(_) => match credit_note_pdf::store_issued_storno(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(value) => Some(value),
                    Err(resp) => return resp,
                },
                None => None,
            };

            // Releasing the final invoice credits the order's paid advances.
            let applied_advances = if locked_status == "draft"
                && requested_status == "sent"
                && locked_invoice_type == "final"
            {
                match advance_application::apply_available_advances_tx(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(applied) => applied,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "apply advances to released final invoice");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                }
            } else {
                Vec::new()
            };
            if !applied_advances.is_empty()
                && let Err(e) =
                    recompute_invoice_settlement_status(&mut transaction, invoice_id).await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after applying advances");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            // The final invoice bills the whole service and deducts the advance
            // money received: what its advances asked for beyond that is closed
            // by a credit note on each advance, so nothing is asked twice
            // (QA D-56).
            let mut advance_credit_notes = if locked_status == "draft"
                && requested_status == "sent"
                && locked_invoice_type == "final"
            {
                match advance_settlement::close_settled_advances_tx(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(response) => return response,
                }
            } else {
                Vec::new()
            };
            // Paid advance money no VAT category of the final takes is
            // corrected on the advance and set off as a payment (owner
            // 2026-11-17, verify2-A S2-1): one amount to pay.
            let mut release_rests = if locked_status == "draft"
                && requested_status == "sent"
                && locked_invoice_type == "final"
            {
                match advance_settlement::apply_advance_rests_tx(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                    None,
                )
                .await
                {
                    Ok(value) => value,
                    Err(response) => {
                        for credit in &mut advance_credit_notes {
                            credit.discard_document().await;
                        }
                        return response;
                    }
                }
            } else {
                advance_settlement::ReleaseRests::default()
            };
            advance_credit_notes.append(&mut release_rests.credit_notes);

            // Money that arrived before the invoice (owner 2026-11-17): the
            // release records it with its receipt day, after the advances it
            // credits and before the issued document is rendered.
            let received_payment = if releasing {
                match record_received_payment_at_release(
                    &mut transaction,
                    invoice_id,
                    body.confirm_overpayment,
                    auth.user_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(response) => {
                        for credit in &mut advance_credit_notes {
                            credit.discard_document().await;
                        }
                        return response;
                    }
                }
            } else {
                None
            };

            let settlement = match sqlx::query(
                r#"SELECT status, paid_amount, prepayment_applied_amount, paid_at
                   FROM invoices
                   WHERE id = $1"#,
            )
            .bind(invoice_id)
            .fetch_one(&mut *transaction)
            .await
            {
                Ok(row) => row,
                Err(e) => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load recomputed invoice settlement");
                    for credit in &mut advance_credit_notes {
                        credit.discard_document().await;
                    }
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            };
            let effective_status = settlement
                .try_get::<String, _>("status")
                .unwrap_or(requested_status);
            let effective_paid_amount = settlement
                .try_get::<Decimal, _>("paid_amount")
                .unwrap_or(Decimal::ZERO);
            let effective_prepayment_amount = settlement
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO);
            let paid_at = settlement
                .try_get::<Option<DateTime<Utc>>, _>("paid_at")
                .unwrap_or_default();
            let paid_at_payload = paid_at.as_ref().map(|value| value.to_rfc3339());

            // GoBD: the issued document is rendered once, inside the release,
            // and kept; downloads serve this copy from now on. Anything the
            // release changes above (number, dates, credited advances) is in it.
            let stored_blob = if releasing {
                match stored_documents::store_invoice_pdf(
                    &mut transaction,
                    invoice_id,
                    stored_documents::TRIGGER_RELEASE,
                    Some(auth.user_id),
                    state.mail_config.console_url.as_deref(),
                )
                .await
                {
                    Ok((_, _, blob)) => blob,
                    Err(resp) => {
                        for credit in &mut advance_credit_notes {
                            credit.discard_document().await;
                        }
                        return resp;
                    }
                }
            } else {
                None
            };
            let stored_sha256 = stored_blob.as_ref().map(|blob| blob.sha256.clone());
            let released_number = if releasing {
                release_number.clone().or(locked_invoice_number.clone())
            } else {
                None
            };
            let storno_blob = storno_document.and_then(|document| {
                document
                    .blob
                    .map(|blob| (blob, document.file_name, document.sha256))
            });
            let audited = async {
                write_invoice_audit_tx(
                    &mut transaction,
                    auth.user_id,
                    "update_invoice_status",
                    invoice_id,
                    serde_json::json!({
                        "from_status": locked_status,
                        "status": effective_status.clone(),
                        "paid_amount": decimal_to_string(effective_paid_amount),
                        "prepayment_applied_amount": decimal_to_string(effective_prepayment_amount),
                        "legacy_payment_transaction_id": legacy_payment_transaction_id,
                        "due_date": release_due_date.or(due_date).map(|value| value.to_string()),
                        "released": releasing,
                        "invoice_number": released_number,
                        "stored_document_sha256": stored_sha256,
                        "payment_received_transaction_id": received_payment
                            .as_ref()
                            .map(|payment| payment.payment_id),
                        "dunning_block_id": dunning_block_id,
                        "dunning_block_reason": block_reason,
                        "storno_document_id": issued_storno.as_ref().map(|storno| storno.id),
                        "storno_document_number": issued_storno.as_ref().map(|storno| storno.document_number.clone()),
                        "storno_issued_on": issued_storno.as_ref().map(|storno| storno.issued_on.to_string()),
                        "storno_reason": storno_reason,
                        "storno_amount_gross": issued_storno.as_ref().map(|storno| decimal_to_string(storno.amount_gross)),
                        "storno_document_sha256": storno_blob.as_ref().map(|(_, _, sha)| sha.clone()),
                        "advance_credit_notes": advance_credit_notes
                            .iter()
                            .map(IssuedCreditNote::summary_json)
                            .collect::<Vec<_>>(),
                        "advance_rest_transfers": release_rests.audit_json()["advance_rest_transfers"].clone(),
                        "storno_reversed_advance_rest_transfers": storno_reversed_transfers.clone(),
                        "storno_reversed_advance_credit_notes": storno_reversed_credits
                            .iter()
                            .map(advance_settlement::ReversedReleaseCredit::audit_json)
                            .collect::<Vec<_>>(),
                    }),
                )
                .await?;
                advance_application::audit_applied_advances_tx(
                    &mut transaction,
                    auth.user_id,
                    "final_invoice_released",
                    &applied_advances,
                )
                .await?;
                advance_application::audit_applied_advances_tx(
                    &mut transaction,
                    auth.user_id,
                    "advance_paid",
                    &legacy_applied_advances,
                )
                .await
            }
            .await;
            let committed = match audited {
                Ok(()) => transaction.commit().await,
                Err(error) => Err(error),
            };
            if let Err(e) = committed {
                tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice status update");
                if let Some(blob) = stored_blob {
                    blob.discard().await;
                }
                if let Some((blob, _, _)) = storno_blob {
                    blob.discard().await;
                }
                for credit in &mut advance_credit_notes {
                    credit.discard_document().await;
                }
                for credit in &mut storno_reversed_credits {
                    credit.discard_document().await;
                }
                if let Some(response) =
                    crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                        &e,
                    )
                {
                    return response;
                }
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            advance_application::publish_applied_advances(
                &state,
                auth.user_id,
                "final_invoice_released",
                &applied_advances,
            )
            .await;
            if !legacy_applied_advances.is_empty() {
                advance_application::follow_up_applied_advances(
                    &state,
                    &auth,
                    "advance_paid",
                    &legacy_applied_advances,
                )
                .await;
            }
            for credit in &advance_credit_notes {
                credit.publish(&state, auth.user_id).await;
            }
            for transfer in &release_rests.transfers {
                for (id, event) in [
                    (
                        transfer.advance_invoice_id,
                        "invoice.credit_transferred_out",
                    ),
                    (invoice_id, "invoice.credit_transferred_in"),
                ] {
                    crate::realtime::publish_invoice_event(
                        &state,
                        Some(auth.user_id),
                        event,
                        id,
                        transfer.payload.clone(),
                    )
                    .await;
                }
            }
            for payload in &storno_reversed_transfers {
                for key in ["source_invoice_id", "target_invoice_id"] {
                    if let Some(id) = payload
                        .get(key)
                        .and_then(Value::as_str)
                        .and_then(|value| Uuid::parse_str(value).ok())
                    {
                        crate::realtime::publish_invoice_event(
                            &state,
                            Some(auth.user_id),
                            "invoice.credit_transfer_reversed",
                            id,
                            payload.clone(),
                        )
                        .await;
                    }
                }
            }
            for credit in &storno_reversed_credits {
                crate::realtime::publish_invoice_event(
                    &state,
                    Some(auth.user_id),
                    "invoice.credit_note_reversed",
                    credit.advance_invoice_id,
                    serde_json::json!({
                        "credit_note_transaction_id": credit.credit_note_id,
                        "reversal_transaction_id": credit.reversal_id,
                        "amount_gross": decimal_to_string(credit.amount_gross),
                        "patient_id": credit.patient_id,
                    }),
                )
                .await;
            }
            if let Some(payment) = &received_payment {
                advance_application::follow_up_applied_advances(
                    &state,
                    &auth,
                    "advance_paid",
                    &payment.applied_advances,
                )
                .await;
                crate::realtime::publish_invoice_event(
                    &state,
                    Some(auth.user_id),
                    "invoice.payment_recorded",
                    invoice_id,
                    serde_json::json!({
                        "payment_transaction_id": payment.payment_id,
                        "overpayment_gross": decimal_to_string(payment.overpayment_gross),
                        "patient_id": patient_id,
                    }),
                )
                .await;
            }
            if let Some(paid_at) = paid_at
                && let Err(resp) = sync_reimbursed_financial_documents_for_paid_invoice(
                    &state,
                    invoice_id,
                    auth.user_id,
                    paid_at,
                )
                .await
            {
                tracing::error!(
                    %invoice_id,
                    status = %resp.status(),
                    "invoice status committed, but reimbursed financial document follow-up failed"
                );
            }

            crate::realtime::publish_invoice_event(
                &state,
                Some(auth.user_id),
                "invoice.status_changed",
                invoice_id,
                serde_json::json!({
                    "patient_id": patient_id,
                    "status": effective_status,
                    "paid_amount": decimal_to_string(effective_paid_amount),
                    "due_date": release_due_date.or(due_date).map(|value| value.to_string()),
                    "paid_at": paid_at_payload,
                    "released": releasing,
                }),
            )
            .await;
            // The issued invoice is in the portal now: its patient is told
            // (owner 2026-11-10), unless the invoice is hidden from the portal.
            if releasing {
                patient_notices::notify_patient(
                    &state,
                    invoice_id,
                    patient_notices::PatientInvoiceNotice::Issued,
                )
                .await;
            }

            match load_invoice_detail(&state, invoice_id, &auth).await {
                Ok(Some(invoice)) => Json(invoice).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "update invoice status");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        INVOICE_PDF_CONTENT_WIDTH_MM, InvoicePdfAgency, InvoicePdfContext, build_invoice_pdf,
        document, invoice_bills_quote, invoice_pdf_filename, invoice_pdf_footer_line,
        invoice_pdf_text_width_mm, wrap_invoice_url_lines,
    };
    use chrono::{NaiveDate, Utc};
    use uuid::Uuid;

    #[test]
    fn only_an_invoice_with_an_estimate_line_names_the_estimate() {
        let basket = serde_json::json!([
            { "description": "Labor", "source": "final_order_service", "source_order_leistung_id": "00000000-0000-0000-0000-000000000001" },
            { "description": "Taxi", "source": "external_invoice" }
        ]);
        assert!(!invoice_bills_quote("interim", &basket));
        assert!(!invoice_bills_quote("final", &basket));
        assert!(invoice_bills_quote("advance", &basket));
        // An older line without a source still names the estimate.
        assert!(invoice_bills_quote(
            "interim",
            &serde_json::json!([{ "description": "MRT" }, { "description": "Taxi", "source": "external_invoice" }])
        ));
        assert!(invoice_bills_quote(
            "interim",
            &serde_json::json!([{ "description": "MRT", "quote_line_index": 0 }])
        ));
        assert!(invoice_bills_quote(
            "final",
            &serde_json::json!([{ "description": "Schluss", "source": "final_closing" }])
        ));
        // Explicit null estimate keys do not count as billing the estimate.
        assert!(!invoice_bills_quote(
            "interim",
            &serde_json::json!([{
                "description": "Labor",
                "source": "final_order_service",
                "quote_id": null,
                "quote_line_index": null,
                "credited_quote_line_index": null
            }])
        ));
    }

    fn sample_context() -> InvoicePdfContext {
        InvoicePdfContext {
            currency: "EUR".to_string(),
            invoice_id: Uuid::new_v4(),
            patient_id: Some(Uuid::new_v4()),
            invoice_number: "INV-UNIT-1".to_string(),
            invoice_type: "final".to_string(),
            released: true,
            portal_visible: true,
            hide_amounts_from_patient: false,
            pdf_visible_to_patient: true,
            issued_at: Utc::now(),
            due_date: Some(NaiveDate::from_ymd_opt(2026, 6, 30).unwrap()),
            payment_term_days: 14,
            total_net: "145.00".to_string(),
            total_vat: "0.00".to_string(),
            total_gross: "145.00".to_string(),
            prepayment_applied_amount: "0.00".to_string(),
            deducted_advances: Vec::new(),
            advance_rests: Vec::new(),
            previous_interims: Vec::new(),
            advance_cover_numbers: Vec::new(),
            notes: Some("Оплатить после получения счёта.".to_string()),
            patient_pid: "PT-INV-UNIT".to_string(),
            patient_name: "Макс Мюллер".to_string(),
            patient_title: Some("Dr.".to_string()),
            recipient: document::InvoiceRecipient {
                name: "Dr. Макс Мюллер".to_string(),
                street: Some("Хрещатик 1".to_string()),
                zip: Some("01001".to_string()),
                city: Some("Київ".to_string()),
                country: Some("Україна".to_string()),
                country_code: Some("UA".to_string()),
                email: None,
                is_payer: false,
                ..Default::default()
            },
            service_period: None,
            services_not_rendered: document::ServicesNotRendered::None,
            stated_service_period: None,
            expected_service_period: None,
            received_payment: None,
            quote_number: Some("Q-UNIT-1".to_string()),
            language: "ru".to_string(),
            pay_link_url: None,
            line_items: super::parse_invoice_pdf_line_items(&serde_json::json!([{
                "description": "Медицинская консультация",
                "quantity": "1", "unit_price": "145.00", "vat_rate": "0",
                "is_cost_passthrough": false, "line_gross": "145.00",
                "comment": "За 2 и 3 квартал 2026",
                "notes": "Подробное описание услуги, которое не должно попадать в счёт."
            }])),
            agency: InvoicePdfAgency {
                name: "GMED - Agentur für Patientenbetreuung".to_string(),
                care_of: Some("Heorhii Hudiiev".to_string()),
                address: Some("Albert-Schweitzer-Straße 56\n81735 München".to_string()),
                phone: Some("+49 151 20943768".to_string()),
                email: Some("contact@gmed-health.com".to_string()),
                website: Some("https://gmed-health.com".to_string()),
                bank_holder: Some("GMED".to_string()),
                bank_name: Some("Test Bank".to_string()),
                bank_swift: Some("TESTDEFF".to_string()),
                bank_iban: Some("DE02120300000000202051".to_string()),
                vat_id: None,
                tax_number: Some("143/999/00001".to_string()),
            },
        }
    }

    fn pdf_text(context: &InvoicePdfContext) -> String {
        let bytes = build_invoice_pdf(context).unwrap();
        pdf_extract::extract_text_from_mem(&bytes).unwrap()
    }

    /// Owner 2026-11-28: the Mollie pay link goes on the invoice as a QR code
    /// with its caption and the link itself; without one nothing is printed.
    #[test]
    fn the_pay_link_prints_as_qr_code_with_caption_and_link() {
        let mut context = sample_context();
        context.language = "de".to_string();
        let url = format!(
            "https://console-dev.gmed-health.com/pay/{}",
            "ab".repeat(32)
        );
        context.pay_link_url = Some(url.clone());
        let bytes = build_invoice_pdf(&context).unwrap();
        if let Ok(path) = std::env::var("INVOICE_PDF_QR_TEST_OUTPUT") {
            std::fs::write(path, &bytes).unwrap();
        }
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(text.contains("Online bezahlen"), "{text}");
        // Owner 2026-12-13: the formal texts of every invoice.
        assert!(
            text.contains("Für unsere Bemühungen erlauben wir uns zu berechnen:"),
            "{text}"
        );
        let heading = text.find("Positionen").expect("Positionen");
        let intro = text.find("Für unsere Bemühungen").expect("intro");
        assert!(heading < intro, "{text}");
        assert!(
            text.contains(
                "Wenn nicht anders angegeben entspricht das Leistungsdatum dem Rechnungsdatum."
            ),
            "{text}"
        );
        assert!(text.contains("Bankverbindung: GMED · Test Bank"), "{text}");
        assert!(text.contains("QR-Code scannen oder Link öffnen"), "{text}");
        let joined: String = text.split_whitespace().collect();
        assert!(joined.contains(&url), "{text}");
        let max_width = INVOICE_PDF_CONTENT_WIDTH_MM - 29.0;
        for line in wrap_invoice_url_lines(&url, 7.5, max_width) {
            assert!(
                invoice_pdf_text_width_mm(&line, 7.5) <= max_width,
                "line overflows right margin: {line}"
            );
        }
        let long_url = format!(
            "https://console-staging-long-domain.gmed-health.com/pay/{}",
            "ab".repeat(32)
        );
        let wrapped = wrap_invoice_url_lines(&long_url, 7.5, max_width);
        assert!(wrapped.len() >= 2, "{wrapped:?}");
        for line in &wrapped {
            assert!(
                invoice_pdf_text_width_mm(line, 7.5) <= max_width,
                "wrapped line overflows right margin: {line}"
            );
        }

        context.pay_link_url = None;
        assert!(!pdf_text(&context).contains("Online bezahlen"));
    }

    #[test]
    fn a_discounted_position_prints_its_rabatt_line_under_it() {
        let mut context = sample_context();
        context.language = "de".to_string();
        context.total_net = "324.00".to_string();
        context.total_vat = "61.56".to_string();
        context.total_gross = "385.56".to_string();
        context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([{
            "description": "Beratungsleistungen",
            "quantity": "2", "unit_price": "180", "vat_rate": "19",
            "discount_percent": "10", "discount_amount": "36",
            "line_net": "324", "line_vat": "61.56", "line_gross": "385.56"
        }]));
        let text = pdf_text(&context);
        assert!(text.contains("Rabatt 10 %: -36,00 € netto"), "{text}");
        // The VAT summary per rate uses the discounted net.
        assert!(text.contains("324,00"), "{text}");
        assert!(text.contains("61,56"), "{text}");
        assert!(text.contains("385,56"), "{text}");
        // A position without a discount has no such line.
        assert!(!pdf_text(&sample_context()).contains("Скидка"));
    }

    /// QA 2026-12-08, T5-10: the unit typed on a counterparty line was saved
    /// and sent in the e-invoice, the PDF printed the bare number.
    #[test]
    fn a_counterparty_line_prints_its_typed_unit_after_the_quantity() {
        let mut context = sample_context();
        context.language = "de".to_string();
        context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([
            {
                "source": "counterparty_manual", "description": "Beratung",
                "quantity": "2.5", "unit": " Std. ", "unit_price": "100", "vat_rate": "19",
                "line_net": "250", "line_vat": "47.5", "line_gross": "297.5"
            },
            {
                "source": "counterparty_manual", "description": "Pauschale ohne Einheit",
                "quantity": "4", "unit_price": "10", "vat_rate": "19",
                "line_net": "40", "line_vat": "7.6", "line_gross": "47.6"
            },
            {
                "description": "Dolmetscherbetreuung", "quantity": "3", "unit": "hour",
                "unit_price": "95", "vat_rate": "19",
                "line_net": "285", "line_vat": "54.15", "line_gross": "339.15"
            }
        ]));
        let text = pdf_text(&context);
        assert!(text.contains("2,5 Std."), "{text}");
        // A line of an estimate keeps its bare quantity: `hour` is a catalogue label.
        assert!(!text.contains("hour"), "{text}");
        let units = context
            .line_items
            .iter()
            .map(|line| line.unit.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(units, [Some("Std."), None, None]);
    }

    #[test]
    fn invoice_footer_includes_current_and_total_pages() {
        assert_eq!(invoice_pdf_footer_line("Page", 2, 5), "Page: 2/5");
    }

    #[test]
    fn every_page_footer_carries_the_bank_details_and_tax_number() {
        // Client 2026-12-01: bank details and the tax number sit in the footer
        // of every page (a walkthrough invoice once printed the IBAN alone on
        // page 2, away from the rest of the payment details).
        let mut context = sample_context();
        context.language = "de".to_string();
        let line = serde_json::json!({
            "description": "Kardiologische Untersuchung", "quantity": "1",
            "unit_price": "100.00", "vat_rate": "0", "is_cost_passthrough": false,
            "line_gross": "100.00"
        });
        for count in 1..=18 {
            context.line_items =
                super::parse_invoice_pdf_line_items(&serde_json::Value::Array(vec![
                    line.clone();
                    count
                ]));
            let bytes = build_invoice_pdf(&context).unwrap();
            let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes).unwrap();
            for (index, page) in pages.iter().enumerate() {
                let compact: String = page.split_whitespace().collect();
                assert!(
                    compact.contains("IBANDE02120300000000202051")
                        && compact.contains("BICTESTDEFF")
                        && compact.contains("Steuernummer143/999/00001")
                        && compact.contains("GMED·TestBank"),
                    "page {} of {count} lines lacks the footer details: {page}",
                    index + 1
                );
            }
        }
    }

    /// QA 2026-12-08 T5-22: «Rechnungsbetrag» went alone onto the next page,
    /// away from the VAT summary above it. The totals stay on one page.
    #[test]
    fn the_amount_to_pay_stays_on_the_page_of_the_vat_summary() {
        let mut context = sample_context();
        context.language = "de".to_string();
        let line = serde_json::json!({
            "description": "Kardiologische Untersuchung", "quantity": "1",
            "unit_price": "100.00", "vat_rate": "0", "is_cost_passthrough": false,
            "line_gross": "100.00"
        });
        for count in 1..=24 {
            context.line_items =
                super::parse_invoice_pdf_line_items(&serde_json::Value::Array(vec![
                    line.clone();
                    count
                ]));
            let bytes = build_invoice_pdf(&context).unwrap();
            let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes).unwrap();
            let total_page = pages
                .iter()
                .position(|page| page.contains("Rechnungsbetrag"))
                .unwrap_or_else(|| panic!("{count} lines: no invoice amount: {pages:?}"));
            assert!(
                pages[total_page].contains("Summe"),
                "{count} lines: the invoice amount is apart from the VAT summary: {pages:?}"
            );
        }
    }

    #[test]
    fn invoice_pdf_preserves_cyrillic_text() {
        let mut context = sample_context();

        let bytes = build_invoice_pdf(&context).unwrap();
        // The ZUGFeRD hybrid keeps the rendered pages readable and carries the XML.
        let xml = super::zugferd::build_cii_xml(&super::zugferd::test_sample());
        let hybrid = super::zugferd::embed_xml_in_pdf(
            &bytes,
            &xml,
            &context.invoice_number,
            context.issued_at,
        )
        .unwrap();
        // The XML served for a stored invoice is read back from its document.
        assert_eq!(
            super::zugferd::extract_xml_from_pdf(&hybrid).as_deref(),
            Some(xml.as_str())
        );
        assert_eq!(super::zugferd::extract_xml_from_pdf(&bytes), None);
        // CI runs the official ZUGFeRD validator (PDF/A-3 + EN 16931) over this file.
        if let Ok(dir) = std::env::var("EINVOICE_SAMPLE_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                std::path::Path::new(&dir).join("hybrid-invoice.pdf"),
                &hybrid,
            )
            .unwrap();
        }
        let hybrid_text = pdf_extract::extract_text_from_mem(&hybrid).unwrap();
        assert!(hybrid_text.contains("Медицинская консультация"));
        assert!(hybrid.windows(12).any(|window| window == b"factur-x.xml"));
        let extracted_text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(extracted_text.contains("INV-UNIT-1"));
        assert!(extracted_text.contains("Медицинская консультация"));
        assert!(extracted_text.contains("PT-INV-UNIT"));
        assert!(extracted_text.contains("Макс Мюллер"));
        assert!(extracted_text.contains("Оплатить после получения счёта."));
        // The remark on the position is printed; the internal service note is not.
        assert!(extracted_text.contains("За 2 и 3 квартал 2026"));
        assert!(!extracted_text.contains("Подробное описание услуги"));
        assert!(extracted_text.contains("GMED - Agentur für Patientenbetreuung Heorhii Hudiiev"));
        assert!(extracted_text.contains("contact@gmed-health.com"));
        assert!(extracted_text.contains("DE02120300000000202051"));
        // The issuer's tax number is printed (a VAT ID only when set).
        assert!(extracted_text.contains("Налоговый номер"));
        assert!(extracted_text.contains("143/999/00001"));
        assert!(!extracted_text.contains("USt-IdNr."));
        assert!(extracted_text.contains("145"));
        assert!(extracted_text.contains("145,00 €"));
        assert_eq!(invoice_pdf_filename(&context), "RECHNUNG-INV-UNIT-1.pdf");
        context.quote_number = None;
        let no_order_text = pdf_text(&context);
        assert!(!no_order_text.contains("ORD-UNIT-1"));
        assert!(!no_order_text.contains("Q-UNIT-1"));
        context.currency = "USD".to_string();
        let usd_text = pdf_text(&context);
        assert!(usd_text.contains("145,00 USD"));
        assert!(!usd_text.contains("€"));
        assert!(!extracted_text.contains("Предоплата"));
        // A final invoice with a credited advance: 145 - 45 advance = 100 to pay.
        context.currency = "EUR".to_string();
        context.language = "de".to_string();
        context.prepayment_applied_amount = "45.00".to_string();
        let prepaid_text = pdf_text(&context);
        assert!(prepaid_text.contains("Anzahlungen"));
        assert!(prepaid_text.contains("-45,00 €"));
        assert!(prepaid_text.contains("Zahlbetrag"));
        assert!(prepaid_text.contains("100,00 €"));
        if let Ok(path) = std::env::var("INVOICE_PDF_TEST_OUTPUT") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    fn issued_context(invoice_type: &str) -> InvoicePdfContext {
        let mut context = sample_context();
        context.language = "de".to_string();
        context.invoice_type = invoice_type.to_string();
        // 23:30 UTC is already the next day in Berlin.
        context.issued_at = "2026-11-15T23:30:00Z".parse().unwrap();
        context.due_date = Some(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        context
    }

    /// Checks that a metadata label and value appear together on their own row
    /// (whether rendered horizontally side-by-side or wrapped across two lines).
    fn has_meta_row(text: &str, label: &str, value: &str) -> bool {
        text.contains(&format!("{label} {value}")) || text.contains(&format!("{label}\n{value}"))
    }

    /// Owner 2026-11-16: every invoice prints its invoice date and the date
    /// it is payable by as two separate rows.
    #[test]
    fn issued_invoices_print_invoice_date_and_payable_by_as_two_rows() {
        for invoice_type in ["advance", "interim", "final"] {
            let text = pdf_text(&issued_context(invoice_type));
            assert!(
                has_meta_row(&text, "Rechnungsdatum", "16.11.2026"),
                "{invoice_type}: {text}"
            );
            assert!(
                has_meta_row(&text, "Zahlbar bis", "30.11.2026"),
                "{invoice_type}: {text}"
            );
            assert!(!text.contains("Fällig am"), "{invoice_type}: {text}");
        }
        // A payer invoice is the same document addressed to the payer.
        let mut payer = issued_context("final");
        payer.recipient.is_payer = true;
        let text = pdf_text(&payer);
        assert!(
            has_meta_row(&text, "Rechnungsdatum", "16.11.2026"),
            "{text}"
        );
        assert!(has_meta_row(&text, "Zahlbar bis", "30.11.2026"), "{text}");
        for (language, issued, due) in [
            ("en", "Invoice date", "Payable by"),
            ("ru", "Дата счёта", "Оплатить до"),
            ("uk", "Дата рахунку", "Сплатити до"),
        ] {
            let mut context = issued_context("final");
            context.language = language.to_string();
            let text = pdf_text(&context);
            assert!(has_meta_row(&text, issued, "16.11.2026"), "{text}");
            assert!(has_meta_row(&text, due, "30.11.2026"), "{text}");
        }
    }

    /// An old invoice without a due date prints no empty «Zahlbar bis» row.
    #[test]
    fn invoice_without_due_date_prints_no_payable_by_row() {
        let mut context = issued_context("final");
        context.due_date = None;
        let text = pdf_text(&context);
        assert!(
            has_meta_row(&text, "Rechnungsdatum", "16.11.2026"),
            "{text}"
        );
        assert!(!text.contains("Zahlbar bis"), "{text}");
    }

    /// A draft previews the dates its release today would give it: today as
    /// the invoice date and the prepared due date, else today plus the term.
    #[test]
    fn draft_preview_shows_todays_invoice_date_and_the_due_date() {
        let mut context = issued_context("final");
        context.released = false;
        context.invoice_number = String::new();
        context.payment_term_days = 10;
        let today = super::invoice_document_date(Utc::now());
        let format = |date: NaiveDate| date.format("%d.%m.%Y").to_string();
        let text = pdf_text(&context);
        assert!(text.contains("ENTWURF – keine gültige Rechnung"), "{text}");
        assert!(
            has_meta_row(&text, "Rechnungsdatum", &format(today)),
            "{text}"
        );
        assert!(has_meta_row(&text, "Zahlbar bis", "30.11.2026"), "{text}");
        context.due_date = None;
        let text = pdf_text(&context);
        let due = today.checked_add_days(chrono::Days::new(10)).unwrap();
        assert!(has_meta_row(&text, "Zahlbar bis", &format(due)), "{text}");
    }

    /// A draft renders as a marked preview without a number; its dates are
    /// the ones a release today would give it.
    #[test]
    fn draft_preview_is_marked_and_carries_no_number() {
        let mut context = sample_context();
        context.language = "de".to_string();
        context.released = false;
        context.invoice_number = String::new();
        let text = pdf_text(&context);
        assert!(text.contains("ENTWURF – keine gültige Rechnung"), "{text}");
        assert!(has_meta_row(&text, "Rechnungsnummer", "ENTWURF"), "{text}");
        assert!(invoice_pdf_filename(&context).starts_with("RECHNUNG-ENTWURF-"));
        // A draft numbered before numbers moved to release keeps its stored
        // number, but the preview still prints none. (The sample patient ID
        // PT-INV-UNIT is printed, so the check names the invoice number.)
        context.invoice_number = "INV-UNIT-1".to_string();
        let text = pdf_text(&context);
        assert!(has_meta_row(&text, "Rechnungsnummer", "ENTWURF"), "{text}");
        assert!(!text.contains("INV-UNIT-1"), "{text}");
        assert!(invoice_pdf_filename(&context).starts_with("RECHNUNG-ENTWURF-"));
    }

    /// § 14 Abs. 4 UStG content: recipient with address, service period, VAT
    /// per rate with the exemption reason; no settlement status and no birth
    /// date on the document.
    #[test]
    fn invoice_pdf_carries_the_mandatory_invoice_content() {
        let mut context = sample_context();
        context.language = "de".to_string();
        context.recipient = document::InvoiceRecipient {
            name: "Ivan Zahler".to_string(),
            street: Some("Kyivska 5".to_string()),
            zip: Some("01001".to_string()),
            city: Some("Kyiv".to_string()),
            country: Some("Ukraine".to_string()),
            country_code: Some("UA".to_string()),
            email: None,
            is_payer: true,
            ..Default::default()
        };
        context.service_period = Some((
            NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 5).unwrap(),
        ));
        context.total_net = "400.00".to_string();
        context.total_vat = "19.00".to_string();
        context.total_gross = "419.00".to_string();
        context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([
            {
                "description": "Dolmetscherstunden", "quantity": "2", "unit_price": "50",
                "vat_rate": "19", "line_net": "100", "line_vat": "19", "line_gross": "119",
                "is_cost_passthrough": false
            },
            {
                "description": "Terminorganisation", "quantity": "1", "unit_price": "100",
                "vat_rate": "0", "line_net": "100", "line_vat": "0", "line_gross": "100",
                "is_cost_passthrough": false
            },
            {
                "description": "Klinikrechnung", "quantity": "1", "unit_price": "200",
                "vat_rate": "0", "line_net": "200", "line_vat": "0", "line_gross": "200",
                "is_cost_passthrough": true
            }
        ]));

        let text = pdf_text(&context);
        assert!(text.contains("Rechnungsempfänger"), "{text}");
        assert!(text.contains("Ivan Zahler"));
        assert!(text.contains("Kyivska 5"));
        assert!(text.contains("01001 Kyiv"));
        assert!(text.contains("Ukraine"));
        assert!(
            !text.contains("USt-IdNr.:"),
            "no recipient VAT id without one"
        );
        // The recipient's USt-IdNr. when known, under the address.
        context.recipient.vat_id = Some("DE987654321".to_string());
        let company_text = pdf_text(&context);
        context.recipient.vat_id = None;
        let address_at = company_text.find("01001 Kyiv").unwrap();
        let vat_id_at = company_text
            .find("USt-IdNr.: DE987654321")
            .unwrap_or_else(|| panic!("{company_text}"));
        assert!(address_at < vat_id_at, "{company_text}");
        // Return address line of the agency above the recipient.
        assert!(text.contains("Albert-Schweitzer-Straße 56 · 81735 München"));
        assert!(text.contains("Leistungszeitraum"));
        assert!(text.contains("01.09.2026 – 05.09.2026"));
        assert!(text.contains("Rechnungsnummer"));
        assert!(text.contains("Rechnungsdatum"));
        // The order number is not printed (owner 2026-12-13).
        assert!(!text.contains("A-20260927-0001-FAMILIE-KOPF-2"), "{text}");
        assert!(!text.contains("Auftrag"), "{text}");
        // VAT breakdown per rate and the totals.
        assert!(text.contains("19 %"));
        assert!(text.contains("0 % (steuerbefreit)"));
        assert!(text.contains("Durchlaufende Posten (0 %)"));
        assert!(text.contains("119,00 €"));
        assert!(text.contains("200,00 €"));
        assert!(text.contains("Summe"));
        assert!(text.contains("Rechnungsbetrag"));
        assert!(text.contains("419,00 €"));
        assert!(text.contains("Steuerbefreiung: Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG"));
        // Settlement state and the patient's birth date are not invoice content.
        for absent in [
            "Status",
            "Bezahlt",
            "Offener Betrag",
            "Geburtsdatum",
            "01.01.1990",
        ] {
            assert!(!text.contains(absent), "{absent} must not be printed");
        }

        // A single service day prints as the service date; no exempt line, no note.
        context.service_period = Some((
            NaiveDate::from_ymd_opt(2026, 9, 3).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 3).unwrap(),
        ));
        context
            .line_items
            .retain(|line| line.vat_rate_value > rust_decimal::Decimal::ZERO);
        let text = pdf_text(&context);
        assert!(text.contains("Leistungsdatum"));
        assert!(text.contains("03.09.2026"));
        assert!(!text.contains("§ 4 Nr. 14"));
    }

    /// § 14 Abs. 4 Nr. 6 UStG: a final invoice without dated services still
    /// names the time of supply (QA D-11).
    #[test]
    fn an_invoice_without_service_dates_still_names_the_time_of_supply() {
        let mut context = sample_context();
        context.language = "de".to_string();
        context.service_period = None;
        let text = pdf_text(&context);
        assert!(text.contains("Leistungsdatum"), "{text}");
        assert!(text.contains("entspricht dem Rechnungsdatum"), "{text}");

        // The formal note under every invoice (owner 2026-12-13) is not the
        // service-date row these checks are about.
        let without_note = |text: String| {
            text.replace(
                "Wenn nicht anders angegeben entspricht das Leistungsdatum dem Rechnungsdatum.",
                "",
            )
        };
        context.services_not_rendered = document::ServicesNotRendered::All;
        let text = without_note(pdf_text(&context));
        assert!(text.contains("Leistung noch nicht erbracht"), "{text}");
        assert!(!text.contains("entspricht dem Rechnungsdatum"), "{text}");
        assert!(!text.contains("Übrige Leistungen"), "{text}");

        // The advance invoice is a prepayment request by its title.
        context.invoice_type = "advance".to_string();
        let text = without_note(pdf_text(&context));
        assert!(!text.contains("Leistungsdatum"), "{text}");
        assert!(!text.contains("noch nicht erbracht"), "{text}");
    }

    /// Owner 2026-11-17: money received before the invoice is stated with its
    /// day; nothing left to pay, no due date; an advance names the expected
    /// period, a period known only by its end prints its month.
    #[test]
    fn money_received_before_the_invoice_and_the_service_period_are_printed() {
        let day = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let mut context = sample_context();
        context.language = "de".to_string();
        context.invoice_type = "advance".to_string();
        context.service_period = Some((day(11, 20), day(11, 25)));
        context.received_payment = Some(document::ReceivedPayment {
            received_on: day(11, 15),
            amount: rust_decimal::Decimal::new(145, 0),
        });
        let text = pdf_text(&context);
        assert!(
            text.contains("Voraussichtlicher Leistungszeitraum"),
            "{text}"
        );
        assert!(text.contains("20.11.2026 – 25.11.2026"), "{text}");
        assert!(text.contains("Zahlung erhalten am"), "{text}");
        assert!(text.contains("15.11.2026"), "{text}");
        assert!(text.contains("Bereits bezahlt"), "{text}");
        assert!(!text.contains("30.06.2026"), "{text}");

        // A part payment: its amount, what is left and the due date.
        context.received_payment = Some(document::ReceivedPayment {
            received_on: day(11, 15),
            amount: rust_decimal::Decimal::new(100, 0),
        });
        let text = pdf_text(&context);
        assert!(text.contains("100,00 €"), "{text}");
        assert!(text.contains("45,00 €"), "{text}");
        assert!(text.contains("30.06.2026"), "{text}");
        assert!(!text.contains("Bereits bezahlt"), "{text}");

        // More than the invoice (QA verify2 B-1): the invoice takes its
        // amount, the excess is printed as credit, nothing is left to pay.
        context.received_payment = Some(document::ReceivedPayment {
            received_on: day(11, 15),
            amount: rust_decimal::Decimal::new(200, 0),
        });
        let text = pdf_text(&context);
        // 200,00 only in the header line; the summary deducts 145,00.
        assert_eq!(text.matches("200,00 €").count(), 1, "{text}");
        assert!(text.contains("145,00 €"), "{text}");
        assert!(text.contains("Überzahlung (Guthaben)"), "{text}");
        assert!(text.contains("55,00 €"), "{text}");
        assert!(text.contains("0,00 €"), "{text}");
        assert!(text.contains("Bereits bezahlt"), "{text}");
        assert_eq!(
            super::einvoice_received_note(
                context.received_payment.unwrap(),
                rust_decimal::Decimal::new(145, 0),
                "EUR"
            ),
            "Zahlung erhalten am 15.11.2026: 200,00 €; auf die Rechnung angerechnet 145,00 €; Überzahlung (Guthaben) 55,00 €"
        );

        // Staff set the period: only its end known on a final invoice.
        context.invoice_type = "final".to_string();
        context.received_payment = None;
        context.stated_service_period = Some(document::StatedServicePeriod {
            from: None,
            to: day(12, 31),
        });
        let text = pdf_text(&context);
        assert!(text.contains("Leistungszeitraum"), "{text}");
        assert!(text.contains("bis 12.2026"), "{text}");
        assert!(!text.contains("Voraussichtlicher"), "{text}");
        assert!(!text.contains("Zahlung erhalten am"), "{text}");

        // Nothing rendered yet: the statement, and the order's planned
        // period as the expected one.
        context.stated_service_period = None;
        context.service_period = None;
        context.services_not_rendered = document::ServicesNotRendered::All;
        context.expected_service_period = Some((day(11, 20), day(11, 25)));
        let text = pdf_text(&context);
        assert!(text.contains("Leistung noch nicht erbracht"), "{text}");
        assert!(
            text.contains("Voraussichtlicher Leistungszeitraum"),
            "{text}"
        );
        assert!(text.contains("20.11.2026 – 25.11.2026"), "{text}");
        context.services_not_rendered = document::ServicesNotRendered::None;
        context.expected_service_period = None;

        // The same rows in the patient's languages.
        context.invoice_type = "advance".to_string();
        context.stated_service_period = None;
        context.received_payment = Some(document::ReceivedPayment {
            received_on: day(11, 15),
            amount: rust_decimal::Decimal::new(145, 0),
        });
        for (language, received, paid) in [
            ("ru", "Оплата получена", "Уже оплачено"),
            ("uk", "Оплату отримано", "Вже сплачено"),
            ("en", "Payment received on", "Already paid"),
        ] {
            context.language = language.to_string();
            let text = pdf_text(&context);
            assert!(text.contains(received), "{language}: {text}");
            assert!(text.contains(paid), "{language}: {text}");
        }
    }

    /// QA 2026-11-10, D-01: the release check announced "Leistung noch nicht
    /// erbracht" and the invoice printed a date taken from planned
    /// appointments. No rendered service: no date at all. Rendered and
    /// planned services together: the date of the rendered ones and the
    /// statement next to it.
    #[test]
    fn services_billed_ahead_are_stated_whatever_dates_are_known() {
        // Days in the past, so they never equal the invoice date of the run.
        let day = |day| NaiveDate::from_ymd_opt(2026, 3, day).unwrap();
        let mut context = sample_context();
        context.language = "de".to_string();

        // A period handed in with "none rendered" is never printed.
        context.service_period = Some((day(10), day(28)));
        context.services_not_rendered = document::ServicesNotRendered::All;
        let text = pdf_text(&context);
        assert!(text.contains("Leistungsdatum"), "{text}");
        assert!(text.contains("Leistung noch nicht erbracht"), "{text}");
        for absent in ["Leistungszeitraum", "10.03.2026", "28.03.2026"] {
            assert!(!text.contains(absent), "{absent}: {text}");
        }

        // Mixed: the day of the rendered service stays, the rest is named.
        context.service_period = Some((day(10), day(10)));
        context.services_not_rendered = document::ServicesNotRendered::Some;
        let text = pdf_text(&context);
        assert!(text.contains("Leistungsdatum"), "{text}");
        assert!(text.contains("10.03.2026"), "{text}");
        assert!(text.contains("Übrige Leistungen"), "{text}");
        assert!(text.contains("Leistung noch nicht erbracht"), "{text}");

        // Mixed without a dated rendered service: the invoice date dates
        // them, the statement stays.
        context.service_period = None;
        let text = pdf_text(&context);
        assert!(text.contains("entspricht dem Rechnungsdatum"), "{text}");
        assert!(text.contains("Übrige Leistungen"), "{text}");
        assert!(text.contains("Leistung noch nicht erbracht"), "{text}");

        // The same statement in the patient's languages.
        for (language, label, statement) in [
            ("ru", "Остальные услуги", "услуги ещё не оказаны"),
            ("uk", "Решта послуг", "послуги ще не надано"),
            ("en", "Other services", "not yet rendered"),
        ] {
            context.language = language.to_string();
            let text = pdf_text(&context);
            assert!(text.contains(label), "{language}: {text}");
            assert!(text.contains(statement), "{language}: {text}");
        }

        // Everything rendered: neither the statement nor the extra cell.
        context.language = "de".to_string();
        context.service_period = Some((day(10), day(10)));
        context.services_not_rendered = document::ServicesNotRendered::None;
        let text = pdf_text(&context);
        assert!(!text.contains("noch nicht erbracht"), "{text}");
        assert!(!text.contains("Übrige Leistungen"), "{text}");

        // The e-invoice note says what the printed invoice says.
        assert_eq!(
            super::einvoice_service_note(document::ServicesNotRendered::None),
            None
        );
        assert_eq!(
            super::einvoice_service_note(document::ServicesNotRendered::All).as_deref(),
            Some("Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)")
        );
        assert_eq!(
            super::einvoice_service_note(document::ServicesNotRendered::Some).as_deref(),
            Some(
                "Übrige Leistungen: Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)"
            )
        );
    }

    /// The advance invoice of the QA walkthrough (order A-20260928-0005): a
    /// 1,000 prepayment split over the quote's VAT groups, 374.83 of it in
    /// the 19 % group.
    fn walkthrough_advance() -> document::DeductedAdvance {
        let advance_lines = serde_json::json!([
            {
                "description": "Anzahlung gemäß Angebot KV-1 – Anteil 19 % USt.",
                "quantity": "1", "unit_price": "314.98", "vat_rate": "19",
                "is_cost_passthrough": false,
                "line_net": "314.98", "line_vat": "59.85", "line_gross": "374.83",
                "source": "advance_prepayment"
            },
            {
                "description": "Anzahlung gemäß Angebot KV-1 – Anteil 0 % USt.",
                "quantity": "1", "unit_price": "625.17", "vat_rate": "0",
                "is_cost_passthrough": false,
                "line_net": "625.17", "line_vat": "0", "line_gross": "625.17",
                "source": "advance_prepayment"
            }
        ]);
        let amount = rust_decimal::Decimal::new(1000, 0);
        document::DeductedAdvance {
            invoice_number: "INV-ADV-1".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
            rows: document::deducted_advance_rows(
                &document::advance_vat_rows(&advance_lines, &[]),
                amount,
            ),
        }
    }

    fn walkthrough_settlement_context() -> InvoicePdfContext {
        let mut context = sample_context();
        context.language = "de".to_string();
        context.total_net = "3360.00".to_string();
        context.total_vat = "248.90".to_string();
        context.total_gross = "3608.90".to_string();
        context.prepayment_applied_amount = "1000.00".to_string();
        context.deducted_advances = vec![walkthrough_advance()];
        context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([
            {
                "description": "Dolmetscherleistung", "quantity": "13.1", "unit_price": "100",
                "vat_rate": "19", "line_net": "1310", "line_vat": "248.90",
                "line_gross": "1558.90", "is_cost_passthrough": false
            },
            {
                "description": "Organisation der Behandlung", "quantity": "1",
                "unit_price": "2050", "vat_rate": "0", "line_net": "2050", "line_vat": "0",
                "line_gross": "2050", "is_cost_passthrough": false
            }
        ]));
        context
    }

    /// § 14 Abs. 5 Satz 2 UStG: the settlement invoice deducts each advance
    /// invoice by number and date with its net and VAT per rate (D-12).
    #[test]
    fn settlement_invoice_deducts_each_advance_with_its_vat_per_rate() {
        let mut context = walkthrough_settlement_context();
        let text = pdf_text(&context);
        // The full delivery per rate stays on the invoice.
        assert!(text.contains("1.558,90 €"), "{text}");
        assert!(text.contains("3.608,90 €"), "{text}");
        assert!(text.contains("ABZÜGLICH GELEISTETER ANZAHLUNGEN"), "{text}");
        assert!(
            text.contains("Anzahlungsrechnung INV-ADV-1 vom 20.09.2026"),
            "{text}"
        );
        // The advance per rate: 19 % 314.98 + 59.85 VAT, 0 % 625.17.
        for amount in ["-314,98 €", "-59,85 €", "-374,83 €", "-625,17 €"] {
            assert!(text.contains(amount), "{amount} missing: {text}");
        }
        // What remains: 2,419.85 net + 189.05 VAT (248.90 - 59.85).
        assert!(text.contains("Verbleibender Betrag"), "{text}");
        for amount in ["2.419,85 €", "189,05 €", "2.608,90 €", "-1.000,00 €"] {
            assert!(text.contains(amount), "{amount} missing: {text}");
        }
        assert!(text.contains("Verbleibender Zahlbetrag"), "{text}");
        // One advance: no separate advance total.
        assert!(!text.contains("Summe Anzahlungen"), "{text}");

        // Two advances get a total of the deducted advances.
        let mut second = walkthrough_advance();
        second.invoice_number = "INV-ADV-2".to_string();
        second.rows =
            document::deducted_advance_rows(&second.rows, rust_decimal::Decimal::new(500, 0));
        context.deducted_advances.push(second);
        context.prepayment_applied_amount = "1500.00".to_string();
        let text = pdf_text(&context);
        assert!(text.contains("Anzahlungsrechnung INV-ADV-2 vom 20.09.2026"));
        assert!(text.contains("Summe Anzahlungen"), "{text}");
        assert!(text.contains("-1.500,00 €"), "{text}");
        assert!(text.contains("2.108,90 €"), "{text}");

        // The patient's language prints the same block.
        let mut russian = walkthrough_settlement_context();
        russian.language = "ru".to_string();
        let text = pdf_text(&russian);
        assert!(text.contains("ЗА ВЫЧЕТОМ ПОЛУЧЕННЫХ ПРЕДОПЛАТ"), "{text}");
        assert!(
            text.contains("Авансовый счёт INV-ADV-1 от 20.09.2026"),
            "{text}"
        );
        assert!(text.contains("Остаток к оплате"), "{text}");
    }

    #[test]
    fn einvoice_note_states_the_vat_of_each_deducted_advance() {
        let dec = |raw: &str| rust_decimal::Decimal::from_str_exact(raw).unwrap();
        assert_eq!(
            super::einvoice_prepayment_note(
                &[walkthrough_advance()],
                "EUR",
                (dec("3360.00"), dec("248.90"), dec("3608.90")),
            )
            .as_deref(),
            Some(concat!(
                "Abzüglich geleisteter Anzahlungen (§ 14 Abs. 5 Satz 2 UStG): ",
                "Anzahlungsrechnung INV-ADV-1 vom 20.09.2026: ",
                "19 %: Netto 314,98 €, MwSt. 59,85 €, Brutto 374,83 €; ",
                "0 % (steuerbefreit): Netto 625,17 €, MwSt. 0,00 €, Brutto 625,17 €. ",
                "Verbleibender Betrag: Netto 2.419,85 €, MwSt. 189,05 €, Brutto 2.608,90 €."
            ))
        );
        assert_eq!(
            super::einvoice_prepayment_note(&[], "EUR", (dec("1"), dec("0"), dec("1"))),
            None
        );
    }
}

#[cfg(test)]
mod released_invoice_tests {
    use super::changes_released_notes;

    #[test]
    fn only_another_text_changes_a_released_remark() {
        assert!(!changes_released_notes(None, Some("Bitte zahlen")));
        assert!(!changes_released_notes(Some("  "), Some("Bitte zahlen")));
        assert!(!changes_released_notes(
            Some(" Bitte zahlen "),
            Some("Bitte zahlen")
        ));
        assert!(!changes_released_notes(
            Some("Bitte zahlen"),
            Some("Bitte zahlen\n")
        ));
        assert!(changes_released_notes(
            Some("Neuer Text"),
            Some("Bitte zahlen")
        ));
        assert!(changes_released_notes(Some("Neuer Text"), None));
    }
}

#[cfg(test)]
mod patient_invoice_redaction_tests {
    use super::redact_patient_invoice_payload;
    use serde_json::json;

    #[test]
    fn portal_payload_drops_staff_context_but_keeps_what_the_patient_sees() {
        let mut invoice = json!({
            "invoice_number": "INV-1",
            "total_gross": "1612",
            "visibility_note": "internal",
            "notes": "Bitte überweisen Sie bis zum Fälligkeitsdatum.",
            "internal_note": "Patient will in Raten zahlen – mit CEO klären",
            "available_prepayments": [{ "invoice_number": "INV-A", "available_amount": "700" }],
            "supporting_documents": [{ "auto_name": "Hotel original.pdf" }],
            "contract_id": "c",
            "payer_relation_options": [{ "related_name": "Brother" }],
            "payer": { "contact_name": "Ivan", "notes": "calls after 6pm" },
            "prepayment_allocations": [{ "amount_gross": "300" }],
            "portal_visibility": {
                "amounts_visible_to_patient": true,
                "line_items_visible_to_patient": true
            },
            "line_items": [{
                "description": "Hotel · HI-1",
                "quantity": "1",
                "unit_price": "481.5",
                "vat_rate": "0",
                "line_gross": "481.5",
                "is_cost_passthrough": true,
                "source_document_id": "d",
                "source_external_invoice_id": "e",
                "vat_source_explanation": "VAT is a legacy snapshot",
                "provider_id": "p"
            }, {
                "description": "Concierge-Begleitung",
                "quantity": "2",
                "unit_price": "240",
                "discount_percent": "10",
                "discount_amount": "48.00",
                "vat_rate": "19",
                "line_gross": "514.08"
            }]
        });
        redact_patient_invoice_payload(&mut invoice);

        for key in [
            "visibility_note",
            "internal_note",
            "available_prepayments",
            "supporting_documents",
            "contract_id",
            "payer_relation_options",
        ] {
            assert!(invoice.get(key).is_none(), "{key}");
        }
        // The printed customer remark stays: it is on the invoice anyway.
        assert_eq!(
            invoice["notes"],
            "Bitte überweisen Sie bis zum Fälligkeitsdatum."
        );
        assert!(invoice["payer"].get("notes").is_none());
        assert_eq!(invoice["payer"]["contact_name"], "Ivan");
        assert_eq!(invoice["total_gross"], "1612");
        assert_eq!(invoice["prepayment_allocations"][0]["amount_gross"], "300");
        let line = &invoice["line_items"][0];
        assert_eq!(line["description"], "Hotel · HI-1");
        assert_eq!(line["line_gross"], "481.5");
        assert_eq!(line["is_cost_passthrough"], true);
        for key in [
            "source_document_id",
            "source_external_invoice_id",
            "vat_source_explanation",
            "provider_id",
        ] {
            assert!(line.get(key).is_none(), "{key}");
        }
        // The line discount reaches the portal, so the patient's line adds up
        // like the PDF «Rabatt 10 %: −48,00 € netto» (QA E-2 2026-11-30).
        let discounted = &invoice["line_items"][1];
        assert_eq!(discounted["discount_percent"], "10");
        assert_eq!(discounted["discount_amount"], "48.00");
    }
}

#[cfg(test)]
mod ledger_year_tests {
    use super::{AccountingLedgerQuery, accounting_ledger_year};
    use chrono::Datelike;

    #[test]
    fn the_default_ledger_year_is_the_berlin_year() {
        let query = |year| AccountingLedgerQuery {
            currency: None,
            year,
            patient_id: None,
        };
        assert_eq!(accounting_ledger_year(&query(Some(2024))), 2024);
        assert_eq!(
            accounting_ledger_year(&query(None)),
            crate::app_time::today().year()
        );
    }
}

#[cfg(test)]
mod invoice_pdf_money_tests {
    use super::{format_invoice_pdf_deduction, format_invoice_pdf_money};

    #[test]
    fn prints_deductions_negative_without_a_negative_zero() {
        assert_eq!(format_invoice_pdf_deduction("0", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_deduction("0.00", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_deduction("50", "EUR"), "-50,00 €");
    }

    #[test]
    fn prints_german_money_with_two_decimals_and_grouping() {
        assert_eq!(format_invoice_pdf_money("428.4", "EUR"), "428,40 €");
        assert_eq!(format_invoice_pdf_money("38260.6", "EUR"), "38.260,60 €");
        assert_eq!(format_invoice_pdf_money("1234567", "EUR"), "1.234.567,00 €");
        assert_eq!(format_invoice_pdf_money("0", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_money("-0", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_money("-15.5", "EUR"), "-15,50 €");
        assert_eq!(format_invoice_pdf_money("99.999", "CHF"), "100,00 CHF");
        assert_eq!(format_invoice_pdf_money("garbage", "EUR"), "0,00 €");
    }

    #[test]
    fn a_cancelled_invoice_owes_nothing() {
        use super::invoice_balance_due;
        use rust_decimal::Decimal;
        let total = Decimal::new(113050, 2);
        assert_eq!(
            invoice_balance_due(
                "cancelled",
                total,
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::ZERO
            ),
            Decimal::ZERO
        );
        assert_eq!(
            invoice_balance_due("sent", total, Decimal::ZERO, Decimal::ZERO, Decimal::ZERO),
            total
        );
        // 1,000 final, 300 advance credited: 700 open.
        assert_eq!(
            invoice_balance_due(
                "partially_paid",
                Decimal::new(1000, 0),
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::new(300, 0),
            ),
            Decimal::new(700, 0)
        );
    }

    #[test]
    fn prints_quantities_and_rates_with_the_invoice_language_decimal_mark() {
        use super::format_invoice_pdf_number;
        assert_eq!(format_invoice_pdf_number("de", "2.5"), "2,5");
        assert_eq!(format_invoice_pdf_number("de", "7.00"), "7");
        assert_eq!(format_invoice_pdf_number("ru", "1.25"), "1,25");
        assert_eq!(format_invoice_pdf_number("en", "2.50"), "2.5");
        assert_eq!(format_invoice_pdf_number("de", "10"), "10");
    }

    #[test]
    fn dates_the_invoice_on_the_german_calendar_day() {
        use chrono::{NaiveDate, TimeZone, Utc};
        // 00:30 CEST on 1 July is 22:30 UTC on 30 June.
        let issued_at = Utc.with_ymd_and_hms(2026, 6, 30, 22, 30, 0).unwrap();
        assert_eq!(
            super::invoice_document_date(issued_at),
            NaiveDate::from_ymd_opt(2026, 7, 1).unwrap()
        );
        let midday = Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap();
        assert_eq!(
            super::invoice_document_date(midday),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap()
        );
    }

    #[test]
    fn prints_midpoint_amounts_rounded_half_away_from_zero() {
        assert_eq!(format_invoice_pdf_money("45.125", "EUR"), "45,13 €");
        assert_eq!(format_invoice_pdf_money("-45.125", "EUR"), "-45,13 €");
    }
}

#[cfg(test)]
mod invoice_line_rounding_tests {
    use super::{compute_invoice_line_parts, decimal_to_string, proportional_share};
    use rust_decimal::Decimal;

    #[test]
    fn invoice_line_matches_the_quote_for_two_and_a_half_hours_at_95_euro() {
        let (net, vat, gross) = compute_invoice_line_parts(
            Decimal::new(25, 1),
            Decimal::new(95, 0),
            Decimal::new(19, 0),
            Decimal::ZERO,
        );
        assert_eq!(net, Decimal::new(23750, 2));
        assert_eq!(vat, Decimal::new(4513, 2));
        assert_eq!(gross, Decimal::new(28263, 2));
        assert_eq!(decimal_to_string(gross), "282.63");
    }

    #[test]
    fn proportional_shares_round_half_away_from_zero() {
        // 90.25 x 1 / 2 = 45.125 -> 45.13; the negative (credit) side mirrors it.
        let amount = Decimal::new(9025, 2);
        assert_eq!(
            proportional_share(amount, Decimal::ONE, Decimal::TWO),
            Decimal::new(4513, 2)
        );
        assert_eq!(
            proportional_share(-amount, Decimal::ONE, Decimal::TWO),
            Decimal::new(-4513, 2)
        );
    }
}

#[cfg(test)]
mod invoice_cash_target_tests {
    use super::{
        CreditedAdvanceSplit, InvoicePaymentContext, credit_notes, document, invoice_cash_targets,
    };
    use rust_decimal::Decimal;
    use serde_json::json;
    use uuid::Uuid;

    fn dec(raw: &str) -> Decimal {
        Decimal::from_str_exact(raw).unwrap()
    }

    /// INV-20260928-0014 of the QA walkthrough (D-16): 1,558.90 at 19 %
    /// (248.90 VAT), 850 medical care and 1,200 pass-through costs, less a
    /// 226.10 credit note on the 19 % line; the 1,000 advance was credited.
    fn walkthrough_final() -> (InvoicePaymentContext, Vec<credit_notes::ExistingCredit>) {
        let context = InvoicePaymentContext {
            invoice_id: Uuid::nil(),
            order_id: Some(Uuid::nil()),
            patient_id: Some(Uuid::nil()),
            invoice_number: "INV-20260928-0014".to_string(),
            invoice_status: "sent".to_string(),
            total_vat: dec("248.90"),
            total_gross: dec("3608.90"),
            credited_amount: dec("226.10"),
            prepayment_applied_amount: dec("1000"),
            currency: "EUR".to_string(),
            line_items: json!([
                {
                    "description": "Interpreter support", "vat_rate": "19",
                    "is_cost_passthrough": false,
                    "line_net": "1310", "line_vat": "248.90", "line_gross": "1558.90"
                },
                {
                    "description": "Organisation der Behandlung", "vat_rate": "0",
                    "is_cost_passthrough": false,
                    "line_net": "850", "line_vat": "0", "line_gross": "850"
                },
                {
                    "description": "Klinikrechnung", "vat_rate": "0",
                    "is_cost_passthrough": true,
                    "line_net": "1200", "line_vat": "0", "line_gross": "1200"
                }
            ]),
        };
        let credit = credit_notes::ExistingCredit {
            vat: dec("36.10"),
            gross: dec("226.10"),
            lines: Some(vec![credit_notes::CreditNoteLine {
                invoice_line_index: 0,
                description: "Interpreter support".to_string(),
                quantity: None,
                unit_price: None,
                vat_rate: dec("19"),
                is_cost_passthrough: false,
                discount_percent: Decimal::ZERO,
                net: dec("190"),
                vat: dec("36.10"),
                gross: dec("226.10"),
            }]),
        };
        (context, vec![credit])
    }

    /// The advance INV-20260928-0012 (1,000 over the composition of the
    /// earlier quote), as the settlement invoice deducts it.
    fn walkthrough_advance() -> document::DeductedAdvance {
        let lines = json!([
            {
                "description": "Anzahlung – Anteil 0 % USt.", "vat_rate": "0",
                "is_cost_passthrough": false,
                "line_net": "336.63", "line_vat": "0", "line_gross": "336.63"
            },
            {
                "description": "Anzahlung – Anteil 19 % USt.", "vat_rate": "19",
                "is_cost_passthrough": false,
                "line_net": "314.98", "line_vat": "59.85", "line_gross": "374.83"
            },
            {
                "description": "Anzahlung – Anteil Auslagen", "vat_rate": "0",
                "is_cost_passthrough": true,
                "line_net": "288.54", "line_vat": "0", "line_gross": "288.54"
            }
        ]);
        document::DeductedAdvance {
            invoice_number: "INV-20260928-0012".to_string(),
            issue_date: chrono::NaiveDate::from_ymd_opt(2026, 9, 28).unwrap(),
            rows: document::deducted_advance_rows(
                &document::advance_vat_rows(&lines, &[]),
                dec("1000"),
            ),
        }
    }

    #[test]
    fn settlement_cash_pays_what_the_advance_left_of_each_category() {
        let (context, credits) = walkthrough_final();
        let credited = CreditedAdvanceSplit::of(&[walkthrough_advance()]);
        assert_eq!(credited.passthrough_gross, dec("288.54"));
        assert_eq!(credited.service_vat, dec("59.85"));

        // The final payment of 2,382.80: 1,200 - 288.54 pass-through and
        // 212.80 - 59.85 VAT, not 845.26 and 149.89 pro rata over the whole
        // invoice.
        let targets = invoice_cash_targets(&context, &credits, credited, dec("2382.80"));
        assert_eq!(
            targets,
            [
                ("service_revenue", dec("1471.34"), dec("152.95")),
                ("cost_passthrough_revenue", dec("911.46"), dec("0")),
                ("patient_credit", dec("0"), dec("0")),
            ]
        );
        // With the advance's 288.54 + 59.85 the order books 1,200 pass-through
        // and 212.80 VAT, as invoiced.
        assert_eq!(targets[1].1 + credited.passthrough_gross, dec("1200"));
        assert_eq!(targets[0].2 + credited.service_vat, dec("212.80"));

        // A part payment takes its share of what remains.
        let targets = invoice_cash_targets(&context, &credits, credited, dec("1000"));
        assert_eq!(
            targets[1],
            ("cost_passthrough_revenue", dec("382.52"), dec("0"))
        );
        assert_eq!(targets[0].2, dec("64.19"));
        // Cash beyond the open amount is patient credit.
        let targets = invoice_cash_targets(&context, &credits, credited, dec("2400"));
        assert_eq!(targets[1].1, dec("911.46"));
        assert_eq!(targets[2], ("patient_credit", dec("17.20"), dec("0")));
    }

    #[test]
    fn invoices_without_credited_advances_keep_the_whole_invoice_split() {
        let (mut context, credits) = walkthrough_final();
        context.prepayment_applied_amount = Decimal::ZERO;
        let targets = invoice_cash_targets(
            &context,
            &credits,
            CreditedAdvanceSplit::default(),
            dec("3382.80"),
        );
        assert_eq!(
            targets,
            [
                ("service_revenue", dec("2182.80"), dec("212.80")),
                ("cost_passthrough_revenue", dec("1200"), dec("0")),
                ("patient_credit", dec("0"), dec("0")),
            ]
        );
    }
}

#[cfg(test)]
mod cancelled_service_invoice_tests {
    use super::{check_cancelled_quote_line_request, quote_line_service_cancelled};
    use rust_decimal::Decimal;
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};
    use uuid::Uuid;

    #[test]
    fn quote_line_service_cancelled_detects_cancelled_source_service_ids() {
        let cancelled_id = Uuid::new_v4();
        let active_id = Uuid::new_v4();
        let cancelled = BTreeSet::from([cancelled_id]);

        assert!(quote_line_service_cancelled(
            &json!({ "source_order_leistung_id": cancelled_id.to_string() }),
            &cancelled,
        ));
        assert!(!quote_line_service_cancelled(
            &json!({ "source_order_leistung_id": active_id.to_string() }),
            &cancelled,
        ));
        assert!(!quote_line_service_cancelled(
            &json!({ "description": "Legacy quote line without link" }),
            &cancelled,
        ));
        assert!(!quote_line_service_cancelled(
            &json!({ "source_order_leistung_id": "not-a-uuid" }),
            &cancelled,
        ));
    }

    #[test]
    fn cancelled_quote_line_is_refused_when_selected_for_interim_invoicing() {
        let cancelled_id = Uuid::new_v4();
        let active_id = Uuid::new_v4();
        let cancelled = BTreeSet::from([cancelled_id]);
        let cancelled_line = json!({ "source_order_leistung_id": cancelled_id.to_string() });
        let active_line = json!({ "source_order_leistung_id": active_id.to_string() });

        let requested_cancelled = BTreeMap::from([(0usize, Decimal::ONE)]);
        assert_eq!(
            check_cancelled_quote_line_request(
                &cancelled_line,
                0,
                &requested_cancelled,
                &cancelled
            ),
            Err("A cancelled service cannot be invoiced")
        );

        let requested_other = BTreeMap::from([(1usize, Decimal::ONE)]);
        assert_eq!(
            check_cancelled_quote_line_request(&cancelled_line, 0, &requested_other, &cancelled),
            Ok(true)
        );
        assert_eq!(
            check_cancelled_quote_line_request(&active_line, 1, &requested_other, &cancelled),
            Ok(false)
        );
    }
}
