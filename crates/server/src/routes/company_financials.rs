use std::{collections::HashMap, str::FromStr};

use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use chrono::{Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/company-financial-position",
        get(get_company_financial_position),
    )
}

#[derive(Deserialize)]
struct CompanyFinancialQuery {
    from: Option<String>,
    to: Option<String>,
    currency: Option<String>,
    movement: Option<String>,
    search: Option<String>,
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn can_read_company_financials(role: Role) -> bool {
    role.can(Capability::CompanyFinanceView)
}

fn decimal_to_string(value: Decimal) -> String {
    crate::money::money_string(value)
}

fn calculated_net_position(
    patient_receivables: Decimal,
    payer_receivables: Decimal,
    patient_credits: Decimal,
    payer_credits: Decimal,
    provider_payables: Decimal,
) -> Decimal {
    (patient_receivables + payer_receivables - patient_credits - payer_credits - provider_payables)
        .round_cents()
}

/// Intrinsic cash side of a non-credit-transfer accounting entry.
/// Mirrors `entry.direction = 'income' AND entry.entry_kind <> 'invoice_refund'`
/// in `cash_summary` / `cash_movements`, so reversals net against their own side.
#[cfg(test)]
fn is_cash_inflow_side(direction: &str, entry_kind: &str) -> bool {
    direction == "income" && entry_kind != "invoice_refund"
}

#[derive(Default)]
struct ProviderPositionAccumulator {
    provider_id: Option<Uuid>,
    provider_name: Option<String>,
    invoice_total_gross: Decimal,
    company_paid_gross: Decimal,
    payable_remaining_gross: Decimal,
    expected_remaining_gross: Decimal,
    in_review_remaining_gross: Decimal,
    invoice_count: i64,
    open_invoice_count: i64,
    in_review_invoice_count: i64,
    partial_invoice_count: i64,
    settled_invoice_count: i64,
    latest_payment_on: Option<NaiveDate>,
}

/// The statuses of a supplier invoice that is a debt to the supplier: only an
/// approved one and its later states count as payable (owner 2026-12-09, QA
/// T5-39). One still in review («На проверке», `received`) is not.
const PAYABLE_PROVIDER_INVOICE_STATUSES: [&str; 3] = ["approved", "overdue", "paid"];

/// How an open supplier invoice counts in the company position: settled,
/// expected (no invoice yet), in review (received, not approved) or payable.
fn provider_liability_kind(status: &str, remaining_gross: Decimal) -> &'static str {
    if remaining_gross <= Decimal::ZERO {
        "settled"
    } else if status == "expected" {
        "expected"
    } else if PAYABLE_PROVIDER_INVOICE_STATUSES.contains(&status) {
        "payable"
    } else {
        "in_review"
    }
}

fn provider_position_key(id: Option<Uuid>, name: Option<&str>) -> (Option<Uuid>, Option<String>) {
    // An invoice can identify its supplier without a link to the providers
    // registry. Keep those named suppliers separate from genuinely unknown ones.
    let name = if id.is_some() {
        None
    } else {
        name.map(|value| {
            value
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .filter(|value| !value.is_empty())
    };
    (id, name)
}

fn parse_date(value: Option<&str>, field: &str) -> Result<Option<NaiveDate>, String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .map_err(|_| format!("Invalid {field}; expected YYYY-MM-DD"))
        })
        .transpose()
}

fn parse_currency(value: Option<&str>) -> Result<Option<String>, String> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let currency = value.to_uppercase();
    if currency.len() != 3
        || !currency
            .chars()
            .all(|character| character.is_ascii_uppercase())
    {
        return Err("Invalid currency; expected a three-letter ISO code".to_string());
    }
    Ok(Some(currency))
}

fn parse_movement(value: Option<&str>) -> Result<String, String> {
    let movement = value.unwrap_or("all").trim().to_lowercase();
    if matches!(movement.as_str(), "all" | "inflow" | "outflow") {
        Ok(movement)
    } else {
        Err("Invalid movement filter".to_string())
    }
}

fn parse_search(value: Option<&str>) -> Result<Option<String>, String> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > 100 {
        return Err("Search is too long".to_string());
    }
    Ok(Some(format!("%{value}%")))
}

/// The per-patient position the company finance page lists. The same SQL
/// feeds [`open_patient_receivables`], so the company finance page, the CEO
/// dashboard and the billing dashboard show one receivables figure.
///
/// An open invoice a third party (Kostenübernehmer) pays is that payer's
/// debt, not the patient's (owner 2026-11-12 #7, QA D-03): `payer_due`, kept
/// out of the patient's balance and listed as «Долг плательщиков».
fn patient_positions_sql() -> String {
    PATIENT_POSITIONS_SQL
        .replace(
            "{THIRD_PARTY_PAYER}",
            super::patient_financials::THIRD_PARTY_PAYER,
        )
        .replace(
            "{INVOICE_RECIPIENT_VALUE}",
            super::patient_financials::INVOICE_RECIPIENT_VALUE,
        )
}

const PATIENT_POSITIONS_SQL: &str = r#"WITH source_allocations AS (
               SELECT allocation.advance_invoice_id,
                      COALESCE(SUM(allocation.amount_gross), 0) AS allocated
               FROM invoice_prepayment_allocations allocation
               GROUP BY allocation.advance_invoice_id
           ), invoice_positions AS (
               SELECT invoice.patient_id,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type <> 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                               AND payer.third_party
                                  THEN GREATEST(
                                      invoice.total_gross
                                          - invoice.credited_amount
                                          - invoice.paid_amount
                                          - invoice.prepayment_applied_amount,
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS payer_due,
                      STRING_AGG(DISTINCT rcpt.value ->> 'name', ', ') FILTER (
                          WHERE invoice.invoice_type <> 'advance'
                            AND invoice.status NOT IN ('draft', 'cancelled')
                            AND payer.third_party
                            AND invoice.total_gross - invoice.credited_amount
                                - invoice.paid_amount - invoice.prepayment_applied_amount > 0
                      ) AS payer_names,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type <> 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                               AND NOT payer.third_party
                                  THEN GREATEST(
                                      invoice.total_gross
                                          - invoice.credited_amount
                                          - invoice.paid_amount
                                          - invoice.prepayment_applied_amount,
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS invoice_due,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type = 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                               AND NOT payer.third_party
                                  THEN GREATEST(
                                      LEAST(
                                          invoice.paid_amount,
                                          GREATEST(invoice.total_gross - invoice.credited_amount, 0)
                                      ) - COALESCE(source.allocated, 0),
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS available_prepayment,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type = 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                               AND payer.third_party
                                  THEN GREATEST(
                                      LEAST(
                                          invoice.paid_amount,
                                          GREATEST(invoice.total_gross - invoice.credited_amount, 0)
                                      ) - COALESCE(source.allocated, 0),
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS payer_available_prepayment,
                      COALESCE(SUM(CASE WHEN invoice.status NOT IN ('draft', 'cancelled')
                                         AND NOT payer.third_party
                          THEN GREATEST(invoice.paid_amount + invoice.prepayment_applied_amount
                              - (invoice.total_gross - invoice.credited_amount), 0)
                          ELSE 0 END), 0) AS invoice_cash_credit,
                      COALESCE(SUM(CASE WHEN invoice.status NOT IN ('draft', 'cancelled')
                                         AND payer.third_party
                          THEN GREATEST(invoice.paid_amount + invoice.prepayment_applied_amount
                              - (invoice.total_gross - invoice.credited_amount), 0)
                          ELSE 0 END), 0) AS payer_cash_credit,
                      COUNT(*) FILTER (
                          WHERE invoice.invoice_type <> 'advance'
                            AND invoice.status NOT IN ('draft', 'cancelled')
                      )::bigint AS released_invoice_count
               FROM invoices invoice
               LEFT JOIN source_allocations source
                 ON source.advance_invoice_id = invoice.id
               LEFT JOIN orders ON orders.id = invoice.order_id
               CROSS JOIN LATERAL (SELECT {INVOICE_RECIPIENT_VALUE} AS value) rcpt
               CROSS JOIN LATERAL (SELECT {THIRD_PARTY_PAYER} AS third_party) payer
               WHERE UPPER(invoice.currency) = $1
                 AND invoice.patient_id IS NOT NULL
               GROUP BY invoice.patient_id
           ), external_allocations AS (
               SELECT allocation.external_invoice_id,
                      COALESCE(SUM(allocation.amount_gross), 0) AS allocated
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN invoices target ON target.id = allocation.patient_invoice_id
               WHERE allocation.reversed_at IS NULL
                 AND target.status NOT IN ('draft', 'cancelled')
               GROUP BY allocation.external_invoice_id
           ), external_positions AS (
               -- Patient receivable per the view: a supplier invoice that a
               -- billed order service covers is GMED's cost, not a claim.
               SELECT external.patient_id,
                      COALESCE(SUM(GREATEST(
                          receivable.patient_receivable_gross - COALESCE(allocation.allocated, 0),
                          0
                      )), 0) AS external_receivable
               FROM external_invoices external
               JOIN external_invoice_receivable_balances receivable
                 ON receivable.external_invoice_id = external.id
               LEFT JOIN external_allocations allocation
                 ON allocation.external_invoice_id = external.id
               WHERE external.status <> 'cancelled'
                 AND receivable.patient_receivable_gross > 0
                 AND UPPER(external.currency) = $1
               GROUP BY external.patient_id
           ), manual_positions AS (
               SELECT adjustment.patient_id,
                      COALESCE(SUM(
                          CASE
                              WHEN adjustment.direction = 'debit' THEN adjustment.amount
                              ELSE -adjustment.amount
                          END
                      ), 0) AS manual_balance
               FROM patient_balance_adjustments adjustment
               WHERE adjustment.currency = $1
               GROUP BY adjustment.patient_id
           ), scoped_patients AS (
               SELECT patient_id FROM invoice_positions
               UNION
               SELECT patient_id FROM external_positions
               UNION
               SELECT patient_id FROM manual_positions
           )
           SELECT patient.id, patient.patient_id AS patient_pid,
                  patient.first_name, patient.last_name, patient.is_active,
                  COALESCE(invoice.invoice_due, 0) AS invoice_due,
                  COALESCE(invoice.payer_due, 0) AS payer_due,
                  invoice.payer_names,
                  COALESCE(invoice.available_prepayment, 0) AS available_prepayment,
                  COALESCE(invoice.payer_available_prepayment, 0) AS payer_available_prepayment,
                  COALESCE(invoice.invoice_cash_credit, 0) AS invoice_cash_credit,
                  COALESCE(invoice.payer_cash_credit, 0) AS payer_cash_credit,
                  COALESCE(invoice.released_invoice_count, 0) AS released_invoice_count,
                  COALESCE(external.external_receivable, 0) AS external_receivable,
                  COALESCE(manual.manual_balance, 0) AS manual_balance
           FROM scoped_patients scoped
           JOIN patients patient ON patient.id = scoped.patient_id
           LEFT JOIN invoice_positions invoice ON invoice.patient_id = patient.id
           LEFT JOIN external_positions external ON external.patient_id = patient.id
           LEFT JOIN manual_positions manual ON manual.patient_id = patient.id"#;

/// One patient's balance with GMED: open released invoices (interim, final,
/// termination) after credit notes, payments and applied advances, plus
/// GMED-paid client costs not billed yet and manual adjustments, less paid
/// advances not applied yet and invoice overpayments. Positive is a debt.
struct PatientBalance {
    invoice_due: Decimal,
    /// Open on invoices a third party pays: the payer's debt, not in
    /// `calculated_balance`.
    payer_due: Decimal,
    /// Unallocated advances and overpayments from third-party payers: GMED's
    /// liability back to the payer, kept out of the patient's own balance.
    payer_credits: Decimal,
    available_prepayment: Decimal,
    external_receivable: Decimal,
    manual_balance: Decimal,
    invoice_cash_credit: Decimal,
    calculated_balance: Decimal,
    reconciliation_required: bool,
}

impl PatientBalance {
    fn from_row(row: &sqlx::postgres::PgRow) -> Self {
        let amount = |column: &str| row.try_get::<Decimal, _>(column).unwrap_or(Decimal::ZERO);
        let invoice_due = amount("invoice_due");
        let payer_due = amount("payer_due");
        let payer_credits =
            (amount("payer_available_prepayment") + amount("payer_cash_credit")).round_cents();
        let available_prepayment = amount("available_prepayment");
        let external_receivable = amount("external_receivable");
        let manual_balance = amount("manual_balance");
        let invoice_cash_credit = amount("invoice_cash_credit");
        let released_invoice_count = row.try_get::<i64, _>("released_invoice_count").unwrap_or(0);
        let calculated_balance = (invoice_due + external_receivable + manual_balance
            - available_prepayment
            - invoice_cash_credit)
            .round_cents();
        Self {
            invoice_due,
            payer_due,
            payer_credits,
            available_prepayment,
            external_receivable,
            manual_balance,
            invoice_cash_credit,
            calculated_balance,
            reconciliation_required: external_receivable > Decimal::ZERO
                && released_invoice_count > 0,
        }
    }
}

/// Open patient receivables (offene Patientenforderungen): the sum of the
/// positive patient balances ([`PatientBalance`]) plus what third-party
/// payers owe. The one definition behind "Долг пациентов" + "Долг
/// плательщиков" on the company finance page, the CEO dashboard and the
/// billing dashboard's "Дебиторка" (docs/architecture/company-finance-figures_ua.md).
/// Unpaid advance invoices are payment requests, not receivables: no service
/// was rendered yet and they are booked when paid; see
/// [`open_advance_requests`].
fn counterparty_positions_sql() -> &'static str {
    r#"WITH resolved AS (
           SELECT invoice.id,
                  invoice.status,
                  invoice.total_gross,
                  invoice.credited_amount,
                  invoice.paid_amount,
                  invoice.prepayment_applied_amount,
                  COALESCE(invoice.recipient_snapshot, invoice_recipient_resolve(
                      invoice.patient_id, invoice.payer_patient_id, invoice.payer_patient_relation_id,
                      invoice.payer_contact_name, invoice.payer_contact_email,
                      invoice.payer_address_street, invoice.payer_address_zip, invoice.payer_address_city,
                      invoice.payer_address_country, invoice.payer_address_supplement,
                      invoice.recipient_provider_id, invoice.recipient_provider_doctor_id,
                      invoice.recipient_entity_type, invoice.recipient_entity_id,
                      invoice.payer_vat_id, invoice.payer_tax_number, invoice.payer_buyer_reference
                  )) AS recipient
           FROM invoices invoice
           WHERE invoice.patient_id IS NULL
             AND invoice.status NOT IN ('draft', 'cancelled')
             AND UPPER(invoice.currency) = $1
       )
       SELECT COALESCE(invoice_recipient_identity(recipient), 'invoice:' || id::text) AS recipient_identity,
              MAX(recipient ->> 'name') AS recipient_name,
              MAX(recipient ->> 'kind') AS recipient_kind,
              MAX(recipient ->> 'entity_type') AS entity_type,
              MAX(recipient ->> 'entity_id') AS entity_id,
              MAX(recipient ->> 'provider_id') AS provider_id,
              MAX(recipient ->> 'provider_doctor_id') AS provider_doctor_id,
              COALESCE(SUM(GREATEST(
                  total_gross - credited_amount - paid_amount - prepayment_applied_amount,
                  0
              )), 0) AS invoice_due,
              COALESCE(SUM(CASE
                  WHEN status = 'overdue' THEN GREATEST(
                      total_gross - credited_amount - paid_amount - prepayment_applied_amount,
                      0
                  )
                  ELSE 0
              END), 0) AS overdue_due,
              COALESCE(SUM(GREATEST(
                  paid_amount + prepayment_applied_amount - (total_gross - credited_amount),
                  0
              )), 0) AS invoice_cash_credit,
              COUNT(*)::bigint AS released_invoice_count
       FROM resolved
       GROUP BY COALESCE(invoice_recipient_identity(recipient), 'invoice:' || id::text)"#
}

pub(crate) async fn open_patient_receivables(
    db: &sqlx::PgPool,
    currency: &str,
) -> Result<Decimal, sqlx::Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&patient_positions_sql()))
        .bind(currency)
        .fetch_all(db)
        .await?;
    let patient_and_payer = rows
        .iter()
        .map(PatientBalance::from_row)
        .map(|balance| balance.calculated_balance.max(Decimal::ZERO) + balance.payer_due)
        .sum::<Decimal>();
    let counterparty_rows = sqlx::query(counterparty_positions_sql())
        .bind(currency)
        .fetch_all(db)
        .await?;
    let counterparty = counterparty_rows
        .iter()
        .map(|row| {
            let due = row
                .try_get::<Decimal, _>("invoice_due")
                .unwrap_or(Decimal::ZERO);
            let credit = row
                .try_get::<Decimal, _>("invoice_cash_credit")
                .unwrap_or(Decimal::ZERO);
            (due - credit).max(Decimal::ZERO)
        })
        .sum::<Decimal>();
    Ok((patient_and_payer + counterparty).round_cents())
}

/// Open amounts of released advance invoices (Anzahlungsanforderungen),
/// shown next to the receivables and never added to them.
pub(crate) async fn open_advance_requests(
    db: &sqlx::PgPool,
    currency: &str,
) -> Result<Decimal, sqlx::Error> {
    let value = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(GREATEST(
                      invoice.total_gross - invoice.credited_amount - invoice.paid_amount,
                      0
                  )), 0)
           FROM invoices invoice
           WHERE invoice.invoice_type = 'advance'
             AND invoice.status IN ('sent', 'partially_paid', 'overdue')
             AND UPPER(invoice.currency) = $1"#,
    )
    .bind(currency)
    .fetch_one(db)
    .await?;
    Ok(value.round_cents())
}

async fn get_company_financial_position(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<CompanyFinancialQuery>,
) -> axum::response::Response {
    if !can_read_company_financials(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let today = crate::app_time::today();
    let default_from = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today);
    let from = match parse_date(query.from.as_deref(), "from") {
        Ok(value) => value.unwrap_or(default_from),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let to = match parse_date(query.to.as_deref(), "to") {
        Ok(value) => value.unwrap_or(today),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    if from > to {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "from cannot be later than to",
        );
    }
    let requested_currency = match parse_currency(query.currency.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let movement = match parse_movement(query.movement.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let search = match parse_search(query.search.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    // Explicit patient deny rules (security review F-177): the company
    // totals stay whole (accounting truth), but a denied patient's row leaves
    // the patient list and the patient's identity is blanked on the
    // liabilities and cash movements, before their search and LIMIT.
    let view_rules =
        match crate::routes::patients::load_patient_view_rule_scope(&state, &auth).await {
            Ok(rules) => rules,
            Err(response) => return response,
        };
    let patient_shown = view_rules.not_denied_sql("patient.id");

    let mut available_currencies = match sqlx::query_scalar::<_, String>(
        r#"SELECT DISTINCT currency
           FROM (
               SELECT UPPER(TRIM(invoice.currency)) AS currency
               FROM invoices invoice
               WHERE invoice.status <> 'cancelled'
               UNION ALL
               SELECT UPPER(TRIM(external.currency))
               FROM external_invoices external
               WHERE external.status <> 'cancelled'
               UNION ALL
               SELECT UPPER(TRIM(adjustment.currency))
               FROM patient_balance_adjustments adjustment
               UNION ALL
               SELECT UPPER(TRIM(entry.currency))
               FROM accounting_entries entry
           ) currencies
           WHERE currency ~ '^[A-Z]{3}$'
           ORDER BY currency"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "load company financial currencies");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load company financial position",
            );
        }
    };
    let currency = requested_currency.unwrap_or_else(|| {
        if available_currencies.iter().any(|value| value == "EUR") {
            "EUR".to_string()
        } else {
            available_currencies
                .first()
                .cloned()
                .unwrap_or_else(|| "EUR".to_string())
        }
    });
    if !available_currencies.iter().any(|value| value == &currency) {
        available_currencies.push(currency.clone());
        available_currencies.sort();
    }

    let patient_rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&patient_positions_sql()))
        .bind(&currency)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, currency = %currency, "load company patient positions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load company financial position",
            );
        }
    };

    let mut patient_receivables = Decimal::ZERO;
    let mut payer_receivables = Decimal::ZERO;
    let mut patient_credits = Decimal::ZERO;
    let mut payer_credits = Decimal::ZERO;
    let mut unreconciled_external_receivables = Decimal::ZERO;
    let mut reconciliation_count = 0_u64;
    let mut patient_positions = Vec::new();
    for row in patient_rows {
        let PatientBalance {
            invoice_due,
            payer_due,
            payer_credits: row_payer_credits,
            available_prepayment,
            external_receivable,
            manual_balance,
            invoice_cash_credit,
            calculated_balance,
            reconciliation_required,
        } = PatientBalance::from_row(&row);
        if calculated_balance > Decimal::ZERO {
            patient_receivables += calculated_balance;
        } else if calculated_balance < Decimal::ZERO {
            patient_credits += -calculated_balance;
        }
        payer_receivables += payer_due;
        payer_credits += row_payer_credits;
        if reconciliation_required {
            reconciliation_count += 1;
            unreconciled_external_receivables += external_receivable;
        }
        if calculated_balance == Decimal::ZERO
            && payer_due == Decimal::ZERO
            && row_payer_credits == Decimal::ZERO
            && !reconciliation_required
        {
            continue;
        }
        if row
            .try_get::<Uuid, _>("id")
            .is_ok_and(|patient_id| view_rules.decision(patient_id) == Some(false))
        {
            continue;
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
        patient_positions.push(json!({
            "patient_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
            "patient_name": patient_name,
            "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
            "invoice_due": decimal_to_string(invoice_due),
            "payer_due": decimal_to_string(payer_due),
            "payer_credits": decimal_to_string(row_payer_credits),
            "payer_names": row.try_get::<Option<String>, _>("payer_names").unwrap_or_default(),
            "external_receivable": decimal_to_string(external_receivable),
            "manual_balance": decimal_to_string(manual_balance),
            "available_prepayment": decimal_to_string(available_prepayment),
            "invoice_cash_credit": decimal_to_string(invoice_cash_credit),
            "calculated_balance": decimal_to_string(calculated_balance),
            "balance_side": if calculated_balance > Decimal::ZERO {
                "debit"
            } else if calculated_balance < Decimal::ZERO {
                "credit"
            } else {
                "settled"
            },
            "reconciliation_required": reconciliation_required,
        }));
    }
    patient_positions.sort_by(|left, right| {
        let left_value = left
            .get("calculated_balance")
            .and_then(Value::as_str)
            .and_then(|value| Decimal::from_str(value).ok())
            .unwrap_or(Decimal::ZERO)
            .abs();
        let right_value = right
            .get("calculated_balance")
            .and_then(Value::as_str)
            .and_then(|value| Decimal::from_str(value).ok())
            .unwrap_or(Decimal::ZERO)
            .abs();
        right_value.cmp(&left_value)
    });

    let counterparty_rows = match sqlx::query(counterparty_positions_sql())
        .bind(&currency)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, currency = %currency, "load company counterparty positions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load company financial position",
            );
        }
    };
    let mut counterparty_receivables = Decimal::ZERO;
    let mut counterparty_credits = Decimal::ZERO;
    let mut counterparty_overdue = Decimal::ZERO;
    let mut counterparty_balances = Vec::new();
    for row in counterparty_rows {
        let invoice_due = row
            .try_get::<Decimal, _>("invoice_due")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let overdue_due = row
            .try_get::<Decimal, _>("overdue_due")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let invoice_cash_credit = row
            .try_get::<Decimal, _>("invoice_cash_credit")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let calculated_balance = (invoice_due - invoice_cash_credit).round_cents();
        if calculated_balance > Decimal::ZERO {
            counterparty_receivables += calculated_balance;
        } else if calculated_balance < Decimal::ZERO {
            counterparty_credits += -calculated_balance;
        }
        counterparty_overdue += overdue_due;
        if invoice_due == Decimal::ZERO && invoice_cash_credit == Decimal::ZERO {
            continue;
        }
        counterparty_balances.push(json!({
            "recipient_identity": row.try_get::<String, _>("recipient_identity").unwrap_or_default(),
            "recipient_name": row.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
            "recipient_kind": row.try_get::<Option<String>, _>("recipient_kind").unwrap_or_default(),
            "entity_type": row.try_get::<Option<String>, _>("entity_type").unwrap_or_default(),
            "entity_id": row.try_get::<Option<String>, _>("entity_id").unwrap_or_default(),
            "provider_id": row.try_get::<Option<String>, _>("provider_id").unwrap_or_default(),
            "provider_doctor_id": row.try_get::<Option<String>, _>("provider_doctor_id").unwrap_or_default(),
            "invoice_due": decimal_to_string(invoice_due),
            "overdue_due": decimal_to_string(overdue_due),
            "invoice_cash_credit": decimal_to_string(invoice_cash_credit),
            "calculated_balance": decimal_to_string(calculated_balance),
            "released_invoice_count": row.try_get::<i64, _>("released_invoice_count").unwrap_or(0),
            "balance_side": if calculated_balance > Decimal::ZERO {
                "debit"
            } else if calculated_balance < Decimal::ZERO {
                "credit"
            } else {
                "settled"
            },
        }));
    }
    counterparty_balances.sort_by(|left, right| {
        let left_value = left
            .get("calculated_balance")
            .and_then(Value::as_str)
            .and_then(|value| Decimal::from_str(value).ok())
            .unwrap_or(Decimal::ZERO)
            .abs();
        let right_value = right
            .get("calculated_balance")
            .and_then(Value::as_str)
            .and_then(|value| Decimal::from_str(value).ok())
            .unwrap_or(Decimal::ZERO)
            .abs();
        right_value.cmp(&left_value)
    });

    let provider_rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT external.id, external.external_invoice_number,
                  CASE WHEN {patient_shown} THEN source_document.id END AS source_document_id,
                  CASE WHEN {patient_shown}
                       THEN COALESCE(NULLIF(BTRIM(source_document.original_filename), ''), source_document.auto_name)
                  END AS source_document_name,
                  external.invoice_date, external.due_date, external.status,
                  external.paid_by, external.amount_gross, external.updated_at,
                  settlement.company_paid_gross,
                  settlement.remaining_provider_liability_gross,
                  settlement.settlement_status, settlement.latest_payment_on,
                  settlement.payment_count, external.order_id,
                  orders.order_number,
                  CASE WHEN {patient_shown} THEN external.patient_id END AS patient_id,
                  CASE WHEN {patient_shown} THEN patient.patient_id END AS patient_pid,
                  CASE WHEN {patient_shown} THEN patient.first_name END AS first_name,
                  CASE WHEN {patient_shown} THEN patient.last_name END AS last_name,
                  provider.id AS provider_id,
                  COALESCE(NULLIF(BTRIM(provider.name), ''), NULLIF(BTRIM(external.supplier_name), '')) AS provider_name
           FROM external_invoices external
           LEFT JOIN documents source_document
             ON source_document.id = external.source_document_id
            AND source_document.file_deleted_at IS NULL
           LEFT JOIN orders ON orders.id = external.order_id
           LEFT JOIN patients patient ON patient.id = external.patient_id
           JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           LEFT JOIN providers provider ON provider.id = external.provider_id
           WHERE external.status <> 'cancelled'
             AND external.paid_by <> 'patient'
             AND external.amount_gross > 0
             AND UPPER(external.currency) = $1
           ORDER BY external.due_date NULLS LAST, external.created_at DESC"#
    )))
    .bind(&currency)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, currency = %currency, "load company provider liabilities");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load company financial position",
            );
        }
    };
    let mut provider_payables = Decimal::ZERO;
    let mut expected_provider_costs = Decimal::ZERO;
    let mut provider_in_review = Decimal::ZERO;
    let mut provider_liabilities = Vec::with_capacity(provider_rows.len());
    let mut provider_position_map = HashMap::<_, ProviderPositionAccumulator>::new();
    for row in provider_rows {
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let amount_gross = row
            .try_get::<Decimal, _>("amount_gross")
            .unwrap_or(Decimal::ZERO);
        let company_paid_gross = row
            .try_get::<Decimal, _>("company_paid_gross")
            .unwrap_or(Decimal::ZERO);
        let remaining_gross = row
            .try_get::<Decimal, _>("remaining_provider_liability_gross")
            .unwrap_or(Decimal::ZERO);
        let settlement_status = row
            .try_get::<String, _>("settlement_status")
            .unwrap_or_default();
        let latest_payment_on = row
            .try_get::<Option<NaiveDate>, _>("latest_payment_on")
            .unwrap_or_default();
        let provider_id = row
            .try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default();
        let provider_name = row
            .try_get::<Option<String>, _>("provider_name")
            .unwrap_or_default();
        let liability_kind = provider_liability_kind(&status, remaining_gross);
        match liability_kind {
            "expected" => expected_provider_costs += remaining_gross,
            "in_review" => provider_in_review += remaining_gross,
            "payable" => provider_payables += remaining_gross,
            _ => {}
        }
        let position = provider_position_map
            .entry(provider_position_key(provider_id, provider_name.as_deref()))
            .or_insert_with(|| ProviderPositionAccumulator {
                provider_id,
                provider_name: provider_name.clone(),
                ..ProviderPositionAccumulator::default()
            });
        position.invoice_total_gross += amount_gross;
        position.company_paid_gross += company_paid_gross;
        position.invoice_count += 1;
        if liability_kind == "payable" {
            position.payable_remaining_gross += remaining_gross;
            position.open_invoice_count += 1;
        } else if liability_kind == "expected" {
            position.expected_remaining_gross += remaining_gross;
        } else if liability_kind == "in_review" {
            position.in_review_remaining_gross += remaining_gross;
            position.in_review_invoice_count += 1;
        } else {
            position.settled_invoice_count += 1;
        }
        if settlement_status == "partial" {
            position.partial_invoice_count += 1;
        }
        if latest_payment_on > position.latest_payment_on {
            position.latest_payment_on = latest_payment_on;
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
        provider_liabilities.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "external_invoice_number": row.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
            "source_document_id": row.try_get::<Option<Uuid>, _>("source_document_id").unwrap_or_default(),
            "source_document_name": row.try_get::<Option<String>, _>("source_document_name").unwrap_or_default(),
            "invoice_date": row.try_get::<Option<NaiveDate>, _>("invoice_date").unwrap_or_default().map(|value| value.to_string()),
            "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
            "status": status,
            "paid_by": row.try_get::<String, _>("paid_by").unwrap_or_default(),
            "liability_kind": liability_kind,
            "amount_gross": decimal_to_string(amount_gross),
            "company_paid_gross": decimal_to_string(company_paid_gross),
            "remaining_gross": decimal_to_string(remaining_gross),
            "settlement_status": settlement_status,
            "latest_payment_on": latest_payment_on.map(|value| value.to_string()),
            "payment_count": row.try_get::<i64, _>("payment_count").unwrap_or(0),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
            "patient_name": patient_name,
            "provider_id": provider_id,
            "provider_name": provider_name,
            "updated_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("updated_at")
                .unwrap_or_default()
                .map(|value| value.to_rfc3339()),
        }));
    }
    let mut provider_positions = provider_position_map
        .into_values()
        .map(|position| {
            json!({
                "provider_id": position.provider_id,
                "provider_name": position.provider_name,
                "invoice_total_gross": decimal_to_string(position.invoice_total_gross),
                "company_paid_gross": decimal_to_string(position.company_paid_gross),
                "payable_remaining_gross": decimal_to_string(position.payable_remaining_gross),
                "expected_remaining_gross": decimal_to_string(position.expected_remaining_gross),
                "in_review_remaining_gross": decimal_to_string(position.in_review_remaining_gross),
                "invoice_count": position.invoice_count,
                "open_invoice_count": position.open_invoice_count,
                "in_review_invoice_count": position.in_review_invoice_count,
                "partial_invoice_count": position.partial_invoice_count,
                "settled_invoice_count": position.settled_invoice_count,
                "latest_payment_on": position.latest_payment_on.map(|value| value.to_string()),
            })
        })
        .collect::<Vec<_>>();
    provider_positions.sort_by(|left, right| {
        let left_value = left
            .get("payable_remaining_gross")
            .and_then(Value::as_str)
            .and_then(|value| Decimal::from_str(value).ok())
            .unwrap_or(Decimal::ZERO);
        let right_value = right
            .get("payable_remaining_gross")
            .and_then(Value::as_str)
            .and_then(|value| Decimal::from_str(value).ok())
            .unwrap_or(Decimal::ZERO);
        right_value.cmp(&left_value)
    });

    // A credit transfer (an overpayment moved to another invoice) books a
    // refund leg and a payment leg without any money moving: it is not a
    // cash movement and stays out of the receipts, payouts and the movement
    // list; it is reported separately as a non-cash offset.
    // Reversals keep their original direction with a negated amount_gross, so
    // each non-cash-excluded entry belongs to one intrinsic side:
    //   - inflow side: `direction = 'income' AND entry_kind <> 'invoice_refund'`
    //     (payment receipts and payment reversals net against `cash_inflow`),
    //   - outflow side: `direction <> 'income' OR entry_kind = 'invoice_refund'`
    //     (refunds, provider payouts and their reversals net against `cash_outflow`).
    let cash_summary = match sqlx::query(
        r#"WITH movements AS (
               SELECT CASE
                          WHEN entry.direction = 'income' THEN entry.amount_gross
                          ELSE -entry.amount_gross
                      END AS signed_amount,
                      (entry.direction = 'income' AND entry.entry_kind <> 'invoice_refund')
                          AS is_inflow_side,
                      COALESCE(entry.metadata ->> 'payment_method', '') = 'credit_transfer'
                          AS non_cash,
                      entry.entry_kind
               FROM accounting_entries entry
               WHERE entry.entry_date >= $1
                 AND entry.entry_date <= $2
                 AND UPPER(entry.currency) = $3
           )
           SELECT COALESCE(SUM(signed_amount) FILTER (WHERE NOT non_cash AND is_inflow_side), 0)
                      AS cash_inflow,
                  COALESCE(SUM(-signed_amount) FILTER (WHERE NOT non_cash AND NOT is_inflow_side), 0)
                      AS cash_outflow,
                  COALESCE(SUM(signed_amount) FILTER (WHERE NOT non_cash), 0) AS net_cash_flow,
                  -- The payment legs net of their reversals: the amount moved
                  -- between invoices in the period.
                  COALESCE(SUM(signed_amount) FILTER (
                      WHERE non_cash AND entry_kind = 'invoice_payment'
                  ), 0) AS non_cash_offsets
           FROM movements"#,
    )
    .bind(from)
    .bind(to)
    .bind(&currency)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, currency = %currency, "load company cash summary");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load company financial position",
            );
        }
    };
    let cash_inflow = cash_summary
        .try_get::<Decimal, _>("cash_inflow")
        .unwrap_or(Decimal::ZERO);
    let cash_outflow = cash_summary
        .try_get::<Decimal, _>("cash_outflow")
        .unwrap_or(Decimal::ZERO);
    let net_cash_flow = cash_summary
        .try_get::<Decimal, _>("net_cash_flow")
        .unwrap_or(Decimal::ZERO);
    let non_cash_offsets = cash_summary
        .try_get::<Decimal, _>("non_cash_offsets")
        .unwrap_or(Decimal::ZERO);

    let cash_rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH movements AS (
               SELECT entry.id, entry.entry_date, entry.category, entry.description,
                      entry.amount_net, entry.amount_vat, entry.amount_gross,
                      CASE
                          WHEN entry.direction = 'income' THEN entry.amount_gross
                          ELSE -entry.amount_gross
                      END AS signed_amount,
                      (entry.direction = 'income' AND entry.entry_kind <> 'invoice_refund')
                          AS is_inflow_side,
                      invoice.id AS invoice_id, invoice.invoice_number,
                       external.id AS external_invoice_id,
                       external.external_invoice_number,
                       orders.id AS order_id, orders.order_number,
                       CASE WHEN {patient_shown} THEN patient.id END AS patient_id,
                       CASE WHEN {patient_shown} THEN patient.patient_id END AS patient_pid,
                       CASE WHEN {patient_shown} THEN patient.first_name END AS first_name,
                       CASE WHEN {patient_shown} THEN patient.last_name END AS last_name,
                       financial_account.id AS financial_account_id,
                       financial_account.name AS financial_account_name
               FROM accounting_entries entry
               LEFT JOIN invoices invoice ON invoice.id = entry.source_invoice_id
               LEFT JOIN external_invoices external
                 ON external.id = entry.source_external_invoice_id
               LEFT JOIN orders ON orders.id = entry.order_id
               LEFT JOIN patients patient ON patient.id = entry.patient_id
               LEFT JOIN company_financial_accounts financial_account
                 ON financial_account.id = entry.financial_account_id
               WHERE entry.entry_date >= $1
                 AND entry.entry_date <= $2
                 AND UPPER(entry.currency) = $3
                 AND COALESCE(entry.metadata ->> 'payment_method', '') <> 'credit_transfer'
           ), filtered AS (
               SELECT *, COUNT(*) OVER() AS total_count
               FROM movements
               WHERE (
                        ($4 = 'all')
                     OR ($4 = 'inflow' AND is_inflow_side)
                     OR ($4 = 'outflow' AND NOT is_inflow_side)
               )
                 AND (
                        $5::text IS NULL
                     OR concat_ws(' ', description, invoice_number,
                                  external_invoice_number, order_number, patient_pid,
                                  first_name, last_name) ILIKE $5
                 )
           )
           SELECT *
           FROM filtered
           ORDER BY entry_date DESC, id DESC
           LIMIT 500"#
    )))
    .bind(from)
    .bind(to)
    .bind(&currency)
    .bind(&movement)
    .bind(search)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, currency = %currency, "load company cash movements");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load company financial position",
            );
        }
    };
    let cash_movement_count = cash_rows
        .first()
        .and_then(|row| row.try_get::<i64, _>("total_count").ok())
        .unwrap_or(0);
    let cash_movements = cash_rows
        .into_iter()
        .map(|row| {
            let signed_amount = row
                .try_get::<Decimal, _>("signed_amount")
                .unwrap_or(Decimal::ZERO);
            let is_inflow_side = row
                .try_get::<bool, _>("is_inflow_side")
                .unwrap_or(signed_amount >= Decimal::ZERO);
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
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "entry_date": row.try_get::<NaiveDate, _>("entry_date").map(|value| value.to_string()).unwrap_or_default(),
                "movement": if is_inflow_side { "inflow" } else { "outflow" },
                "category": row.try_get::<String, _>("category").unwrap_or_default(),
                "description": row.try_get::<String, _>("description").unwrap_or_default(),
                "amount_net": decimal_to_string(row.try_get::<Decimal, _>("amount_net").unwrap_or(Decimal::ZERO).abs()),
                "amount_vat": decimal_to_string(row.try_get::<Decimal, _>("amount_vat").unwrap_or(Decimal::ZERO).abs()),
                "amount_gross": decimal_to_string(signed_amount.abs()),
                "signed_amount": decimal_to_string(signed_amount),
                "invoice_id": row.try_get::<Option<Uuid>, _>("invoice_id").unwrap_or_default(),
                "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
                "external_invoice_id": row.try_get::<Option<Uuid>, _>("external_invoice_id").unwrap_or_default(),
                "external_invoice_number": row.try_get::<Option<String>, _>("external_invoice_number").unwrap_or_default(),
                "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
                "patient_name": if patient_name.is_empty() { None::<String> } else { Some(patient_name) },
                "financial_account_id": row.try_get::<Option<Uuid>, _>("financial_account_id").unwrap_or_default(),
                "financial_account_name": row.try_get::<Option<String>, _>("financial_account_name").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    let advance_requests = match open_advance_requests(&state.db, &currency).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, currency = %currency, "load open advance requests");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load company financial position",
            );
        }
    };

    patient_receivables = patient_receivables.round_cents();
    payer_receivables = payer_receivables.round_cents();
    counterparty_receivables = counterparty_receivables.round_cents();
    counterparty_credits = counterparty_credits.round_cents();
    counterparty_overdue = counterparty_overdue.round_cents();
    patient_credits = patient_credits.round_cents();
    payer_credits = payer_credits.round_cents();
    provider_payables = provider_payables.round_cents();
    expected_provider_costs = expected_provider_costs.round_cents();
    provider_in_review = provider_in_review.round_cents();
    unreconciled_external_receivables = unreconciled_external_receivables.round_cents();
    let calculated_net_position = (calculated_net_position(
        patient_receivables,
        payer_receivables,
        patient_credits,
        payer_credits,
        provider_payables,
    ) + counterparty_receivables
        - counterparty_credits)
        .round_cents();
    let reconciliation_required = reconciliation_count > 0;

    Json(json!({
        "currency": currency,
        "available_currencies": available_currencies,
        "as_of": today.to_string(),
        "period": {
            "from": from.to_string(),
            "to": to.to_string(),
        },
        "summary": {
            "patient_receivables_calculated": decimal_to_string(patient_receivables),
            "payer_receivables_calculated": decimal_to_string(payer_receivables),
            "counterparty_receivables_calculated": decimal_to_string(counterparty_receivables),
            "counterparty_credits": decimal_to_string(counterparty_credits),
            "counterparty_overdue": decimal_to_string(counterparty_overdue),
            "patient_credits": decimal_to_string(patient_credits),
            "payer_credits": decimal_to_string(payer_credits),
            "provider_payables": decimal_to_string(provider_payables),
            "expected_provider_costs": decimal_to_string(expected_provider_costs),
            "provider_in_review": decimal_to_string(provider_in_review),
            "unreconciled_external_receivables": decimal_to_string(unreconciled_external_receivables),
            "reconciliation_required": reconciliation_required,
            "reconciliation_patient_count": reconciliation_count,
            "calculated_net_position": decimal_to_string(calculated_net_position),
            "confirmed_net_position": if reconciliation_required {
                Value::Null
            } else {
                json!(decimal_to_string(calculated_net_position))
            },
            "open_advance_requests": decimal_to_string(advance_requests),
            "cash_inflow": decimal_to_string(cash_inflow),
            "cash_outflow": decimal_to_string(cash_outflow),
            "net_cash_flow": decimal_to_string(net_cash_flow),
            "non_cash_offsets": decimal_to_string(non_cash_offsets),
        },
        "patient_positions": patient_positions,
        "counterparty_balances": counterparty_balances,
        "provider_positions": provider_positions,
        "provider_liabilities": provider_liabilities,
        "cash_movements": cash_movements,
        "cash_movement_count": cash_movement_count,
        "cash_movements_truncated": cash_movement_count > 500,
        "generated_at": Utc::now().to_rfc3339(),
    }))
    .into_response()
}

#[cfg(test)]
mod provider_group_tests {
    use super::*;

    #[test]
    fn unlinked_suppliers_keep_separate_balances() {
        let mut totals = HashMap::new();
        for (name, amount) in [
            (Some("Telekom Deutschland GmbH"), 30),
            (Some(" telekom   deutschland gmbh "), 20),
            (Some("Stadtwerke"), 70),
            (None, 10),
            (Some("  "), 5),
        ] {
            *totals.entry(provider_position_key(None, name)).or_insert(0) += amount;
        }
        assert_eq!(totals.len(), 3);
        assert_eq!(
            totals[&provider_position_key(None, Some("Telekom Deutschland GmbH"))],
            50
        );
        assert_eq!(totals[&provider_position_key(None, Some("Stadtwerke"))], 70);
        assert_eq!(totals[&provider_position_key(None, None)], 15);
    }

    #[test]
    fn registry_identity_takes_priority_without_linking_invoices_by_name() {
        let id = Uuid::new_v4();
        assert_eq!(
            provider_position_key(Some(id), Some("Old name")),
            provider_position_key(Some(id), Some("New name"))
        );
        assert_ne!(
            provider_position_key(Some(id), Some("Telekom")),
            provider_position_key(None, Some("Telekom"))
        );
        assert_ne!(
            provider_position_key(Some(id), Some("Telekom")),
            provider_position_key(Some(Uuid::new_v4()), Some("Telekom"))
        );
    }

    #[test]
    fn only_approved_supplier_invoices_are_payable() {
        let open = Decimal::new(100, 0);
        assert_eq!(provider_liability_kind("received", open), "in_review");
        assert_eq!(provider_liability_kind("expected", open), "expected");
        for status in PAYABLE_PROVIDER_INVOICE_STATUSES {
            assert_eq!(provider_liability_kind(status, open), "payable");
        }
        assert_eq!(
            provider_liability_kind("received", Decimal::ZERO),
            "settled"
        );
    }

    #[test]
    fn net_position_subtracts_third_party_payer_credits() {
        let net = calculated_net_position(
            Decimal::new(100000, 2),
            Decimal::new(50000, 2),
            Decimal::new(20000, 2),
            Decimal::new(35000, 2),
            Decimal::new(10000, 2),
        );
        assert_eq!(net, Decimal::new(85000, 2));
    }

    #[test]
    fn reversals_net_against_their_own_cash_side() {
        let entries = [
            // Payment 1000 + reversal -1000 -> net inflow 0, outflow 0
            ("income", "invoice_payment", Decimal::new(100000, 2)),
            ("income", "invoice_payment", Decimal::new(-100000, 2)),
            // Refund -250 + refund reversal +250 -> net outflow 0, inflow 0
            ("income", "invoice_refund", Decimal::new(-25000, 2)),
            ("income", "invoice_refund", Decimal::new(25000, 2)),
            // Provider payout 400 + reversal -400 -> net outflow 0, inflow 0
            (
                "expense",
                "external_invoice_payment",
                Decimal::new(40000, 2),
            ),
            (
                "expense",
                "external_invoice_payment",
                Decimal::new(-40000, 2),
            ),
            // Real payment 300, real refund -50, real provider payout 120
            ("income", "invoice_payment", Decimal::new(30000, 2)),
            ("income", "invoice_refund", Decimal::new(-5000, 2)),
            (
                "expense",
                "external_invoice_payment",
                Decimal::new(12000, 2),
            ),
        ];
        let mut cash_inflow = Decimal::ZERO;
        let mut cash_outflow = Decimal::ZERO;
        let mut net_cash_flow = Decimal::ZERO;
        for (direction, kind, gross) in entries {
            let signed = if direction == "income" { gross } else { -gross };
            net_cash_flow += signed;
            if is_cash_inflow_side(direction, kind) {
                cash_inflow += signed;
            } else {
                cash_outflow += -signed;
            }
        }
        assert_eq!(cash_inflow, Decimal::new(30000, 2));
        assert_eq!(cash_outflow, Decimal::new(17000, 2));
        assert_eq!(net_cash_flow, Decimal::new(13000, 2));
        assert_eq!(cash_inflow - cash_outflow, net_cash_flow);
    }
}
