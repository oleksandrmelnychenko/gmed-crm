use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::stored_documents::{
    self, KIND_DUNNING_LETTER, NewInvoiceDocument, PendingBlob, TRIGGER_DUNNING,
};
use super::{
    InvoicePdfAgency, InvoicesDeps, document, err, invoice_document_date,
    resolve_invoice_pdf_language,
};

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::invoices::dunning_pdf::{
    build_dunning_letter_pdf, dunning_letter_body, dunning_letter_credit_note,
    dunning_letter_filename, dunning_letter_title,
};
pub(super) use gmed_doc_pdfs::invoices::types::{
    DEFAULT_DUNNING_PAYMENT_TERM_DAYS, DunningLetterContext, dunning_payment_due_date,
};

pub(super) async fn load_dunning_payment_term_days(
    conn: &mut PgConnection,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT value #>> '{}' FROM system_settings WHERE key = 'dunning_payment_term_days'",
    )
    .fetch_optional(conn)
    .await?
    .and_then(|value| value.trim().parse::<u64>().ok())
    .filter(|days| (1..=365).contains(days))
    .unwrap_or(DEFAULT_DUNNING_PAYMENT_TERM_DAYS))
}

pub(super) async fn load_dunning_letter_context(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    dunning_event_id: Uuid,
) -> Result<Option<DunningLetterContext>, sqlx::Error> {
    let sql = format!(
        r#"SELECT dunning.level, dunning.sent_at, dunning.payment_due_date, dunning.balance_due,
                  i.invoice_number, i.issued_at, i.due_date, i.currency, i.total_gross,
                  i.recipient_language,
                  p.patient_id AS patient_pid, p.title, p.first_name, p.last_name, p.languages,
                  COALESCE((
                      SELECT SUM(GREATEST(
                          other.paid_amount + other.prepayment_applied_amount
                              - (other.total_gross - other.credited_amount),
                          0))
                      FROM invoices other
                      WHERE other.patient_id IS NOT DISTINCT FROM i.patient_id
                        AND other.currency = i.currency
                        AND other.id <> i.id
                        AND other.status NOT IN ('draft', 'cancelled')
                        AND (
                            (i.patient_id IS NOT NULL
                             AND COALESCE(invoice_recipient_identity(other.recipient_snapshot), '')
                                 = COALESCE(invoice_recipient_identity(i.recipient_snapshot), ''))
                            OR (i.patient_id IS NULL
                                AND NULLIF(btrim(COALESCE(invoice_recipient_identity(i.recipient_snapshot), '')), '') IS NOT NULL
                                AND invoice_recipient_identity(other.recipient_snapshot)
                                    = invoice_recipient_identity(i.recipient_snapshot))
                        )
                  ), 0) AS available_credit,
                  {recipient_columns},
                  (SELECT jsonb_object_agg(key, value #>> '{{}}') FROM system_settings
                    WHERE key LIKE 'agency\_%') AS agency
           FROM invoice_dunning_events dunning
           JOIN invoices i ON i.id = dunning.invoice_id
           LEFT JOIN patients p ON p.id = i.patient_id
           WHERE dunning.id = $1 AND dunning.invoice_id = $2"#,
        recipient_columns = document::RECIPIENT_COLUMNS,
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(dunning_event_id)
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };

    let letter_date = invoice_document_date(
        row.try_get::<DateTime<Utc>, _>("sent_at")
            .unwrap_or_else(|_| Utc::now()),
    );
    let payment_due_date = match row
        .try_get::<Option<NaiveDate>, _>("payment_due_date")
        .unwrap_or_default()
    {
        Some(date) => date,
        None => dunning_payment_due_date(letter_date, load_dunning_payment_term_days(conn).await?),
    };
    let agency = row
        .try_get::<Option<Value>, _>("agency")
        .unwrap_or_default()
        .unwrap_or(Value::Null);
    let setting = |key: &str| {
        agency
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    };
    let patient_name = [
        row.try_get::<Option<String>, _>("title")
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("first_name")
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("last_name")
            .unwrap_or_default(),
    ]
    .into_iter()
    .flatten()
    .map(|part| part.trim().to_string())
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ");

    Ok(Some(DunningLetterContext {
        level: row.try_get::<String, _>("level").unwrap_or_default(),
        letter_date,
        payment_due_date,
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default(),
        invoice_date: invoice_document_date(
            row.try_get::<DateTime<Utc>, _>("issued_at")
                .unwrap_or_else(|_| Utc::now()),
        ),
        invoice_due_date: row
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default(),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        balance_due: row
            .try_get::<Decimal, _>("balance_due")
            .unwrap_or(Decimal::ZERO),
        available_credit: row
            .try_get::<Decimal, _>("available_credit")
            .unwrap_or(Decimal::ZERO),
        patient_name,
        patient_pid: row
            .try_get::<Option<String>, _>("patient_pid")
            .unwrap_or_default()
            .unwrap_or_default(),
        language: row
            .try_get::<Option<String>, _>("recipient_language")
            .unwrap_or_default()
            .filter(|lang| !lang.trim().is_empty() && !super::is_retired_document_language(lang))
            .unwrap_or_else(|| {
                resolve_invoice_pdf_language(
                    &row.try_get::<Option<Vec<String>>, _>("languages")
                        .unwrap_or_default()
                        .unwrap_or_default(),
                )
            }),
        recipient: document::recipient_from_row(&row),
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

pub(super) struct RenderedLetter {
    pub bytes: Vec<u8>,
    pub file_name: String,
    pub blob: Option<PendingBlob>,
}

pub(super) async fn store_dunning_letter<D: InvoicesDeps>(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    dunning_event_id: Uuid,
    generated_by: Option<Uuid>,
    deps: &D,
) -> Result<Option<RenderedLetter>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, %dunning_event_id, "store dunning letter");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to store the dunning letter",
        )
    };
    let Some(context) = load_dunning_letter_context(conn, invoice_id, dunning_event_id)
        .await
        .map_err(failed)?
    else {
        return Ok(None);
    };
    let file_name = dunning_letter_filename(&context.level, &context.invoice_number);
    let language = context.language.clone();
    let bytes = match tokio::task::spawn_blocking(move || build_dunning_letter_pdf(&context)).await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(message)) => return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message)),
        Err(error) => {
            tracing::error!(%error, %invoice_id, %dunning_event_id, "build dunning letter pdf task");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to store the dunning letter",
            ));
        }
    };
    let blob = stored_documents::write_blob(&bytes, &file_name, deps).await?;
    let inserted = stored_documents::insert_row(
        conn,
        &NewInvoiceDocument {
            invoice_id,
            kind: KIND_DUNNING_LETTER,
            dunning_event_id: Some(dunning_event_id),
            credit_note_transaction_id: None,
            storno_document_id: None,
            file_name: &file_name,
            language: &language,
            trigger: TRIGGER_DUNNING,
            generated_by,
        },
        &blob,
    )
    .await;
    match inserted {
        Ok(Some(_)) => Ok(Some(RenderedLetter {
            bytes,
            file_name,
            blob: Some(blob),
        })),
        Ok(None) => {
            blob.discard(deps).await;
            Ok(Some(RenderedLetter {
                bytes,
                file_name,
                blob: None,
            }))
        }
        Err(error) => {
            blob.discard(deps).await;
            Err(failed(error))
        }
    }
}

pub(super) async fn dunning_letter_pdf<D: InvoicesDeps>(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    dunning_event_id: Uuid,
    actor: Uuid,
    deps: &D,
) -> Result<Option<(Vec<u8>, String, &'static str)>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, %dunning_event_id, "load dunning letter");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the dunning letter",
        )
    };
    if let Some(document) = stored_documents::load(conn, invoice_id, Some(dunning_event_id))
        .await
        .map_err(failed)?
    {
        let bytes = stored_documents::read_bytes(&document, deps).await?;
        return Ok(Some((bytes, document.file_name, "stored")));
    }
    let Some(letter) =
        store_dunning_letter(conn, invoice_id, dunning_event_id, Some(actor), deps).await?
    else {
        return Ok(None);
    };
    if letter.blob.is_some() {
        return Ok(Some((
            letter.bytes,
            letter.file_name,
            "stored-on-first-download",
        )));
    }
    let document = stored_documents::load(conn, invoice_id, Some(dunning_event_id))
        .await
        .map_err(failed)?
        .ok_or_else(|| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the dunning letter",
            )
        })?;
    let bytes = stored_documents::read_bytes(&document, deps).await?;
    Ok(Some((bytes, document.file_name, "stored")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(level: &str, language: &str) -> DunningLetterContext {
        DunningLetterContext {
            level: level.to_string(),
            letter_date: NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
            payment_due_date: NaiveDate::from_ymd_opt(2026, 11, 3).unwrap(),
            invoice_number: "INV-20260927-0042".to_string(),
            invoice_date: NaiveDate::from_ymd_opt(2026, 9, 27).unwrap(),
            invoice_due_date: NaiveDate::from_ymd_opt(2026, 10, 11),
            currency: "EUR".to_string(),
            total_gross: Decimal::new(119000, 2),
            balance_due: Decimal::new(69000, 2),
            available_credit: Decimal::ZERO,
            patient_name: "Anna Muster".to_string(),
            patient_pid: "PT-1".to_string(),
            language: language.to_string(),
            recipient: document::InvoiceRecipient {
                name: "Ivan Zahler".to_string(),
                street: Some("Kyivska 5".to_string()),
                zip: Some("01001".to_string()),
                city: Some("Kyiv".to_string()),
                country: Some("Ukraine".to_string()),
                country_code: Some("UA".to_string()),
                email: None,
                is_payer: true,
                ..Default::default()
            },
            agency: InvoicePdfAgency {
                name: "GMED - Agentur für Patientenbetreuung".to_string(),
                care_of: None,
                address: Some("Albert-Schweitzer-Straße 56\n81735 München".to_string()),
                phone: None,
                email: None,
                website: None,
                bank_holder: Some("GMED".to_string()),
                bank_name: None,
                bank_swift: None,
                bank_iban: Some("DE02120300000000202051".to_string()),
                vat_id: None,
                tax_number: None,
            },
        }
    }

    fn text(context: &DunningLetterContext) -> String {
        pdf_extract::extract_text_from_mem(&build_dunning_letter_pdf(context).unwrap()).unwrap()
    }

    #[test]
    fn letters_name_the_level_invoice_open_amount_and_new_deadline() {
        let reminder = text(&context("first", "de"));
        assert!(reminder.contains("Zahlungserinnerung"), "{reminder}");
        assert!(reminder.contains("INV-20260927-0042"));
        assert!(reminder.contains("Ivan Zahler"));
        assert!(reminder.contains("01001 Kyiv"));
        assert!(reminder.contains("1.190,00 €"));
        assert!(reminder.contains("-500,00 €"));
        assert!(reminder.contains("690,00 €"));
        assert!(reminder.contains("Datum\n20.10.2026"), "{reminder}");
        assert!(
            reminder.contains("Rechnungsdatum\n27.09.2026"),
            "{reminder}"
        );
        assert!(
            reminder.contains("Ursprünglich fällig am\n11.10.2026"),
            "{reminder}"
        );
        assert!(reminder.contains("Zahlbar bis\n03.11.2026"), "{reminder}");
        let flowing = reminder.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            flowing.contains("Bitte überweisen Sie den offenen Betrag bis zum 03.11.2026."),
            "{reminder}"
        );
        assert!(!reminder.contains("Neue Zahlungsfrist"), "{reminder}");
        assert!(reminder.contains("Verwendungszweck"));
        assert!(reminder.contains("DE02120300000000202051"));

        let first_notice = text(&context("second", "de"));
        assert!(first_notice.contains("1. Mahnung"));
        let last_notice = text(&context("collections", "de"));
        assert!(last_notice.contains("2. Mahnung"));
        assert!(last_notice.contains("Inkassounternehmen"));

        let russian = text(&context("second", "ru"));
        assert!(russian.contains("Первое требование об оплате"));
        assert!(russian.contains("Оплатить до\n03.11.2026"), "{russian}");
        let english = text(&context("first", "en"));
        assert!(english.contains("Payable by\n03.11.2026"), "{english}");
        let ukrainian = text(&context("first", "uk"));
        assert!(ukrainian.contains("Сплатити до\n03.11.2026"), "{ukrainian}");
    }

    #[test]
    fn a_credit_on_another_invoice_is_named_but_not_netted() {
        let plain = text(&context("first", "de"));
        assert!(!plain.contains("Guthaben"), "{plain}");

        let mut letter = context("first", "de");
        letter.available_credit = Decimal::new(3000, 2);
        let reminder = text(&letter);
        assert!(
            reminder.contains("Guthaben 30,00 € verfügbar"),
            "{reminder}"
        );
        assert!(reminder.contains("Buchhaltung verrechnet"), "{reminder}");
        assert!(reminder.contains("690,00 €"), "{reminder}");
        assert!(!reminder.contains("660,00 €"), "{reminder}");

        letter.language = "ru".to_string();
        let russian = text(&letter);
        assert!(russian.contains("переплата 30,00 €"), "{russian}");
    }

    #[test]
    fn closing_and_signature_stay_together() {
        let mut letter = context("first", "de");
        letter.agency.care_of = Some("Heorhii Hudiiev".to_string());
        letter.agency.bank_name = Some("Commerzbank München".to_string());
        letter.agency.bank_swift = Some("COBADEFFXXX".to_string());
        letter.recipient.name = "Ready Lead".to_string();
        let pages = pdf_extract::extract_text_from_mem_by_pages(
            &build_dunning_letter_pdf(&letter).unwrap(),
        )
        .unwrap();
        let closing_page = pages
            .iter()
            .find(|page| page.contains("Mit freundlichen Grüßen"))
            .expect("closing");
        let after_closing = closing_page
            .split("Mit freundlichen Grüßen")
            .nth(1)
            .and_then(|rest| rest.split("Dokument-Nr.").next())
            .unwrap_or_default();
        assert!(
            after_closing.contains("GMED - Agentur für Patientenbetreuung"),
            "signature is not under the closing: {pages:?}"
        );
    }

    #[test]
    fn deadline_and_file_name_follow_the_level() {
        assert_eq!(
            dunning_payment_due_date(NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(), 14),
            NaiveDate::from_ymd_opt(2026, 11, 3).unwrap()
        );
        assert_eq!(
            dunning_letter_filename("first", "INV-1"),
            "ZAHLUNGSERINNERUNG-INV-1.pdf"
        );
        assert_eq!(
            dunning_letter_filename("second", "INV-1"),
            "1-MAHNUNG-INV-1.pdf"
        );
        assert_eq!(
            dunning_letter_filename("collections", "INV/1"),
            "2-MAHNUNG-INV-1.pdf"
        );
    }
}
