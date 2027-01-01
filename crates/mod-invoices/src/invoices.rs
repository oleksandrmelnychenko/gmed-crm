use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Number as JsonNumber, Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::str::FromStr;
use uuid::Uuid;

use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};

pub mod advance_application;
mod advance_rows;
pub(crate) mod advance_settlement;
mod closing_final;
mod concierge_lines;
pub(crate) mod correction_einvoice;
mod counterparty;
mod credit_note_pdf;
pub mod credit_notes;
mod credit_transfers;
mod document;
mod document_terms;
mod drafts;
mod dunning_blocks;
mod dunning_letters;
pub mod final_delivery;
mod final_preview;
pub mod ledger_text;
pub mod line_comments;
pub mod line_dates;
pub(crate) mod line_terms;
pub(crate) mod online_payment;
mod patient_notices;
pub mod payer;
pub mod rebilling_waivers;
mod release;
pub use release::payment_term_days_from;
pub mod service_reversal;
mod stored_documents;
mod storno;
pub mod termination_settlements;
mod zugferd;

/// Host hooks for the invoices module, bridging server-owned patient access,
/// document storage, order/appointment helpers, and sanctions helpers.
pub trait InvoicesDeps: payer::PayerLeadDeps + Clone + Send + Sync + 'static {
    type PatientViewRules: crate::PatientViewRuleScope;

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl Future<Output = Result<Uuid, Response>> + Send;

    fn has_billing_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl Future<Output = Result<bool, Response>> + Send;

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl Future<Output = Result<Self::PatientViewRules, Response>> + Send;

    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl Future<Output = Result<String, Response>> + Send;

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl Future<Output = Result<Vec<u8>, std::io::Error>> + Send;

    fn store_document_blob(
        &self,
        data: &[u8],
        original_filename: &str,
    ) -> impl Future<Output = Result<(i64, String, String), Response>> + Send;

    fn remove_document_blob(&self, storage_key: &str) -> impl Future<Output = ()> + Send;

    fn payer_estimate_catalog_rows(
        &self,
        conn: &mut sqlx::PgConnection,
    ) -> impl Future<Output = Result<Vec<(String, String)>, sqlx::Error>> + Send;

    fn sync_order_total_estimated(
        &self,
        conn: &mut sqlx::PgConnection,
        order_id: Uuid,
    ) -> impl Future<Output = Result<(), sqlx::Error>> + Send;

    fn line_billed_sql(&self) -> &'static str;

    fn line_billed_quantity_sql(&self) -> &'static str;

    fn open_quantity(&self, quantity: Decimal, on_invoice: bool, billed: Decimal) -> Decimal;

    fn order_line_amounts(
        &self,
        quantity: Decimal,
        unit_price: Decimal,
        vat_rate: Decimal,
        discount: Decimal,
        pass_through: bool,
    ) -> money::LineAmounts;

    fn pass_through_profile_key(&self) -> &'static str;

    fn order_appointments_to_cancel_preview(
        &self,
        conn: &mut sqlx::PgConnection,
        order_id: Uuid,
    ) -> impl Future<Output = Result<Vec<(Uuid, NaiveDate, Option<chrono::NaiveTime>)>, sqlx::Error>>
    + Send;

    fn publish_cancelled_order_appointments(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        order_id: Uuid,
        appointment_ids: &[Uuid],
        reason: &'static str,
    ) -> impl Future<Output = ()> + Send;

    fn contact_name_is_organisation(&self, name: &str) -> bool;
}

/// A JSON body the handler reads only after its permission check (QA D-45):
/// a role without the right gets 403 even for an empty or malformed body; an
/// allowed role keeps axum's own rejection (422/400/415).
pub type JsonBody<T> = Result<Json<T>, axum::extract::rejection::JsonRejection>;

#[allow(clippy::result_large_err)]
pub fn read_json_body<T>(body: JsonBody<T>) -> Result<T, axum::response::Response> {
    gmed_mod_finance_ops::company_financial_accounts::read_body(body)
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
#[cfg(test)]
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
pub use dunning::{
    run_auto_dunning_scheduler_once_with_deps, spawn_auto_dunning_scheduler_with_deps,
};
#[allow(unused_imports)]
pub use helpers::{
    INTERNAL_NOTE_MAX_CHARS, INTERNAL_NOTE_TOO_LONG, INVOICE_DISPLAY_CREDITED,
    INVOICE_LINE_PROFILE_MISMATCH, internal_note_too_long, invoice_display_status,
    invoice_line_profile_conflict, normalize_internal_note, redact_row_for_patient_export,
};
#[allow(unused_imports)]
pub use quote_advances_and_enrichment::invoice_bills_quote;

pub fn export_correction_samples_for_external_validation() {
    correction_einvoice::export_correction_samples_for_external_validation();
}

pub fn assert_and_export_invoice_pdf_cyrillic_sample() {
    let mut context = InvoicePdfContext {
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
        line_items: parse_invoice_pdf_line_items(&serde_json::json!([{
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
    };
    let pdf_text = |ctx: &InvoicePdfContext| {
        let bytes = build_invoice_pdf(ctx).unwrap();
        pdf_extract::extract_text_from_mem(&bytes).unwrap()
    };

    let bytes = build_invoice_pdf(&context).unwrap();
    // The ZUGFeRD hybrid keeps the rendered pages readable and carries the XML.
    let xml = zugferd::build_cii_xml(&zugferd::test_sample());
    let hybrid =
        zugferd::embed_xml_in_pdf(&bytes, &xml, &context.invoice_number, context.issued_at)
            .unwrap();
    // The XML served for a stored invoice is read back from its document.
    assert_eq!(
        zugferd::extract_xml_from_pdf(&hybrid).as_deref(),
        Some(xml.as_str())
    );
    assert_eq!(zugferd::extract_xml_from_pdf(&bytes), None);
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

pub fn router_with_deps<D: InvoicesDeps>(deps: D) -> Router<AppState> {
    let d1 = deps.clone();
    let d2 = deps.clone();
    let d3 = deps.clone();
    let d4 = deps.clone();
    let d5 = deps.clone();
    let d6 = deps.clone();
    let d7 = deps.clone();
    let d8 = deps.clone();
    let d9 = deps.clone();
    let d10 = deps.clone();
    let d11 = deps.clone();
    let d12 = deps.clone();
    let d13 = deps.clone();
    let d14 = deps.clone();
    let d15 = deps.clone();
    let d16 = deps.clone();
    let d17 = deps.clone();
    let d18 = deps.clone();
    let d19 = deps.clone();
    let d20 = deps.clone();
    let d21 = deps.clone();
    let d22 = deps.clone();
    let d23 = deps.clone();
    let d24 = deps.clone();
    let d25 = deps.clone();
    let d26 = deps.clone();
    let d27 = deps.clone();
    let d28 = deps.clone();
    let d29 = deps.clone();
    let d30 = deps.clone();
    let d31 = deps.clone();
    let d32 = deps.clone();
    let d33 = deps.clone();
    let d34 = deps.clone();
    let d35 = deps.clone();
    let d36 = deps.clone();
    let d37 = deps.clone();
    let d38 = deps.clone();
    let d39 = deps.clone();
    let d40 = deps.clone();
    let d41 = deps.clone();
    let d42 = deps.clone();
    let d43 = deps.clone();
    let d44 = deps.clone();
    let d45 = deps.clone();
    let d46 = deps.clone();
    let d47 = deps.clone();
    let d48 = deps.clone();
    let d49 = deps.clone();
    let d50 = deps.clone();
    let d51 = deps.clone();
    let d52 = deps.clone();
    let d53 = deps.clone();
    let d54 = deps.clone();
    let d55 = deps.clone();
    let d56 = deps.clone();
    let d57 = deps.clone();
    let d58 = deps;

    Router::new()
        .merge(termination_settlements::router_with_deps(d1))
        .merge(rebilling_waivers::router_with_deps(d2))
        .route(
            "/me/invoices",
            get(move |state, auth, query| list_my_invoices(state, auth, query, d3.clone())),
        )
        .route(
            "/me/invoices/{invoice_id}",
            get(move |state, auth, path| get_my_invoice(state, auth, path, d4.clone())),
        )
        .route(
            "/me/invoices/{invoice_id}/payments",
            get(move |state, auth, path| list_my_invoice_payments(state, auth, path, d5.clone())),
        )
        .route(
            "/me/invoices/{invoice_id}/credit-notes",
            get(move |state, auth, path| {
                list_my_invoice_credit_notes(state, auth, path, d6.clone())
            }),
        )
        .route(
            "/me/invoices/{invoice_id}/credit-notes/{credit_note_id}/pdf",
            get(move |state, auth, path| {
                credit_note_pdf::download_my_credit_note_pdf(state, auth, path, d7.clone())
            }),
        )
        .route(
            "/me/invoices/{invoice_id}/refunds",
            get(move |state, auth, path| list_my_invoice_refunds(state, auth, path, d8.clone())),
        )
        .route(
            "/me/invoices/{invoice_id}/storno/pdf",
            get(move |state, auth, path| {
                credit_note_pdf::download_my_storno_pdf(state, auth, path, d9.clone())
            }),
        )
        .route(
            "/me/invoices/{invoice_id}/pdf",
            get(move |state, auth, path| download_my_invoice_pdf(state, auth, path, d10.clone())),
        )
        .route(
            "/me/invoices/{invoice_id}/dunning",
            get(move |state, auth, path| list_my_dunning_letters(state, auth, path, d11.clone())),
        )
        .route(
            "/me/invoices/{invoice_id}/dunning/{dunning_event_id}/pdf",
            get(move |state, auth, path| {
                download_my_dunning_letter(state, auth, path, d12.clone())
            }),
        )
        .route(
            "/invoices/accounting-ledger",
            get(move |state, auth, query| get_accounting_ledger(state, auth, query, d13.clone())),
        )
        .route(
            "/invoices/accounting-ledger/export",
            get(move |state, auth, query| {
                export_accounting_ledger(state, auth, query, d14.clone())
            }),
        )
        .route(
            "/invoices/issuer-tax-registration",
            get(get_issuer_tax_registration),
        )
        .route(
            "/invoices/recipients/directory",
            get(move |state, auth, query| {
                counterparty::search_recipient_directory(state, auth, query, d58.clone())
            }),
        )
        .route(
            "/invoices",
            get(move |state, auth, query| list_invoices(state, auth, query, d15.clone())).post(
                move |state, auth, body| {
                    counterparty::create_counterparty_invoice(state, auth, body, d16.clone())
                },
            ),
        )
        .route(
            "/invoices/{invoice_id}",
            get(move |state, auth, path| get_invoice(state, auth, path, d17.clone())).delete(
                move |state, auth, path| {
                    drafts::discard_invoice_draft(state, auth, path, d18.clone())
                },
            ),
        )
        .route(
            "/invoices/{invoice_id}/draft",
            get(move |state, auth, path| {
                drafts::get_invoice_draft_editor(state, auth, path, d19.clone())
            })
            .put(move |state, auth, path, body| {
                drafts::update_invoice_draft(state, auth, path, body, d20.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/related-order",
            put(move |state, auth, path, body| {
                counterparty::update_counterparty_related_order(
                    state,
                    auth,
                    path,
                    body,
                    d21.clone(),
                )
            }),
        )
        .route(
            "/invoices/{invoice_id}/pdf",
            get(move |state, auth, path| download_invoice_pdf(state, auth, path, d22.clone())),
        )
        .route(
            "/invoices/{invoice_id}/storno/pdf",
            get(move |state, auth, path| {
                credit_note_pdf::download_storno_pdf(state, auth, path, d23.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/zugferd.xml",
            get(move |state, auth, path| {
                download_invoice_zugferd_xml(state, auth, path, d24.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/status",
            post(move |state, auth, path, body| {
                update_invoice_status(state, auth, path, body, d25.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/payments",
            get(move |state, auth, path| list_invoice_payments(state, auth, path, d26.clone()))
                .post(move |state, auth, path, body| {
                    create_invoice_payment(state, auth, path, body, d27.clone())
                }),
        )
        .route(
            "/invoices/{invoice_id}/payments/{payment_id}/reversal",
            post(move |state, auth, path, body| {
                reverse_invoice_payment(state, auth, path, body, d28.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/payments/{payment_id}/correction",
            post(move |state, auth, path, body| {
                correct_invoice_payment(state, auth, path, body, d29.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes",
            get(move |state, auth, path| list_invoice_credit_notes(state, auth, path, d30.clone()))
                .post(move |state, auth, path, body| {
                    create_invoice_credit_note(state, auth, path, body, d31.clone())
                }),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes/{credit_note_id}/reversal",
            post(move |state, auth, path, body| {
                reverse_invoice_credit_note(state, auth, path, body, d32.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes/{credit_note_id}/pdf",
            get(move |state, auth, path| {
                credit_note_pdf::download_credit_note_pdf(state, auth, path, d33.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/credit-notes/{credit_note_id}/zugferd.xml",
            get(move |state, auth, path| {
                credit_note_pdf::download_credit_note_zugferd_xml(state, auth, path, d34.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/storno/zugferd.xml",
            get(move |state, auth, path| {
                credit_note_pdf::download_storno_zugferd_xml(state, auth, path, d35.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/refunds",
            get(move |state, auth, path| list_invoice_refunds(state, auth, path, d36.clone()))
                .post(move |state, auth, path, body| {
                    create_invoice_refund(state, auth, path, body, d37.clone())
                }),
        )
        .route(
            "/invoices/{invoice_id}/refunds/{refund_id}/reversal",
            post(move |state, auth, path, body| {
                reverse_invoice_refund(state, auth, path, body, d38.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/credit-transfers",
            post(move |state, auth, path, body| {
                credit_transfers::create_credit_transfer(state, auth, path, body, d39.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/credit-transfers/{transfer_id}/reversal",
            post(move |state, auth, path, body| {
                credit_transfers::reverse_credit_transfer(state, auth, path, body, d40.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/visibility",
            post(move |state, auth, path, body| {
                update_invoice_visibility(state, auth, path, body, d41.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/payer",
            post(move |state, auth, path, body| {
                payer::update_invoice_payer(state, auth, path, body, d42.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/line-comments",
            post(move |state, auth, path, body| {
                line_comments::update_invoice_line_comments(state, auth, path, body, d43.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/internal-note",
            post(move |state, auth, path, body| {
                update_invoice_internal_note(state, auth, path, body, d44.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/prepayment-allocations",
            post(move |state, auth, path, body| {
                apply_invoice_prepayment(state, auth, path, body, d45.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/prepayment-allocations/{allocation_id}",
            delete(move |state, auth, path| {
                release_invoice_prepayment(state, auth, path, d46.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/advance-rest",
            post(move |state, auth, path| {
                advance_settlement::close_advance_rest(state, auth, path, d47.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/dunning",
            get(move |state, auth, path| list_dunning_events(state, auth, path, d48.clone())).post(
                move |state, auth, path, body| {
                    create_dunning_event(state, auth, path, body, d49.clone())
                },
            ),
        )
        .route(
            "/invoices/{invoice_id}/dunning/{dunning_event_id}/pdf",
            get(move |state, auth, path| download_dunning_letter(state, auth, path, d50.clone())),
        )
        .route(
            "/invoices/{invoice_id}/dunning-block",
            post(move |state, auth, path, body| {
                dunning_blocks::set_dunning_block(state, auth, path, body, d51.clone())
            }),
        )
        .route(
            "/invoices/{invoice_id}/dunning-block/clear",
            post(move |state, auth, path, body| {
                dunning_blocks::clear_dunning_block(state, auth, path, body, d52.clone())
            }),
        )
        .route(
            "/quotes/{quote_id}/invoices",
            post(move |state, auth, path, body| {
                create_invoice_from_quote(state, auth, path, body, d53.clone())
            }),
        )
        .route(
            "/quotes/{quote_id}/advance-preview",
            get(move |state, auth, path| {
                preview_prepayment_advance(state, auth, path, d54.clone())
            }),
        )
        .route(
            "/quotes/{quote_id}/final-preview",
            post(move |state, auth, path, body| {
                final_preview::preview_final_invoice(state, auth, path, body, d55.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/billing-workspace",
            get(move |state, auth, path| {
                get_patient_billing_workspace(state, auth, path, d56.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/billing-invoices",
            post(move |state, auth, path, body| {
                create_patient_billing_invoice(state, auth, path, body, d57.clone())
            }),
        )
}
