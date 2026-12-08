//! Releasing a draft invoice: it gets its number, its invoice date and a due
//! date on or after that date.
//!
//! Numbers come from `invoice_number_counter`, a single row locked by the
//! releasing transaction: a release that fails rolls its number back, so the
//! issued numbers have no gaps. Drafts carry no number (drafts numbered before
//! this rule keep theirs).

use chrono::{Days, NaiveDate};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::{BilledQuoteLine, gen_invoice_number, load_billed_quote_lines, unbilled_line_gross};
use crate::money::CommercialRounding;

/// Payment term when neither the request nor the draft names a due date.
pub(super) const DEFAULT_INVOICE_PAYMENT_TERM_DAYS: u64 = 14;

/// Error code of a release refused because GMED's own tax registration is
/// missing; the UI points to the system settings with it.
pub(super) const ISSUER_TAX_REGISTRATION_MISSING: &str = "issuer_tax_registration_missing";

/// Error code of a release refused because a service the draft bills was
/// cancelled after the draft was made.
pub(super) const BILLS_CANCELLED_SERVICE: &str = "invoice_bills_cancelled_service";

/// The cancelled services a draft bills. A draft only reserves its services,
/// so a contract termination can cancel one under it; the release must not
/// bill it (QA 2026-10-31). The rows are locked to wait for a cancellation
/// running right now.
pub(super) async fn cancelled_services_on_draft(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let services: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT service.status, service.description
           FROM order_leistungen service
           WHERE service.id IN (
               SELECT allocation.order_leistung_id
               FROM invoice_order_line_allocations allocation
               WHERE allocation.invoice_id = $1
           ) OR EXISTS (
               SELECT 1 FROM invoices invoice
               WHERE invoice.id = $1
                 AND invoice.line_items @> jsonb_build_array(
                     jsonb_build_object('source_order_leistung_id', service.id::text)
                 )
           )
           ORDER BY service.created_at, service.id
           FOR SHARE OF service"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await?;
    Ok(services
        .into_iter()
        .filter(|(status, _)| status == "cancelled")
        .map(|(_, description)| description)
        .collect())
}

/// Error code of an advance draft refused because its order is already cancelled or completed.
pub(super) const ADVANCE_ON_CLOSED_ORDER: &str = "advance_on_closed_order";

/// Whether the order linked to an advance draft is already cancelled or completed.
pub(super) async fn advance_on_closed_order(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM invoices advance
               JOIN orders o ON o.id = advance.order_id
               WHERE advance.id = $1
                 AND o.status IN ('cancelled', 'completed')
           )"#,
    )
    .bind(invoice_id)
    .fetch_one(conn)
    .await
}

/// Error code of an advance draft refused because a final invoice bills its quote.
pub(super) const ADVANCE_BESIDE_FINAL: &str = "advance_beside_final_invoice";

/// Whether the quote of an advance draft has an active final invoice; one
/// credited in full no longer bills anything (doc 3.3).
pub(super) async fn active_final_invoice_on_quote(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM invoices advance
               JOIN invoices final_invoice ON final_invoice.quote_id = advance.quote_id
               WHERE advance.id = $1
                 AND final_invoice.invoice_type = 'final'
                 AND final_invoice.status <> 'cancelled'
                 AND (final_invoice.total_gross <= 0
                      OR final_invoice.credited_amount < final_invoice.total_gross)
           )"#,
    )
    .bind(invoice_id)
    .fetch_one(conn)
    .await
}

/// Error code of an advance refused because it bills more than the quote has
/// left: interim invoices already bill the rest (QA 2026-11-01, Y2 B1).
pub(super) const ADVANCE_OVER_BILLED: &str = "advance_over_billed_quote";

/// Whether a draft advance exceeds what the quote has left to bill, when
/// invoices already bill part of it or other advances of the order still ask
/// for it. The advances of a replaced estimate version count too: the new
/// version carries the same services, and two versions together must not
/// ask for more than the order holds (QA 2026-12-08, T1-01).
pub(super) async fn advance_exceeds_unbilled_quote(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(advance) = sqlx::query(
        r#"SELECT advance.total_gross, quote.id AS quote_id, quote.order_id, quote.line_items
           FROM invoices advance
           JOIN quotes quote ON quote.id = advance.quote_id
           WHERE advance.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };
    let quote_id: Uuid = advance.try_get("quote_id")?;
    let order_id: Uuid = advance.try_get("order_id")?;
    let billed = billed_quote_lines(conn, quote_id).await?;
    let cancelled: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM order_leistungen WHERE order_id = $1 AND status = 'cancelled'",
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?;
    let existing_advances: Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(GREATEST(
               other.total_gross - other.credited_amount - COALESCE(allocated.amount, 0),
               0
           )), 0)::NUMERIC
           FROM invoices other
           LEFT JOIN quotes other_quote ON other_quote.id = other.quote_id
           LEFT JOIN LATERAL (
               SELECT SUM(allocation.amount_gross) AS amount
               FROM invoice_prepayment_allocations allocation
               WHERE allocation.advance_invoice_id = other.id
           ) allocated ON TRUE
           -- The advances a final invoice of this quote would settle, as in
           -- `quote_open_advance_rest`.
           WHERE (other.quote_id = $1
                  OR (other.order_id = $3
                      AND (other.quote_id IS NULL
                           OR other_quote.status IN ('superseded', 'rejected', 'expired'))))
             AND other.id <> $2
             AND other.invoice_type = 'advance'
             AND other.status NOT IN ('draft', 'cancelled')"#,
    )
    .bind(quote_id)
    .bind(invoice_id)
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;
    if billed.is_empty() && cancelled.is_empty() && existing_advances <= Decimal::ZERO {
        return Ok(false);
    }
    let lines: Value = advance.try_get("line_items")?;
    let unbilled = unbilled_quote_gross(&lines, &billed, &cancelled);
    let total: Decimal = advance.try_get("total_gross")?;
    Ok((existing_advances + total).round_cents() > unbilled)
}

async fn billed_quote_lines(
    conn: &mut PgConnection,
    quote_id: Uuid,
) -> Result<BTreeMap<usize, BilledQuoteLine>, sqlx::Error> {
    load_billed_quote_lines(conn, quote_id, None).await
}

/// The gross of the quote no invoice bills, cancelled services left out.
fn unbilled_quote_gross(
    lines: &Value,
    billed: &BTreeMap<usize, BilledQuoteLine>,
    cancelled: &[Uuid],
) -> Decimal {
    lines
        .as_array()
        .map(|lines| {
            lines
                .iter()
                .enumerate()
                .filter(|(_, line)| {
                    !line
                        .get("source_order_leistung_id")
                        .and_then(Value::as_str)
                        .and_then(|value| Uuid::parse_str(value).ok())
                        .is_some_and(|service_id| cancelled.contains(&service_id))
                })
                .map(|(line_index, line)| unbilled_line_gross(line, billed.get(&line_index)))
                .sum()
        })
        .unwrap_or(Decimal::ZERO)
}

/// Error code of an interim invoice refused because it bills what an unpaid
/// advance already asks for (QA 2026-11-01, Z1 N1).
pub(super) const INTERIM_OVER_OPEN_ADVANCE: &str = "interim_over_open_advance";

/// Whether an interim invoice, whose allocations are stored, leaves less of the
/// quote unbilled than released advances still ask for: the reverse of
/// [`advance_exceeds_unbilled_quote`]. Without this the patient owes both at
/// once. A paid advance asks for nothing: its money is credited into the
/// interim invoice by hand (doc 9.2). Overage on the invoice is outside the
/// quote and is not counted.
pub(super) async fn interim_exceeds_open_advance(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(interim) = sqlx::query(
        r#"SELECT quote.id AS quote_id, quote.order_id, quote.line_items,
                  quote_open_advance_rest(quote.id) AS open_rest
           FROM invoices interim
           JOIN quotes quote ON quote.id = interim.quote_id
           WHERE interim.id = $1
             AND EXISTS (SELECT 1 FROM invoice_order_line_allocations allocation
                         WHERE allocation.invoice_id = interim.id)"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };
    let open_rest: Decimal = interim.try_get("open_rest")?;
    if open_rest <= Decimal::ZERO {
        return Ok(false);
    }
    let billed = billed_quote_lines(conn, interim.try_get("quote_id")?).await?;
    let cancelled: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM order_leistungen WHERE order_id = $1 AND status = 'cancelled'",
    )
    .bind(interim.try_get::<Uuid, _>("order_id")?)
    .fetch_all(&mut *conn)
    .await?;
    let lines: Value = interim.try_get("line_items")?;
    Ok(open_rest.round_cents() > unbilled_quote_gross(&lines, &billed, &cancelled))
}

/// Error code of a release refused because the draft bills more of a service
/// than the order now holds.
pub(super) const BILLS_ABOVE_ACTUALS: &str = "invoice_bills_above_actual_services";

/// The services a draft would bill above their current quantity: an approved
/// report replaced the planned hours, or a completed appointment took a unit
/// of the block, after the draft was made (QA 2026-10-31, R3-1). A credited
/// invoice no longer bills its line (doc 3.3).
pub(super) async fn services_billed_above_actuals(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        r#"SELECT service.description
           FROM order_leistungen service
           WHERE service.status <> 'cancelled'
             -- A final invoice bills what staff set as actually delivered,
             -- above the order's record too (owner 2026-11-17: 3 h planned,
             -- 5 h actual is billable); the dialog allows it, so the release
             -- does not refuse it (QA 2026-11-19, B S2-1). Only a draft made
             -- before the delivery was recorded is stale and refused. A
             -- termination settlement keeps the check.
             AND NOT (
                 EXISTS (
                     SELECT 1 FROM invoices releasing
                     WHERE releasing.id = $1 AND releasing.invoice_type = 'final'
                       AND NOT EXISTS (
                           SELECT 1 FROM order_termination_settlements settlement
                           WHERE settlement.final_invoice_id = releasing.id
                       )
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM invoice_order_line_allocations own
                     WHERE own.invoice_id = $1
                       AND own.order_leistung_id = service.id
                       AND GREATEST(service.delivered_at, service.approved_at) > own.created_at
                 )
             )
             AND service.id IN (
                 SELECT allocation.order_leistung_id
                 FROM invoice_order_line_allocations allocation
                 WHERE allocation.invoice_id = $1
             )
             AND (
                 SELECT COALESCE(SUM(allocation.quantity), 0)
                 FROM invoice_order_line_allocations allocation
                 JOIN invoices invoice ON invoice.id = allocation.invoice_id
                 WHERE allocation.order_leistung_id = service.id
                   AND invoice.status <> 'cancelled'
                   AND invoice.invoice_type <> 'advance'
                   AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
             ) > round(service.quantity, 2)
           ORDER BY service.created_at, service.id"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await
}

/// Error code of a release refused because a pass-through line carries VAT.
pub(super) const PASSTHROUGH_WITH_VAT: &str = "invoice_passthrough_line_with_vat";

/// Descriptions of the draft's pass-through lines billed with VAT. A
/// durchlaufender Posten is billed at 0 %; the VAT of its purchase is not the
/// patient's (QA 2026-11-19, S1-1). A draft made before the fix is refused
/// instead of being numbered with 19 %.
pub(super) async fn passthrough_lines_with_vat(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        r#"SELECT COALESCE(line.value ->> 'description', '')
           FROM invoices invoice
           CROSS JOIN LATERAL jsonb_array_elements(
               CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                    THEN invoice.line_items ELSE '[]'::jsonb END
           ) AS line(value)
           WHERE invoice.id = $1
             AND line.value -> 'is_cost_passthrough' = 'true'::jsonb
             AND (
                 CASE WHEN BTRIM(line.value ->> 'vat_rate') ~ '^-?[0-9]+(\.[0-9]+)?$'
                      THEN BTRIM(line.value ->> 'vat_rate')::NUMERIC <> 0 ELSE FALSE END
                 OR CASE WHEN BTRIM(line.value ->> 'line_vat') ~ '^-?[0-9]+(\.[0-9]+)?$'
                      THEN BTRIM(line.value ->> 'line_vat')::NUMERIC <> 0 ELSE FALSE END
             )"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await
}

/// Whether GMED's Steuernummer or USt-IdNr. is set (`system_settings`
/// `agency_tax_number` / `agency_vat_id`). An invoice must name one of them
/// (§ 14 Abs. 4 Nr. 2 UStG) and the e-invoice cannot be built without it, so
/// a draft is not released while both are empty. Drafts stay possible.
pub(crate) async fn issuer_tax_registration_configured(
    conn: &mut PgConnection,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM system_settings
               WHERE key IN ('agency_tax_number', 'agency_vat_id')
                 AND NULLIF(BTRIM(value #>> '{}'), '') IS NOT NULL
           )"#,
    )
    .fetch_one(conn)
    .await
}

/// Refuses to issue a document while GMED's tax registration is missing:
/// the release check of invoices, also for credit notes, their reversals and
/// cancellation documents (QA D2-09), which print the issuer the same way.
pub(super) async fn ensure_issuer_tax_registration(
    conn: &mut PgConnection,
) -> Result<(), axum::response::Response> {
    match issuer_tax_registration_configured(conn).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(super::coded_err(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            ISSUER_TAX_REGISTRATION_MISSING,
            "GMED's tax number or VAT ID is missing; set it in the system settings before issuing invoices or correction documents",
            serde_json::json!({}),
        )),
        Err(error) => {
            tracing::error!(%error, "load issuer tax registration");
            Err(super::err(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to issue the document",
            ))
        }
    }
}

/// SQL for GMED's USt-IdNr. (`key` `vat_id`) or Steuernummer (`tax_number`)
/// as an issued document prints it: the snapshot taken when the document
/// (alias `document`, column `issuer_tax_snapshot`) was issued, whatever the
/// settings say later (QA D2-09); documents issued before snapshots existed
/// (2026-10-12) read the current setting.
pub(crate) fn issued_tax_registration_sql(document: &str, key: &str) -> String {
    let setting = match key {
        "vat_id" => "agency_vat_id",
        _ => "agency_tax_number",
    };
    format!(
        "CASE WHEN {document}.issuer_tax_snapshot IS NOT NULL \
              THEN NULLIF(BTRIM({document}.issuer_tax_snapshot ->> '{key}'), '') \
              ELSE (SELECT value #>> '{{}}' FROM system_settings WHERE key = '{setting}') END"
    )
}

/// A draft prepared from order or quote lines that still carry the former
/// English demo texts of the seeded catalogue ("Interpreter support") is
/// refreshed to the German catalogue texts right before it is released, so
/// the issued invoice, its archived PDF and its e-invoice print German. Only
/// an unreleased draft is touched; issued invoices keep what they printed.
/// Returns whether the draft changed.
pub(super) async fn refresh_draft_catalog_texts(
    conn: &mut PgConnection,
    invoice_id: uuid::Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(mut line_items) = sqlx::query_scalar::<_, serde_json::Value>(
        r#"SELECT line_items FROM invoices
           WHERE id = $1 AND status = 'draft' AND released_at IS NULL"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };
    if !crate::order_document_texts::germanize_legacy_catalog_lines(&mut line_items) {
        return Ok(false);
    }
    sqlx::query(
        r#"UPDATE invoices SET line_items = $2
           WHERE id = $1 AND status = 'draft' AND released_at IS NULL"#,
    )
    .bind(invoice_id)
    .bind(&line_items)
    .execute(&mut *conn)
    .await?;
    Ok(true)
}

/// `system_settings.invoice_payment_term_days`, else the default.
pub(super) async fn load_invoice_payment_term_days(
    conn: &mut PgConnection,
) -> Result<u64, sqlx::Error> {
    Ok(payment_term_days_from(
        sqlx::query_scalar::<_, String>(PAYMENT_TERM_DAYS_SQL)
            .fetch_optional(conn)
            .await?
            .as_deref(),
    ))
}

/// The stored payment term as text (a subquery, usable in a select list).
pub(crate) const PAYMENT_TERM_DAYS_SQL: &str =
    "SELECT value #>> '{}' FROM system_settings WHERE key = 'invoice_payment_term_days'";

/// The payment term a stored setting gives: 1 to 365 days, else the default.
pub(crate) fn payment_term_days_from(raw: Option<&str>) -> u64 {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|days| (1..=365).contains(days))
        .unwrap_or(DEFAULT_INVOICE_PAYMENT_TERM_DAYS)
}

/// The due date a released invoice carries: the requested one, else the one
/// prepared on the draft, else the invoice date plus the payment term. It may
/// not lie before the invoice date.
pub(super) fn release_due_date(
    invoice_date: NaiveDate,
    requested: Option<NaiveDate>,
    stored: Option<NaiveDate>,
    payment_term_days: u64,
) -> Result<NaiveDate, &'static str> {
    let due_date = requested.or(stored).unwrap_or_else(|| {
        invoice_date
            .checked_add_days(Days::new(payment_term_days))
            .unwrap_or(invoice_date)
    });
    if due_date < invoice_date {
        return Err("The due date must be on or after the invoice date");
    }
    Ok(due_date)
}

/// Takes the next invoice number inside the releasing transaction.
pub(super) async fn next_invoice_number(
    conn: &mut PgConnection,
    invoice_date: NaiveDate,
) -> Result<String, sqlx::Error> {
    let value: i64 = sqlx::query_scalar(
        r#"UPDATE invoice_number_counter
           SET last_value = last_value + 1
           WHERE singleton
           RETURNING last_value"#,
    )
    .fetch_one(conn)
    .await?;
    Ok(gen_invoice_number(invoice_date, value))
}

/// Number range of credit notes and their reversals (`CN-…`, `CNR-…`).
pub(super) const SERIES_CREDIT_NOTE: &str = "credit_note";
/// Number range of cancellation documents (`STORNO-…`).
pub(super) const SERIES_INVOICE_STORNO: &str = "invoice_storno";

/// Takes the next number of a correction document range inside the issuing
/// transaction. The counter row stays locked until the transaction ends, so a
/// failed issue rolls its number back and the range has no gaps (GoBD).
pub(super) async fn next_correction_number(
    conn: &mut PgConnection,
    series: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"UPDATE invoice_document_number_counters
           SET last_value = last_value + 1
           WHERE series = $1
           RETURNING last_value"#,
    )
    .bind(series)
    .fetch_one(conn)
    .await
}

/// `CN-2026-000042`, `CNR-2026-000043`: credit notes and their reversals
/// share one range.
pub(super) fn credit_note_number(prefix: &str, issued_on: NaiveDate, value: i64) -> String {
    format!("{prefix}-{}-{value:06}", issued_on.format("%Y"))
}

/// `STORNO-20260928-0001`, dated like the invoice numbers.
pub(super) fn storno_number(issued_on: NaiveDate, value: i64) -> String {
    format!("STORNO-{}-{value:04}", issued_on.format("%Y%m%d"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn due_date_defaults_to_the_payment_term_after_the_invoice_date() {
        assert_eq!(
            release_due_date(day("2026-09-27"), None, None, 14),
            Ok(day("2026-10-11"))
        );
        assert_eq!(
            release_due_date(day("2026-09-27"), None, Some(day("2026-10-01")), 14),
            Ok(day("2026-10-01"))
        );
        assert_eq!(
            release_due_date(
                day("2026-09-27"),
                Some(day("2026-09-27")),
                Some(day("2026-10-01")),
                14
            ),
            Ok(day("2026-09-27"))
        );
    }

    #[test]
    fn correction_document_numbers_keep_their_formats() {
        assert_eq!(
            credit_note_number("CN", day("2026-09-28"), 42),
            "CN-2026-000042"
        );
        assert_eq!(
            credit_note_number("CNR", day("2026-01-02"), 7),
            "CNR-2026-000007"
        );
        assert_eq!(storno_number(day("2026-09-28"), 1), "STORNO-20260928-0001");
    }

    #[test]
    fn issued_documents_read_the_tax_registration_of_their_issue() {
        let sql = issued_tax_registration_sql("credit", "tax_number");
        assert!(
            sql.contains("credit.issuer_tax_snapshot ->> 'tax_number'"),
            "{sql}"
        );
        assert!(sql.contains("key = 'agency_tax_number'"), "{sql}");
        assert!(sql.contains("value #>> '{}'"), "{sql}");
        let sql = issued_tax_registration_sql("i", "vat_id");
        assert!(sql.contains("i.issuer_tax_snapshot ->> 'vat_id'"), "{sql}");
        assert!(sql.contains("key = 'agency_vat_id'"), "{sql}");
    }

    #[test]
    fn due_date_before_the_invoice_date_is_refused() {
        assert!(release_due_date(day("2026-09-27"), Some(day("2026-09-26")), None, 14).is_err());
        // A draft prepared with a date that has passed by release needs a new one.
        assert!(release_due_date(day("2026-09-27"), None, Some(day("2026-09-20")), 14).is_err());
    }
}
