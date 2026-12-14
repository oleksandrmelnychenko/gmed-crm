use super::*;

#[derive(Deserialize)]
pub(super) struct ListInvoicesQuery {
    pub(super) search: Option<String>,
    pub(super) scope: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) quote_id: Option<Uuid>,
    pub(super) status: Option<String>,
    pub(super) invoice_type: Option<String>,
    /// Invoices created in the last N days, drafts and cancelled ones left out:
    /// the Billing home's «invoices in 30 days» counter (QA 2026-11-12, B S3-4).
    pub(super) created_within_days: Option<i32>,
    /// Released invoices with an amount still open: with `invoice_type=advance`
    /// the Billing home's «requested advances» counter (release QA
    /// 2026-11-13, C F2), the rule of `open_advance_requests`.
    pub(super) open: Option<bool>,
    /// With `order_id`: also the patient invoices without an order that bill
    /// lines of that order, the invoices its economics count (the rule of
    /// `order_invoice_shares_cte!` in orders.rs; QA 2026-12-08, T2-03).
    pub(super) order_lines: Option<bool>,
    pub(super) page: Option<usize>,
    pub(super) per_page: Option<usize>,
}

#[derive(Deserialize)]
pub(super) struct ListMyInvoicesQuery {
    pub(super) status: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct AccountingLedgerQuery {
    pub(super) currency: Option<String>,
    pub(super) year: Option<i32>,
    pub(super) patient_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct CreateInvoiceRequest {
    pub(super) invoice_type: Option<String>,
    pub(super) due_date: Option<String>,
    pub(super) notes: Option<String>,
    /// Staff-only note, see [`normalize_internal_note`].
    pub(super) internal_note: Option<String>,
    pub(super) line_items: Option<Vec<CreateInvoiceLineSelection>>,
    /// Advance invoices only: `prepayment` bills the order's required
    /// prepayment as "Anzahlung" lines; `positions` (default) bills the
    /// selected quote positions.
    pub(super) advance_basis: Option<String>,
    /// Money that arrived before the invoice (Billing/CEO only).
    pub(super) payment_received: Option<document_terms::ReceivedPaymentInput>,
    /// The service period, when it is not the one of the lines and order.
    pub(super) service_period: Option<document_terms::ServicePeriodInput>,
    /// Final invoices only: delivered services of the order outside the
    /// quote (`final_delivery`).
    #[serde(default)]
    pub(super) order_services: Vec<final_delivery::OrderServiceSelection>,
}

#[derive(Deserialize)]
pub(super) struct CreatePatientBillingInvoiceRequest {
    pub(super) request_id: Uuid,
    pub(super) order_id: Option<Uuid>,
    pub(super) quote_id: Option<Uuid>,
    pub(super) currency: Option<String>,
    pub(super) invoice_type: Option<String>,
    pub(super) due_date: Option<String>,
    pub(super) notes: Option<String>,
    /// Staff-only note, see [`normalize_internal_note`].
    pub(super) internal_note: Option<String>,
    pub(super) line_items: Option<Vec<CreateInvoiceLineSelection>>,
    pub(super) external_invoice_ids: Vec<Uuid>,
    /// Billing's own text for the line of a re-billed receipt, by incoming
    /// invoice (QA 2026-12-08 T7-06); empty keeps the default text.
    #[serde(default)]
    pub(super) external_invoice_descriptions: BTreeMap<Uuid, String>,
    /// Ready concierge services billed at their sale price (F-C8).
    #[serde(default)]
    pub(super) concierge_service_ids: Vec<Uuid>,
    /// Final invoices only: delivered services of the order outside the
    /// quote (`final_delivery`).
    #[serde(default)]
    pub(super) order_services: Vec<final_delivery::OrderServiceSelection>,
}

#[derive(Deserialize)]
pub(super) struct UpdateInvoiceInternalNoteRequest {
    /// Required; empty or `null` clears the note. A body without the field
    /// is refused: `{}` cleared the note (QA 2026-12-08 T5-37).
    #[serde(deserialize_with = "Option::deserialize")]
    pub(super) internal_note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateInvoiceLineSelection {
    pub(super) line_index: usize,
    pub(super) quantity: MoneyInput,
    /// Remark printed under the position, see [`line_comments`].
    pub(super) comment: Option<String>,
    /// A discount above the estimate line's own (order basket, owner
    /// 2026-12-12): the patient pays less than signed, never more. It applies
    /// only to an invoice that bills the whole line at once.
    #[serde(default)]
    pub(super) discount_percent: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct ApplyInvoicePrepaymentRequest {
    pub(super) request_id: Uuid,
    pub(super) advance_invoice_id: Uuid,
    pub(super) amount_gross: MoneyInput,
    // `confirm_recipient_mismatch` is gone: another person's advance is never
    // credited by hand (owner decision 2026-11-12); serde ignores the field.
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum MoneyInput {
    String(String),
    Number(JsonNumber),
}

impl MoneyInput {
    pub(super) fn parse_decimal(&self) -> Option<Decimal> {
        match self {
            Self::String(value) => Decimal::from_str(value.trim()).ok(),
            Self::Number(value) => Decimal::from_str(&value.to_string()).ok(),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct UpdateInvoiceStatusRequest {
    pub(super) status: String,
    pub(super) due_date: Option<String>,
    pub(super) paid_amount: Option<MoneyInput>,
    pub(super) notes: Option<String>,
    /// Why a released invoice is cancelled (printed on its cancellation
    /// document), or why an overdue invoice goes back to `sent` (the reason of
    /// the dunning block that keeps it there).
    pub(super) reason: Option<String>,
    /// Never applied here: lines change only in the draft editor, and an
    /// issued invoice only by credit note. Read so that a request carrying
    /// them is refused instead of answered with 200 (QA 2026-11-15, A-6).
    pub(super) line_items: Option<Value>,
    /// The payment received before the release exceeds what the invoice asks:
    /// billing confirmed the excess as the patient's credit.
    #[serde(default)]
    pub(super) confirm_overpayment: bool,
    /// Warnings about the recipient that billing confirmed for a release.
    #[serde(flatten)]
    pub(super) confirmations: payer::ReleaseConfirmations,
}

#[derive(Deserialize)]
pub(super) struct CreateInvoicePaymentRequest {
    pub(super) request_id: Uuid,
    pub(super) amount_gross: MoneyInput,
    pub(super) payment_method: String,
    pub(super) payment_reference: Option<String>,
    pub(super) received_on: String,
    pub(super) note: Option<String>,
    /// A receipt above the open balance is recorded only when billing
    /// confirms it; the excess becomes the patient's credit balance.
    pub(super) accept_overpayment: Option<bool>,
    /// Remitter, when not the invoice recipient.
    pub(super) payer_name: Option<String>,
    /// How a part payment of an advance is split over its VAT categories,
    /// set by hand (owner 2026-11-15); absent = pro rata.
    pub(super) category_split: Option<Vec<PaymentCategorySplitPart>>,
    /// The GMED account that received the money, e.g. a cash box for a cash
    /// receipt (QA T5-02); absent = the default account of the currency.
    pub(super) financial_account_id: Option<Uuid>,
}

/// One part of a payment split: a VAT category of the advance
/// (`taxed` with its rate, `zero_rated`, `passthrough`) and its gross.
#[derive(Deserialize)]
pub(super) struct PaymentCategorySplitPart {
    pub(super) kind: String,
    pub(super) vat_rate: Option<MoneyInput>,
    pub(super) amount_gross: MoneyInput,
}

#[derive(Deserialize)]
pub(super) struct CorrectInvoicePaymentRequest {
    pub(super) request_id: Uuid,
    pub(super) amount_gross: MoneyInput,
    pub(super) payment_method: String,
    pub(super) payment_reference: Option<String>,
    pub(super) received_on: String,
    pub(super) note: Option<String>,
    pub(super) reason: String,
    pub(super) accept_overpayment: Option<bool>,
    /// Remitter of the corrected receipt; absent keeps the original one, an
    /// empty value clears it.
    pub(super) payer_name: Option<String>,
    /// VAT split of the corrected receipt on an advance; absent = pro rata.
    pub(super) category_split: Option<Vec<PaymentCategorySplitPart>>,
}

#[derive(Deserialize)]
pub(super) struct ReverseInvoicePaymentRequest {
    pub(super) reversed_on: Option<String>,
    pub(super) note: String,
}

/// One invoice line to credit: in full, or with a gross amount.
#[derive(Deserialize)]
pub(super) struct CreditNoteLineSelection {
    pub(super) line_index: usize,
    pub(super) amount_gross: Option<MoneyInput>,
}

/// A credit note credits selected invoice lines (`lines`), or `amount_gross`
/// within one `vat_rate`. A bare `amount_gross` (older clients) is accepted
/// only when the invoice has a single VAT rate.
#[derive(Deserialize)]
pub(super) struct CreateInvoiceCreditNoteRequest {
    pub(super) request_id: Uuid,
    pub(super) amount_gross: Option<MoneyInput>,
    pub(super) vat_rate: Option<MoneyInput>,
    pub(super) lines: Option<Vec<CreditNoteLineSelection>>,
    pub(super) reason: String,
    pub(super) issued_on: String,
    pub(super) portal_visible: Option<bool>,
}

impl CreateInvoiceCreditNoteRequest {
    pub(super) fn selection(&self) -> Result<credit_notes::CreditSelection, &'static str> {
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
pub(super) struct ReverseInvoiceCreditNoteRequest {
    pub(super) reason: String,
    pub(super) issued_on: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateInvoiceRefundRequest {
    pub(super) request_id: Uuid,
    pub(super) amount_gross: MoneyInput,
    pub(super) payment_method: String,
    pub(super) payment_reference: Option<String>,
    pub(super) refunded_on: String,
    pub(super) reason: String,
    pub(super) note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ReverseInvoiceRefundRequest {
    pub(super) reversed_on: Option<String>,
    pub(super) reason: String,
}

#[derive(Deserialize)]
pub(super) struct UpdateInvoiceVisibilityRequest {
    pub(super) portal_visible: Option<bool>,
    pub(super) hide_amounts_from_patient: Option<bool>,
    pub(super) line_items_visible_to_patient: Option<bool>,
    pub(super) pdf_visible_to_patient: Option<bool>,
    pub(super) visibility_note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateDunningEventRequest {
    pub(super) level: String,
    pub(super) note: Option<String>,
    /// CEO only: send the next level although the deadline of the previous
    /// letter is still running (3 to 1000 characters, audited).
    #[serde(default)]
    pub(super) deadline_override_reason: Option<String>,
}

pub(super) struct QuoteInvoiceContext {
    pub(super) quote_id: Uuid,
    pub(super) order_id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) contract_id: Option<Uuid>,
    pub(super) quote_number: String,
    pub(super) order_number: String,
    pub(super) quote_status: String,
    pub(super) total_net: Decimal,
    pub(super) total_vat: Decimal,
    pub(super) total_gross: Decimal,
    pub(super) line_items: Value,
    pub(super) notes: Option<String>,
    /// The order was stopped by framework contract termination. Its final
    /// invoice settles only what accrued, so the "every remaining quote line"
    /// rule does not apply and cancelled services can never be invoiced.
    pub(super) order_contract_terminated: bool,
    pub(super) cancelled_source_line_ids: BTreeSet<Uuid>,
    /// Current quantity of the order's not cancelled services: an approved
    /// report or a split planned block changes it after the quote was made.
    pub(super) service_quantities: BTreeMap<Uuid, Decimal>,
    /// The order's services with their delivery state: what a final
    /// invoice proposes and accepts (`final_delivery`).
    pub(super) order_service_facts: Vec<final_delivery::OrderServiceFact>,
    /// Quote lines an active final invoice settles: nothing more is billed
    /// of them beside it (`quote_line_closed_by_final`).
    pub(super) final_closed_lines: BTreeSet<usize>,
    /// The draft whose lines are being rebuilt (see `drafts`): its own
    /// allocations and package overages count as open, not as billed.
    pub(super) editing_invoice_id: Option<Uuid>,
}

pub(super) struct InvoiceCreationSnapshot {
    pub(super) total_net: Decimal,
    pub(super) total_vat: Decimal,
    pub(super) total_gross: Decimal,
    pub(super) line_items: Value,
    pub(super) allocations: Vec<InvoiceLineAllocationSnapshot>,
    pub(super) consumption_ids: Vec<Uuid>,
}

pub(super) struct InvoiceLineAllocationSnapshot {
    pub(super) quote_line_index: i32,
    pub(super) order_leistung_id: Option<Uuid>,
    pub(super) quantity: Decimal,
    pub(super) description: String,
    pub(super) unit_price_net: Decimal,
    pub(super) vat_rate: Decimal,
    pub(super) discount_percent: Decimal,
    pub(super) amount_net: Decimal,
    pub(super) amount_vat: Decimal,
    pub(super) amount_gross: Decimal,
}

pub(super) struct InvoiceDunningContext {
    pub(super) invoice_id: Uuid,
    pub(super) patient_id: Option<Uuid>,
    pub(super) status: String,
    pub(super) due_date: Option<NaiveDate>,
    pub(super) total_gross: Decimal,
    pub(super) credited_amount: Decimal,
    pub(super) paid_amount: Decimal,
    pub(super) prepayment_applied_amount: Decimal,
}

pub(super) struct ExternalInvoiceAccountingContext {
    pub(super) external_invoice_id: Uuid,
    pub(super) order_id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) external_invoice_number: String,
    pub(super) status: String,
    pub(super) paid_by: String,
    pub(super) paid_at: Option<DateTime<Utc>>,
    pub(super) amount_vat: Decimal,
    pub(super) amount_gross: Decimal,
    pub(super) currency: String,
}

pub(super) struct InvoicePaymentContext {
    pub(super) invoice_id: Uuid,
    pub(super) order_id: Option<Uuid>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) invoice_number: String,
    pub(super) invoice_status: String,
    pub(super) total_vat: Decimal,
    pub(super) total_gross: Decimal,
    pub(super) credited_amount: Decimal,
    pub(super) prepayment_applied_amount: Decimal,
    pub(super) currency: String,
    pub(super) line_items: Value,
}

pub(super) struct AccountingEntryInsert<'a> {
    pub(super) entry_kind: &'a str,
    pub(super) direction: &'a str,
    pub(super) category: &'a str,
    pub(super) source_invoice_id: Option<Uuid>,
    pub(super) source_external_invoice_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) entry_date: NaiveDate,
    pub(super) description: String,
    pub(super) amount_net: Decimal,
    pub(super) amount_vat: Decimal,
    pub(super) amount_gross: Decimal,
    pub(super) currency: &'a str,
    pub(super) metadata: Value,
    pub(super) created_by: Option<Uuid>,
}

pub(super) struct AutoDunningCandidate {
    pub(super) invoice_id: Uuid,
    pub(super) status: String,
    pub(super) due_date: NaiveDate,
    pub(super) total_gross: Decimal,
    pub(super) credited_amount: Decimal,
    pub(super) paid_amount: Decimal,
    pub(super) prepayment_applied_amount: Decimal,
    pub(super) first_sent_at: Option<DateTime<Utc>>,
    pub(super) second_sent_at: Option<DateTime<Utc>>,
    pub(super) collections_sent_at: Option<DateTime<Utc>>,
    /// New payment deadlines set by the first and second letters.
    pub(super) first_payment_due_date: Option<NaiveDate>,
    pub(super) second_payment_due_date: Option<NaiveDate>,
    /// Debt state of the invoice's order (`order_debt_management`).
    pub(super) debt_status: String,
}

/// Timing rules of the automatic dunning run.
#[derive(Clone, Copy, Debug)]
pub(super) struct AutoDunningRules {
    /// Days after the due date before the first reminder.
    pub(super) grace_days: i64,
    pub(super) second_delay_days: i64,
    pub(super) collections_delay_days: i64,
    /// Payment term of a letter, for letters stored without their deadline.
    pub(super) letter_term_days: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AutoDunningRunSummary {
    pub overdue_marked: u64,
    pub dunning_events_created: u64,
}

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::invoices::types::{
    InvoicePdfAgency, InvoicePdfCellAlign, InvoicePdfColor, InvoicePdfContext, InvoicePdfLayout,
    InvoicePdfLineItem,
};
