//! Credit-note document (Rechnungskorrektur) and cancellation document
//! (Stornorechnung) as PDF.
//!
//! The document references the corrected invoice by number and date, lists the
//! credited lines with their VAT rates and sums net, VAT and gross per rate
//! (§ 14 Abs. 4 UStG items that change with the correction). A reversal of a
//! credit note (Storno der Rechnungskorrektur) prints the same lines and
//! references the reversed credit note. Legacy pro-rata credit notes, created
//! before line-level credits, print as one line with their stored totals. A
//! cancellation document reverses every line of a released invoice.
//!
//! Every document is rendered once when it is issued and stored with the
//! invoice documents (GoBD); downloads serve the stored copy. Credit notes
//! issued before documents were stored get their copy on the first download.
//!
//! The layout is self-contained on purpose: invoice PDF layout helpers evolve
//! with the invoice document and must not change credit notes by accident.

use axum::{
    body::Body,
    extract::{Extension, Path, State},
    http::StatusCode,
};
use chrono::{DateTime, NaiveDate, Utc};
use printpdf::{
    Color, Mm, Op, PaintMode, PdfDocument, PdfFontHandle, PdfPage, PdfWarnMsg, Point, Pt, Rect,
    Rgb, WindingOrder,
};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::credit_notes::{CreditNoteLine, parse_credit_note_lines};
use super::stored_documents::{self, NewInvoiceDocument, PendingBlob};
use super::{
    INVOICE_DOCUMENT_SOURCE_HEADER, can_read_invoices, ensure_invoice_access, err,
    invoice_is_patient_visible,
};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::pdf_text::{
    add_onest_pdf_fonts, onest_cap_height_mm, onest_descender_mm, onest_text_width_mm,
    pdf_text_save_options, unicode_show_text_op, wrap_onest_text,
};
use crate::routes::me::resolve_self_patient_id;
use crate::services::patient_pdf_brand::{
    PatientPdfBrand, append_company_chrome_onest, append_din5008_fold_marks,
};
use crate::state::AppState;
use gmed_domain::role::Role;

const PAGE_WIDTH_MM: f32 = 210.0;
const PAGE_HEIGHT_MM: f32 = 297.0;
const LEFT_MM: f32 = 18.0;
const RIGHT_MM: f32 = 18.0;
const TOP_MM: f32 = 34.5;
const CONTENT_BOTTOM_MM: f32 = 30.0;
const HEADER_REFERENCE_Y_MM: f32 = 278.0;
const HEADER_PAGE_COUNTER_Y_MM: f32 = 282.5;
const HEADER_LOGO_TOP_MM: f32 = 284.5;
const HEADER_LOGO_HEIGHT_MM: f32 = 7.0;
const HEADER_RULE_Y_MM: f32 = 274.5;
const FOOTER_RULE_Y_MM: f32 = 21.5;
const FOOTER_CONTENT_TOP_MM: f32 = 18.8;
const CELL_PAD_X_MM: f32 = 1.5;
const CONTENT_WIDTH_MM: f32 = PAGE_WIDTH_MM - LEFT_MM - RIGHT_MM;

/// `transaction_type` of a cancellation document (Stornorechnung).
pub(crate) const STORNO_DOCUMENT: &str = "storno";

pub(crate) struct CreditNotePdfContext {
    /// Credit-note transaction, or cancellation document for a `storno`.
    pub credit_note_id: Uuid,
    pub invoice_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub transaction_type: String,
    pub document_number: String,
    pub reversed_document_number: Option<String>,
    pub reversed_issued_on: Option<NaiveDate>,
    pub reason: String,
    pub issued_on: NaiveDate,
    pub currency: String,
    pub amount_net: Decimal,
    pub amount_vat: Decimal,
    pub amount_gross: Decimal,
    pub lines: Option<Vec<CreditNoteLine>>,
    pub credit_portal_visible: bool,
    pub invoice_number: String,
    pub invoice_date: NaiveDate,
    pub invoice_status: String,
    pub invoice_portal_visible: bool,
    pub hide_amounts_from_patient: bool,
    pub pdf_visible_to_patient: bool,
    pub order_number: Option<String>,
    pub patient_pid: String,
    pub patient_name: String,
    pub language: String,
    pub agency: PatientPdfBrand,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
    /// The corrected invoice's addressee (payer or patient). A correction is
    /// sent to the same party as the invoice and names it like the invoice.
    pub(super) recipient: Option<super::document::InvoiceRecipient>,
    /// Cancellation document of a final invoice: the advances the final
    /// deducted (released by the Storno), printed below the totals.
    pub(super) deducted_advances: Vec<super::document::DeductedAdvance>,
    /// GMED's country (ISO 3166-1 alpha-2) for the embedded e-invoice.
    pub agency_country_code: Option<String>,
    /// Unit and exemption reason of each line of the corrected invoice, by
    /// `invoice_line_index` (QA3: the Storno XML wrote `C62` where the
    /// invoice had `HUR`).
    pub(crate) invoice_line_terms: Vec<super::line_terms::InvoiceLineTerms>,
}

/// [`CreditNotePdfContext::invoice_line_terms`] of an invoice.
async fn corrected_invoice_line_terms(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<super::line_terms::InvoiceLineTerms>, sqlx::Error> {
    let line_items: Option<Value> =
        sqlx::query_scalar::<_, Option<Value>>("SELECT line_items FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_optional(&mut *conn)
            .await?
            .flatten();
    match line_items {
        Some(line_items) => super::line_terms::invoice_line_terms(conn, &line_items).await,
        None => Ok(Vec::new()),
    }
}

fn setting(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column)
        .unwrap_or_default()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(crate) async fn load_credit_note_pdf_context(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    credit_note_id: Uuid,
) -> Result<Option<CreditNotePdfContext>, sqlx::Error> {
    // GMED's tax registration as of the issue of this credit note (QA D2-09).
    let sql = format!(
        r#"SELECT credit.id, credit.invoice_id, credit.transaction_type, credit.document_number,
                  credit.reason, credit.issued_on, credit.currency, credit.amount_net,
                  credit.amount_vat, credit.amount_gross, credit.line_items,
                  credit.released_advances,
                  credit.portal_visible AS credit_portal_visible,
                  original.document_number AS reversed_document_number,
                  original.issued_on AS reversed_issued_on,
                  invoice.patient_id, invoice.invoice_number, invoice.issued_at, invoice.status,
                  invoice.portal_visible, invoice.hide_amounts_from_patient,
                  invoice.pdf_visible_to_patient, invoice.recipient_language,
                  orders.order_number,
                  patient.patient_id AS patient_pid, patient.title, patient.first_name,
                  patient.last_name, patient.languages,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_name') AS agency_name,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_care_of') AS agency_care_of,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_address') AS agency_address,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_phone') AS agency_phone,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_email') AS agency_email,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_website') AS agency_website,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_country_code') AS agency_country_code,
                  {vat_id} AS agency_vat_id,
                  {tax_number} AS agency_tax_number
           FROM invoice_credit_note_transactions credit
           JOIN invoices invoice ON invoice.id = credit.invoice_id
           LEFT JOIN patients patient ON patient.id = invoice.patient_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           LEFT JOIN invoice_credit_note_transactions original
             ON original.id = credit.reverses_transaction_id
           WHERE credit.id = $1 AND credit.invoice_id = $2"#,
        vat_id = super::release::issued_tax_registration_sql("credit", "vat_id"),
        tax_number = super::release::issued_tax_registration_sql("credit", "tax_number"),
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(credit_note_id)
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };

    let name = patient_name(&row);
    let issued_at = row
        .try_get::<DateTime<Utc>, _>("issued_at")
        .unwrap_or_else(|_| Utc::now());
    let recipient = super::document::load_invoice_recipient(conn, invoice_id).await?;
    let lines = lines_for_recipient(
        conn,
        parse_credit_note_lines(row.try_get::<Option<Value>, _>("line_items")?.as_ref()),
        recipient.as_ref(),
    )
    .await?;
    let invoice_line_terms = corrected_invoice_line_terms(conn, invoice_id).await?;
    Ok(Some(CreditNotePdfContext {
        invoice_line_terms,
        recipient,
        // A credit note on a final invoice: the advance deductions it
        // released, as stored at issue (QA 2026-11-16).
        deducted_advances: super::storno::deducted_advances_from_json(
            row.try_get::<Option<Value>, _>("released_advances")?
                .as_ref(),
        ),
        credit_note_id,
        invoice_id,
        patient_id: row.try_get("patient_id")?,
        transaction_type: row.try_get("transaction_type")?,
        document_number: row.try_get("document_number")?,
        reversed_document_number: row.try_get("reversed_document_number")?,
        reversed_issued_on: row.try_get("reversed_issued_on")?,
        reason: row.try_get("reason")?,
        issued_on: row.try_get("issued_on")?,
        currency: row.try_get("currency")?,
        amount_net: row.try_get("amount_net")?,
        amount_vat: row.try_get("amount_vat")?,
        amount_gross: row.try_get("amount_gross")?,
        lines,
        credit_portal_visible: row.try_get("credit_portal_visible")?,
        invoice_number: row.try_get("invoice_number")?,
        invoice_date: issued_at
            .with_timezone(&chrono_tz::Europe::Berlin)
            .date_naive(),
        invoice_status: row.try_get("status")?,
        invoice_portal_visible: row.try_get("portal_visible")?,
        hide_amounts_from_patient: row.try_get("hide_amounts_from_patient")?,
        pdf_visible_to_patient: row.try_get("pdf_visible_to_patient")?,
        order_number: row.try_get("order_number")?,
        patient_pid: row
            .try_get::<Option<String>, _>("patient_pid")
            .unwrap_or_default()
            .unwrap_or_default(),
        patient_name: name,
        language: row
            .try_get::<Option<String>, _>("recipient_language")
            .unwrap_or_default()
            .filter(|lang| !lang.trim().is_empty() && !super::is_retired_document_language(lang))
            .unwrap_or_else(|| {
                super::resolve_invoice_pdf_language(
                    &row.try_get::<Option<Vec<String>>, _>("languages")
                        .unwrap_or_default()
                        .unwrap_or_default(),
                )
            }),
        agency: PatientPdfBrand {
            name: setting(&row, "agency_name")
                .unwrap_or_else(|| "GMED – Agentur für Patientenbetreuung".to_string()),
            responsible_person: setting(&row, "agency_care_of").unwrap_or_default(),
            address: setting(&row, "agency_address"),
            phone: setting(&row, "agency_phone"),
            email: setting(&row, "agency_email"),
            website: setting(&row, "agency_website"),
        },
        vat_id: setting(&row, "agency_vat_id"),
        tax_number: setting(&row, "agency_tax_number"),
        agency_country_code: setting(&row, "agency_country_code").map(|code| code.to_uppercase()),
    }))
}

/// A correction goes to whoever the invoice went to: a third party who pays
/// reads the type of each service, like on the invoice (QA 2026-11-01).
async fn lines_for_recipient(
    conn: &mut PgConnection,
    lines: Option<Vec<CreditNoteLine>>,
    recipient: Option<&super::document::InvoiceRecipient>,
) -> Result<Option<Vec<CreditNoteLine>>, sqlx::Error> {
    if !recipient.is_some_and(|recipient| recipient.is_third_party_payer()) {
        return Ok(lines);
    }
    let catalog = crate::routes::documents::payer_estimate_catalog_rows(&mut *conn).await?;
    Ok(lines.map(|lines| {
        lines
            .into_iter()
            .map(|line| CreditNoteLine {
                description: crate::routes::documents::payer_invoice_line_label(
                    &line.description,
                    line.is_cost_passthrough,
                    line.vat_rate,
                    &catalog,
                ),
                ..line
            })
            .collect()
    }))
}

fn patient_name(row: &sqlx::postgres::PgRow) -> String {
    [
        setting(row, "title"),
        setting(row, "first_name"),
        setting(row, "last_name"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
}

/// Printing context of an invoice's cancellation document. Its stored amounts
/// and lines are negative; the document prints them with the credit sign.
pub(crate) async fn load_storno_pdf_context(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Option<CreditNotePdfContext>, sqlx::Error> {
    // GMED's tax registration as of the cancellation (QA D2-09).
    let sql = format!(
        r#"SELECT storno.id, storno.document_number, storno.reason, storno.issued_on,
                  storno.currency, storno.amount_net, storno.amount_vat, storno.amount_gross,
                  storno.line_items, storno.original_invoice_number,
                  storno.original_invoice_date, storno.deducted_advances,
                  invoice.patient_id, invoice.status,
                  invoice.portal_visible, invoice.hide_amounts_from_patient,
                  invoice.pdf_visible_to_patient, invoice.recipient_language,
                  orders.order_number,
                  patient.patient_id AS patient_pid, patient.title, patient.first_name,
                  patient.last_name, patient.languages,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_name') AS agency_name,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_care_of') AS agency_care_of,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_address') AS agency_address,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_phone') AS agency_phone,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_email') AS agency_email,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_website') AS agency_website,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_country_code') AS agency_country_code,
                  {vat_id} AS agency_vat_id,
                  {tax_number} AS agency_tax_number
           FROM invoice_storno_documents storno
           JOIN invoices invoice ON invoice.id = storno.invoice_id
           LEFT JOIN patients patient ON patient.id = invoice.patient_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE storno.invoice_id = $1"#,
        vat_id = super::release::issued_tax_registration_sql("storno", "vat_id"),
        tax_number = super::release::issued_tax_registration_sql("storno", "tax_number"),
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let recipient = super::document::load_invoice_recipient(conn, invoice_id).await?;
    let lines = parse_credit_note_lines(row.try_get::<Option<Value>, _>("line_items")?.as_ref())
        .map(|lines| {
            lines
                .into_iter()
                .map(|line| CreditNoteLine {
                    net: -line.net,
                    vat: -line.vat,
                    gross: -line.gross,
                    ..line
                })
                .collect::<Vec<_>>()
        })
        .filter(|lines| !lines.is_empty());
    let lines = lines_for_recipient(conn, lines, recipient.as_ref()).await?;
    let invoice_line_terms = corrected_invoice_line_terms(conn, invoice_id).await?;
    Ok(Some(CreditNotePdfContext {
        invoice_line_terms,
        recipient,
        deducted_advances: super::storno::deducted_advances_from_json(
            row.try_get::<Option<Value>, _>("deducted_advances")?
                .as_ref(),
        ),
        credit_note_id: row.try_get("id")?,
        invoice_id,
        patient_id: row.try_get("patient_id")?,
        transaction_type: STORNO_DOCUMENT.to_string(),
        document_number: row.try_get("document_number")?,
        reversed_document_number: None,
        reversed_issued_on: None,
        reason: row.try_get("reason")?,
        issued_on: row.try_get("issued_on")?,
        currency: row.try_get("currency")?,
        amount_net: -row.try_get::<Decimal, _>("amount_net")?,
        amount_vat: -row.try_get::<Decimal, _>("amount_vat")?,
        amount_gross: -row.try_get::<Decimal, _>("amount_gross")?,
        lines,
        credit_portal_visible: true,
        invoice_number: row.try_get("original_invoice_number")?,
        invoice_date: row.try_get("original_invoice_date")?,
        invoice_status: row.try_get("status")?,
        invoice_portal_visible: row.try_get("portal_visible")?,
        hide_amounts_from_patient: row.try_get("hide_amounts_from_patient")?,
        pdf_visible_to_patient: row.try_get("pdf_visible_to_patient")?,
        order_number: row.try_get("order_number")?,
        patient_pid: row
            .try_get::<Option<String>, _>("patient_pid")
            .unwrap_or_default()
            .unwrap_or_default(),
        patient_name: patient_name(&row),
        language: row
            .try_get::<Option<String>, _>("recipient_language")
            .unwrap_or_default()
            .filter(|lang| !lang.trim().is_empty() && !super::is_retired_document_language(lang))
            .unwrap_or_else(|| {
                super::resolve_invoice_pdf_language(
                    &row.try_get::<Option<Vec<String>>, _>("languages")
                        .unwrap_or_default()
                        .unwrap_or_default(),
                )
            }),
        agency: PatientPdfBrand {
            name: setting(&row, "agency_name")
                .unwrap_or_else(|| "GMED – Agentur für Patientenbetreuung".to_string()),
            responsible_person: setting(&row, "agency_care_of").unwrap_or_default(),
            address: setting(&row, "agency_address"),
            phone: setting(&row, "agency_phone"),
            email: setting(&row, "agency_email"),
            website: setting(&row, "agency_website"),
        },
        vat_id: setting(&row, "agency_vat_id"),
        tax_number: setting(&row, "agency_tax_number"),
        agency_country_code: setting(&row, "agency_country_code").map(|code| code.to_uppercase()),
    }))
}

/// The VAT summary of a correction: one row per rate, the 0 % lines split
/// into VAT-free services and pass-through costs, taxed rates first.
fn printed_vat_breakdown(
    lines: &[CreditNoteLine],
) -> Vec<(Decimal, bool, Decimal, Decimal, Decimal)> {
    let mut rows: Vec<(Decimal, bool, Decimal, Decimal, Decimal)> = Vec::new();
    for line in lines {
        let rate = line.vat_rate.normalize();
        let passthrough = rate <= Decimal::ZERO && line.is_cost_passthrough;
        match rows
            .iter_mut()
            .find(|(existing, kind, ..)| *existing == rate && *kind == passthrough)
        {
            Some((_, _, net, vat, gross)) => {
                *net += line.net;
                *vat += line.vat;
                *gross += line.gross;
            }
            None => rows.push((rate, passthrough, line.net, line.vat, line.gross)),
        }
    }
    rows.sort_by_key(|(rate, passthrough, ..)| (std::cmp::Reverse(*rate), *passthrough));
    rows
}

pub(super) fn label(language: &str, key: &'static str) -> &'static str {
    match (language, key) {
        ("uk", "title") => "Коригування рахунку",
        ("ru", "title") => "Корректировка счёта",
        ("en", "title") => "Invoice correction (credit note)",
        (_, "title") => "Rechnungskorrektur (Gutschrift)",
        ("uk", "reversal_title") => "Сторно коригування рахунку",
        ("ru", "reversal_title") => "Сторно корректировки счёта",
        ("en", "reversal_title") => "Cancellation of invoice correction",
        (_, "reversal_title") => "Storno der Rechnungskorrektur",
        ("uk", "storno_title") => "Сторно рахунку",
        ("ru", "storno_title") => "Сторнирование счёта",
        ("en", "storno_title") => "Cancellation invoice",
        (_, "storno_title") => "Stornorechnung",
        ("uk", "storno_lines") => "Сторновані позиції",
        ("ru", "storno_lines") => "Сторнированные позиции",
        ("en", "storno_lines") => "Cancelled items",
        (_, "storno_lines") => "Stornierte Positionen",
        ("uk", "storno_total") => "Сума сторно",
        ("ru", "storno_total") => "Сумма сторно",
        ("en", "storno_total") => "Cancellation total",
        (_, "storno_total") => "Stornobetrag",
        ("uk", "storno_advances_heading") => "Плюс зараховані передоплати",
        ("ru", "storno_advances_heading") => "Плюс зачтённые предоплаты",
        ("en", "storno_advances_heading") => "Plus advance payments deducted",
        (_, "storno_advances_heading") => "Zuzüglich verrechneter Anzahlungen",
        ("uk", "credit_advances_heading") => "Плюс звільнені передоплати",
        ("ru", "credit_advances_heading") => "Плюс освобождённые предоплаты",
        ("en", "credit_advances_heading") => "Plus advance payments released",
        (_, "credit_advances_heading") => "Zuzüglich freigegebener Anzahlungen",
        ("uk", "credit_advances_statement") => {
            "Звільнені передоплати більше не зараховуються в рахунку і знову доступні."
        }
        ("ru", "credit_advances_statement") => {
            "Освобождённые предоплаты больше не зачитываются в счёте и снова доступны."
        }
        ("en", "credit_advances_statement") => {
            "The released advance payments are no longer deducted on the invoice and are available again."
        }
        (_, "credit_advances_statement") => {
            "Die freigegebenen Anzahlungen werden mit der Rechnung nicht mehr verrechnet und stehen wieder zur Verfügung."
        }
        ("uk", "storno_advances_statement") => "Передоплати, зараховані в рахунку, знову доступні.",
        ("ru", "storno_advances_statement") => "Предоплаты, зачтённые в счёте, снова доступны.",
        ("en", "storno_advances_statement") => {
            "The advance payments deducted on the invoice are available again."
        }
        (_, "storno_advances_statement") => {
            "Die mit der Rechnung verrechneten Anzahlungen stehen wieder zur Verfügung."
        }
        ("uk", "refers_to") => "до рахунку",
        ("ru", "refers_to") => "к счёту",
        ("en", "refers_to") => "for invoice",
        (_, "refers_to") => "zur Rechnung",
        ("uk", "of") => "від",
        ("ru", "of") => "от",
        ("en", "of") => "of",
        (_, "of") => "vom",
        ("uk", "document_number") => "Номер документа",
        ("ru", "document_number") => "Номер документа",
        ("en", "document_number") => "Document no.",
        (_, "document_number") => "Dokument-Nr.",
        ("uk", "issued_on") => "Дата",
        ("ru", "issued_on") => "Дата",
        ("en", "issued_on") => "Date",
        (_, "issued_on") => "Datum",
        ("uk", "invoice") => "Первинний рахунок",
        ("ru", "invoice") => "Исходный счёт",
        ("en", "invoice") => "Original invoice",
        (_, "invoice") => "Ursprüngliche Rechnung",
        ("uk", "invoice_date") => "Дата рахунку",
        ("ru", "invoice_date") => "Дата счёта",
        ("en", "invoice_date") => "Invoice date",
        (_, "invoice_date") => "Rechnungsdatum",
        ("uk", "reversed") => "Сторнований документ",
        ("ru", "reversed") => "Сторнируемый документ",
        ("en", "reversed") => "Cancelled document",
        (_, "reversed") => "Stornierter Beleg",
        // «Kunde» as on the invoice (owner 2026-12-13).
        ("uk", "patient") => "Клієнт",
        ("ru", "patient") => "Клиент",
        ("en", "patient") => "Customer",
        (_, "patient") => "Kunde",
        ("uk", "patient_id") => "ID клієнта",
        ("ru", "patient_id") => "ID клиента",
        ("en", "patient_id") => "Customer ID",
        (_, "patient_id") => "Kunden-ID",
        ("uk", "order") => "Замовлення",
        ("ru", "order") => "Заказ",
        ("en", "order") => "Order",
        (_, "order") => "Auftrag",
        ("uk", "vat_id") => "ІПН ПДВ (USt-IdNr.)",
        ("ru", "vat_id") => "ИНН НДС (USt-IdNr.)",
        ("en", "vat_id") => "VAT ID",
        (_, "vat_id") => "USt-IdNr.",
        ("uk", "tax_number") => "Податковий номер",
        ("ru", "tax_number") => "Налоговый номер",
        ("en", "tax_number") => "Tax number",
        (_, "tax_number") => "Steuernummer",
        ("uk", "reason") => "Причина",
        ("ru", "reason") => "Причина",
        ("en", "reason") => "Reason",
        (_, "reason") => "Grund",
        ("uk", "lines") => "Скориговані позиції",
        ("ru", "lines") => "Скорректированные позиции",
        ("en", "lines") => "Corrected items",
        (_, "lines") => "Korrigierte Positionen",
        ("uk", "item") => "Позиція",
        ("ru", "item") => "Позиция",
        ("en", "item") => "Item",
        (_, "item") => "Leistung",
        ("uk", "quantity") => "К-сть",
        ("ru", "quantity") => "Кол-во",
        ("en", "quantity") => "Qty",
        (_, "quantity") => "Menge",
        ("uk", "unit_price") => "Ціна",
        ("ru", "unit_price") => "Цена",
        ("en", "unit_price") => "Unit price",
        (_, "unit_price") => "Einzelpreis netto",
        ("uk", "vat_rate") => "ПДВ",
        ("ru", "vat_rate") => "НДС",
        ("en", "vat_rate") => "VAT",
        (_, "vat_rate") => "MwSt.",
        ("uk", "amount") => "Сума",
        ("ru", "amount") => "Сумма",
        ("en", "amount") => "Amount",
        (_, "amount") => "Betrag",
        ("uk", "partial") => "часткове коригування",
        ("ru", "partial") => "частичная корректировка",
        ("en", "partial") => "partial correction",
        (_, "partial") => "Teilkorrektur",
        ("uk", "passthrough") => "перевиставлені витрати без ПДВ",
        ("ru", "passthrough") => "перевыставленные расходы без НДС",
        ("en", "passthrough") => "VAT-free cost passthrough",
        (_, "passthrough") => "MwSt-freie Durchlaufkostenposition",
        ("uk", "legacy_line") => "Коригування рахунку (пропорційно)",
        ("ru", "legacy_line") => "Корректировка счёта (пропорционально)",
        ("en", "legacy_line") => "Invoice correction (pro rata)",
        (_, "legacy_line") => "Rechnungskorrektur (anteilig)",
        ("uk", "vat_summary") => "ПДВ за ставками",
        ("ru", "vat_summary") => "НДС по ставкам",
        ("en", "vat_summary") => "VAT by rate",
        (_, "vat_summary") => "Umsatzsteuer nach Steuersätzen",
        ("uk", "rate") => "Ставка",
        ("ru", "rate") => "Ставка",
        ("en", "rate") => "Rate",
        (_, "rate") => "Steuersatz",
        ("uk", "vat_amount") => "Сума ПДВ",
        ("ru", "vat_amount") => "Сумма НДС",
        ("en", "vat_amount") => "VAT amount",
        (_, "vat_amount") => "MwSt.-Betrag",
        ("uk", "net") => "Нетто",
        ("ru", "net") => "Нетто",
        ("en", "net") => "Net",
        (_, "net") => "Netto",
        ("uk", "gross") => "Брутто",
        ("ru", "gross") => "Брутто",
        ("en", "gross") => "Gross",
        (_, "gross") => "Brutto",
        ("uk", "total_net") => "Разом нетто",
        ("ru", "total_net") => "Итого нетто",
        ("en", "total_net") => "Net total",
        (_, "total_net") => "Summe netto",
        ("uk", "total_vat") => "Разом ПДВ",
        ("ru", "total_vat") => "Итого НДС",
        ("en", "total_vat") => "VAT total",
        (_, "total_vat") => "Summe MwSt.",
        ("uk", "total_gross") => "Сума коригування",
        ("ru", "total_gross") => "Сумма корректировки",
        ("en", "total_gross") => "Correction total",
        (_, "total_gross") => "Korrekturbetrag",
        ("uk", "credit_statement") => {
            "Цей документ зменшує суму зазначеного рахунку на суму коригування. Решта рахунку залишається без змін."
        }
        ("ru", "credit_statement") => {
            "Этот документ уменьшает сумму указанного счёта на сумму корректировки. В остальном счёт остаётся без изменений."
        }
        ("en", "credit_statement") => {
            "This document reduces the invoice above by the correction total. The invoice is otherwise unchanged."
        }
        (_, "credit_statement") => {
            "Dieses Dokument mindert die oben genannte Rechnung um den Korrekturbetrag. Im Übrigen bleibt die Rechnung unverändert."
        }
        ("uk", "reversal_statement") => {
            "Цей документ скасовує зазначене коригування; сума рахунку знову підлягає сплаті в цьому розмірі."
        }
        ("ru", "reversal_statement") => {
            "Этот документ отменяет указанную корректировку; сумма счёта снова подлежит оплате в этом размере."
        }
        ("en", "reversal_statement") => {
            "This document cancels the correction above; the invoice amount is payable again to this extent."
        }
        (_, "reversal_statement") => {
            "Dieses Dokument hebt die oben genannte Rechnungskorrektur auf; der Rechnungsbetrag ist in dieser Höhe wieder geschuldet."
        }
        ("uk", "storno_statement") => {
            "Цей документ повністю сторнує зазначений рахунок; сума рахунку більше не підлягає сплаті."
        }
        ("ru", "storno_statement") => {
            "Этот документ полностью сторнирует указанный счёт; сумма счёта больше не подлежит оплате."
        }
        ("en", "storno_statement") => {
            "This document cancels the invoice above in full; the invoice amount is no longer payable."
        }
        (_, "storno_statement") => {
            "Diese Stornorechnung hebt die oben genannte Rechnung vollständig auf; der Rechnungsbetrag ist nicht mehr geschuldet."
        }
        ("uk", "page") => "Сторінка",
        ("ru", "page") => "Страница",
        ("en", "page") => "Page",
        (_, "page") => "Seite",
        _ => key,
    }
}

fn format_date(value: NaiveDate) -> String {
    value.format("%d.%m.%Y").to_string()
}

/// German money notation, as on the invoice: "-1.234,56 €".
pub(crate) fn format_money(amount: Decimal, currency: &str) -> String {
    let cents = (amount.abs().round_cents() * Decimal::from(100))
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
    let sign = if amount.is_sign_negative() && cents > 0 {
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

fn format_number(language: &str, value: Decimal) -> String {
    let plain = value.normalize().to_string();
    if language == "en" {
        plain
    } else {
        plain.replace('.', ",")
    }
}

#[derive(Clone, Copy)]
enum Tone {
    Body,
    Muted,
}

fn color(tone: Tone) -> Color {
    match tone {
        Tone::Muted => Color::Rgb(Rgb::new(0.41, 0.44, 0.48, None)),
        Tone::Body => Color::Rgb(Rgb::new(0.08, 0.09, 0.10, None)),
    }
}

fn pt_to_mm(value: f32) -> f32 {
    value * 0.352_778
}

fn text_width_mm(text: &str, size_pt: f32, bold: bool) -> f32 {
    onest_text_width_mm(text, size_pt, bold)
}

fn wrap(text: &str, size_pt: f32, width_mm: f32, bold: bool) -> Vec<String> {
    wrap_onest_text(text, size_pt, width_mm, bold)
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
}

struct Layout {
    pages: Vec<PdfPage>,
    ops: Vec<Op>,
    y_mm: f32,
    reference: String,
    brand: PatientPdfBrand,
    regular: PdfFontHandle,
    bold: PdfFontHandle,
}

impl Layout {
    fn text(&mut self, text: &str, x_mm: f32, y_mm: f32, size_pt: f32, bold: bool, tone: Tone) {
        self.ops.push(Op::SetFont {
            font: if bold {
                self.bold.clone()
            } else {
                self.regular.clone()
            },
            size: Pt(size_pt),
        });
        self.ops.push(Op::StartTextSection);
        self.ops.push(Op::SetTextCursor {
            pos: Point::new(Mm(x_mm), Mm(y_mm)),
        });
        self.ops.push(Op::SetFillColor { col: color(tone) });
        self.ops.push(unicode_show_text_op(text));
        self.ops.push(Op::EndTextSection);
    }

    fn fill_rect(&mut self, x_mm: f32, y_mm: f32, width_mm: f32, height_mm: f32, col: Color) {
        self.ops.push(Op::SetFillColor { col });
        self.ops.push(Op::DrawPolygon {
            polygon: Rect {
                x: Mm(x_mm).into(),
                y: Mm(y_mm).into(),
                width: Mm(width_mm).into(),
                height: Mm(height_mm).into(),
                mode: Some(PaintMode::Fill),
                winding_order: Some(WindingOrder::NonZero),
            }
            .to_polygon(),
        });
    }

    fn finish_page(&mut self) {
        if self.ops.is_empty() {
            return;
        }
        let reference = self.reference.clone();
        let x_mm = (PAGE_WIDTH_MM - RIGHT_MM - text_width_mm(&reference, 8.2, true)).max(LEFT_MM);
        self.text(
            &reference,
            x_mm,
            HEADER_REFERENCE_Y_MM,
            8.2,
            true,
            Tone::Body,
        );
        append_din5008_fold_marks(&mut self.ops);
        self.ops.extend(crate::pdf_logo::gmed_logo_ops(
            LEFT_MM,
            HEADER_LOGO_TOP_MM,
            HEADER_LOGO_HEIGHT_MM,
            Color::Rgb(Rgb::new(0.05, 0.06, 0.07, None)),
        ));
        append_company_chrome_onest(
            &mut self.ops,
            &self.brand,
            &self.regular,
            LEFT_MM,
            PAGE_WIDTH_MM - RIGHT_MM,
            HEADER_RULE_Y_MM,
            FOOTER_RULE_Y_MM,
            FOOTER_CONTENT_TOP_MM,
        );
        self.pages.push(PdfPage::new(
            Mm(PAGE_WIDTH_MM),
            Mm(PAGE_HEIGHT_MM),
            std::mem::take(&mut self.ops),
        ));
        self.y_mm = PAGE_HEIGHT_MM - TOP_MM;
    }

    fn ensure(&mut self, needed_mm: f32) {
        if self.y_mm - needed_mm < CONTENT_BOTTOM_MM {
            self.finish_page();
        }
    }

    fn space(&mut self, mm: f32) {
        self.ensure(mm);
        self.y_mm -= mm;
    }

    fn paragraph(&mut self, text: &str, size_pt: f32, bold: bool, tone: Tone) {
        let height = pt_to_mm(size_pt * 1.38);
        let cap = onest_cap_height_mm(size_pt, bold);
        for line in wrap(text, size_pt, CONTENT_WIDTH_MM, bold) {
            self.ensure(height);
            self.text(&line, LEFT_MM, self.y_mm - cap, size_pt, bold, tone);
            self.y_mm -= height;
        }
    }

    /// Munich DIN 5008 B two-column header: left envelope-window address block
    /// (return line + recipient when present) and right frameless key-value
    /// metadata rows separated by subtle hairlines.
    fn din5008_header(
        &mut self,
        sender_line: Option<&str>,
        recipient_name: Option<&str>,
        recipient_lines: &[String],
        recipient_vat_id: Option<&str>,
        meta_cells: &[(&str, String)],
    ) {
        const LEFT_COL_WIDTH_MM: f32 = 85.0;
        const RIGHT_COL_X_MM: f32 = LEFT_MM + 90.0;
        const RIGHT_COL_WIDTH_MM: f32 = CONTENT_WIDTH_MM - 90.0; // 84.0 mm
        const RIGHT_COL_END_X_MM: f32 = RIGHT_COL_X_MM + RIGHT_COL_WIDTH_MM;

        let top_y_mm = self.y_mm;
        let mut left_y = top_y_mm;

        if let Some(name) = recipient_name {
            if let Some(sender) = sender_line {
                let sender_pt = [6.0_f32, 5.8, 5.6, 5.4]
                    .into_iter()
                    .find(|&pt| text_width_mm(sender, pt, false) <= LEFT_COL_WIDTH_MM)
                    .unwrap_or(5.4);
                let sender_cap = onest_cap_height_mm(sender_pt, false);
                let sender_step = pt_to_mm(sender_pt * 1.32);
                for line in wrap(sender, sender_pt, LEFT_COL_WIDTH_MM, false) {
                    self.text(
                        &line,
                        LEFT_MM,
                        left_y - sender_cap,
                        sender_pt,
                        false,
                        Tone::Muted,
                    );
                    left_y -= sender_step;
                }
                left_y -= 0.8;
                self.fill_rect(
                    LEFT_MM,
                    left_y,
                    LEFT_COL_WIDTH_MM,
                    0.2,
                    Color::Rgb(Rgb::new(0.84, 0.86, 0.88, None)),
                );
                left_y -= 2.6;
            }
            let name_pt = 10.0;
            let name_cap = onest_cap_height_mm(name_pt, true);
            let name_step = pt_to_mm(name_pt * 1.32);
            for line in wrap(name, name_pt, LEFT_COL_WIDTH_MM, true) {
                self.text(&line, LEFT_MM, left_y - name_cap, name_pt, true, Tone::Body);
                left_y -= name_step;
            }
            left_y -= 0.4;
            let addr_pt = 9.4;
            let addr_cap = onest_cap_height_mm(addr_pt, false);
            let addr_step = pt_to_mm(addr_pt * 1.38);
            for raw_line in recipient_lines {
                for line in wrap(raw_line, addr_pt, LEFT_COL_WIDTH_MM, false) {
                    self.text(
                        &line,
                        LEFT_MM,
                        left_y - addr_cap,
                        addr_pt,
                        false,
                        Tone::Body,
                    );
                    left_y -= addr_step;
                }
            }
            if let Some(vat_id) = recipient_vat_id {
                left_y -= 0.8;
                let vat_pt = 8.4;
                let vat_cap = onest_cap_height_mm(vat_pt, false);
                let vat_step = pt_to_mm(vat_pt * 1.32);
                for line in wrap(vat_id, vat_pt, LEFT_COL_WIDTH_MM, false) {
                    self.text(&line, LEFT_MM, left_y - vat_cap, vat_pt, false, Tone::Body);
                    left_y -= vat_step;
                }
            }
        }

        let mut right_y = top_y_mm - 3.0;
        let meta_pt = 8.2;
        let meta_cap = onest_cap_height_mm(meta_pt, false);
        let meta_val_cap = onest_cap_height_mm(meta_pt, true);
        let meta_desc = onest_descender_mm(meta_pt, true);
        let meta_step = pt_to_mm(meta_pt * 1.32);
        let row_pad_bottom = 1.5;
        let row_gap = 1.4;
        let hairline = Color::Rgb(Rgb::new(0.92, 0.93, 0.95, None));

        for (index, (name, value)) in meta_cells.iter().enumerate() {
            let label_w = text_width_mm(name, meta_pt, false);
            let value_w = text_width_mm(value, meta_pt, true);
            if label_w + value_w + 4.0 <= RIGHT_COL_WIDTH_MM {
                let baseline = right_y - meta_cap.max(meta_val_cap);
                self.text(name, RIGHT_COL_X_MM, baseline, meta_pt, false, Tone::Muted);
                self.text(
                    value,
                    (RIGHT_COL_END_X_MM - value_w).max(RIGHT_COL_X_MM),
                    baseline,
                    meta_pt,
                    true,
                    Tone::Body,
                );
                right_y = baseline - meta_desc - row_pad_bottom;
            } else {
                for line in wrap(name, meta_pt, RIGHT_COL_WIDTH_MM, false) {
                    self.text(
                        &line,
                        RIGHT_COL_X_MM,
                        right_y - meta_cap,
                        meta_pt,
                        false,
                        Tone::Muted,
                    );
                    right_y -= meta_step;
                }
                for line in wrap(value, meta_pt, RIGHT_COL_WIDTH_MM, true) {
                    let w = text_width_mm(&line, meta_pt, true);
                    self.text(
                        &line,
                        (RIGHT_COL_END_X_MM - w).max(RIGHT_COL_X_MM),
                        right_y - meta_val_cap,
                        meta_pt,
                        true,
                        Tone::Body,
                    );
                    right_y -= meta_step;
                }
                right_y -= 0.4;
            }
            if index + 1 < meta_cells.len() {
                self.fill_rect(
                    RIGHT_COL_X_MM,
                    right_y,
                    RIGHT_COL_WIDTH_MM,
                    0.16,
                    hairline.clone(),
                );
                right_y -= row_gap;
            }
        }

        self.y_mm = left_y.min(right_y) - 5.5;
    }

    fn row(&mut self, cells: &[(&str, f32, Align)], header: bool, bold: bool) {
        self.row_styled(cells, header, bold, false, false);
    }

    fn position_row(&mut self, cells: &[(&str, f32, Align)]) {
        self.row_styled(cells, false, false, false, true);
    }

    fn row_styled(
        &mut self,
        cells: &[(&str, f32, Align)],
        header: bool,
        bold: bool,
        emphasized: bool,
        bold_last_column: bool,
    ) {
        let size_pt = if header {
            6.9
        } else if emphasized {
            9.8
        } else if bold {
            8.9
        } else {
            8.8
        };
        let effective_bold = header || bold;
        let line_height = pt_to_mm(size_pt * 1.32);
        let cap = onest_cap_height_mm(size_pt, effective_bold);
        let desc = if header {
            0.25
        } else {
            onest_descender_mm(size_pt, effective_bold)
        };
        let total: f32 = cells.iter().map(|(_, width, _)| width).sum();
        let scale = CONTENT_WIDTH_MM / total.max(1.0);
        let col_count = cells.len();
        let wrapped = cells
            .iter()
            .enumerate()
            .map(|(idx, (text, width, _))| {
                let cell_bold = effective_bold || (bold_last_column && idx + 1 == col_count);
                let text = if header {
                    text.to_uppercase()
                } else {
                    (*text).to_string()
                };
                wrap(
                    &text,
                    size_pt,
                    (width * scale - CELL_PAD_X_MM * 2.0).max(6.0),
                    cell_bold,
                )
            })
            .collect::<Vec<_>>();
        let lines = wrapped.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let pad_y = if header {
            2.0
        } else if emphasized {
            2.4
        } else {
            2.0
        };
        let top_rule = if emphasized {
            0.45
        } else if header {
            0.35
        } else {
            0.0
        };
        let bottom_rule = if header {
            0.35
        } else if emphasized {
            0.45
        } else {
            0.18
        };
        let text_block = (lines.saturating_sub(1) as f32) * line_height + cap + desc;
        let height = top_rule + pad_y + text_block + pad_y + bottom_rule;
        self.ensure(height + 0.4);
        let top = self.y_mm;
        let bottom = top - height;
        if emphasized {
            self.fill_rect(
                LEFT_MM,
                top - top_rule,
                CONTENT_WIDTH_MM,
                top_rule,
                color(Tone::Body),
            );
            self.fill_rect(
                LEFT_MM,
                bottom,
                CONTENT_WIDTH_MM,
                bottom_rule,
                color(Tone::Body),
            );
        } else {
            if header {
                // Munich DIN 5008 open table header: crisp dark ink rules top and bottom, no gray box fill.
                self.fill_rect(
                    LEFT_MM,
                    top - top_rule,
                    CONTENT_WIDTH_MM,
                    top_rule,
                    color(Tone::Body),
                );
            }
            self.fill_rect(
                LEFT_MM,
                bottom,
                CONTENT_WIDTH_MM,
                bottom_rule,
                if header {
                    color(Tone::Body)
                } else {
                    Color::Rgb(Rgb::new(0.89, 0.90, 0.92, None))
                },
            );
        }
        let first_baseline = top - top_rule - pad_y - cap;
        let mut x_mm = LEFT_MM;
        for (idx, ((_, width, align), lines)) in cells.iter().zip(wrapped).enumerate() {
            let width = width * scale;
            let cell_bold = effective_bold || (bold_last_column && idx + 1 == col_count);
            let pad_left = if idx == 0 { 0.0 } else { CELL_PAD_X_MM };
            let pad_right = if idx + 1 == col_count {
                0.0
            } else {
                CELL_PAD_X_MM
            };
            for (index, line) in lines.iter().enumerate() {
                let text_x = match align {
                    Align::Left => x_mm + pad_left,
                    Align::Right => {
                        (x_mm + width - pad_right - text_width_mm(line, size_pt, cell_bold))
                            .max(x_mm + pad_left)
                    }
                };
                self.text(
                    line,
                    text_x,
                    first_baseline - index as f32 * line_height,
                    size_pt,
                    cell_bold,
                    if header { Tone::Muted } else { Tone::Body },
                );
            }
            x_mm += width;
        }
        self.y_mm = bottom;
    }

    /// Munich DIN 5008 right-half accounting summary block (`x = 104..192 mm`),
    /// with classic German double accounting underline on the final total and
    /// zero gray/orange box fill.
    fn summary_row(&mut self, label: &str, value: &str, bold: bool, emphasized: bool) {
        const SUMMARY_X_MM: f32 = LEFT_MM + 86.0;
        const SUMMARY_WIDTH_MM: f32 = CONTENT_WIDTH_MM - 86.0;
        const VALUE_COL_MM: f32 = 34.0;
        const LABEL_COL_MM: f32 = SUMMARY_WIDTH_MM - VALUE_COL_MM - 2.0;

        let font_size_pt = if emphasized { 10.6 } else { 8.9 };
        let effective_bold = bold || emphasized;
        let line_height_mm = pt_to_mm(font_size_pt * 1.3);
        let cap_mm = onest_cap_height_mm(font_size_pt, effective_bold);
        let desc_mm = onest_descender_mm(font_size_pt, effective_bold);
        let label_lines = wrap(label, font_size_pt, LABEL_COL_MM, effective_bold);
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
            self.space(1.2);
        }
        self.ensure(row_height_mm + 0.4);
        let row_top_mm = self.y_mm;
        let row_bottom_mm = row_top_mm - row_height_mm;
        let ink = color(Tone::Body);

        if emphasized {
            self.fill_rect(
                SUMMARY_X_MM,
                row_top_mm - top_rule_mm,
                SUMMARY_WIDTH_MM,
                top_rule_mm,
                ink.clone(),
            );
            self.fill_rect(
                SUMMARY_X_MM,
                row_bottom_mm + 0.85,
                SUMMARY_WIDTH_MM,
                0.28,
                ink.clone(),
            );
            self.fill_rect(SUMMARY_X_MM, row_bottom_mm, SUMMARY_WIDTH_MM, 0.35, ink);
        } else {
            self.fill_rect(
                SUMMARY_X_MM,
                row_bottom_mm,
                SUMMARY_WIDTH_MM,
                bottom_rule_mm,
                Color::Rgb(Rgb::new(0.92, 0.93, 0.95, None)),
            );
        }

        let first_baseline_mm = row_top_mm - top_rule_mm - pad_top_mm - cap_mm;
        let label_tone = if effective_bold {
            Tone::Body
        } else {
            Tone::Muted
        };
        for (line_index, line) in label_lines.iter().enumerate() {
            self.text(
                line,
                SUMMARY_X_MM,
                first_baseline_mm - line_index as f32 * line_height_mm,
                font_size_pt,
                effective_bold,
                label_tone,
            );
        }
        let value_w = text_width_mm(value, font_size_pt, effective_bold);
        self.text(
            value,
            (SUMMARY_X_MM + SUMMARY_WIDTH_MM - value_w).max(SUMMARY_X_MM + LABEL_COL_MM + 2.0),
            first_baseline_mm,
            font_size_pt,
            effective_bold,
            Tone::Body,
        );
        self.y_mm = row_bottom_mm;
    }

    fn finish(mut self, language: &str) -> Vec<PdfPage> {
        self.finish_page();
        let total = self.pages.len();
        let regular = self.regular.clone();
        for (index, page) in self.pages.iter_mut().enumerate() {
            let text = format!("{}: {}/{}", label(language, "page"), index + 1, total);
            let x_mm = (PAGE_WIDTH_MM - RIGHT_MM - text_width_mm(&text, 7.0, false)).max(LEFT_MM);
            page.ops.push(Op::SetFont {
                font: regular.clone(),
                size: Pt(7.0),
            });
            page.ops.push(Op::StartTextSection);
            page.ops.push(Op::SetTextCursor {
                pos: Point::new(Mm(x_mm), Mm(HEADER_PAGE_COUNTER_Y_MM)),
            });
            page.ops.push(Op::SetFillColor {
                col: color(Tone::Muted),
            });
            page.ops.push(unicode_show_text_op(&text));
            page.ops.push(Op::EndTextSection);
        }
        self.pages
    }
}

/// Lines printed on the document: the credited lines, or one pro-rata line
/// for a legacy credit note.
fn printed_lines(context: &CreditNotePdfContext) -> Vec<CreditNoteLine> {
    match &context.lines {
        Some(lines) if !lines.is_empty() => lines.clone(),
        _ => vec![CreditNoteLine {
            invoice_line_index: 0,
            description: label(&context.language, "legacy_line").to_string(),
            quantity: None,
            unit_price: None,
            vat_rate: Decimal::ZERO,
            is_cost_passthrough: false,
            discount_percent: Decimal::ZERO,
            net: context.amount_net,
            vat: context.amount_vat,
            gross: context.amount_gross,
        }],
    }
}

/// Cancellation document of a final invoice that deducted advances: the
/// advances as the final listed them, re-added (the Storno releases them),
/// and what remains, the negative of the final's «Verbleibender Betrag»
/// (QA 2026-11-16 S2-3). A credit note on a final lists the deductions it
/// released the same way; what remains is what the final no longer asks.
fn render_released_advances(layout: &mut Layout, context: &CreditNotePdfContext, sign: Decimal) {
    let language = context.language.as_str();
    let heading = if context.transaction_type == STORNO_DOCUMENT {
        "storno_advances_heading"
    } else {
        "credit_advances_heading"
    };
    let currency = context.currency.as_str();
    let amount_row = |layout: &mut Layout,
                      text: &str,
                      (net, vat, gross): (Decimal, Decimal, Decimal),
                      bold: bool| {
        let (net, vat, gross) = (
            format_money(net, currency),
            format_money(vat, currency),
            format_money(gross, currency),
        );
        layout.row(
            &[
                (text, 76.0, Align::Left),
                (net.as_str(), 32.0, Align::Right),
                (vat.as_str(), 32.0, Align::Right),
                (gross.as_str(), 32.0, Align::Right),
            ],
            false,
            bold,
        );
    };
    let advance_row_count: usize = 2
        + context
            .deducted_advances
            .iter()
            .map(|advance| 1 + advance.rows.len())
            .sum::<usize>()
        + usize::from(context.deducted_advances.len() > 1);
    layout.ensure((4.5 + advance_row_count as f32 * 7.8).min(140.0));
    layout.space(4.5);
    layout.row(
        &[
            (label(language, heading), 76.0, Align::Left),
            (label(language, "net"), 32.0, Align::Right),
            (label(language, "vat_amount"), 32.0, Align::Right),
            (label(language, "gross"), 32.0, Align::Right),
        ],
        true,
        false,
    );
    let mut released = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    for advance in &context.deducted_advances {
        let reference = super::invoice_pdf_advance_reference(language, advance);
        layout.row(&[(reference.as_str(), 172.0, Align::Left)], false, false);
        for row in &advance.rows {
            let text = super::invoice_pdf_vat_group_label(language, row);
            amount_row(layout, text.as_str(), (row.net, row.vat, row.gross), false);
            released.0 += row.net;
            released.1 += row.vat;
            released.2 += row.gross;
        }
    }
    if context.deducted_advances.len() > 1 {
        amount_row(
            layout,
            super::invoice_pdf_label(language, "advances_total"),
            released,
            true,
        );
    }
    amount_row(
        layout,
        super::invoice_pdf_label(language, "remaining_amount"),
        (
            sign * context.amount_net + released.0,
            sign * context.amount_vat + released.1,
            sign * context.amount_gross + released.2,
        ),
        true,
    );
}

pub(crate) fn build_credit_note_pdf(
    context: &CreditNotePdfContext,
) -> Result<Vec<u8>, &'static str> {
    let language = context.language.as_str();
    let is_reversal = context.transaction_type == "reversal";
    let is_storno = context.transaction_type == STORNO_DOCUMENT;
    // A credit note reduces the invoice (negative), its reversal restores it.
    let sign = if is_reversal {
        Decimal::ONE
    } else {
        Decimal::NEGATIVE_ONE
    };
    let mut document = PdfDocument::new(&context.document_number);
    let (regular, bold) = add_onest_pdf_fonts(&mut document)?;
    let mut layout = Layout {
        pages: Vec::new(),
        ops: Vec::new(),
        y_mm: PAGE_HEIGHT_MM - TOP_MM,
        reference: format!(
            "{}: {}",
            label(language, "document_number"),
            context.document_number
        ),
        brand: context.agency.clone(),
        regular,
        bold,
    };

    let mut cells = vec![
        (
            label(language, "document_number"),
            context.document_number.clone(),
        ),
        (label(language, "issued_on"), format_date(context.issued_on)),
        (label(language, "invoice"), context.invoice_number.clone()),
        (
            label(language, "invoice_date"),
            format_date(context.invoice_date),
        ),
    ];
    if let Some(reversed) = &context.reversed_document_number {
        cells.push((
            label(language, "reversed"),
            match context.reversed_issued_on {
                Some(date) => format!("{reversed} ({})", format_date(date)),
                None => reversed.clone(),
            },
        ));
    }
    if !context.patient_name.is_empty() {
        cells.push((label(language, "patient"), context.patient_name.clone()));
    }
    if !context.patient_pid.is_empty() {
        cells.push((label(language, "patient_id"), context.patient_pid.clone()));
    }
    if let Some(order) = context
        .order_number
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        cells.push((label(language, "order"), order.to_string()));
    }
    if let Some(vat_id) = &context.vat_id {
        cells.push((label(language, "vat_id"), vat_id.clone()));
    }
    if let Some(tax_number) = &context.tax_number {
        cells.push((label(language, "tax_number"), tax_number.clone()));
    }

    let sender = std::iter::once(context.agency.name.trim().to_string())
        .chain(
            context
                .agency
                .address
                .as_deref()
                .unwrap_or_default()
                .replace('\r', "\n")
                .split(['\n', ','])
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(ToOwned::to_owned),
        )
        .collect::<Vec<_>>()
        .join(" · ");
    let recipient_lines = context
        .recipient
        .as_ref()
        .map(|recipient| recipient.address_lines())
        .unwrap_or_default();
    let recipient_vat_id = context
        .recipient
        .as_ref()
        .and_then(|recipient| recipient.vat_id.as_deref())
        .map(|vat_id| format!("{}: {vat_id}", label(language, "vat_id")));

    layout.din5008_header(
        context.recipient.as_ref().map(|_| sender.as_str()),
        context
            .recipient
            .as_ref()
            .map(|recipient| recipient.name.as_str()),
        &recipient_lines,
        recipient_vat_id.as_deref(),
        &cells,
    );

    layout.paragraph(
        &label(
            language,
            if is_storno {
                "storno_title"
            } else if is_reversal {
                "reversal_title"
            } else {
                "title"
            },
        )
        .to_uppercase(),
        17.5,
        true,
        Tone::Body,
    );
    layout.space(0.8);
    layout.paragraph(
        &format!(
            "{} {} {} {}",
            label(language, "refers_to"),
            context.invoice_number,
            label(language, "of"),
            format_date(context.invoice_date)
        ),
        9.4,
        false,
        Tone::Muted,
    );
    // Staff write the reason in their own words, it may name the treatment.
    if !context
        .recipient
        .as_ref()
        .is_some_and(|recipient| recipient.is_third_party_payer())
    {
        layout.space(2.0);
        layout.paragraph(
            &format!("{}: {}", label(language, "reason"), context.reason.trim()),
            9.0,
            false,
            Tone::Body,
        );
    }
    layout.space(3.8);

    layout.paragraph(
        label(language, if is_storno { "storno_lines" } else { "lines" }),
        10.2,
        true,
        Tone::Body,
    );
    layout.space(1.5);
    layout.row(
        &[
            (label(language, "item"), 78.0, Align::Left),
            (label(language, "quantity"), 20.0, Align::Right),
            (label(language, "unit_price"), 27.0, Align::Right),
            (label(language, "vat_rate"), 19.0, Align::Right),
            (label(language, "amount"), 30.0, Align::Right),
        ],
        true,
        false,
    );
    let lines = printed_lines(context);
    for line in &lines {
        let mut description = line.description.trim().to_string();
        if line.is_cost_passthrough {
            description.push_str(" · ");
            description.push_str(label(language, "passthrough"));
        }
        if line.quantity.is_none() && context.lines.is_some() && !is_storno {
            description.push_str(" · ");
            description.push_str(label(language, "partial"));
        }
        let quantity = line
            .quantity
            .map(|value| format_number(language, value))
            .unwrap_or_default();
        let unit_price = line
            .unit_price
            .map(|value| format_money(value, &context.currency))
            .unwrap_or_default();
        let rate = if context.lines.is_some() {
            format!("{} %", format_number(language, line.vat_rate))
        } else {
            "—".to_string()
        };
        let amount = format_money(sign * line.gross, &context.currency);
        layout.position_row(&[
            (description.as_str(), 78.0, Align::Left),
            (quantity.as_str(), 20.0, Align::Right),
            (unit_price.as_str(), 27.0, Align::Right),
            (rate.as_str(), 19.0, Align::Right),
            (amount.as_str(), 30.0, Align::Right),
        ]);
        // The discount of a whole credited line under it, like the invoice
        // prints it (QA2 S3: the Storno showed «— —» and no «Rabatt»).
        if let Some(discount) = line.discount_amount() {
            let text = format!(
                "{} {} %: {} {}",
                if language == "de" {
                    "Rabatt"
                } else if language == "uk" {
                    "Знижка"
                } else if language == "en" {
                    "Discount"
                } else {
                    "Скидка"
                },
                format_number(language, line.discount_percent),
                // A deduction from the list price, signed like on the invoice
                // (QA3 B S3).
                format_money(-discount, &context.currency),
                if language == "de" {
                    "netto"
                } else if language == "en" {
                    "net"
                } else {
                    "нетто"
                },
            );
            layout.row(
                &[
                    (text.as_str(), 78.0, Align::Left),
                    ("", 20.0, Align::Right),
                    ("", 27.0, Align::Right),
                    ("", 19.0, Align::Right),
                    ("", 30.0, Align::Right),
                ],
                false,
                false,
            );
        }
    }
    layout.space(4.2);

    if context.lines.is_some() {
        layout.paragraph(label(language, "vat_summary"), 10.2, true, Tone::Body);
        layout.space(1.5);
        layout.row(
            &[
                (label(language, "rate"), 40.0, Align::Left),
                (label(language, "net"), 44.0, Align::Right),
                (label(language, "vat_amount"), 44.0, Align::Right),
                (label(language, "gross"), 44.0, Align::Right),
            ],
            true,
            false,
        );
        for (rate, passthrough, net, vat, gross) in printed_vat_breakdown(&lines) {
            // 0 % splits like the invoice: VAT-free services and
            // «Durchlaufende Posten (0 %)» (QA3 S3-16).
            let rate = if rate > Decimal::ZERO {
                format!("{} %", format_number(language, rate))
            } else if passthrough {
                super::invoice_pdf_label(language, "vat_group_passthrough").to_string()
            } else {
                super::invoice_pdf_label(language, "vat_group_zero_rated").to_string()
            };
            let net = format_money(sign * net, &context.currency);
            let vat = format_money(sign * vat, &context.currency);
            let gross = format_money(sign * gross, &context.currency);
            layout.row(
                &[
                    (rate.as_str(), 40.0, Align::Left),
                    (net.as_str(), 44.0, Align::Right),
                    (vat.as_str(), 44.0, Align::Right),
                    (gross.as_str(), 44.0, Align::Right),
                ],
                false,
                false,
            );
        }
        layout.space(3.5);
    }

    // Keep the three accounting summary lines together on one page.
    layout.ensure(30.0);
    for (key, amount, emphasized) in [
        ("total_net", context.amount_net, false),
        ("total_vat", context.amount_vat, false),
        (
            if is_storno {
                "storno_total"
            } else {
                "total_gross"
            },
            context.amount_gross,
            true,
        ),
    ] {
        let value = format_money(sign * amount, &context.currency);
        layout.summary_row(label(language, key), value.as_str(), emphasized, emphasized);
    }
    // A Storno or a credit note of a final invoice re-adds the advance
    // deductions it released; a reversal never stores any.
    let lists_advances = !is_reversal && !context.deducted_advances.is_empty();
    if lists_advances {
        render_released_advances(&mut layout, context, sign);
    }
    layout.space(3.8);
    layout.paragraph(
        label(
            language,
            if is_storno {
                "storno_statement"
            } else if is_reversal {
                "reversal_statement"
            } else {
                "credit_statement"
            },
        ),
        8.6,
        false,
        Tone::Muted,
    );
    if lists_advances {
        layout.space(1.5);
        layout.paragraph(
            label(
                language,
                if is_storno {
                    "storno_advances_statement"
                } else {
                    "credit_advances_statement"
                },
            ),
            8.6,
            false,
            Tone::Muted,
        );
    }

    let mut warnings: Vec<PdfWarnMsg> = Vec::new();
    Ok(document
        .with_pages(layout.finish(language))
        .save(&pdf_text_save_options(), &mut warnings))
}

fn safe_file_part(document_number: &str) -> String {
    document_number
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => character,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

pub(crate) fn credit_note_pdf_filename(document_number: &str) -> String {
    format!("RECHNUNGSKORREKTUR-{}.pdf", safe_file_part(document_number))
}

pub(crate) fn storno_pdf_filename(document_number: &str) -> String {
    format!("STORNORECHNUNG-{}.pdf", safe_file_part(document_number))
}

fn context_file_name(context: &CreditNotePdfContext) -> String {
    if context.transaction_type == STORNO_DOCUMENT {
        storno_pdf_filename(&context.document_number)
    } else {
        credit_note_pdf_filename(&context.document_number)
    }
}

fn pdf_response(bytes: Vec<u8>, file_name: &str, source: &'static str) -> axum::response::Response {
    match axum::response::Response::builder()
        .header("content-type", "application/pdf")
        .header(
            "content-disposition",
            crate::content_disposition::inline(file_name),
        )
        .header(INVOICE_DOCUMENT_SOURCE_HEADER, source)
        .body(Body::from(bytes))
    {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(%error, "build correction document pdf response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build the document PDF",
            )
        }
    }
}

/// The document row a correction context is stored under.
fn new_document<'a>(
    context: &'a CreditNotePdfContext,
    file_name: &'a str,
    trigger: &'static str,
    generated_by: Option<Uuid>,
) -> NewInvoiceDocument<'a> {
    let storno = context.transaction_type == STORNO_DOCUMENT;
    NewInvoiceDocument {
        invoice_id: context.invoice_id,
        kind: if storno {
            stored_documents::KIND_STORNO
        } else {
            stored_documents::KIND_CREDIT_NOTE
        },
        dunning_event_id: None,
        credit_note_transaction_id: (!storno).then_some(context.credit_note_id),
        storno_document_id: storno.then_some(context.credit_note_id),
        file_name,
        language: &context.language,
        trigger,
        generated_by,
    }
}

/// A correction document rendered and stored at issue.
pub(super) struct IssuedCorrectionDocument {
    pub file_name: String,
    pub sha256: String,
    /// Blob written by this call; discard it when the transaction fails.
    pub blob: Option<PendingBlob>,
}

async fn store_issued(
    conn: &mut PgConnection,
    context: &CreditNotePdfContext,
    generated_by: Uuid,
) -> Result<IssuedCorrectionDocument, axum::response::Response> {
    let bytes = super::correction_einvoice::render_correction_pdf(context)
        .map_err(|message| err(StatusCode::INTERNAL_SERVER_ERROR, message))?;
    let file_name = context_file_name(context);
    let blob = stored_documents::store_rendered(
        conn,
        &new_document(
            context,
            &file_name,
            stored_documents::TRIGGER_ISSUE,
            Some(generated_by),
        ),
        &bytes,
    )
    .await?;
    Ok(IssuedCorrectionDocument {
        sha256: stored_documents::sha256_hex(&bytes),
        file_name,
        blob,
    })
}

/// Renders and stores a credit note (or reversal) inside its issuing
/// transaction.
pub(super) async fn store_issued_credit_note(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    credit_note_id: Uuid,
    generated_by: Uuid,
) -> Result<IssuedCorrectionDocument, axum::response::Response> {
    let context = load_credit_note_pdf_context(conn, invoice_id, credit_note_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, %invoice_id, %credit_note_id, "load issued credit note document");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to store the credit-note document",
            )
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Credit note not found"))?;
    store_issued(conn, &context, generated_by).await
}

/// Renders and stores an invoice's cancellation document inside the
/// cancelling transaction.
pub(super) async fn store_issued_storno(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    generated_by: Uuid,
) -> Result<IssuedCorrectionDocument, axum::response::Response> {
    let context = load_storno_pdf_context(conn, invoice_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, %invoice_id, "load issued cancellation document");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to store the cancellation document",
            )
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Cancellation document not found"))?;
    store_issued(conn, &context, generated_by).await
}

/// The stored PDF of a correction document. A credit note issued before
/// documents were stored gets its copy now, from the current data; a
/// concurrent first download that stored first wins.
async fn stored_or_first_download(
    conn: &mut PgConnection,
    context: &CreditNotePdfContext,
    actor: Uuid,
) -> Result<(Vec<u8>, String, &'static str), axum::response::Response> {
    let storno = context.transaction_type == STORNO_DOCUMENT;
    let (credit_id, storno_id) = if storno {
        (None, Some(context.credit_note_id))
    } else {
        (Some(context.credit_note_id), None)
    };
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, invoice_id = %context.invoice_id, document_id = %context.credit_note_id, "load stored correction document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the document",
        )
    };
    if let Some(document) = stored_documents::load_correction(conn, credit_id, storno_id)
        .await
        .map_err(failed)?
    {
        let bytes = stored_documents::read_bytes(&document).await?;
        return Ok((bytes, document.file_name, "stored"));
    }
    let bytes = super::correction_einvoice::render_correction_pdf(context)
        .map_err(|message| err(StatusCode::INTERNAL_SERVER_ERROR, message))?;
    let file_name = context_file_name(context);
    let stored = stored_documents::store_rendered(
        conn,
        &new_document(
            context,
            &file_name,
            stored_documents::TRIGGER_FIRST_DOWNLOAD,
            Some(actor),
        ),
        &bytes,
    )
    .await?;
    if stored.is_some() {
        return Ok((bytes, file_name, "stored-on-first-download"));
    }
    let document = stored_documents::load_correction(conn, credit_id, storno_id)
        .await
        .map_err(failed)?
        .ok_or_else(|| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the document",
            )
        })?;
    let bytes = stored_documents::read_bytes(&document).await?;
    Ok((bytes, document.file_name, "stored"))
}

async fn acquire(
    state: &AppState,
) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, axum::response::Response> {
    state.db.acquire().await.map_err(|error| {
        tracing::error!(%error, "acquire correction document connection");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the document",
        )
    })
}

fn audit_download(
    state: &AppState,
    actor: Uuid,
    action: &str,
    context: &CreditNotePdfContext,
    document: &'static str,
    source: &str,
) {
    let key = if context.transaction_type == STORNO_DOCUMENT {
        "storno_document_id"
    } else {
        "credit_note_transaction_id"
    };
    state.audit_sender.try_send(audit::domain_event(
        action,
        Some(actor),
        "invoice",
        Some(context.invoice_id),
        serde_json::json!({
            key: context.credit_note_id,
            "document_number": context.document_number,
            "document": document,
            "source": source,
        }),
    ));
}

pub(crate) async fn download_credit_note_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, credit_note_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut conn = match acquire(&state).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    let context = match load_credit_note_pdf_context(&mut conn, invoice_id, credit_note_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Credit note not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, %credit_note_id, "load credit-note pdf context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit note",
            );
        }
    };
    if let Err(response) = ensure_invoice_access(&state, &auth, context.patient_id).await {
        return response;
    }
    let (bytes, file_name, source) =
        match stored_or_first_download(&mut conn, &context, auth.user_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    audit_download(
        &state,
        auth.user_id,
        "download_credit_note_pdf",
        &context,
        source,
        "staff_workspace",
    );
    pdf_response(bytes, &file_name, source)
}

pub(crate) async fn download_my_credit_note_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, credit_note_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = auth.require_any_role(&[Role::Patient]) {
        return response;
    }
    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut conn = match acquire(&state).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    let context = match load_credit_note_pdf_context(&mut conn, invoice_id, credit_note_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Credit note not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, %credit_note_id, "load portal credit-note pdf context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit note",
            );
        }
    };
    if context.patient_id != Some(patient_id)
        || !context.invoice_portal_visible
        || !invoice_is_patient_visible(&context.invoice_status)
        || !context.credit_portal_visible
    {
        return err(StatusCode::NOT_FOUND, "Credit note not found");
    }
    if context.hide_amounts_from_patient || !context.pdf_visible_to_patient {
        return err(
            StatusCode::FORBIDDEN,
            "Credit-note PDF is hidden from patient",
        );
    }
    let (bytes, file_name, source) =
        match stored_or_first_download(&mut conn, &context, auth.user_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    audit_download(
        &state,
        auth.user_id,
        "download_portal_credit_note_pdf",
        &context,
        source,
        "patient_portal",
    );
    pdf_response(bytes, &file_name, source)
}

pub(crate) async fn download_storno_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut conn = match acquire(&state).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    let context = match load_storno_pdf_context(&mut conn, invoice_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Cancellation document not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load cancellation document context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the cancellation document",
            );
        }
    };
    if let Err(response) = ensure_invoice_access(&state, &auth, context.patient_id).await {
        return response;
    }
    let (bytes, file_name, source) =
        match stored_or_first_download(&mut conn, &context, auth.user_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    audit_download(
        &state,
        auth.user_id,
        "download_storno_document_pdf",
        &context,
        source,
        "staff_workspace",
    );
    pdf_response(bytes, &file_name, source)
}

pub(crate) async fn download_my_storno_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_any_role(&[Role::Patient]) {
        return response;
    }
    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut conn = match acquire(&state).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    let context = match load_storno_pdf_context(&mut conn, invoice_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Cancellation document not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load portal cancellation document context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the cancellation document",
            );
        }
    };
    if context.patient_id != Some(patient_id) || !context.invoice_portal_visible {
        return err(StatusCode::NOT_FOUND, "Cancellation document not found");
    }
    if context.hide_amounts_from_patient || !context.pdf_visible_to_patient {
        return err(
            StatusCode::FORBIDDEN,
            "Cancellation document PDF is hidden from patient",
        );
    }
    let (bytes, file_name, source) =
        match stored_or_first_download(&mut conn, &context, auth.user_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    audit_download(
        &state,
        auth.user_id,
        "download_portal_storno_document_pdf",
        &context,
        source,
        "patient_portal",
    );
    pdf_response(bytes, &file_name, source)
}

/// The e-invoice XML of a correction: the one embedded in its stored PDF, so
/// it cannot drift from the archived document. A document stored before
/// corrections carried XML (or not stored yet) gets it built from its data,
/// like an invoice without a stored document (`live`).
async fn correction_zugferd_xml(
    conn: &mut PgConnection,
    context: &CreditNotePdfContext,
) -> Result<(String, &'static str), axum::response::Response> {
    let storno = context.transaction_type == STORNO_DOCUMENT;
    let (credit_id, storno_id) = if storno {
        (None, Some(context.credit_note_id))
    } else {
        (Some(context.credit_note_id), None)
    };
    let stored = stored_documents::load_correction(conn, credit_id, storno_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, document_id = %context.credit_note_id, "load stored correction document for zugferd");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            )
        })?;
    if let Some(document) = stored {
        let bytes = stored_documents::read_bytes(&document).await?;
        if let Some(xml) = super::zugferd::extract_xml_from_pdf(&bytes) {
            return Ok((xml, "stored"));
        }
    }
    let invoice = super::correction_einvoice::correction_einvoice(context);
    let missing = super::correction_einvoice::missing_requirements(context, &invoice);
    if !missing.is_empty() {
        return Err(axum::response::IntoResponse::into_response((
            StatusCode::UNPROCESSABLE_ENTITY,
            axum::Json(serde_json::json!({
                "message": format!("E-invoice is missing mandatory data: {}", missing.join(", ")),
                "missing": missing,
            })),
        )));
    }
    Ok((super::zugferd::build_cii_xml(&invoice), "live"))
}

fn xml_response(
    xml: String,
    document_number: &str,
    source: &'static str,
) -> axum::response::Response {
    let file_part = document_number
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
                "attachment; filename=\"{file_part}-{}\"",
                super::zugferd::ZUGFERD_XML_FILENAME
            ),
        )
        .header(INVOICE_DOCUMENT_SOURCE_HEADER, source)
        .body(Body::from(xml))
    {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(%error, "build correction zugferd xml response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            )
        }
    }
}

/// `GET /invoices/{id}/credit-notes/{credit_note_id}/zugferd.xml`: staff
/// with invoice access, like the invoice's e-invoice (no portal route).
pub(crate) async fn download_credit_note_zugferd_xml(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, credit_note_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut conn = match acquire(&state).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    let context = match load_credit_note_pdf_context(&mut conn, invoice_id, credit_note_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Credit note not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, %credit_note_id, "load credit-note zugferd context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    if let Err(response) = ensure_invoice_access(&state, &auth, context.patient_id).await {
        return response;
    }
    let (xml, source) = match correction_zugferd_xml(&mut conn, &context).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    audit_download(
        &state,
        auth.user_id,
        "download_credit_note_zugferd_xml",
        &context,
        source,
        "staff_workspace",
    );
    xml_response(xml, &context.document_number, source)
}

/// `GET /invoices/{id}/storno/zugferd.xml`: the Stornorechnung's e-invoice.
pub(crate) async fn download_storno_zugferd_xml(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut conn = match acquire(&state).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    let context = match load_storno_pdf_context(&mut conn, invoice_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Cancellation document not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load cancellation document zugferd context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    if let Err(response) = ensure_invoice_access(&state, &auth, context.patient_id).await {
        return response;
    }
    let (xml, source) = match correction_zugferd_xml(&mut conn, &context).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    audit_download(
        &state,
        auth.user_id,
        "download_storno_zugferd_xml",
        &context,
        source,
        "staff_workspace",
    );
    xml_response(xml, &context.document_number, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn dec(value: &str) -> Decimal {
        Decimal::from_str(value).unwrap()
    }

    fn context(lines: Option<Vec<CreditNoteLine>>, transaction_type: &str) -> CreditNotePdfContext {
        CreditNotePdfContext {
            invoice_line_terms: Vec::new(),
            credit_note_id: Uuid::nil(),
            invoice_id: Uuid::nil(),
            patient_id: Some(Uuid::nil()),
            transaction_type: transaction_type.to_string(),
            document_number: "CN-2026-000001".to_string(),
            reversed_document_number: None,
            reversed_issued_on: None,
            reason: "Hotel nicht in Anspruch genommen".to_string(),
            issued_on: NaiveDate::from_ymd_opt(2026, 9, 27).unwrap(),
            currency: "EUR".to_string(),
            amount_net: dec("481.50"),
            amount_vat: Decimal::ZERO,
            amount_gross: dec("481.50"),
            lines,
            credit_portal_visible: true,
            invoice_number: "INV-20260901-0001".to_string(),
            invoice_date: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
            invoice_status: "sent".to_string(),
            invoice_portal_visible: true,
            hide_amounts_from_patient: false,
            pdf_visible_to_patient: true,
            order_number: Some("ORD-1".to_string()),
            patient_pid: "PT-1".to_string(),
            patient_name: "Test Patient".to_string(),
            language: "de".to_string(),
            agency: PatientPdfBrand {
                name: "GMED".to_string(),
                ..PatientPdfBrand::default()
            },
            vat_id: Some("DE123456789".to_string()),
            tax_number: None,
            recipient: Some(super::super::document::InvoiceRecipient {
                name: "Ivan Zahler".to_string(),
                street: Some("Hauptstraße 1".to_string()),
                zip: Some("10115".to_string()),
                city: Some("Berlin".to_string()),
                country: Some("Deutschland".to_string()),
                country_code: Some("DE".to_string()),
                email: None,
                is_payer: true,
                ..Default::default()
            }),
            deducted_advances: Vec::new(),
            agency_country_code: Some("DE".to_string()),
        }
    }

    #[test]
    fn credit_note_is_addressed_like_the_invoice() {
        // The walkthrough's Rechnungskorrektur had no addressee at all.
        let bytes = build_credit_note_pdf(&context(None, "credit_note")).unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(text.contains("Ivan Zahler"), "{text}");
        assert!(text.contains("Hauptstraße 1"), "{text}");
        assert!(text.contains("10115 Berlin"), "{text}");
    }

    /// Owner 2026-11-16: a credit note or Stornorechnung is not paid by a
    /// date, so it prints its own date and the invoice's, never an empty
    /// «Zahlbar bis» row.
    #[test]
    fn credit_note_and_storno_print_dates_but_no_payable_by_row() {
        let has_meta_row = |text: &str, label: &str, value: &str| {
            text.contains(&format!("{label} {value}"))
                || text.contains(&format!("{label}\n{value}"))
        };
        for transaction_type in ["credit_note", STORNO_DOCUMENT] {
            let bytes = build_credit_note_pdf(&context(None, transaction_type)).unwrap();
            let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
            assert!(has_meta_row(&text, "Datum", "27.09.2026"), "{text}");
            assert!(
                has_meta_row(&text, "Rechnungsdatum", "01.09.2026"),
                "{text}"
            );
            for due in ["Zahlbar bis", "Fällig am"] {
                assert!(!text.contains(due), "{transaction_type}: {text}");
            }
        }
    }

    #[test]
    fn a_third_party_payer_reads_no_reason() {
        let mut note = context(None, "credit_note");
        let text = |note: &CreditNotePdfContext| {
            pdf_extract::extract_text_from_mem(&build_credit_note_pdf(note).unwrap()).unwrap()
        };
        assert!(text(&note).contains("Hotel nicht in Anspruch"));
        note.recipient.as_mut().unwrap().service_recipient_name = Some("Anna Patientin".into());
        assert!(!text(&note).contains("Hotel nicht in Anspruch"));
    }

    #[test]
    fn credit_note_pdf_renders_lines_and_legacy_notes() {
        let hotel = CreditNoteLine {
            invoice_line_index: 1,
            description: "Hotel".to_string(),
            quantity: Some(dec("3")),
            unit_price: Some(dec("160.5")),
            vat_rate: Decimal::ZERO,
            is_cost_passthrough: true,
            discount_percent: Decimal::ZERO,
            net: dec("481.50"),
            vat: Decimal::ZERO,
            gross: dec("481.50"),
        };
        let bytes = build_credit_note_pdf(&context(Some(vec![hotel]), "credit_note")).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        let bytes = build_credit_note_pdf(&context(None, "reversal")).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn storno_document_prints_its_title_and_negative_totals() {
        let consultation = CreditNoteLine {
            invoice_line_index: 0,
            description: "Organisation der Behandlung".to_string(),
            quantity: Some(dec("1")),
            unit_price: Some(dec("481.50")),
            vat_rate: Decimal::ZERO,
            is_cost_passthrough: false,
            discount_percent: Decimal::ZERO,
            net: dec("481.50"),
            vat: Decimal::ZERO,
            gross: dec("481.50"),
        };
        let mut storno = context(Some(vec![consultation]), STORNO_DOCUMENT);
        storno.document_number = "STORNO-20260928-0001".to_string();
        let bytes = build_credit_note_pdf(&storno).unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(text.contains("STORNORECHNUNG"), "{text}");
        assert!(text.contains("INV-20260901-0001"), "{text}");
        assert!(text.contains("-481,50"), "{text}");
        assert!(text.contains("Stornobetrag"), "{text}");
        assert!(!text.contains("Teilkorrektur"), "{text}");
        assert_eq!(
            storno_pdf_filename("STORNO-20260928-0001"),
            "STORNORECHNUNG-STORNO-20260928-0001.pdf"
        );
    }

    /// QA 2026-11-16 S2-3 (INV-20261116-0062): the final asked 1.647,30 /
    /// 33,80 VAT after 1.700,00 / 93,50 VAT of advances; its Storno states
    /// the released advances and the negative of that remaining amount.
    #[test]
    fn storno_of_a_final_mirrors_its_deducted_advances() {
        use super::super::document::{DeductedAdvance, VatBreakdownRow, VatGroupKind};
        let row = |kind, rate: &str, vat: &str, gross: &str| VatBreakdownRow {
            kind,
            rate: dec(rate),
            net: dec(gross) - dec(vat),
            vat: dec(vat),
            gross: dec(gross),
        };
        let mut storno = context(None, STORNO_DOCUMENT);
        storno.document_number = "STORNO-20261116-0010".to_string();
        storno.amount_net = dec("3220.00");
        storno.amount_vat = dec("127.30");
        storno.amount_gross = dec("3347.30");
        storno.deducted_advances = vec![
            DeductedAdvance {
                invoice_number: "INV-20261116-0058".to_string(),
                issue_date: NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
                rows: vec![
                    row(VatGroupKind::Taxed, "19", "41.79", "261.71"),
                    row(VatGroupKind::ZeroRated, "0", "0", "238.29"),
                ],
            },
            DeductedAdvance {
                invoice_number: "INV-20261116-0061".to_string(),
                issue_date: NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
                rows: vec![
                    row(VatGroupKind::Taxed, "19", "51.71", "323.88"),
                    row(VatGroupKind::ZeroRated, "0", "0", "223.42"),
                    row(VatGroupKind::Passthrough, "0", "0", "652.70"),
                ],
            },
        ];
        let bytes = build_credit_note_pdf(&storno).unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(
            text.to_lowercase()
                .contains("zuzüglich verrechneter anzahlungen"),
            "{text}"
        );
        assert!(text.contains("INV-20261116-0058"), "{text}");
        assert!(text.contains("Summe Anzahlungen"), "{text}");
        assert!(text.contains("1.700,00"), "{text}");
        assert!(text.contains("93,50"), "{text}");
        assert!(text.contains("Verbleibender Betrag"), "{text}");
        assert!(text.contains("-1.647,30"), "{text}");
        assert!(text.contains("-1.613,50"), "{text}");
        assert!(text.contains("-33,80"), "{text}");
        assert!(text.contains("-3.347,30"), "{text}");
        assert!(text.contains("wieder zur Verfügung"), "{text}");
    }

    /// QA 2026-11-16 (fix-81 open item): a credit note of 1.000,00 (19 %,
    /// VAT 159,66) on a final that deducted 227,53 / VAT 36,33 there releases
    /// that deduction; the final then asks 772,47 less.
    #[test]
    fn credit_note_of_a_final_lists_the_advances_it_released() {
        use super::super::document::{DeductedAdvance, VatBreakdownRow, VatGroupKind};
        let mut credit = context(None, "credit_note");
        credit.amount_net = dec("840.34");
        credit.amount_vat = dec("159.66");
        credit.amount_gross = dec("1000.00");
        credit.deducted_advances = vec![DeductedAdvance {
            invoice_number: "INV-20261116-0058".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
            rows: vec![VatBreakdownRow {
                kind: VatGroupKind::Taxed,
                rate: dec("19"),
                net: dec("191.20"),
                vat: dec("36.33"),
                gross: dec("227.53"),
            }],
        }];
        let bytes = build_credit_note_pdf(&credit).unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(
            text.to_lowercase()
                .contains("zuzüglich freigegebener anzahlungen"),
            "{text}"
        );
        assert!(text.contains("INV-20261116-0058"), "{text}");
        assert!(text.contains("227,53"), "{text}");
        assert!(text.contains("Verbleibender Betrag"), "{text}");
        assert!(text.contains("-772,47"), "{text}");
        assert!(text.contains("-123,33"), "{text}");
        assert!(text.contains("nicht mehr verrechnet"), "{text}");

        // Its reversal states no release.
        let mut reversal = context(None, "reversal");
        reversal.deducted_advances = credit.deducted_advances.clone();
        let bytes = build_credit_note_pdf(&reversal).unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(!text.contains("INV-20261116-0058"), "{text}");
    }

    #[test]
    fn credit_note_money_and_filenames_follow_the_invoice_notation() {
        assert_eq!(format_money(dec("-1234.5"), "EUR"), "-1.234,50 €");
        assert_eq!(format_money(dec("0"), "USD"), "0,00 USD");
        assert_eq!(
            credit_note_pdf_filename("CN-2026/000001"),
            "RECHNUNGSKORREKTUR-CN-2026-000001.pdf"
        );
    }

    #[test]
    fn corrections_and_stornos_always_use_german_pdf_language() {
        for langs in [vec!["en"], vec!["uk"], vec!["ru"], vec!["en-GB", "ru-RU"]] {
            let owned: Vec<String> = langs.into_iter().map(str::to_string).collect();
            let resolved = super::super::resolve_invoice_pdf_language(&owned);
            assert_eq!(resolved, "de");
            assert_eq!(label(&resolved, "storno_title"), "Stornorechnung");
            assert_eq!(label(&resolved, "title"), "Rechnungskorrektur (Gutschrift)");
            assert_eq!(
                label(&resolved, "reversal_title"),
                "Storno der Rechnungskorrektur"
            );
        }
    }
}
