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

mod accounting;
mod api_dto;
mod creation_patient_billing;
mod creation_quote_and_prepayments;
mod credit_notes_issue;
mod credit_notes_reversals;
mod detail;
mod dunning;
mod helpers;
mod listing;
mod payments_recording;
mod payments_reversals;
mod pdf_delivery;
mod pdf_labels_and_format;
mod pdf_layout;
mod pdf_render;
mod quote_advances_and_enrichment;
mod quote_snapshots;
mod refunds;
mod status_updates;
mod status_updates_helpers;
#[cfg(test)]
mod tests;

use accounting::*;
use api_dto::*;
use creation_patient_billing::*;
use creation_quote_and_prepayments::*;
use credit_notes_issue::*;
use credit_notes_reversals::*;
use detail::*;
use dunning::*;
use helpers::*;
use listing::*;
use payments_recording::*;
use payments_reversals::*;
use pdf_delivery::*;
use pdf_labels_and_format::*;
use pdf_layout::*;
use pdf_render::*;
use quote_advances_and_enrichment::*;
use quote_snapshots::*;
use refunds::*;
use status_updates::*;
use status_updates_helpers::*;

pub use accounting::{
    sync_external_invoice_accounting_entries_from_current_state,
    sync_external_invoice_accounting_entries_tx,
};
pub use api_dto::AutoDunningRunSummary;
pub use dunning::{run_auto_dunning_scheduler_once, spawn_auto_dunning_scheduler};
#[allow(unused_imports)]
pub(crate) use helpers::{
    INTERNAL_NOTE_MAX_CHARS, INTERNAL_NOTE_TOO_LONG, INVOICE_DISPLAY_CREDITED,
    INVOICE_LINE_PROFILE_MISMATCH, internal_note_too_long, invoice_display_status,
    invoice_line_profile_conflict, normalize_internal_note, redact_row_for_patient_export,
};
#[allow(unused_imports)]
pub(crate) use quote_advances_and_enrichment::invoice_bills_quote;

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
