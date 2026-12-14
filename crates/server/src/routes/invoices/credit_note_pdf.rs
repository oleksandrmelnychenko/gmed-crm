//! Credit-note document (Rechnungskorrektur) and cancellation document
//! (Stornorechnung) as PDF.

use axum::{
    body::Body,
    extract::{Extension, Path, State},
    http::StatusCode,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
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
use crate::routes::me::resolve_self_patient_id;
use crate::services::patient_pdf_brand::PatientPdfBrand;
use crate::state::AppState;
use gmed_domain::role::Role;

mod layout;
#[cfg(test)]
mod tests;

pub(super) use layout::label;
pub(crate) use layout::{build_credit_note_pdf, format_money};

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
