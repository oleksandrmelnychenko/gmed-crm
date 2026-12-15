use super::*;

macro_rules! order_invoice_shares_cte {
    () => {
        r#"invoice_credit_totals AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END)
                          FILTER (WHERE COALESCE(jsonb_typeof(transaction.line_items), '') <> 'array'), 0) AS unlined_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END)
                          FILTER (WHERE COALESCE(jsonb_typeof(transaction.line_items), '') <> 'array'), 0) AS unlined_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END)
                          FILTER (WHERE COALESCE(jsonb_typeof(transaction.line_items), '') <> 'array'), 0) AS unlined_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           ), orderless_line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(credited.value ->> 'invoice_line_index', '')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(transaction.line_items) = 'array'
                        THEN transaction.line_items ELSE '[]'::jsonb END
               ) AS credited(value)
               WHERE invoice.order_id IS NULL
                 AND invoice.patient_id = $3
                 AND UPPER(invoice.currency) = $2
               GROUP BY 1, 2
           ), orderless_own_lines AS (
               SELECT invoice.id AS invoice_id,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS own_net,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS own_vat,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS own_gross,
                      COALESCE(SUM(COALESCE(credit.amount_net, 0)), 0) AS credited_net,
                      COALESCE(SUM(COALESCE(credit.amount_vat, 0)), 0) AS credited_vat,
                      COALESCE(SUM(COALESCE(credit.amount_gross, 0)), 0) AS credited_gross
               FROM invoices invoice
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                        THEN invoice.line_items ELSE '[]'::jsonb END
               ) WITH ORDINALITY AS line(value, position)
               LEFT JOIN orderless_line_credits credit
                      ON credit.invoice_id = invoice.id
                     AND credit.invoice_line_index = (line.position - 1)::INTEGER
               WHERE invoice.order_id IS NULL
                 AND invoice.patient_id = $3
                 AND UPPER(invoice.currency) = $2
                 AND line.value ->> 'source_order_id' = $1::TEXT
               GROUP BY invoice.id
           ), orderless_shares AS (
               SELECT own.invoice_id,
                      own.own_net,
                      own.own_vat,
                      own.own_gross,
                      ROUND(own.credited_net + CASE WHEN invoice.total_net > 0
                          THEN COALESCE(credit.unlined_net, 0) * own.own_net / invoice.total_net
                          ELSE 0 END, 2) AS credited_net,
                      ROUND(own.credited_vat + CASE WHEN invoice.total_vat > 0
                          THEN COALESCE(credit.unlined_vat, 0) * own.own_vat / invoice.total_vat
                          ELSE 0 END, 2) AS credited_vat,
                      ROUND(own.credited_gross + CASE WHEN invoice.total_gross > 0
                          THEN COALESCE(credit.unlined_gross, 0) * own.own_gross / invoice.total_gross
                          ELSE 0 END, 2) AS credited_gross,
                      invoice.total_gross,
                      invoice.total_gross - COALESCE(credit.amount_gross, 0) AS invoice_due_gross
               FROM orderless_own_lines own
               JOIN invoices invoice ON invoice.id = own.invoice_id
               LEFT JOIN invoice_credit_totals credit ON credit.invoice_id = invoice.id
           ), order_invoice_shares AS (
               SELECT invoice.id AS invoice_id,
                      invoice.total_net AS own_net,
                      invoice.total_vat AS own_vat,
                      invoice.total_gross AS own_gross,
                      COALESCE(credit.amount_net, 0) AS credited_net,
                      COALESCE(credit.amount_vat, 0) AS credited_vat,
                      COALESCE(credit.amount_gross, 0) AS credited_gross,
                      1::NUMERIC AS paid_share
               FROM invoices invoice
               LEFT JOIN invoice_credit_totals credit ON credit.invoice_id = invoice.id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               UNION ALL
               SELECT share.invoice_id,
                      share.own_net,
                      share.own_vat,
                      share.own_gross,
                      share.credited_net,
                      share.credited_vat,
                      share.credited_gross,
                      -- What is paid on the invoice goes to its orders by what
                      -- each still asks for after the credit notes.
                      ROUND(CASE
                          WHEN share.invoice_due_gross > 0
                              THEN LEAST(GREATEST(
                                  (share.own_gross - share.credited_gross) / share.invoice_due_gross, 0), 1)
                          WHEN share.total_gross > 0
                              THEN LEAST(GREATEST(share.own_gross / share.total_gross, 0), 1)
                          ELSE 0
                      END, 10) AS paid_share
               FROM orderless_shares share
           )"#
    };
}

pub(super) async fn get_order_economics<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    if let Err(response) = require_full_order_read(&auth) {
        return response;
    }

    let order = match sqlx::query(
        r#"SELECT id, patient_id, UPPER(currency) AS currency
           FROM orders
           WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order economics context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let patient_id = order
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    match can_access_order(&state, &auth, order_id, patient_id, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let currency = order
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let mut economics_transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "begin order economics snapshot");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    if let Err(error) = sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *economics_transaction)
        .await
    {
        tracing::error!(error = %error, order_id = %order_id, "configure order economics snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order economics",
        );
    }

    let invoice = match sqlx::query(concat!(
        "WITH ",
        order_invoice_shares_cte!(),
        r#", payments AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'payment'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_payment_transactions transaction
               WHERE transaction.invoice_id IN (SELECT invoice_id FROM order_invoice_shares)
               GROUP BY transaction.invoice_id
           ), refunds AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'refund'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_refund_transactions transaction
               WHERE transaction.invoice_id IN (SELECT invoice_id FROM order_invoice_shares)
               GROUP BY transaction.invoice_id
           ), eligible AS (
               SELECT share.own_net AS total_net,
                      share.own_vat AS total_vat,
                      share.own_gross AS total_gross,
                      share.credited_net,
                      share.credited_vat,
                      share.credited_gross,
                      -- The order's part of what was paid on the invoice.
                      ROUND((GREATEST(COALESCE(payments.amount_gross, 0) - COALESCE(refunds.amount_gross, 0), 0)
                             + COALESCE(invoice.prepayment_applied_amount, 0)) * share.paid_share, 2) AS settled_gross,
                      ROUND((COALESCE(payments.amount_gross, 0) - COALESCE(refunds.amount_gross, 0)
                             + COALESCE(invoice.prepayment_applied_amount, 0)) * share.paid_share, 2) AS paid_gross
               FROM order_invoice_shares share
               JOIN invoices invoice ON invoice.id = share.invoice_id
               LEFT JOIN payments ON payments.invoice_id = invoice.id
               LEFT JOIN refunds ON refunds.invoice_id = invoice.id
               WHERE invoice.invoice_type <> 'advance'
                 AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
           )
           SELECT COALESCE(SUM(GREATEST(total_net - credited_net, 0)), 0) AS revenue_net,
                  COALESCE(SUM(GREATEST(total_vat - credited_vat, 0)), 0) AS revenue_vat,
                  COALESCE(SUM(GREATEST(total_gross - credited_gross, 0)), 0) AS revenue_gross,
                  COALESCE(SUM(credited_net), 0) AS credited_net,
                  COALESCE(SUM(credited_vat), 0) AS credited_vat,
                  COALESCE(SUM(credited_gross), 0) AS credited_gross,
                  COALESCE(SUM(LEAST(
                      GREATEST(total_gross - credited_gross, 0),
                      settled_gross
                  )), 0) AS invoice_settled_gross,
                  COALESCE(SUM(GREATEST(
                      total_gross - credited_gross - paid_gross,
                      0
                  )), 0) AS invoice_outstanding_gross,
                  (SELECT COUNT(*)
                   FROM invoices mismatched
                   WHERE mismatched.order_id = $1
                     AND mismatched.status IN ('sent', 'partially_paid', 'paid', 'overdue')
                     AND UPPER(mismatched.currency) <> $2) AS currency_mismatch_count
           FROM eligible"#
    ))
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load recognized order revenue");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    let advances = match sqlx::query(
        r#"WITH credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           ), payments AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'payment'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_payment_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           ), refunds AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'refund'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_refund_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           )
           SELECT
               COALESCE(SUM(GREATEST(invoice.total_gross - COALESCE(credits.amount_gross, 0), 0))
                   FILTER (WHERE invoice.invoice_type = 'advance'), 0) AS advance_invoiced_gross,
               COALESCE(SUM(GREATEST(
                   invoice.total_gross - COALESCE(credits.amount_gross, 0)
                       - COALESCE(payments.amount_gross, 0) + COALESCE(refunds.amount_gross, 0),
                   0
               )) FILTER (WHERE invoice.invoice_type = 'advance'), 0) AS advance_outstanding_gross,
               COALESCE(SUM(COALESCE(invoice.prepayment_applied_amount, 0))
                   FILTER (WHERE invoice.invoice_type <> 'advance'), 0) AS prepayment_applied_gross
           FROM invoices invoice
           LEFT JOIN credits ON credits.invoice_id = invoice.id
           LEFT JOIN payments ON payments.invoice_id = invoice.id
           LEFT JOIN refunds ON refunds.invoice_id = invoice.id
           WHERE invoice.order_id = $1
             AND UPPER(invoice.currency) = $2
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order advance invoices");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    let cash = match sqlx::query(concat!(
        "WITH ",
        order_invoice_shares_cte!(),
        r#", payments AS (
               SELECT COALESCE(SUM(ROUND(CASE WHEN transaction.transaction_type = 'payment'
                                              THEN transaction.amount_gross ELSE -transaction.amount_gross END
                                         * share.paid_share, 2)), 0) AS amount
               FROM invoice_payment_transactions transaction
               JOIN order_invoice_shares share ON share.invoice_id = transaction.invoice_id
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.status <> 'cancelled'
                 AND COALESCE(transaction.payment_method, '') <> 'credit_transfer'
           ), refunds AS (
               SELECT COALESCE(SUM(ROUND(CASE WHEN transaction.transaction_type = 'refund'
                                              THEN transaction.amount_gross ELSE -transaction.amount_gross END
                                         * share.paid_share, 2)), 0) AS amount
               FROM invoice_refund_transactions transaction
               JOIN order_invoice_shares share ON share.invoice_id = transaction.invoice_id
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.status <> 'cancelled'
                 AND COALESCE(transaction.payment_method, '') <> 'credit_transfer'
           )
           SELECT payments.amount AS received_gross,
                  refunds.amount AS refunded_gross,
                  payments.amount - refunds.amount AS collected_gross
           FROM payments CROSS JOIN refunds"#
    ))
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order cash journal");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    let held = match sqlx::query(concat!(
        "WITH ",
        order_invoice_shares_cte!(),
        r#"
           SELECT
               COALESCE(SUM(ROUND(GREATEST(
                   LEAST(invoice.paid_amount, invoice.total_gross - invoice.credited_amount)
                   - COALESCE((
                       SELECT SUM(allocation.amount_gross)
                       FROM invoice_prepayment_allocations allocation
                       WHERE allocation.advance_invoice_id = invoice.id
                   ), 0),
                   0
               ) * share.paid_share, 2)) FILTER (WHERE invoice.invoice_type = 'advance'), 0) AS advance_available_gross,
               COALESCE(SUM(ROUND(invoice.prepayment_applied_amount * share.paid_share, 2))
                   FILTER (WHERE invoice.invoice_type <> 'advance'), 0) AS advance_applied_gross,
               COALESCE(SUM(ROUND(GREATEST(
                   invoice.paid_amount + invoice.prepayment_applied_amount
                   - (invoice.total_gross - invoice.credited_amount),
                   0
               ) * share.paid_share, 2)), 0) AS patient_credit_gross
           FROM invoices invoice
           JOIN order_invoice_shares share ON share.invoice_id = invoice.id
           WHERE invoice.status NOT IN ('draft', 'cancelled')"#
    ))
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order patient credit");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let advance_available_gross = held
        .try_get::<rust_decimal::Decimal, _>("advance_available_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let patient_credit_gross = held
        .try_get::<rust_decimal::Decimal, _>("patient_credit_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let patient_open_gross = order_patient_open_gross(
        invoice
            .try_get::<rust_decimal::Decimal, _>("invoice_outstanding_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO),
        advances
            .try_get::<rust_decimal::Decimal, _>("advance_outstanding_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO),
        advance_available_gross,
        patient_credit_gross,
    );

    let external = match sqlx::query(
        r#"SELECT
               COALESCE(SUM(amount_net) FILTER (
                   WHERE status <> 'cancelled'
                     AND paid_by <> 'patient'
                     AND (service_delivered OR status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS incurred_net,
               COALESCE(SUM(amount_vat) FILTER (
                   WHERE status <> 'cancelled'
                     AND paid_by <> 'patient'
                     AND (service_delivered OR status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS incurred_vat,
               COALESCE(SUM(amount_gross) FILTER (
                   WHERE status <> 'cancelled'
                     AND paid_by <> 'patient'
                     AND (service_delivered OR status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS incurred_gross,
               COALESCE(SUM(amount_gross) FILTER (
                   WHERE status <> 'cancelled' AND paid_by = 'patient'
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS patient_paid_direct_gross,
               COALESCE(SUM(settlement.company_paid_gross) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS company_paid_gross,
               -- Still to pay: approved invoices only; one in review is a
               -- cost of a delivered service but no debt yet (owner
               -- 2026-12-09, QA T5-39).
               COALESCE(SUM(settlement.remaining_provider_liability_gross) FILTER (
                   WHERE external.status IN ('approved', 'overdue', 'paid')
                     AND external.paid_by <> 'patient'
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS remaining_liability_gross,
               COALESCE(SUM(receivable.remaining_receivable_gross) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS unbilled_patient_receivable_gross,
               COUNT(*) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND UPPER(external.currency) <> $2
               ) AS currency_mismatch_count,
               COUNT(*) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND (external.amount_net < 0 OR external.amount_vat < 0
                          OR external.amount_gross < 0
                          OR external.amount_net + external.amount_vat <> external.amount_gross)
               ) AS amount_mismatch_count,
               COUNT(*) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
                     AND external.order_leistung_id IS NULL
                     -- A posted Concierge receipt has no order line by design
                     -- (owner 2026-11-12 #1): nothing to fix (QA 2026-11-13, F-B4).
                     AND external.source_concierge_expense_id IS NULL
               ) AS unassigned_cost_count,
               COALESCE(SUM(external.amount_gross) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND external.order_leistung_id IS NULL
                     AND external.source_concierge_expense_id IS NULL
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS unassigned_cost_gross,
               COALESCE(SUM(external.amount_net) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
                     AND external.order_leistung_id IS NULL
                     AND NOT receivable.concierge_sale_billed
                     AND (
                         receivable.released_allocated_receivable_gross > 0
                         OR (external.source_concierge_expense_id IS NOT NULL
                             AND receivable.patient_receivable_gross > 0)
                     )
               ), 0) AS unlinked_passthrough_cost_net
           FROM external_invoices external
           JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = external.id
           WHERE external.order_id = $1"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order provider costs");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    let service_rows = match sqlx::query(
        r#"WITH legacy_credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (
                   invoice.order_id = $1
                   OR (
                       invoice.order_id IS NULL
                       AND EXISTS (
                           SELECT 1 FROM invoice_service_billings billing
                           WHERE billing.invoice_id = invoice.id
                             AND billing.order_id = $1
                       )
                   )
               )
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NULL
               GROUP BY transaction.invoice_id
           ), line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(
                          invoice.line_items
                              -> ((credited.value ->> 'invoice_line_index')::INTEGER)
                              ->> 'quote_line_index',
                          ''
                      )::INTEGER AS quote_line_index,
                      (credited.value ->> 'invoice_line_index')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(transaction.line_items) AS credited(value)
               WHERE (
                   invoice.order_id = $1
                   OR (
                       invoice.order_id IS NULL
                       AND EXISTS (
                           SELECT 1 FROM invoice_service_billings billing
                           WHERE billing.invoice_id = invoice.id
                             AND billing.order_id = $1
                       )
                   )
               )
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
                 AND jsonb_typeof(invoice.line_items) = 'array'
               GROUP BY 1, 2, 3
           ), service_revenue AS (
               -- Estimate allocations, lines outside the estimate (QA3 D
               -- S2-1) and a final's credit of a never delivered quantity
               -- (negative, QA3 C S1-1), including orderless patient invoices
               -- attributed back to their order via `invoice_service_billings`.
               SELECT allocation.order_leistung_id,
                      COALESCE(SUM(CASE WHEN allocation.amount_net < 0 THEN allocation.amount_net
                          ELSE GREATEST(
                          CASE WHEN invoice.total_net > 0 THEN allocation.amount_net
                               * GREATEST(invoice.total_net - COALESCE(legacy.amount_net, 0), 0)
                               / invoice.total_net ELSE allocation.amount_net END
                          - COALESCE(line_credit.amount_net, 0),
                          0
                      ) END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN allocation.amount_gross < 0 THEN allocation.amount_vat
                          ELSE GREATEST(
                          CASE WHEN invoice.total_vat > 0 THEN allocation.amount_vat
                               * GREATEST(invoice.total_vat - COALESCE(legacy.amount_vat, 0), 0)
                               / invoice.total_vat ELSE 0 END
                          - COALESCE(line_credit.amount_vat, 0),
                          0
                      ) END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN allocation.amount_gross < 0 THEN allocation.amount_gross
                          ELSE GREATEST(
                          CASE WHEN invoice.total_gross > 0 THEN allocation.amount_gross
                               * GREATEST(invoice.total_gross - COALESCE(legacy.amount_gross, 0), 0)
                               / invoice.total_gross ELSE allocation.amount_gross END
                          - COALESCE(line_credit.amount_gross, 0),
                          0
                      ) END), 0) AS amount_gross
               FROM invoice_service_billings allocation
               JOIN invoices invoice ON invoice.id = allocation.invoice_id
               LEFT JOIN legacy_credits legacy ON legacy.invoice_id = invoice.id
               LEFT JOIN line_credits line_credit
                      ON line_credit.invoice_id = invoice.id
                     AND (
                         CASE
                             WHEN allocation.invoice_line_index IS NOT NULL
                                 THEN line_credit.invoice_line_index = allocation.invoice_line_index
                             ELSE line_credit.quote_line_index = allocation.quote_line_index
                         END
                     )
               WHERE UPPER(invoice.currency) = $2
                 AND allocation.order_id = $1
                 AND invoice.invoice_type <> 'advance'
                 AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
                 AND allocation.order_leistung_id IS NOT NULL
               GROUP BY allocation.order_leistung_id
           ), service_cost AS (
               SELECT external.order_leistung_id,
                      COALESCE(SUM(external.amount_net), 0) AS amount_net,
                      COALESCE(SUM(external.amount_vat), 0) AS amount_vat,
                      COALESCE(SUM(external.amount_gross), 0) AS amount_gross,
                      COALESCE(SUM(settlement.company_paid_gross), 0) AS paid_gross,
                      -- Approved invoices only (QA T5-39), as in the order total.
                      COALESCE(SUM(settlement.remaining_provider_liability_gross) FILTER (
                          WHERE external.status IN ('approved', 'overdue', 'paid')
                      ), 0) AS unpaid_gross
               FROM external_invoices external
               JOIN external_invoice_provider_settlement_balances settlement
                 ON settlement.external_invoice_id = external.id
               WHERE external.order_id = $1
                 AND external.order_leistung_id IS NOT NULL
                 AND external.status <> 'cancelled'
                 AND external.paid_by <> 'patient'
                 AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                 AND UPPER(external.currency) = $2
                 AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                 AND external.amount_net + external.amount_vat = external.amount_gross
               GROUP BY external.order_leistung_id
           )
           SELECT service.id,
                  COALESCE(service.agency_service_name_snapshot, service.description) AS name,
                  service.description,
                  -- The catalogue's key and Russian name: the UI shows the
                  -- service in its language like the service list (QA D3-03).
                  COALESCE(service.agency_service_key_snapshot, catalog.service_key) AS agency_service_key,
                  catalog.service_name AS catalog_service_name,
                  catalog.name_ru AS catalog_name_ru,
                  service.status,
                  service.is_cost_passthrough,
                  service.patient_billable,
                  service.basket_added_at IS NOT NULL AS basket_item,
                  UPPER(service.currency) AS currency,
                  CASE WHEN service.quantity > 0
                             AND service.quantity <= 1000000
                             AND service.unit_price_snapshot >= 0
                             AND service.unit_price_snapshot <= 9999999999.99
                             AND service.vat_rate_snapshot BETWEEN 0 AND 100
                             AND service.quantity * service.unit_price_snapshot <= 9999999999.99
                       THEN service.quantity ELSE 0 END AS quantity,
                  CASE WHEN service.quantity > 0
                             AND service.quantity <= 1000000
                             AND service.unit_price_snapshot >= 0
                             AND service.unit_price_snapshot <= 9999999999.99
                             AND service.vat_rate_snapshot BETWEEN 0 AND 100
                             AND service.quantity * service.unit_price_snapshot <= 9999999999.99
                       THEN service.unit_price_snapshot ELSE 0 END AS unit_price_snapshot,
                  CASE WHEN service.vat_rate_snapshot BETWEEN 0 AND 100
                       THEN service.vat_rate_snapshot ELSE 0 END AS vat_rate_snapshot,
                  service.discount_percent,
                  COALESCE(
                      service.quantity > 0
                      AND service.quantity <= 1000000
                      AND service.unit_price_snapshot >= 0
                      AND service.unit_price_snapshot <= 9999999999.99
                      AND service.vat_rate_snapshot BETWEEN 0 AND 100
                      AND service.quantity * service.unit_price_snapshot <= 9999999999.99,
                      false
                  ) AS calculation_valid,
                  service.planned_partner_cost_net,
                  service.planned_partner_cost_vat,
                  service.planned_partner_cost_gross,
                  COALESCE(revenue.amount_net, 0) AS actual_revenue_net,
                  COALESCE(revenue.amount_vat, 0) AS actual_revenue_vat,
                  COALESCE(revenue.amount_gross, 0) AS actual_revenue_gross,
                  COALESCE(cost.amount_net, 0) AS actual_cost_net,
                  COALESCE(cost.amount_vat, 0) AS actual_cost_vat,
                  COALESCE(cost.amount_gross, 0) AS actual_cost_gross,
                  COALESCE(cost.paid_gross, 0) AS partner_paid_gross,
                  COALESCE(cost.unpaid_gross, 0) AS partner_unpaid_gross
           FROM order_leistungen service
           LEFT JOIN service_revenue revenue ON revenue.order_leistung_id = service.id
           LEFT JOIN service_cost cost ON cost.order_leistung_id = service.id
           LEFT JOIN agency_service_catalog catalog ON catalog.id = service.agency_service_id
           WHERE service.order_id = $1
           ORDER BY service.created_at, service.id"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order service economics");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };
    let concierge_rows = match sqlx::query(
        r#"SELECT service.id,
                  service.title,
                  service.service_kind,
                  service.status,
                  service.billing_status,
                  UPPER(service.currency) AS currency,
                  service.quantity,
                  service.unit_price,
                  service.starts_at
           FROM concierge_services service
           LEFT JOIN appointments appointment ON appointment.id = service.appointment_id
           WHERE COALESCE(service.order_id, appointment.order_id) = $1
             AND service.status <> 'cancelled'
             AND service.billing_status NOT IN ('waived', 'reversed')
             AND service.unit_price IS NOT NULL
             AND service.unit_price > 0
             AND service.quantity > 0
             -- A service whose receipt a live invoice re-bills is billed at
             -- cost, not at its sale price (QA D-02); it is not «готово к
             -- выставлению счёта» any more (QA T7-11), as in the budget.
             AND NOT EXISTS (
                 SELECT 1
                 FROM concierge_receipt_services receipt_service
                 JOIN external_invoices external
                   ON external.id = receipt_service.external_invoice_id
                  AND external.status <> 'cancelled'
                 JOIN external_invoice_patient_invoice_allocations allocation
                   ON allocation.external_invoice_id = receipt_service.external_invoice_id
                  AND allocation.reversed_at IS NULL
                 JOIN invoices rebilling ON rebilling.id = allocation.patient_invoice_id
                 WHERE receipt_service.concierge_service_id = service.id
                   AND rebilling.status <> 'cancelled'
                   AND NOT (rebilling.total_gross > 0
                            AND COALESCE(rebilling.credited_amount, 0) >= rebilling.total_gross)
             )
           ORDER BY service.starts_at NULLS LAST, service.created_at, service.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order concierge sales");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let concierge_invoiced_rows = match sqlx::query(
        r#"WITH legacy_credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NULL
               GROUP BY transaction.invoice_id
           ), line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(credited.value ->> 'invoice_line_index', '')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(transaction.line_items) AS credited(value)
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
                 AND jsonb_typeof(transaction.line_items) = 'array'
               GROUP BY 1, 2
           )
           SELECT link.concierge_service_id,
                  COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_net > 0 THEN link.amount_net
                           * GREATEST(invoice.total_net - COALESCE(legacy.amount_net, 0), 0)
                           / invoice.total_net ELSE 0 END
                      - COALESCE(line_credit.amount_net, 0),
                      0
                  )), 0) AS amount_net,
                  COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_vat > 0 THEN link.amount_vat
                           * GREATEST(invoice.total_vat - COALESCE(legacy.amount_vat, 0), 0)
                           / invoice.total_vat ELSE 0 END
                      - COALESCE(line_credit.amount_vat, 0),
                      0
                  )), 0) AS amount_vat,
                  COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_gross > 0 THEN link.amount_gross
                           * GREATEST(invoice.total_gross - COALESCE(legacy.amount_gross, 0), 0)
                           / invoice.total_gross ELSE 0 END
                      - COALESCE(line_credit.amount_gross, 0),
                      0
                  )), 0) AS amount_gross
           FROM invoice_concierge_service_lines link
           JOIN invoices invoice ON invoice.id = link.invoice_id
           LEFT JOIN legacy_credits legacy ON legacy.invoice_id = invoice.id
           LEFT JOIN line_credits line_credit
                  ON line_credit.invoice_id = invoice.id
                 AND line_credit.invoice_line_index = link.invoice_line_index
           WHERE (
                 invoice.order_id = $1
                 OR (
                     invoice.order_id IS NULL
                     AND invoice.patient_id = $3
                     AND invoice.line_items -> link.invoice_line_index ->> 'source_order_id' = $1::TEXT
                 )
             )
             AND UPPER(invoice.currency) = $2
             AND invoice.invoice_type <> 'advance'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
           GROUP BY link.concierge_service_id"#,
    )
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order concierge invoice lines");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let concierge_invoiced = concierge_invoiced_revenue(&concierge_invoiced_rows);
    let rebilled_receipts_net = match sqlx::query_scalar::<_, rust_decimal::Decimal>(
        r#"WITH legacy_credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NULL
               GROUP BY transaction.invoice_id
           ), line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(credited.value ->> 'invoice_line_index', '')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(transaction.line_items) AS credited(value)
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
                 AND jsonb_typeof(transaction.line_items) = 'array'
               GROUP BY 1, 2
           )
           SELECT COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_net > 0
                           THEN COALESCE(NULLIF(line.value ->> 'line_net', '')::NUMERIC, 0)
                                * GREATEST(invoice.total_net - COALESCE(legacy.amount_net, 0), 0)
                                / invoice.total_net
                           ELSE 0 END
                      - COALESCE(line_credit.amount_net, 0),
                      0
                  )), 0)
           FROM invoices invoice
           CROSS JOIN LATERAL jsonb_array_elements(
               CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                    THEN invoice.line_items ELSE '[]'::jsonb END
           ) WITH ORDINALITY AS line(value, position)
           LEFT JOIN legacy_credits legacy ON legacy.invoice_id = invoice.id
           LEFT JOIN line_credits line_credit
                  ON line_credit.invoice_id = invoice.id
                 AND line_credit.invoice_line_index = line.position - 1
           WHERE (
                 invoice.order_id = $1
                 OR (
                     invoice.order_id IS NULL
                     AND invoice.patient_id = $3
                     AND line.value ->> 'source_order_id' = $1::TEXT
                 )
             )
             AND UPPER(invoice.currency) = $2
             AND invoice.invoice_type <> 'advance'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
             AND line.value ->> 'source' = 'external_invoice'
             AND COALESCE(line.value ->> 'source_order_leistung_id', '') = ''"#,
    )
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(value) => value.round_commercial(2),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order re-billed receipts");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let counterparty_rows = match sqlx::query(
        r#"SELECT invoice.id,
                  invoice.invoice_number,
                  invoice.status::text AS status,
                  UPPER(invoice.currency) AS currency,
                  COALESCE(invoice.recipient_snapshot ->> 'name', invoice.payer_contact_name) AS recipient_name,
                  GREATEST(invoice.total_net - credit.amount_net, 0) AS revenue_net,
                  GREATEST(invoice.total_vat - credit.amount_vat, 0) AS revenue_vat,
                  GREATEST(invoice.total_gross - credit.amount_gross, 0) AS revenue_gross,
                  GREATEST(invoice.total_gross - invoice.credited_amount - invoice.paid_amount, 0) AS outstanding_gross,
                  -- Lines and active credit notes: the pass-through part
                  -- stays out of the margin (owner 2026-12-09, QA T5-41).
                  invoice.line_items,
                  invoice.total_net,
                  COALESCE((
                      SELECT jsonb_agg(jsonb_build_object(
                                 'amount_net', credit_note.amount_net,
                                 'line_items', credit_note.line_items
                             ) ORDER BY credit_note.created_at, credit_note.id)
                      FROM invoice_credit_note_transactions credit_note
                      WHERE credit_note.invoice_id = invoice.id
                        AND credit_note.transaction_type = 'credit_note'
                        AND NOT EXISTS (
                            SELECT 1 FROM invoice_credit_note_transactions reversal
                            WHERE reversal.reverses_transaction_id = credit_note.id
                              AND reversal.transaction_type = 'reversal'
                        )
                  ), '[]'::jsonb) AS active_credits
           FROM invoices invoice
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               WHERE transaction.invoice_id = invoice.id
           ) credit
           WHERE invoice.related_order_id = $1
             AND invoice.invoice_scope = 'counterparty'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
           ORDER BY invoice.issued_at, invoice.created_at, invoice.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order counterparty invoices");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    if let Err(error) = economics_transaction.commit().await {
        tracing::error!(error = %error, order_id = %order_id, "commit order economics snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order economics",
        );
    }

    let margin_visible = matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant);
    let currency_mismatch_count = external
        .try_get::<i64, _>("currency_mismatch_count")
        .unwrap_or_default();
    let invoice_currency_mismatch_count = invoice
        .try_get::<i64, _>("currency_mismatch_count")
        .unwrap_or_default();
    let amount_mismatch_count = external
        .try_get::<i64, _>("amount_mismatch_count")
        .unwrap_or_default();
    let service_currency_mismatch_count = service_rows
        .iter()
        .filter(|row| {
            row.try_get::<String, _>("currency")
                .is_ok_and(|service_currency| service_currency != currency)
        })
        .count();
    let service_amount_mismatch_count = service_rows
        .iter()
        .filter(|row| !row.try_get::<bool, _>("calculation_valid").unwrap_or(false))
        .count();
    let economics_valid = currency_mismatch_count == 0
        && invoice_currency_mismatch_count == 0
        && amount_mismatch_count == 0
        && service_currency_mismatch_count == 0
        && service_amount_mismatch_count == 0;

    let revenue_net = invoice
        .try_get::<rust_decimal::Decimal, _>("revenue_net")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let incurred_net = external
        .try_get::<rust_decimal::Decimal, _>("incurred_net")
        .unwrap_or(rust_decimal::Decimal::ZERO);

    let mut planned_revenue_net = rust_decimal::Decimal::ZERO;
    let mut planned_revenue_vat = rust_decimal::Decimal::ZERO;
    let mut planned_cost_net = rust_decimal::Decimal::ZERO;
    let mut planned_cost_vat = rust_decimal::Decimal::ZERO;
    let mut planned_cost_gross = rust_decimal::Decimal::ZERO;
    let mut assigned_revenue_net = rust_decimal::Decimal::ZERO;
    let mut planned_passthrough = PassthroughAmounts::default();
    let mut actual_passthrough = PassthroughAmounts::default();
    let has_planned_billable = service_rows.iter().any(|row| {
        let cancelled = row
            .try_get::<String, _>("status")
            .is_ok_and(|status| status == "cancelled");
        let billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
        let basket_item = row.try_get::<bool, _>("basket_item").unwrap_or(false);
        !cancelled && billable && !basket_item
    });
    let services = service_rows
        .into_iter()
        .map(|row| {
            let service_currency = row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| currency.clone());
            let currency_matches_order = service_currency == currency;
            let calculation_valid = row
                .try_get::<bool, _>("calculation_valid")
                .unwrap_or(false);
            let cancelled = row
                .try_get::<String, _>("status")
                .is_ok_and(|status| status == "cancelled");
            let is_cost_passthrough = row
                .try_get::<bool, _>("is_cost_passthrough")
                .unwrap_or(false);
            let patient_billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
            let basket_item = row.try_get::<bool, _>("basket_item").unwrap_or(false);
            let counts_as_planned = economics_line_counts_as_planned(
                currency_matches_order,
                calculation_valid,
                cancelled,
                patient_billable,
                basket_item,
                has_planned_billable,
            );
            let quantity = row
                .try_get::<rust_decimal::Decimal, _>("quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let unit_price = row
                .try_get::<rust_decimal::Decimal, _>("unit_price_snapshot")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let vat_rate = if is_cost_passthrough {
                rust_decimal::Decimal::ZERO
            } else {
                row.try_get::<rust_decimal::Decimal, _>("vat_rate_snapshot")
                    .unwrap_or(rust_decimal::Decimal::ZERO)
            };
            let money::LineAmounts {
                net: service_planned_net,
                vat: service_planned_vat,
                gross: service_planned_gross,
            } = money::line_amounts(
                quantity,
                unit_price,
                vat_rate,
                row.try_get::<rust_decimal::Decimal, _>("discount_percent")
                    .unwrap_or(rust_decimal::Decimal::ZERO),
            );
            let service_planned_cost_net = row
                .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let service_planned_cost_vat = row
                .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_vat")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let service_planned_cost_gross = row
                .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            if counts_as_planned {
                planned_revenue_net += service_planned_net;
                planned_revenue_vat += service_planned_vat;
                planned_cost_net += service_planned_cost_net;
                planned_cost_vat += service_planned_cost_vat;
                planned_cost_gross += service_planned_cost_gross;
                if is_cost_passthrough {
                    planned_passthrough.revenue_net += service_planned_net;
                    planned_passthrough.cost_net += service_planned_cost_net;
                }
            }

            let actual_revenue_net = row
                .try_get::<rust_decimal::Decimal, _>("actual_revenue_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let actual_cost_net = row
                .try_get::<rust_decimal::Decimal, _>("actual_cost_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            assigned_revenue_net += actual_revenue_net;
            if is_cost_passthrough {
                actual_passthrough.revenue_net += actual_revenue_net;
                actual_passthrough.cost_net += actual_cost_net;
            }
            serde_json::json!({
                "order_leistung_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "description": row.try_get::<String, _>("description").unwrap_or_default(),
                "agency_service_key": row.try_get::<Option<String>, _>("agency_service_key").unwrap_or_default(),
                "catalog_service_name": row.try_get::<Option<String>, _>("catalog_service_name").unwrap_or_default(),
                "catalog_name_ru": row.try_get::<Option<String>, _>("catalog_name_ru").unwrap_or_default(),
                "currency": service_currency,
                "currency_matches_order": currency_matches_order,
                "calculation_valid": calculation_valid,
                "cancelled": cancelled,
                "is_cost_passthrough": is_cost_passthrough,
                "planned_revenue_net": counts_as_planned.then(|| economics_money(service_planned_net)),
                "planned_revenue_vat": counts_as_planned.then(|| economics_money(service_planned_vat)),
                "planned_revenue_gross": counts_as_planned.then(|| economics_money(service_planned_gross)),
                "planned_partner_cost_net": (margin_visible && counts_as_planned).then(|| economics_money(service_planned_cost_net)),
                "planned_partner_cost_vat": (margin_visible && counts_as_planned).then(|| economics_money(service_planned_cost_vat)),
                "planned_partner_cost_gross": (margin_visible && counts_as_planned).then(|| economics_money(service_planned_cost_gross)),
                "actual_revenue_net": economics_money(actual_revenue_net),
                "actual_revenue_vat": economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_revenue_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
                "actual_revenue_gross": economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_revenue_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
                "actual_partner_cost_net": (margin_visible && economics_valid).then(|| economics_money(actual_cost_net)),
                "actual_partner_cost_vat": (margin_visible && economics_valid).then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_cost_vat").unwrap_or(rust_decimal::Decimal::ZERO))),
                "actual_partner_cost_gross": (margin_visible && economics_valid).then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_cost_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
                "partner_paid_gross": margin_visible.then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("partner_paid_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
                "partner_unpaid_gross": margin_visible.then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("partner_unpaid_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
                "margin_net": (margin_visible && economics_valid && !is_cost_passthrough).then(|| economics_money(actual_revenue_net - actual_cost_net)),
            })
        })
        .collect::<Vec<_>>();

    assigned_revenue_net += concierge_invoiced
        .values()
        .map(|amounts| amounts.net)
        .sum::<rust_decimal::Decimal>();
    assigned_revenue_net += rebilled_receipts_net;
    actual_passthrough.revenue_net += rebilled_receipts_net;
    actual_passthrough.cost_net += external
        .try_get::<rust_decimal::Decimal, _>("unlinked_passthrough_cost_net")
        .unwrap_or(rust_decimal::Decimal::ZERO);

    let planned_revenue_gross = planned_revenue_net + planned_revenue_vat;
    let planned_margin_net = planned_passthrough.margin_of(planned_revenue_net, planned_cost_net);
    let agency_revenue_net = revenue_net - actual_passthrough.revenue_net;
    let counterparty_income = order_counterparty_income(&counterparty_rows, &currency);
    let counterparty_agency_net = counterparty_income.agency_revenue_net();
    let margin_net =
        actual_passthrough.margin_of(revenue_net, incurred_net) + counterparty_agency_net;
    let margin_base_net = agency_revenue_net + counterparty_agency_net;
    let margin_percent = if margin_base_net > rust_decimal::Decimal::ZERO {
        (margin_net / margin_base_net * rust_decimal::Decimal::new(100, 0)).round_commercial(2)
    } else {
        rust_decimal::Decimal::ZERO
    };
    let advance_invoiced_gross = advances
        .try_get::<rust_decimal::Decimal, _>("advance_invoiced_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let prepayment_applied_gross = advances
        .try_get::<rust_decimal::Decimal, _>("prepayment_applied_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let billed_to_patient_gross = (invoice
        .try_get::<rust_decimal::Decimal, _>("revenue_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        + advance_invoiced_gross
        - prepayment_applied_gross.min(advance_invoiced_gross))
    .max(rust_decimal::Decimal::ZERO);
    let patient_outstanding_gross = invoice
        .try_get::<rust_decimal::Decimal, _>("invoice_outstanding_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        + advances
            .try_get::<rust_decimal::Decimal, _>("advance_outstanding_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO);
    let final_invoice_issued = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM invoices
               WHERE order_id = $1 AND invoice_type = 'final'
                 AND status NOT IN ('draft', 'cancelled')
                 AND (total_gross <= 0 OR credited_amount < total_gross)
           )"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    let mut warnings = Vec::new();
    if currency_mismatch_count > 0 {
        warnings.push("external_invoice_currency_mismatch");
    }
    if invoice_currency_mismatch_count > 0 {
        warnings.push("invoice_currency_mismatch");
    }
    if amount_mismatch_count > 0 {
        warnings.push("external_invoice_amount_mismatch");
    }
    if service_currency_mismatch_count > 0 {
        warnings.push("order_service_currency_mismatch");
    }
    if service_amount_mismatch_count > 0 {
        warnings.push("order_service_amount_mismatch");
    }
    if external
        .try_get::<i64, _>("unassigned_cost_count")
        .unwrap_or_default()
        > 0
    {
        warnings.push("unassigned_external_costs");
    }
    if external
        .try_get::<rust_decimal::Decimal, _>("unbilled_patient_receivable_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        > rust_decimal::Decimal::ZERO
    {
        warnings.push("unbilled_patient_receivable");
    }
    if revenue_net > assigned_revenue_net + rust_decimal::Decimal::new(1, 2)
        || assigned_revenue_net > revenue_net + rust_decimal::Decimal::new(1, 2)
    {
        warnings.push("unassigned_invoice_revenue");
    }
    if margin_visible && counterparty_income.currency_mismatch_count > 0 {
        warnings.push("counterparty_invoice_currency_mismatch");
    }
    let concierge_sales = order_concierge_sales(&concierge_rows, &currency, &concierge_invoiced);

    Json(serde_json::json!({
        "order_id": order_id,
        "currency": currency,
        "economics_valid": economics_valid,
        "margin_visible": margin_visible,
        "planned": {
            "revenue_net": economics_money(planned_revenue_net),
            "revenue_vat": economics_money(planned_revenue_vat),
            "revenue_gross": economics_money(planned_revenue_gross),
            "partner_cost_net": (margin_visible && economics_valid).then(|| economics_money(planned_cost_net)),
            "partner_cost_vat": (margin_visible && economics_valid).then(|| economics_money(planned_cost_vat)),
            "partner_cost_gross": (margin_visible && economics_valid).then(|| economics_money(planned_cost_gross)),
            "margin_net": (margin_visible && economics_valid).then(|| economics_money(planned_margin_net)),
            "passthrough_revenue_net": economics_money(planned_passthrough.revenue_net),
            "passthrough_cost_net": (margin_visible && economics_valid).then(|| economics_money(planned_passthrough.cost_net)),
        },
        "actual": {
            "recognized_revenue_net": economics_money(revenue_net),
            "agency_revenue_net": economics_money(agency_revenue_net),
            "passthrough_revenue_net": economics_money(actual_passthrough.revenue_net),
            "passthrough_cost_net": (margin_visible && economics_valid).then(|| economics_money(actual_passthrough.cost_net)),
            "recognized_revenue_vat": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("revenue_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
            "recognized_revenue_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("revenue_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "credited_net": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("credited_net").unwrap_or(rust_decimal::Decimal::ZERO)),
            "credited_vat": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("credited_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
            "credited_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("credited_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "advance_invoiced_gross": economics_money(advance_invoiced_gross),
            "prepayment_applied_gross": economics_money(prepayment_applied_gross),
            "billed_to_patient_gross": economics_money(billed_to_patient_gross),
            "final_invoice_issued": final_invoice_issued,
            "patient_outstanding_gross": economics_money(patient_outstanding_gross),
            "invoice_settled_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("invoice_settled_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "invoice_outstanding_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("invoice_outstanding_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "advance_available_gross": economics_money(advance_available_gross),
            "advance_applied_gross": economics_money(held.try_get::<rust_decimal::Decimal, _>("advance_applied_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "patient_credit_gross": economics_money(patient_credit_gross),
            "patient_open_gross": economics_money(patient_open_gross),
            "patient_cash_received_gross": economics_money(cash.try_get::<rust_decimal::Decimal, _>("received_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "patient_cash_refunded_gross": economics_money(cash.try_get::<rust_decimal::Decimal, _>("refunded_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "patient_cash_collected_gross": economics_money(cash.try_get::<rust_decimal::Decimal, _>("collected_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "partner_cost_net": (margin_visible && economics_valid).then(|| economics_money(incurred_net)),
            "partner_cost_vat": (margin_visible && economics_valid).then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("incurred_vat").unwrap_or(rust_decimal::Decimal::ZERO))),
            "partner_cost_gross": (margin_visible && economics_valid).then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("incurred_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
            "paid_to_partner_gross": margin_visible.then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("company_paid_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
            "unpaid_to_partner_gross": margin_visible.then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("remaining_liability_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
            "paid_directly_by_patient_gross": economics_money(external.try_get::<rust_decimal::Decimal, _>("patient_paid_direct_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "unbilled_patient_receivable_gross": economics_money(external.try_get::<rust_decimal::Decimal, _>("unbilled_patient_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "margin_net": (margin_visible && economics_valid).then(|| economics_money(margin_net)),
            "margin_percent": (margin_visible && economics_valid).then(|| economics_money(margin_percent)),
        },
        "unassigned_external_cost_gross": margin_visible.then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("unassigned_cost_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
        "counterparty_income": margin_visible.then(|| counterparty_income.to_json()),
        "warnings": warnings,
        "services": services,
        "concierge_sales": concierge_sales,
    }))
    .into_response()
}
