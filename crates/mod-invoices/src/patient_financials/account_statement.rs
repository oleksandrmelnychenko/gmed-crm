use super::*;

pub async fn staff_balance_summary(
    state: &AppState,
    patient_id: Uuid,
    currency: Option<String>,
) -> Result<Value, sqlx::Error> {
    let statement = load_patient_account_statement(
        state,
        patient_id,
        &PatientFinancialQuery {
            currency,
            ..PatientFinancialQuery::default()
        },
        false,
        None,
    )
    .await?;
    Ok(staff_summary(&statement))
}

fn staff_summary(statement: &Value) -> Value {
    let summary = &statement["summary"];
    let parse = |key: &str| {
        summary[key]
            .as_str()
            .and_then(|value| value.trim().parse::<Decimal>().ok())
    };
    let third_party_open_due = parse("third_party_open_due")
        .unwrap_or(Decimal::ZERO)
        .max(Decimal::ZERO);
    let reconciliation_required = summary["balance_side"] == "reconciliation_required";
    let (closing_balance, balance_side) = if reconciliation_required {
        (Value::Null, "reconciliation_required")
    } else {
        let own = parse("patient_own_balance").unwrap_or(Decimal::ZERO);
        let aligned_closing = (own + third_party_open_due).round_cents();
        let side = if aligned_closing > Decimal::ZERO {
            "debit"
        } else if aligned_closing < Decimal::ZERO {
            "credit"
        } else {
            "settled"
        };
        (serde_json::json!(decimal_to_string(aligned_closing)), side)
    };
    serde_json::json!({
        "currency": statement["currency"],
        "closing_balance": closing_balance,
        "provisional_balance": summary["patient_own_provisional_balance"],
        "balance_side": balance_side,
        "patient_own_balance": summary["patient_own_balance"],
        "patient_own_provisional_balance": summary["patient_own_provisional_balance"],
        "patient_own_balance_side": summary["patient_own_balance_side"],
        "third_party_open_due": summary["third_party_open_due"],
        "third_party_net_balance": summary["third_party_net_balance"],
        "available_prepayment": summary["patient_own_available_prepayment"],
    })
}

/// One primary currency per visible patient. Reuse the statement queries and
/// rounding rules, without loading the recipient, service and item detail tabs.
pub async fn staff_balance_summaries(
    state: &AppState,
    patients: &[(Uuid, String)],
) -> Result<Vec<Value>, sqlx::Error> {
    use std::collections::HashMap;
    if patients.is_empty() {
        return Ok(Vec::new());
    }
    let (ids, currencies): (Vec<_>, Vec<_>) = patients.iter().cloned().unzip();
    for currency in &currencies {
        parse_query_currency(Some(currency)).map_err(sqlx::Error::Protocol)?;
    }
    let invoices = format!(
        "SELECT scope.patient_id AS owner_id, item.*
         FROM unnest($1::uuid[], $7::text[]) scope(patient_id, currency)
         CROSS JOIN LATERAL ({}) item",
        invoice_sql("scope.patient_id", "scope.currency")
    );
    let ledger = format!(
        "SELECT scope.patient_id AS owner_id, item.*
         FROM unnest($1::uuid[], $6::text[]) scope(patient_id, currency)
         CROSS JOIN LATERAL ({}) item",
        settlement_sql("scope.patient_id", "scope.currency")
    );
    let (invoice_rows, movements, mut by_patient) = tokio::try_join!(
        sqlx::query(sqlx::AssertSqlSafe(invoices))
            .bind(&ids)
            .bind(None::<NaiveDate>)
            .bind(None::<NaiveDate>)
            .bind(None::<Uuid>)
            .bind(None::<Uuid>)
            .bind(false)
            .bind(&currencies)
            .bind(None::<String>)
            .bind(None::<Uuid>)
            .fetch_all(&state.db),
        sqlx::query(sqlx::AssertSqlSafe(ledger))
            .bind(&ids)
            .bind(None::<NaiveDate>)
            .bind(None::<Uuid>)
            .bind(None::<Uuid>)
            .bind(false)
            .bind(&currencies)
            .bind(None::<Uuid>)
            .fetch_all(&state.db),
        load_open_termination_uninvoiced_movements(state, &ids, None, &currencies),
    )?;
    let mut by_invoice_owner = HashMap::<Uuid, Vec<_>>::new();
    for row in invoice_rows {
        by_invoice_owner
            .entry(row.try_get("owner_id")?)
            .or_default()
            .push(row);
    }
    for row in movements {
        by_patient
            .entry(row.try_get("owner_id")?)
            .or_default()
            .push(settlement_movement(row));
    }
    Ok(patients
        .iter()
        .map(|(id, currency)| {
            let data = StatementCurrencyData {
                invoice_rows: by_invoice_owner.remove(id).unwrap_or_default(),
                credit_rows: Vec::new(),
                external_data: ExternalStatementData::Skipped,
                service_rows: Vec::new(),
                settlement: calculate_ledger(
                    by_patient.remove(id).unwrap_or_default(),
                    None,
                    currency,
                    false,
                ),
            };
            let view = StatementView {
                patient_id: *id,
                currency: currency.clone(),
                available_currencies: Vec::new(),
                available_recipients: Vec::new(),
                recipient_filter: None,
                portal_scope: false,
                to: None,
            };
            staff_summary(&render_statement(view, data, true))
        })
        .collect())
}

enum ExternalStatementData {
    Skipped,
    PortalCount(u64),
    StaffRows(Vec<sqlx::postgres::PgRow>),
}

struct StatementScope<'a> {
    patient_id: Uuid,
    query: &'a PatientFinancialQuery,
    portal_scope: bool,
    currency: &'a str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    recipient_filter: Option<&'a str>,
    viewer: Option<Uuid>,
}

struct StatementCurrencyData {
    invoice_rows: Vec<sqlx::postgres::PgRow>,
    credit_rows: Vec<sqlx::postgres::PgRow>,
    external_data: ExternalStatementData,
    service_rows: Vec<sqlx::postgres::PgRow>,
    settlement: SettlementLedger,
}

fn invoice_sql(patient: &'static str, currency: &'static str) -> String {
    recipient_sql(
            r#"SELECT invoice.id, invoice.order_id, invoice.invoice_number,
                      invoice.invoice_type, invoice.status, invoice.issued_at,
                      invoice.due_date, invoice.total_gross,
                      COALESCE((
                          SELECT SUM(CASE WHEN credit.transaction_type = 'credit_note' THEN credit.amount_gross ELSE -credit.amount_gross END)
                          FROM invoice_credit_note_transactions credit
                          WHERE credit.invoice_id = invoice.id
                            AND ($3::date IS NULL OR credit.issued_on <= $3)
                      ), 0) AS credited_amount,
                      CASE WHEN $3::date IS NULL THEN invoice.paid_amount ELSE
                          COALESCE((
                              SELECT SUM(CASE WHEN payment.transaction_type = 'payment' THEN payment.amount_gross ELSE -payment.amount_gross END)
                              FROM invoice_payment_transactions payment
                              WHERE payment.invoice_id = invoice.id
                                AND payment.received_on <= $3
                          ), 0)
                          - COALESCE((
                              SELECT SUM(CASE WHEN refund.transaction_type = 'refund' THEN refund.amount_gross ELSE -refund.amount_gross END)
                              FROM invoice_refund_transactions refund
                              WHERE refund.invoice_id = invoice.id
                                AND refund.refunded_on <= $3
                          ), 0)
                      END AS paid_amount,
                      CASE WHEN $3::date IS NULL THEN invoice.prepayment_applied_amount ELSE COALESCE((
                          SELECT SUM(allocation.amount_gross)
                          FROM invoice_prepayment_allocation_history allocation
                          WHERE allocation.target_invoice_id = invoice.id
                            AND (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3
                            AND (allocation.released_at IS NULL OR (allocation.released_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                      ), 0) END AS prepayment_applied_amount,
                      invoice.portal_visible,
                      invoice.hide_amounts_from_patient, orders.order_number,
                      COALESCE((
                          SELECT SUM(allocation.amount_gross)
                          FROM invoice_prepayment_allocation_history allocation
                          WHERE allocation.advance_invoice_id = invoice.id
                            AND ($3::date IS NULL OR (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3)
                            AND (allocation.released_at IS NULL OR (allocation.released_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                      ), 0) AS allocated_from_advance,
                      rcpt.value ->> 'name' AS recipient_name,
                      invoice_recipient_identity(rcpt.value) AS recipient_identity,
                      -- A third party (Kostenübernehmer) receives and pays the
                      -- invoice: its own payer's role, else the order's.
                      COALESCE((rcpt.value ->> 'is_payer')::boolean, false)
                      AND (CASE WHEN invoice.payer_patient_id IS NOT NULL
                                     OR invoice.payer_patient_relation_id IS NOT NULL
                                     OR NULLIF(btrim(invoice.payer_contact_name), '') IS NOT NULL
                                THEN invoice.payer_role ELSE orders.payer_role END)
                          IS NOT DISTINCT FROM 'cost_bearer' AS third_party_payer,
                      -- A minor's invoice to the other parent, for a parent's
                      -- login: that parent pays it (owner decision 2026-11-13).
                      {OTHER_REPRESENTATIVE} AS other_representative_payer
               FROM invoices invoice
               LEFT JOIN orders ON orders.id = invoice.order_id
               CROSS JOIN LATERAL (SELECT {INVOICE_RECIPIENT_VALUE} AS value) rcpt
               WHERE invoice.patient_id = {PATIENT}
                 AND (invoice.status <> 'cancelled' OR ($3::date IS NOT NULL AND EXISTS (
                         SELECT 1 FROM invoice_storno_documents storno
                         WHERE storno.invoice_id = invoice.id AND storno.issued_on > $3
                     )))
                 AND ($8::text IS NULL OR invoice_recipient_identity(rcpt.value) = $8)
                 AND ($2::date IS NULL OR (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date >= $2)
                 AND ($3::date IS NULL OR (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date <= $3)
                 AND ($4::uuid IS NULL OR invoice.order_id = $4)
                 AND ($5::uuid IS NULL OR EXISTS (
                        SELECT 1
                        FROM patient_service_packages package
                        WHERE package.patient_id = invoice.patient_id
                          AND package.package_id = $5
                          AND (
                                package.order_id = invoice.order_id
                                OR EXISTS (
                                    SELECT 1
                                    FROM service_package_consumptions consumption
                                    WHERE consumption.patient_service_package_id = package.id
                                      AND (
                                            consumption.order_id = invoice.order_id
                                            OR consumption.invoice_id = invoice.id
                                      )
                                )
                          )
                 ))
                 AND (
                        $6::boolean = false
                        OR (
                            invoice.portal_visible = true
                            AND portal_item_visible(invoice.patient_id, 'invoice', invoice.id::text)
                            AND invoice.status <> 'draft'
                        )
                 )
                 AND invoice.currency = {CURRENCY}
               ORDER BY invoice.issued_at DESC, invoice.created_at DESC"#,
        )
        .replace(
            "{OTHER_REPRESENTATIVE}",
            &crate::invoices::payer::other_representative_payer_sql("invoice", "$9"),
        ).replace("{PATIENT}", patient).replace("{CURRENCY}", currency)
}

async fn load_statement_currency_data(
    state: &AppState,
    scope: &StatementScope<'_>,
) -> Result<StatementCurrencyData, sqlx::Error> {
    let invoice_rows_fut = async {
        let sql = invoice_sql("$1", "$7");
        sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(scope.patient_id)
            .bind(scope.from)
            .bind(scope.to)
            .bind(scope.query.order_id)
            .bind(scope.query.package_id)
            .bind(scope.portal_scope)
            .bind(scope.currency)
            .bind(scope.recipient_filter)
            .bind(scope.viewer.filter(|_| scope.portal_scope))
            .fetch_all(&state.db)
            .await
    };

    let credit_rows_fut = async {
        let sql = recipient_sql(
            r#"SELECT credit.id, credit.transaction_type, credit.document_number,
                      credit.reason, credit.amount_gross, credit.issued_on,
                      credit.portal_visible, invoice.id AS invoice_id,
                      invoice.order_id, invoice.invoice_number,
                      invoice.hide_amounts_from_patient, orders.order_number,
                      rcpt.value ->> 'name' AS recipient_name
               FROM invoice_credit_note_transactions credit
               JOIN invoices invoice ON invoice.id = credit.invoice_id
               LEFT JOIN orders ON orders.id = invoice.order_id
               CROSS JOIN LATERAL (SELECT {INVOICE_RECIPIENT_VALUE} AS value) rcpt
               WHERE invoice.patient_id = $1
                 AND (invoice.status <> 'cancelled' OR ($3::date IS NOT NULL AND EXISTS (
                         SELECT 1 FROM invoice_storno_documents storno
                         WHERE storno.invoice_id = invoice.id AND storno.issued_on > $3
                     )))
                 AND ($8::text IS NULL OR invoice_recipient_identity(rcpt.value) = $8)
                 AND ($2::date IS NULL OR credit.issued_on >= $2)
                 AND ($3::date IS NULL OR credit.issued_on <= $3)
                 AND ($4::uuid IS NULL OR invoice.order_id = $4)
                 AND ($5::uuid IS NULL OR EXISTS (
                        SELECT 1
                        FROM patient_service_packages package
                        WHERE package.patient_id = invoice.patient_id
                          AND package.package_id = $5
                          AND package.order_id = invoice.order_id
                 ))
                 AND invoice.currency = $6
                 AND (
                        $7::boolean = false
                        OR (
                            invoice.portal_visible = true
                            AND portal_item_visible(invoice.patient_id, 'invoice', invoice.id::text)
                            AND credit.portal_visible = true
                        )
                 )
               ORDER BY credit.issued_on DESC, credit.created_at DESC"#,
        );
        sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(scope.patient_id)
            .bind(scope.from)
            .bind(scope.to)
            .bind(scope.query.order_id)
            .bind(scope.query.package_id)
            .bind(scope.currency)
            .bind(scope.portal_scope)
            .bind(scope.recipient_filter)
            .fetch_all(&state.db)
            .await
    };

    let external_data_fut = async {
        if scope.recipient_filter.is_some() {
            Ok(ExternalStatementData::Skipped)
        } else if scope.portal_scope {
            let count = sqlx::query_scalar::<_, i64>(
                r#"SELECT COUNT(*)
                   FROM external_invoices external
                   JOIN external_invoice_receivable_balances balance
                     ON balance.external_invoice_id = external.id
                   WHERE external.patient_id = $1
                     AND external.status <> 'cancelled'
                     AND balance.released_remaining_receivable_gross > 0
                     AND external.currency = $2"#,
            )
            .bind(scope.patient_id)
            .bind(scope.currency)
            .fetch_one(&state.db)
            .await?
            .max(0) as u64;
            Ok(ExternalStatementData::PortalCount(count))
        } else {
            let rows = sqlx::query(
                r#"SELECT external.id, external.order_id,
                          external.external_invoice_number, external.invoice_date,
                          external.created_at, external.status, external.paid_by,
                          external.service_delivered, external.amount_gross,
                          external.currency,
                          balance.patient_receivable_gross + balance.waived_receivable_gross AS original_receivable_gross,
                          balance.order_service_billed, balance.concierge_sale_billed,
                          CASE WHEN $3::date IS NULL THEN balance.waived_receivable_gross ELSE COALESCE((
                              SELECT SUM(waiver.amount_gross)
                              FROM external_invoice_rebilling_waivers waiver
                              WHERE waiver.external_invoice_id = external.id
                                AND (waiver.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3
                                AND (waiver.reversed_at IS NULL OR (waiver.reversed_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                          ), 0) END AS waived_receivable_gross,
                          external.patient_receivable_gross AS source_receivable_gross,
                          CASE WHEN $3::date IS NULL THEN balance.released_allocated_receivable_gross ELSE COALESCE((
                              SELECT SUM(allocation.amount_gross)
                              FROM external_invoice_patient_invoice_allocations allocation
                              JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
                              WHERE allocation.external_invoice_id = external.id
                                AND (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3
                                AND (allocation.reversed_at IS NULL OR (allocation.reversed_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                                AND patient_invoice.status <> 'draft' AND (patient_invoice.status <> 'cancelled' OR ($3::date IS NOT NULL AND EXISTS (
                         SELECT 1 FROM invoice_storno_documents storno
                         WHERE storno.invoice_id = patient_invoice.id AND storno.issued_on > $3
                     )))
                          ), 0) END AS allocated_receivable_gross,
                          -- As of a past date, waivers recorded later do not count yet.
                          CASE WHEN $3::date IS NULL THEN balance.released_remaining_receivable_gross ELSE GREATEST(
                              balance.patient_receivable_gross + balance.waived_receivable_gross
                              - COALESCE((
                                  SELECT SUM(waiver.amount_gross)
                                  FROM external_invoice_rebilling_waivers waiver
                                  WHERE waiver.external_invoice_id = external.id
                                    AND (waiver.reversed_at IS NULL OR (waiver.reversed_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                                    AND (waiver.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3
                              ), 0)
                              - COALESCE((
                                  SELECT SUM(allocation.amount_gross)
                                  FROM external_invoice_patient_invoice_allocations allocation
                                  JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
                                  WHERE allocation.external_invoice_id = external.id
                                    AND (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3
                                    AND (allocation.reversed_at IS NULL OR (allocation.reversed_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                                    AND patient_invoice.status <> 'draft' AND (patient_invoice.status <> 'cancelled' OR ($3::date IS NOT NULL AND EXISTS (
                         SELECT 1 FROM invoice_storno_documents storno
                         WHERE storno.invoice_id = patient_invoice.id AND storno.issued_on > $3
                     )))
                              ), 0),
                              0
                          ) END AS remaining_receivable_gross,
                          external.provider_liability_gross, orders.order_number,
                          provider.name AS provider_name
                   FROM external_invoices external
                   JOIN external_invoice_receivable_balances balance
                     ON balance.external_invoice_id = external.id
                   LEFT JOIN orders ON orders.id = external.order_id
                   LEFT JOIN providers provider ON provider.id = external.provider_id
                   WHERE external.patient_id = $1
                     AND external.status <> 'cancelled'
                     AND ($2::date IS NULL OR COALESCE(external.invoice_date, (external.created_at AT TIME ZONE 'Europe/Berlin')::date) >= $2)
                     AND ($3::date IS NULL OR COALESCE(external.invoice_date, (external.created_at AT TIME ZONE 'Europe/Berlin')::date) <= $3)
                     AND ($4::uuid IS NULL OR external.order_id = $4)
                     AND ($5::uuid IS NULL OR EXISTS (
                            SELECT 1
                            FROM patient_service_packages package
                            WHERE package.patient_id = external.patient_id
                              AND package.package_id = $5
                              AND package.order_id = external.order_id
                     ))
                     AND external.currency = $6
                   ORDER BY COALESCE(external.invoice_date, (external.created_at AT TIME ZONE 'Europe/Berlin')::date) DESC,
                            external.created_at DESC"#,
            )
            .bind(scope.patient_id)
            .bind(scope.from)
            .bind(scope.to)
            .bind(scope.query.order_id)
            .bind(scope.query.package_id)
            .bind(scope.currency)
            .fetch_all(&state.db)
            .await?;
            Ok(ExternalStatementData::StaffRows(rows))
        }
    };

    let service_rows_fut = async {
        if scope.recipient_filter.is_some() || scope.portal_scope {
            Ok(Vec::new())
        } else {
            sqlx::query(
                r#"SELECT service.id, service.order_id, service.created_at,
                          service.description,
                          COALESCE(service.agency_service_name_snapshot, service.description) AS service_name,
                          service.quantity,
                          COALESCE(service.unit_price_snapshot, service.unit_price) AS unit_price,
                          COALESCE(service.vat_rate_snapshot, service.vat_rate) AS vat_rate,
                          service.is_cost_passthrough,
                          service.discount_percent,
                          COALESCE(service.currency_snapshot, service.currency) AS currency,
                          service.status, orders.order_number, service.patient_billable,
                          -- What released invoices bill of the service: estimate
                          -- allocations and lines outside the estimate
                          -- (`invoice_service_billings`, QA3 B S3: the row of an
                          -- extra line showed its planned amount, not the billed).
                          billed.quantity AS invoiced_quantity,
                          billed.gross AS invoiced_gross
                   FROM order_leistungen service
                   JOIN orders ON orders.id = service.order_id
                   CROSS JOIN LATERAL (
                       SELECT COALESCE(SUM(billing.quantity), 0) AS quantity,
                              COALESCE(SUM(billing.amount_gross), 0) AS gross
                       FROM invoice_service_billings billing
                       JOIN invoices invoice ON invoice.id = billing.invoice_id
                       WHERE billing.order_id = service.order_id
                         AND billing.order_leistung_id = service.id
                         AND billing.quantity > 0
                         AND invoice.released_at IS NOT NULL
                         AND (invoice.status <> 'cancelled' OR ($3::date IS NOT NULL AND EXISTS (
                             SELECT 1 FROM invoice_storno_documents storno
                             WHERE storno.invoice_id = invoice.id AND storno.issued_on > $3
                         )))
                         AND (
                             invoice.total_gross <= 0
                             OR CASE
                                 WHEN $3::date IS NULL THEN invoice.credited_amount
                                 ELSE COALESCE((
                                     SELECT SUM(CASE WHEN credit.transaction_type = 'credit_note' THEN credit.amount_gross ELSE -credit.amount_gross END)
                                     FROM invoice_credit_note_transactions credit
                                     WHERE credit.invoice_id = invoice.id
                                       AND credit.issued_on <= $3
                                 ), 0)
                             END < invoice.total_gross
                         )
                   ) billed
                   WHERE orders.patient_id = $1
                     -- A cancelled service is no unbilled service (QA2 B S2-4).
                     AND service.status <> 'cancelled'
                     AND ($2::date IS NULL OR (service.created_at AT TIME ZONE 'Europe/Berlin')::date >= $2)
                     AND ($3::date IS NULL OR (service.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3)
                     AND ($4::uuid IS NULL OR service.order_id = $4)
                     AND ($5::uuid IS NULL OR EXISTS (
                            SELECT 1
                            FROM patient_service_packages package
                            WHERE package.patient_id = orders.patient_id
                              AND package.package_id = $5
                              AND (
                                    package.order_id = service.order_id
                                    OR EXISTS (
                                        SELECT 1
                                        FROM service_package_consumptions consumption
                                        WHERE consumption.patient_service_package_id = package.id
                                          AND consumption.order_leistung_id = service.id
                                    )
                              )
                     ))
                     AND COALESCE(service.currency_snapshot, service.currency) = $6
                   ORDER BY service.created_at DESC"#,
            )
            .bind(scope.patient_id)
            .bind(scope.from)
            .bind(scope.to)
            .bind(scope.query.order_id)
            .bind(scope.query.package_id)
            .bind(scope.currency)
            .fetch_all(&state.db)
            .await
        }
    };

    let (invoice_rows, credit_rows, external_data, service_rows, settlement) = tokio::try_join!(
        invoice_rows_fut,
        credit_rows_fut,
        external_data_fut,
        service_rows_fut,
        load_patient_settlement_ledger(
            state,
            scope.patient_id,
            scope.query,
            scope.portal_scope,
            scope.currency,
            scope.from,
            scope.to,
            scope.viewer,
        ),
    )?;

    Ok(StatementCurrencyData {
        invoice_rows,
        credit_rows,
        external_data,
        service_rows,
        settlement,
    })
}

pub(super) async fn load_patient_account_statement(
    state: &AppState,
    patient_id: Uuid,
    query: &PatientFinancialQuery,
    portal_scope: bool,
    viewer: Option<Uuid>,
) -> Result<Value, sqlx::Error> {
    let from = parse_query_date(query.from.as_deref(), "from").map_err(sqlx::Error::Protocol)?;
    let to = parse_query_date(query.to.as_deref(), "to").map_err(sqlx::Error::Protocol)?;
    let requested_currency =
        parse_query_currency(query.currency.as_deref()).map_err(sqlx::Error::Protocol)?;
    let recipient_filter = query
        .payer
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && !portal_scope)
        .map(ToOwned::to_owned);

    let available_currencies_fut = async {
        sqlx::query_scalar::<_, String>(
            r#"SELECT DISTINCT currency
               FROM (
                   SELECT UPPER(TRIM(invoice.currency)) AS currency
                   FROM invoices invoice
                   WHERE invoice.patient_id = $1
                     AND (invoice.status <> 'cancelled' OR ($3::date IS NOT NULL AND EXISTS (
                         SELECT 1 FROM invoice_storno_documents storno
                         WHERE storno.invoice_id = invoice.id AND storno.issued_on > $3
                     )))
                     AND TRIM(COALESCE(invoice.currency, '')) <> ''
                     AND (
                            $2::boolean = false
                            OR (
                                invoice.portal_visible = true
                                AND portal_item_visible(invoice.patient_id, 'invoice', invoice.id::text)
                                AND invoice.status <> 'draft'
                            )
                     )
                   UNION ALL
                   SELECT UPPER(TRIM(external.currency)) AS currency
                   FROM external_invoices external
                   WHERE external.patient_id = $1
                     AND $2::boolean = false
                     AND external.status <> 'cancelled'
                     AND TRIM(COALESCE(external.currency, '')) <> ''
                   UNION ALL
                   SELECT adjustment.currency
                   FROM patient_balance_adjustments adjustment
                   WHERE adjustment.patient_id = $1
               ) currencies
               ORDER BY currency"#,
        )
        .bind(patient_id)
        .bind(portal_scope)
        .bind(to)
        .fetch_all(&state.db)
        .await
    };

    let available_recipients_fut = async {
        if portal_scope {
            Ok::<Vec<Value>, sqlx::Error>(Vec::new())
        } else {
            let sql = recipient_sql(
                r#"SELECT DISTINCT ON (invoice_recipient_identity(rcpt.value))
                          invoice_recipient_identity(rcpt.value) AS identity,
                          rcpt.value ->> 'name' AS name,
                          COALESCE((rcpt.value ->> 'is_payer')::boolean, false) AS is_payer
                   FROM invoices invoice
                   CROSS JOIN LATERAL (SELECT {INVOICE_RECIPIENT_VALUE} AS value) rcpt
                   WHERE invoice.patient_id = $1 AND (invoice.status <> 'cancelled' OR ($2::date IS NOT NULL AND EXISTS (
                         SELECT 1 FROM invoice_storno_documents storno
                         WHERE storno.invoice_id = invoice.id AND storno.issued_on > $2
                     )))
                   ORDER BY invoice_recipient_identity(rcpt.value), invoice.created_at DESC"#,
            );
            let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
                .bind(patient_id)
                .bind(to)
                .fetch_all(&state.db)
                .await?;
            Ok(rows
                .into_iter()
                .map(|row| {
                    serde_json::json!({
                        "identity": row.try_get::<Option<String>, _>("identity").unwrap_or_default(),
                        "name": row.try_get::<Option<String>, _>("name").unwrap_or_default(),
                        "is_payer": row.try_get::<bool, _>("is_payer").unwrap_or(false),
                    })
                })
                .collect::<Vec<_>>())
        }
    };

    let (
        currency,
        mut available_currencies,
        available_recipients,
        StatementCurrencyData {
            invoice_rows,
            credit_rows,
            external_data,
            service_rows,
            settlement,
        },
    ) = if let Some(currency) = requested_currency {
        let (available_currencies, available_recipients, data) = {
            let scope = StatementScope {
                patient_id,
                query,
                portal_scope,
                currency: &currency,
                from,
                to,
                recipient_filter: recipient_filter.as_deref(),
                viewer,
            };
            tokio::try_join!(
                available_currencies_fut,
                available_recipients_fut,
                load_statement_currency_data(state, &scope),
            )?
        };
        (currency, available_currencies, available_recipients, data)
    } else {
        let (available_currencies, available_recipients) =
            tokio::try_join!(available_currencies_fut, available_recipients_fut)?;
        let currency = if available_currencies.iter().any(|value| value == "EUR") {
            "EUR".to_string()
        } else {
            available_currencies
                .first()
                .cloned()
                .unwrap_or_else(|| "EUR".to_string())
        };
        let data = {
            let scope = StatementScope {
                patient_id,
                query,
                portal_scope,
                currency: &currency,
                from,
                to,
                recipient_filter: recipient_filter.as_deref(),
                viewer,
            };
            load_statement_currency_data(state, &scope).await?
        };
        (currency, available_currencies, available_recipients, data)
    };
    if !available_currencies.iter().any(|value| value == &currency) {
        available_currencies.push(currency.clone());
        available_currencies.sort();
    }

    Ok(render_statement(
        StatementView {
            patient_id,
            currency,
            available_currencies,
            available_recipients,
            recipient_filter,
            portal_scope,
            to,
        },
        StatementCurrencyData {
            invoice_rows,
            credit_rows,
            external_data,
            service_rows,
            settlement,
        },
        false,
    ))
}

struct StatementView {
    patient_id: Uuid,
    currency: String,
    available_currencies: Vec<String>,
    available_recipients: Vec<Value>,
    recipient_filter: Option<String>,
    portal_scope: bool,
    to: Option<NaiveDate>,
}

fn render_statement(view: StatementView, data: StatementCurrencyData, summary_only: bool) -> Value {
    let StatementView {
        patient_id,
        currency,
        available_currencies,
        available_recipients,
        recipient_filter,
        portal_scope,
        to,
    } = view;
    let StatementCurrencyData {
        invoice_rows,
        credit_rows,
        external_data,
        service_rows,
        settlement,
    } = data;
    let mut items = Vec::new();
    let mut invoiced_gross = Decimal::ZERO;
    let mut cash_paid = Decimal::ZERO;
    let mut prepayment_applied = Decimal::ZERO;
    let mut available_prepayment = Decimal::ZERO;
    let mut patient_own_available_prepayment = Decimal::ZERO;
    let mut credit_balance = Decimal::ZERO;
    let mut invoice_due = Decimal::ZERO;
    let mut hidden_amount_count = 0_u64;
    let mut open_invoices = Vec::new();
    let mut open_item_indexes = Vec::new();
    let mut third_party_invoiced = Decimal::ZERO;
    let mut third_party_open_invoices = Vec::new();
    let mut separate_third_party_open_invoices = Vec::new();
    let mut separate_third_party_item_indexes = Vec::new();

    for row in invoice_rows {
        let is_third_party = row.try_get::<bool, _>("third_party_payer").unwrap_or(false);
        let other_representative = portal_scope
            && !is_third_party
            && row
                .try_get::<bool, _>("other_representative_payer")
                .unwrap_or(false);
        let separate_third_party = portal_scope && (is_third_party || other_representative);
        let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
        let mut status = row.try_get::<String, _>("status").unwrap_or_default();
        let total_gross = row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO);
        let paid = row
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO);
        let credited = row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO);
        let applied = row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO);
        let allocated = row
            .try_get::<Decimal, _>("allocated_from_advance")
            .unwrap_or(Decimal::ZERO);
        let due = if status == "draft" {
            Decimal::ZERO
        } else {
            (total_gross - credited - paid - applied).max(Decimal::ZERO)
        };
        let advance_available = if invoice_type == "advance" {
            (paid.min(total_gross - credited) - allocated).max(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        if let Some(as_of) = to.filter(|_| status != "draft") {
            status = historical_invoice_status(
                due,
                paid + applied,
                row.try_get::<Option<NaiveDate>, _>("due_date")
                    .unwrap_or_default(),
                as_of,
            )
            .to_string();
        }
        let amounts_visible = !portal_scope
            || !row
                .try_get::<bool, _>("hide_amounts_from_patient")
                .unwrap_or(true);
        let display_status =
            crate::invoices::invoice_display_status(&status, total_gross, credited).to_string();
        let payment_state = if !amounts_visible {
            "amount_hidden"
        } else if status == "draft" {
            "not_issued"
        } else if display_status == crate::invoices::INVOICE_DISPLAY_CREDITED {
            "credited"
        } else if due <= Decimal::ZERO {
            "paid"
        } else if paid + applied > Decimal::ZERO {
            "partially_paid"
        } else {
            "unpaid"
        };

        let invoice_credit = if status == "draft" {
            Decimal::ZERO
        } else {
            (paid + applied - (total_gross - credited)).max(Decimal::ZERO)
        };
        let open_invoice = crate::invoices::advance_application::OpenInvoice {
            order_id: row
                .try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
            recipient: row
                .try_get::<Option<String>, _>("recipient_identity")
                .unwrap_or_default(),
            is_advance: invoice_type == "advance",
            due,
            advance_available,
            issued_at: row
                .try_get::<chrono::DateTime<Utc>, _>("issued_at")
                .unwrap_or_else(|_| Utc::now()),
            id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
        };
        if amounts_visible && is_third_party && status != "draft" {
            third_party_open_invoices.push(open_invoice.clone());
        }
        if amounts_visible && separate_third_party {
            if status != "draft" {
                third_party_invoiced += if invoice_type == "advance" {
                    (total_gross - credited - allocated).max(Decimal::ZERO)
                } else {
                    (total_gross - credited).max(Decimal::ZERO)
                };
                separate_third_party_item_indexes.push(items.len());
                separate_third_party_open_invoices.push(open_invoice);
            }
        } else if amounts_visible {
            invoiced_gross += if status == "draft" {
                Decimal::ZERO
            } else if invoice_type == "advance" {
                (total_gross - credited - allocated).max(Decimal::ZERO)
            } else {
                (total_gross - credited).max(Decimal::ZERO)
            };
            cash_paid += paid;
            prepayment_applied += applied;
            available_prepayment += advance_available;
            if !is_third_party {
                patient_own_available_prepayment += advance_available;
            }
            credit_balance += invoice_credit;
            invoice_due += due;
            if !summary_only && status != "draft" {
                open_item_indexes.push(items.len());
                open_invoices.push(open_invoice);
            }
        } else if !separate_third_party {
            hidden_amount_count += 1;
        }

        if summary_only {
            continue;
        }
        items.push(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "kind": if invoice_type == "advance" { "prepayment" } else { "invoice" },
            "entry_date": row.try_get::<chrono::DateTime<Utc>, _>("issued_at").map(|value| gmed_doc_engine::app_time::date_of(value).to_string()).unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
            "document_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
            "description": if invoice_type == "advance" { "Advance payment" } else { "Patient invoice" },
            "display_status": display_status,
            "status": status,
            "payment_state": payment_state,
            "paid_by": if separate_third_party { "third_party" } else { "patient" },
            "paid_by_representative": other_representative,
            "recipient_name": row.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
            "recipient_identity": row.try_get::<Option<String>, _>("recipient_identity").unwrap_or_default(),
            "amounts_visible": amounts_visible,
            "amount_gross": if amounts_visible { serde_json::json!(decimal_to_string(total_gross)) } else { Value::Null },
            "credited_amount": if amounts_visible { serde_json::json!(decimal_to_string(credited)) } else { Value::Null },
            "adjusted_amount_gross": if amounts_visible { serde_json::json!(decimal_to_string((total_gross - credited).max(Decimal::ZERO))) } else { Value::Null },
            "cash_paid": if amounts_visible { serde_json::json!(decimal_to_string(paid)) } else { Value::Null },
            "prepayment_applied": if amounts_visible { serde_json::json!(decimal_to_string(applied)) } else { Value::Null },
            "prepayment_allocated": if amounts_visible && invoice_type == "advance" { serde_json::json!(decimal_to_string(allocated)) } else { Value::Null },
            "prepayment_available": if amounts_visible && invoice_type == "advance" { serde_json::json!(decimal_to_string(advance_available)) } else { Value::Null },
            "amount_due": if amounts_visible { serde_json::json!(decimal_to_string(due)) } else { Value::Null },
            "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
        }));
    }

    let net_dues = crate::invoices::advance_application::net_open_balances(&open_invoices);
    let mut amount_to_pay = Decimal::ZERO;
    for ((item_index, open), net) in open_item_indexes
        .iter()
        .zip(open_invoices.iter())
        .zip(net_dues.iter())
    {
        amount_to_pay += net.to_pay;
        if let Some(item) = items.get_mut(*item_index).and_then(Value::as_object_mut) {
            item.insert(
                "invoice_balance_due".to_string(),
                serde_json::json!(decimal_to_string(open.due)),
            );
            item.insert(
                "advance_credit".to_string(),
                serde_json::json!(decimal_to_string(net.advance_credit)),
            );
            item.insert(
                "amount_due".to_string(),
                serde_json::json!(decimal_to_string(net.to_pay)),
            );
        }
    }
    let third_party_open_due = third_party_open_invoices
        .iter()
        .zip(crate::invoices::advance_application::net_open_balances(
            &third_party_open_invoices,
        ))
        .filter(|(open, _)| !open.is_advance)
        .fold(Decimal::ZERO, |total, (_, net)| total + net.to_pay);
    let separate_third_party_net = crate::invoices::advance_application::net_open_balances(
        &separate_third_party_open_invoices,
    );
    let mut third_party_due = Decimal::ZERO;
    for ((item_index, open), net) in separate_third_party_item_indexes
        .iter()
        .zip(separate_third_party_open_invoices.iter())
        .zip(separate_third_party_net.iter())
    {
        if !open.is_advance {
            third_party_due += net.to_pay;
        }
        if let Some(item) = items.get_mut(*item_index).and_then(Value::as_object_mut) {
            item.insert(
                "invoice_balance_due".to_string(),
                serde_json::json!(decimal_to_string(open.due)),
            );
            item.insert(
                "advance_credit".to_string(),
                serde_json::json!(decimal_to_string(net.advance_credit)),
            );
            item.insert(
                "amount_due".to_string(),
                serde_json::json!(decimal_to_string(net.to_pay)),
            );
        }
    }

    for row in credit_rows {
        let transaction_type = row
            .try_get::<String, _>("transaction_type")
            .unwrap_or_default();
        let amount = row
            .try_get::<Decimal, _>("amount_gross")
            .unwrap_or(Decimal::ZERO);
        let effective_amount = if transaction_type == "credit_note" {
            -amount
        } else {
            amount
        };
        let amounts_visible = !portal_scope
            || !row
                .try_get::<bool, _>("hide_amounts_from_patient")
                .unwrap_or(true);
        items.push(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "kind": if transaction_type == "credit_note" { "credit_note" } else { "credit_note_reversal" },
            "entry_date": row.try_get::<NaiveDate, _>("issued_on").map(|value| value.to_string()).unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
            "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_default(),
            "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
            "document_number": row.try_get::<String, _>("document_number").unwrap_or_default(),
            "description": row.try_get::<String, _>("reason").unwrap_or_default(),
            "status": if transaction_type == "credit_note" { "credited" } else { "reversed" },
            "payment_state": "invoice_adjustment",
            "amounts_visible": amounts_visible,
            "amount_gross": if amounts_visible { serde_json::json!(decimal_to_string(effective_amount)) } else { Value::Null },
            "currency": currency,
        }));
    }

    let mut external_receivable = Decimal::ZERO;
    let external_item_count: u64;
    match external_data {
        ExternalStatementData::Skipped => {
            external_item_count = 0;
        }
        ExternalStatementData::PortalCount(count) => {
            external_item_count = count;
        }
        ExternalStatementData::StaffRows(external_rows) => {
            external_item_count = external_rows.len() as u64;
            for row in external_rows {
                let paid_by = row
                    .try_get::<String, _>("paid_by")
                    .unwrap_or_else(|_| "unpaid".to_string());
                let service_delivered =
                    row.try_get::<bool, _>("service_delivered").unwrap_or(false);
                let original_receivable = row
                    .try_get::<Decimal, _>("original_receivable_gross")
                    .unwrap_or(Decimal::ZERO);
                let allocated_receivable = row
                    .try_get::<Decimal, _>("allocated_receivable_gross")
                    .unwrap_or(Decimal::ZERO);
                let remaining_receivable = row
                    .try_get::<Decimal, _>("remaining_receivable_gross")
                    .unwrap_or(Decimal::ZERO);
                let liability = row
                    .try_get::<Decimal, _>("provider_liability_gross")
                    .unwrap_or(Decimal::ZERO);
                external_receivable += remaining_receivable;
                let order_service_billed = row
                    .try_get::<bool, _>("order_service_billed")
                    .unwrap_or(false);
                let source_receivable = row
                    .try_get::<Decimal, _>("source_receivable_gross")
                    .unwrap_or(Decimal::ZERO);
                let waived_receivable = row
                    .try_get::<Decimal, _>("waived_receivable_gross")
                    .unwrap_or(Decimal::ZERO);
                let receivable = (original_receivable - waived_receivable).max(Decimal::ZERO);
                let payment_state = if order_service_billed && source_receivable > Decimal::ZERO {
                    "order_service_cost"
                } else if row
                    .try_get::<bool, _>("concierge_sale_billed")
                    .unwrap_or(false)
                    && source_receivable > Decimal::ZERO
                {
                    "concierge_sale_cost"
                } else if waived_receivable > Decimal::ZERO
                    && remaining_receivable <= Decimal::ZERO
                    && allocated_receivable <= Decimal::ZERO
                {
                    "rebilling_waived"
                } else if (receivable > Decimal::ZERO || waived_receivable > Decimal::ZERO)
                    && remaining_receivable <= Decimal::ZERO
                {
                    "reconciled_to_patient_invoice"
                } else {
                    match paid_by.as_str() {
                        "patient" => "patient_paid",
                        "agency" => "gmed_paid_patient_due",
                        _ if service_delivered => "provider_unpaid_patient_due",
                        _ => "provider_unpaid",
                    }
                };
                let created_at = row
                    .try_get::<chrono::DateTime<Utc>, _>("created_at")
                    .map(gmed_doc_engine::app_time::date_of)
                    .unwrap_or_else(|_| gmed_doc_engine::app_time::today());
                let entry_date = row
                    .try_get::<Option<NaiveDate>, _>("invoice_date")
                    .unwrap_or_default()
                    .unwrap_or(created_at);

                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "kind": "external_expense",
                    "entry_date": entry_date.to_string(),
                    "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                    "document_number": row.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
                    "description": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default().unwrap_or_else(|| "External provider".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "payment_state": payment_state,
                    "paid_by": paid_by,
                    "service_delivered": service_delivered,
                    "amounts_visible": true,
                    "amount_gross": decimal_to_string(row.try_get::<Decimal, _>("amount_gross").unwrap_or(Decimal::ZERO)),
                    "patient_receivable": decimal_to_string(receivable),
                    "allocated_receivable": decimal_to_string(allocated_receivable),
                    "remaining_receivable": decimal_to_string(remaining_receivable),
                    "waived_receivable": decimal_to_string(waived_receivable),
                    "provider_liability": decimal_to_string(liability),
                    "amount_due": decimal_to_string(remaining_receivable),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                }));
            }

            for row in service_rows {
                let quantity = row
                    .try_get::<Decimal, _>("quantity")
                    .unwrap_or(Decimal::ZERO);
                let invoiced_quantity = row
                    .try_get::<Decimal, _>("invoiced_quantity")
                    .unwrap_or(Decimal::ZERO);
                let unit_price = row
                    .try_get::<Decimal, _>("unit_price")
                    .unwrap_or(Decimal::ZERO);
                let vat_rate = gmed_shared::money::billed_vat_rate(
                    row.try_get::<bool, _>("is_cost_passthrough")
                        .unwrap_or(false),
                    row.try_get::<Decimal, _>("vat_rate")
                        .unwrap_or(Decimal::ZERO),
                );
                let gross = gmed_shared::money::line_amounts(
                    quantity,
                    unit_price,
                    vat_rate,
                    row.try_get::<Decimal, _>("discount_percent")
                        .unwrap_or(Decimal::ZERO),
                )
                .gross;
                let invoiced_gross = row
                    .try_get::<Decimal, _>("invoiced_gross")
                    .unwrap_or(Decimal::ZERO);
                let gross = if invoiced_quantity >= quantity && invoiced_gross > Decimal::ZERO {
                    invoiced_gross
                } else {
                    gross
                };
                let financial_state = if invoiced_quantity <= Decimal::ZERO
                    && !row.try_get::<bool, _>("patient_billable").unwrap_or(true)
                {
                    "not_billable"
                } else if invoiced_quantity <= Decimal::ZERO {
                    "not_invoiced"
                } else if invoiced_quantity < quantity {
                    "partially_invoiced"
                } else {
                    "invoiced"
                };
                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "kind": "service",
                    "entry_date": row.try_get::<chrono::DateTime<Utc>, _>("created_at").map(|value| gmed_doc_engine::app_time::date_of(value).to_string()).unwrap_or_default(),
                    "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "description": row.try_get::<String, _>("service_name").unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "payment_state": financial_state,
                    "amounts_visible": true,
                    "quantity": decimal_to_string(quantity),
                    "invoiced_quantity": decimal_to_string(invoiced_quantity),
                    "amount_gross": decimal_to_string(gross),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                }));
            }
        }
    }

    items.sort_by(|left, right| {
        right
            .get("entry_date")
            .and_then(Value::as_str)
            .cmp(&left.get("entry_date").and_then(Value::as_str))
    });
    let total_due = amount_to_pay + external_receivable;
    let reconciliation_required = settlement.settlement_invoice_debit > Decimal::ZERO
        && settlement.external_balance > Decimal::ZERO;
    let settlement_complete = !reconciliation_required
        && (!portal_scope || (hidden_amount_count == 0 && external_item_count == 0));
    let balance_side = if !settlement_complete {
        "reconciliation_required"
    } else if settlement.calculated_balance > Decimal::ZERO {
        "debit"
    } else if settlement.calculated_balance < Decimal::ZERO {
        "credit"
    } else {
        "settled"
    };
    let patient_own_balance_side = if !settlement_complete {
        "reconciliation_required"
    } else if settlement.patient_own_balance > Decimal::ZERO {
        "debit"
    } else if settlement.patient_own_balance < Decimal::ZERO {
        "credit"
    } else {
        "settled"
    };

    let mut statement = serde_json::json!({
        "patient_id": patient_id,
        "currency": currency,
        "available_currencies": available_currencies,
        "scope": if portal_scope { "patient_portal" } else { "staff" },
        "recipient_filter": recipient_filter,
        "available_recipients": available_recipients,
        "movements_scope": "patient",
        "amounts_complete": !portal_scope || (hidden_amount_count == 0 && external_item_count == 0),
        "summary": {
            "invoiced_gross": decimal_to_string(invoiced_gross),
            "cash_paid": decimal_to_string(cash_paid),
            "prepayment_applied": decimal_to_string(prepayment_applied),
            "available_prepayment": decimal_to_string(available_prepayment),
            "credit_balance": decimal_to_string(credit_balance),
            "invoice_due": decimal_to_string(invoice_due),
            "amount_to_pay": decimal_to_string(amount_to_pay),
            "external_receivable": if portal_scope { Value::Null } else { serde_json::json!(decimal_to_string(external_receivable)) },
            "total_due": if reconciliation_required || (portal_scope && (hidden_amount_count > 0 || external_item_count > 0)) { Value::Null } else { serde_json::json!(decimal_to_string(total_due)) },
            "reconciliation_required": reconciliation_required,
            "opening_balance": decimal_to_string(settlement.opening_balance),
            "debit_total": decimal_to_string(settlement.debit_total),
            "credit_total": decimal_to_string(settlement.credit_total),
            "calculated_balance": decimal_to_string(settlement.calculated_balance),
            "closing_balance": if settlement_complete { serde_json::json!(decimal_to_string(settlement.calculated_balance)) } else { Value::Null },
            "provisional_balance": if reconciliation_required && !portal_scope { serde_json::json!(decimal_to_string(settlement.calculated_balance)) } else { Value::Null },
            "balance_side": balance_side,
            "unreconciled_external_debit": if reconciliation_required { serde_json::json!(decimal_to_string(settlement.external_balance)) } else { serde_json::json!("0") },
        },
        "redaction": {
            "hidden_invoice_amount_count": hidden_amount_count,
            "external_expense_count": if portal_scope { external_item_count } else { 0 },
            "services_hidden": portal_scope,
        },
        "movements": settlement.movements,
        "items": items,
    });
    statement["summary"]["third_party_invoiced_gross"] = if portal_scope {
        serde_json::json!(decimal_to_string(third_party_invoiced))
    } else {
        Value::Null
    };
    statement["summary"]["third_party_due"] = if portal_scope {
        serde_json::json!(decimal_to_string(third_party_due))
    } else {
        Value::Null
    };
    statement["summary"]["third_party_open_due"] =
        serde_json::json!(decimal_to_string(third_party_open_due));
    statement["summary"]["third_party_net_balance"] =
        serde_json::json!(decimal_to_string(settlement.third_party_net_balance));
    statement["summary"]["patient_own_balance"] = if settlement_complete {
        serde_json::json!(decimal_to_string(settlement.patient_own_balance))
    } else {
        Value::Null
    };
    statement["summary"]["patient_own_provisional_balance"] =
        if reconciliation_required && !portal_scope {
            serde_json::json!(decimal_to_string(settlement.patient_own_balance))
        } else {
            Value::Null
        };
    statement["summary"]["patient_own_balance_side"] = serde_json::json!(patient_own_balance_side);
    statement["summary"]["patient_own_available_prepayment"] =
        serde_json::json!(decimal_to_string(patient_own_available_prepayment));
    statement
}

pub(super) async fn get_patient_account_statement<D: PatientFinancialsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Query(query): Query<PatientFinancialQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_read_patient_financials(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_patient_access_with_deps(&deps, &state, &auth, patient_id).await {
        return resp;
    }
    if let Err(message) = parse_query_date(query.from.as_deref(), "from") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
    }
    if let Err(message) = parse_query_date(query.to.as_deref(), "to") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
    }
    if let Err(message) = parse_query_currency(query.currency.as_deref()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
    }

    match load_patient_account_statement(&state, patient_id, &query, false, None).await {
        Ok(statement) => Json(statement).into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load patient account statement");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient account statement",
            )
        }
    }
}

pub(super) async fn get_my_account_statement<D: PatientFinancialsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<PatientFinancialQuery>,
    deps: D,
) -> axum::response::Response {
    if auth.role != Role::Patient {
        return err(StatusCode::FORBIDDEN, "Patient access required");
    }
    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };
    if let Err(message) = parse_query_date(query.from.as_deref(), "from") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
    }
    if let Err(message) = parse_query_date(query.to.as_deref(), "to") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
    }
    if let Err(message) = parse_query_currency(query.currency.as_deref()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
    }
    let portal_query = PatientFinancialQuery {
        from: query.from,
        to: query.to,
        order_id: None,
        package_id: None,
        include_pass_through: None,
        currency: query.currency,
        payer: None,
    };
    match load_patient_account_statement(
        &state,
        patient_id,
        &portal_query,
        true,
        Some(auth.user_id),
    )
    .await
    {
        Ok(statement) => Json(statement).into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load portal account statement");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load account statement",
            )
        }
    }
}
