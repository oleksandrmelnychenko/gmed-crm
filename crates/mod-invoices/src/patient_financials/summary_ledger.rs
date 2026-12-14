use super::*;

pub(super) fn historical_invoice_status(
    due: Decimal,
    settled: Decimal,
    due_date: Option<NaiveDate>,
    as_of: NaiveDate,
) -> &'static str {
    if due <= Decimal::ZERO {
        "paid"
    } else if due_date.is_some_and(|date| date < as_of) {
        "overdue"
    } else if settled > Decimal::ZERO {
        "partially_paid"
    } else {
        "sent"
    }
}

pub(super) async fn get_patient_financial_summary<D: PatientFinancialsDeps>(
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

    let from = match parse_query_date(query.from.as_deref(), "from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let to = match parse_query_date(query.to.as_deref(), "to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let currency = match parse_query_currency(query.currency.as_deref()) {
        Ok(Some(value)) => value,
        Ok(None) => "EUR".to_string(),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let include_pass_through = query.include_pass_through.unwrap_or(true);
    if !include_pass_through {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Pass-through positions cannot yet be excluded symmetrically from revenue and cost",
        );
    }

    let invoice_rows_sql = recipient_sql(
        r#"SELECT invoice.id, invoice.order_id, invoice.invoice_number,
                  invoice.invoice_type, invoice.status, invoice.issued_at, invoice.due_date,
                  invoice.total_net, invoice.total_vat, invoice.total_gross,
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
                  COALESCE((
                      SELECT SUM(CASE WHEN credit.transaction_type = 'credit_note' THEN credit.amount_net ELSE -credit.amount_net END)
                      FROM invoice_credit_note_transactions credit
                      WHERE credit.invoice_id = invoice.id
                        AND ($3::date IS NULL OR credit.issued_on <= $3)
                  ), 0) AS credited_net,
                  COALESCE((
                      SELECT SUM(CASE WHEN credit.transaction_type = 'credit_note' THEN credit.amount_vat ELSE -credit.amount_vat END)
                      FROM invoice_credit_note_transactions credit
                      WHERE credit.invoice_id = invoice.id
                        AND ($3::date IS NULL OR credit.issued_on <= $3)
                  ), 0) AS credited_vat,
                  CASE WHEN $3::date IS NULL THEN invoice.prepayment_applied_amount ELSE COALESCE((
                      SELECT SUM(allocation.amount_gross)
                      FROM invoice_prepayment_allocation_history allocation
                      WHERE allocation.target_invoice_id = invoice.id
                        AND (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3
                        AND (allocation.released_at IS NULL OR (allocation.released_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                  ), 0) END AS prepayment_applied_amount,
                  COALESCE((
                      SELECT SUM(allocation.amount_gross)
                      FROM invoice_prepayment_allocation_history allocation
                      WHERE allocation.advance_invoice_id = invoice.id
                        AND ($3::date IS NULL OR (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date <= $3)
                        AND (allocation.released_at IS NULL OR (allocation.released_at AT TIME ZONE 'Europe/Berlin')::date > $3)
                  ), 0) AS allocated_from_advance,
                  invoice_recipient_identity(rcpt.value) AS recipient_identity,
                  {THIRD_PARTY_PAYER} AS third_party_payer,
                  invoice.line_items
           FROM invoices invoice
           LEFT JOIN orders ON orders.id = invoice.order_id
           CROSS JOIN LATERAL (SELECT {INVOICE_RECIPIENT_VALUE} AS value) rcpt
           WHERE invoice.patient_id = $1
             AND invoice.status <> 'draft'
             AND (invoice.status <> 'cancelled' OR ($3::date IS NOT NULL AND EXISTS (
                     SELECT 1 FROM invoice_storno_documents storno
                     WHERE storno.invoice_id = invoice.id AND storno.issued_on > $3
                 )))
             AND (invoice.invoice_type = 'advance' OR $2::date IS NULL OR (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date >= $2)
             AND ($3::date IS NULL OR (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date <= $3)
             AND ($4::uuid IS NULL OR invoice.order_id = $4)
             AND ($5::uuid IS NULL OR EXISTS (
                    SELECT 1
                    FROM patient_service_packages psp
                    WHERE psp.patient_id = invoice.patient_id
                      AND psp.package_id = $5
                      AND (
                            psp.order_id = invoice.order_id
                            OR EXISTS (
                                SELECT 1
                                FROM service_package_consumptions spc
                                WHERE spc.patient_service_package_id = psp.id
                                  AND (
                                        spc.order_id = invoice.order_id
                                        OR spc.invoice_id = invoice.id
                                  )
                            )
                      )
             ))
             AND invoice.currency = $6
           ORDER BY invoice.issued_at DESC, invoice.created_at DESC"#,
    )
    .replace("{THIRD_PARTY_PAYER}", THIRD_PARTY_PAYER);
    let invoice_rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&invoice_rows_sql))
        .bind(patient_id)
        .bind(from)
        .bind(to)
        .bind(query.order_id)
        .bind(query.package_id)
        .bind(&currency)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load patient invoice financials");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient financial summary",
            );
        }
    };

    let external_receivable_row = match sqlx::query(
        r#"SELECT COALESCE(SUM(
                  CASE WHEN UPPER(external.currency) = $6
                             AND (receivable_order.id IS NULL OR UPPER(receivable_order.currency) = $6)
                       THEN CASE WHEN $3::date IS NULL THEN balance.released_remaining_receivable_gross ELSE GREATEST(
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
                   ) END ELSE 0 END
               ), 0) AS patient_receivable_gross,
               COUNT(*) FILTER (
                   WHERE UPPER(external.currency) <> UPPER(receivable_order.currency)
               ) AS currency_mismatch_count
           FROM external_invoices external
           LEFT JOIN orders receivable_order ON receivable_order.id = external.order_id
           JOIN external_invoice_receivable_balances balance
             ON balance.external_invoice_id = external.id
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
             AND (
                 UPPER(external.currency) = $6
                 OR UPPER(receivable_order.currency) = $6
             )"#,
    )
    .bind(patient_id)
    .bind(from)
    .bind(to)
    .bind(query.order_id)
    .bind(query.package_id)
    .bind(&currency)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load patient external receivables");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient financial summary",
            );
        }
    };

    let expense_row = match sqlx::query(
        r#"SELECT COALESCE(SUM(external.amount_net) FILTER (
                      WHERE UPPER(external.currency) = $6
                        AND (patient_order.id IS NULL OR UPPER(patient_order.currency) = $6)
                        AND external.amount_net >= 0
                        AND external.amount_vat >= 0
                        AND external.amount_gross >= 0
                        AND external.amount_net + external.amount_vat = external.amount_gross
                  ), 0) AS expenses_net,
                  COALESCE(SUM(external.amount_vat) FILTER (
                      WHERE UPPER(external.currency) = $6
                        AND (patient_order.id IS NULL OR UPPER(patient_order.currency) = $6)
                        AND external.amount_net >= 0
                        AND external.amount_vat >= 0
                        AND external.amount_gross >= 0
                        AND external.amount_net + external.amount_vat = external.amount_gross
                  ), 0) AS expenses_vat,
                  COALESCE(SUM(external.amount_gross) FILTER (
                      WHERE UPPER(external.currency) = $6
                        AND (patient_order.id IS NULL OR UPPER(patient_order.currency) = $6)
                        AND external.amount_net >= 0
                        AND external.amount_vat >= 0
                        AND external.amount_gross >= 0
                        AND external.amount_net + external.amount_vat = external.amount_gross
                  ), 0) AS expenses_gross,
                  COUNT(*) FILTER (
                      WHERE external.amount_net < 0
                         OR external.amount_vat < 0
                         OR external.amount_gross < 0
                         OR external.amount_net + external.amount_vat <> external.amount_gross
                   ) AS invalid_expense_count,
                   COUNT(*) FILTER (
                       WHERE UPPER(external.currency) <> UPPER(patient_order.currency)
                   ) AS currency_mismatch_count
           FROM external_invoices external
           LEFT JOIN orders patient_order ON patient_order.id = external.order_id
           WHERE external.patient_id = $1
             AND external.status <> 'cancelled'
             AND external.paid_by <> 'patient'
             AND (external.service_delivered OR external.status IN ('approved', 'paid'))
             AND ($2::date IS NULL OR COALESCE(external.invoice_date, (external.received_at AT TIME ZONE 'Europe/Berlin')::date, (external.created_at AT TIME ZONE 'Europe/Berlin')::date) >= $2)
             AND ($3::date IS NULL OR COALESCE(external.invoice_date, (external.received_at AT TIME ZONE 'Europe/Berlin')::date, (external.created_at AT TIME ZONE 'Europe/Berlin')::date) <= $3)
             AND ($4::uuid IS NULL OR external.order_id = $4)
             AND ($5::uuid IS NULL OR EXISTS (
                    SELECT 1
                    FROM patient_service_packages psp
                    WHERE psp.patient_id = external.patient_id
                      AND psp.package_id = $5
                      AND (
                            psp.order_id = external.order_id
                            OR EXISTS (
                                SELECT 1
                                FROM service_package_consumptions spc
                                WHERE spc.patient_service_package_id = psp.id
                                  AND (
                                        spc.order_id = external.order_id
                                  )
                            )
                      )
             ))
             AND (
                 UPPER(external.currency) = $6
                 OR UPPER(patient_order.currency) = $6
             )"#,
    )
    .bind(patient_id)
    .bind(from)
    .bind(to)
    .bind(query.order_id)
    .bind(query.package_id)
    .bind(&currency)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load patient expense financials");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient financial summary",
            );
        }
    };

    let mut revenue_net = Decimal::ZERO;
    let mut revenue_vat = Decimal::ZERO;
    let mut revenue_gross = Decimal::ZERO;
    let mut paid_amount = Decimal::ZERO;
    let mut prepayment_applied_amount = Decimal::ZERO;
    let mut open_balance = Decimal::ZERO;
    let mut overdue_amount = Decimal::ZERO;
    let mut third_party_open_balance = Decimal::ZERO;
    let mut third_party_overdue_amount = Decimal::ZERO;
    let mut order_breakdown = Vec::new();
    let mut open_invoices = Vec::new();
    let mut summary_invoice_meta: Vec<Option<(usize, bool, bool)>> = Vec::new();
    let mut service_breakdown = std::collections::BTreeMap::<String, (Decimal, Decimal)>::new();
    let as_of_date = to.unwrap_or_else(gmed_doc_engine::app_time::today);

    for row in invoice_rows {
        let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
        let is_advance = invoice_type == "advance";
        let is_third_party = row.try_get::<bool, _>("third_party_payer").unwrap_or(false);
        let total_net = row
            .try_get::<Decimal, _>("total_net")
            .unwrap_or(Decimal::ZERO);
        let total_vat = row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO);
        let total_gross = row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO);
        let credited = row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO);
        let credited_net = row
            .try_get::<Decimal, _>("credited_net")
            .unwrap_or(Decimal::ZERO);
        let credited_vat = row
            .try_get::<Decimal, _>("credited_vat")
            .unwrap_or(Decimal::ZERO);
        let paid = row
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO);
        let prepayment_applied = row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO);
        let allocated = row
            .try_get::<Decimal, _>("allocated_from_advance")
            .unwrap_or(Decimal::ZERO);
        let balance = (total_gross - credited - paid - prepayment_applied).max(Decimal::ZERO);
        let advance_available = if is_advance {
            (paid.min(total_gross - credited) - allocated).max(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        let open_invoice = crate::invoices::advance_application::OpenInvoice {
            order_id: row
                .try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
            recipient: row
                .try_get::<Option<String>, _>("recipient_identity")
                .unwrap_or_default(),
            is_advance,
            due: balance,
            advance_available,
            issued_at: row
                .try_get::<DateTime<Utc>, _>("issued_at")
                .unwrap_or_else(|_| Utc::now()),
            id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
        };
        if is_advance {
            open_invoices.push(open_invoice);
            summary_invoice_meta.push(None);
            continue;
        }
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let due_date = row
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default();
        let status = to.map_or(status, |as_of| {
            historical_invoice_status(balance, paid + prepayment_applied, due_date, as_of)
                .to_string()
        });
        let is_overdue_candidate = (to.is_none() && status == "overdue")
            || due_date.is_some_and(|value| value < as_of_date);
        let line_items = row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([]));

        revenue_net += (total_net - credited_net).max(Decimal::ZERO);
        revenue_vat += (total_vat - credited_vat).max(Decimal::ZERO);
        revenue_gross += (total_gross - credited).max(Decimal::ZERO);
        paid_amount += paid;
        prepayment_applied_amount += prepayment_applied;

        if let Some(items) = line_items.as_array() {
            for item in items {
                let original_gross =
                    value_to_decimal(item.get("line_gross").unwrap_or(&Value::Null));
                let original_net = value_to_decimal(item.get("line_net").unwrap_or(&Value::Null));
                let gross = if total_gross > Decimal::ZERO {
                    (original_gross * (total_gross - credited).max(Decimal::ZERO) / total_gross)
                        .round_cents()
                } else {
                    Decimal::ZERO
                };
                let net = if total_net > Decimal::ZERO {
                    (original_net * (total_net - credited_net).max(Decimal::ZERO) / total_net)
                        .round_cents()
                } else {
                    Decimal::ZERO
                };
                let entry = service_breakdown
                    .entry(line_service_type(item))
                    .or_insert((Decimal::ZERO, Decimal::ZERO));
                entry.0 += net;
                entry.1 += gross;
            }
        }

        let breakdown_index = order_breakdown.len();
        open_invoices.push(open_invoice);
        summary_invoice_meta.push(Some((
            breakdown_index,
            is_third_party,
            is_overdue_candidate,
        )));

        order_breakdown.push(serde_json::json!({
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "invoice_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
            "status": status,
            "third_party_payer": is_third_party,
            "revenue_net": decimal_to_string(total_net),
            "revenue_vat": decimal_to_string(total_vat),
            "revenue_gross": decimal_to_string(total_gross),
            "credited_amount": decimal_to_string(credited),
            "adjusted_revenue_net": decimal_to_string((total_net - credited_net).max(Decimal::ZERO)),
            "adjusted_revenue_vat": decimal_to_string((total_vat - credited_vat).max(Decimal::ZERO)),
            "adjusted_revenue_gross": decimal_to_string((total_gross - credited).max(Decimal::ZERO)),
            "paid_amount": decimal_to_string(paid),
            "prepayment_applied_amount": decimal_to_string(prepayment_applied),
            "settled_amount": decimal_to_string(paid + prepayment_applied),
            "invoice_balance_due": decimal_to_string(balance),
            "advance_credit": "0",
            "open_balance": decimal_to_string(balance),
        }));
    }

    let net_dues = crate::invoices::advance_application::net_open_balances(&open_invoices);
    for (meta, net) in summary_invoice_meta.into_iter().zip(net_dues) {
        let Some((breakdown_index, is_third_party, is_overdue_candidate)) = meta else {
            continue;
        };
        let net_balance = net.to_pay;
        if let Some(entry) = order_breakdown
            .get_mut(breakdown_index)
            .and_then(Value::as_object_mut)
        {
            entry.insert(
                "advance_credit".to_string(),
                serde_json::json!(decimal_to_string(net.advance_credit)),
            );
            entry.insert(
                "open_balance".to_string(),
                serde_json::json!(decimal_to_string(net_balance)),
            );
        }
        if is_third_party {
            third_party_open_balance += net_balance;
            if is_overdue_candidate && net_balance > Decimal::ZERO {
                third_party_overdue_amount += net_balance;
            }
        } else {
            open_balance += net_balance;
            if is_overdue_candidate && net_balance > Decimal::ZERO {
                overdue_amount += net_balance;
            }
        }
    }

    let external_receivable_gross = external_receivable_row
        .try_get::<Decimal, _>("patient_receivable_gross")
        .unwrap_or(Decimal::ZERO);
    let receivable_currency_mismatch_count = external_receivable_row
        .try_get::<i64, _>("currency_mismatch_count")
        .unwrap_or_default();
    let reconciliation_required =
        revenue_gross > Decimal::ZERO && external_receivable_gross > Decimal::ZERO;

    let expenses_net = expense_row
        .try_get::<Decimal, _>("expenses_net")
        .unwrap_or(Decimal::ZERO);
    let expenses_vat = expense_row
        .try_get::<Decimal, _>("expenses_vat")
        .unwrap_or(Decimal::ZERO);
    let expenses_gross = expense_row
        .try_get::<Decimal, _>("expenses_gross")
        .unwrap_or(Decimal::ZERO);
    let invalid_expense_count = expense_row
        .try_get::<i64, _>("invalid_expense_count")
        .unwrap_or_default();
    let expense_currency_mismatch_count = expense_row
        .try_get::<i64, _>("currency_mismatch_count")
        .unwrap_or_default();
    let expense_economics_valid = invalid_expense_count == 0
        && expense_currency_mismatch_count == 0
        && receivable_currency_mismatch_count == 0;
    let margin_net = revenue_net - expenses_net;
    let costs_recorded = expenses_net > Decimal::ZERO;
    let margin_percent = if revenue_net > Decimal::ZERO && costs_recorded {
        Some((margin_net / revenue_net * Decimal::new(100, 0)).round_commercial(2))
    } else {
        None
    };
    let margin_allowed = can_read_profit_margin(auth.role);
    let mut issues = Vec::new();
    if reconciliation_required {
        issues.push("invoice_and_external_receivable_reconciliation_required");
    }
    if !expense_economics_valid {
        if invalid_expense_count > 0 {
            issues.push("external_invoice_amount_mismatch");
        }
        if expense_currency_mismatch_count > 0 || receivable_currency_mismatch_count > 0 {
            issues.push("external_invoice_currency_mismatch");
        }
    }

    let service_breakdown = service_breakdown
        .into_iter()
        .map(|(service_type, (net, gross))| {
            serde_json::json!({
                "service_type": service_type,
                "revenue_net": decimal_to_string(net),
                "revenue_gross": decimal_to_string(gross),
            })
        })
        .collect::<Vec<_>>();

    let mut payload = serde_json::json!({
        "patient_id": patient_id,
        "currency": currency,
        "filters": {
            "from": from.map(|value| value.to_string()),
            "to": to.map(|value| value.to_string()),
            "order_id": query.order_id,
            "package_id": query.package_id,
            "include_pass_through": include_pass_through,
        },
        "revenue_net": decimal_to_string(revenue_net),
        "revenue_vat": decimal_to_string(revenue_vat),
        "revenue_gross": decimal_to_string(revenue_gross),
        "paid_amount": decimal_to_string(paid_amount),
        "prepayment_applied_amount": decimal_to_string(prepayment_applied_amount),
        "settled_amount": decimal_to_string(paid_amount + prepayment_applied_amount),
        "external_receivable_gross": decimal_to_string(external_receivable_gross),
        "open_balance": decimal_to_string(open_balance),
        "overdue_amount": decimal_to_string(overdue_amount),
        "expenses_net": if margin_allowed && expense_economics_valid { serde_json::json!(decimal_to_string(expenses_net)) } else { Value::Null },
        "expenses_vat": if margin_allowed && expense_economics_valid { serde_json::json!(decimal_to_string(expenses_vat)) } else { Value::Null },
        "expenses_gross": if margin_allowed && expense_economics_valid { serde_json::json!(decimal_to_string(expenses_gross)) } else { Value::Null },
        "margin_net": if margin_allowed && expense_economics_valid { serde_json::json!(decimal_to_string(margin_net)) } else { Value::Null },
        "margin_percent": match margin_percent {
            Some(value) if margin_allowed && expense_economics_valid => serde_json::json!(decimal_to_string(value)),
            _ => Value::Null,
        },
        "costs_recorded": costs_recorded,
        "margin_visible": margin_allowed,
        "economics_valid": expense_economics_valid,
        "reconciliation_required": reconciliation_required,
        "breakdown_by_order": order_breakdown,
        "breakdown_by_service_type": service_breakdown,
        "issues": issues,
    });
    payload["third_party_open_balance"] =
        serde_json::json!(decimal_to_string(third_party_open_balance));
    payload["third_party_open_due"] =
        serde_json::json!(decimal_to_string(third_party_open_balance));
    payload["third_party_overdue_amount"] =
        serde_json::json!(decimal_to_string(third_party_overdue_amount));
    Json(payload).into_response()
}

pub(super) async fn get_patient_financial_ledger<D: PatientFinancialsDeps>(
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

    let from = match parse_query_date(query.from.as_deref(), "from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let to = match parse_query_date(query.to.as_deref(), "to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let currency = match parse_query_currency(query.currency.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let payer = query
        .payer
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let margin_allowed = can_read_profit_margin(auth.role);

    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&recipient_sql(
        r#"SELECT ae.id, ae.entry_date, ae.direction, ae.category, ae.description,
                  ae.entry_kind, ae.metadata,
                  ae.amount_net, ae.amount_vat, ae.amount_gross, ae.currency,
                  invoice.invoice_number, ei.external_invoice_number, o.order_number
           FROM accounting_entries ae
           LEFT JOIN invoices invoice ON invoice.id = ae.source_invoice_id
           LEFT JOIN LATERAL (
               SELECT {INVOICE_RECIPIENT_VALUE} AS value WHERE invoice.id IS NOT NULL
           ) rcpt ON true
           LEFT JOIN external_invoices ei ON ei.id = ae.source_external_invoice_id
           LEFT JOIN orders o ON o.id = ae.order_id
           WHERE ae.patient_id = $1
             AND ($2::date IS NULL OR ae.entry_date >= $2)
             AND ($3::date IS NULL OR ae.entry_date <= $3)
             AND ($4::uuid IS NULL OR ae.order_id = $4)
             AND ($5::uuid IS NULL OR EXISTS (
                    SELECT 1
                    FROM patient_service_packages psp
                    WHERE psp.patient_id = ae.patient_id
                      AND psp.package_id = $5
                      AND (
                            psp.order_id = ae.order_id
                            OR EXISTS (
                                SELECT 1
                                FROM service_package_consumptions spc
                                WHERE spc.patient_service_package_id = psp.id
                                  AND (
                                        spc.order_id = ae.order_id
                                        OR spc.invoice_id = ae.source_invoice_id
                                  )
                            )
                      )
             ))
             AND ($6::text IS NULL OR invoice_recipient_identity(rcpt.value) = $6)
             AND ($7::text IS NULL OR UPPER(ae.currency) = $7)
           ORDER BY ae.entry_date DESC, ae.created_at DESC"#,
    )))
    .bind(patient_id)
    .bind(from)
    .bind(to)
    .bind(query.order_id)
    .bind(query.package_id)
    .bind(payer)
    .bind(currency)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let entries = rows
                .into_iter()
                .filter_map(|row| {
                    let direction = row.try_get::<String, _>("direction").unwrap_or_default();
                    if direction == "expense" && !margin_allowed {
                        return None;
                    }
                    let entry_kind = row.try_get::<String, _>("entry_kind").unwrap_or_default();
                    let raw_description =
                        row.try_get::<String, _>("description").unwrap_or_default();
                    let metadata = row
                        .try_get::<Option<Value>, _>("metadata")
                        .unwrap_or_default()
                        .unwrap_or(Value::Null);
                    let invoice_number = row
                        .try_get::<Option<String>, _>("invoice_number")
                        .unwrap_or_default();
                    let external_invoice_number = row
                        .try_get::<Option<String>, _>("external_invoice_number")
                        .unwrap_or_default();
                    let entry = crate::invoices::ledger_text::LedgerEntry {
                        entry_kind: &entry_kind,
                        description: &raw_description,
                        metadata: &metadata,
                        invoice_number: invoice_number.as_deref(),
                        external_invoice_number: external_invoice_number.as_deref(),
                    };
                    let description =
                        crate::invoices::ledger_text::display_description(&entry);
                    Some(serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "entry_date": row.try_get::<NaiveDate, _>("entry_date").map(|value| value.to_string()).unwrap_or_default(),
                        "direction": direction,
                        "category": row.try_get::<String, _>("category").unwrap_or_default(),
                        "description": description,
                        "amount_net": decimal_to_string(row.try_get::<Decimal, _>("amount_net").unwrap_or(Decimal::ZERO)),
                        "amount_vat": decimal_to_string(row.try_get::<Decimal, _>("amount_vat").unwrap_or(Decimal::ZERO)),
                        "amount_gross": decimal_to_string(row.try_get::<Decimal, _>("amount_gross").unwrap_or(Decimal::ZERO)),
                        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                        "invoice_number": invoice_number,
                        "external_invoice_number": external_invoice_number,
                        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                    }))
                })
                .collect::<Vec<_>>();
            Json(serde_json::json!({
                "patient_id": patient_id,
                "margin_visible": margin_allowed,
                "entries": entries,
            }))
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load patient financial ledger");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient financial ledger",
            )
        }
    }
}

pub(super) async fn export_patient_financial_ledger<D: PatientFinancialsDeps>(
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

    let from = match parse_query_date(query.from.as_deref(), "from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let to = match parse_query_date(query.to.as_deref(), "to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let currency = match parse_query_currency(query.currency.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let margin_allowed = can_read_profit_margin(auth.role);

    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&recipient_sql(
        r#"SELECT ae.id, ae.entry_date, ae.direction, ae.category, ae.description,
                  ae.entry_kind, ae.metadata,
                  ae.amount_net, ae.amount_vat, ae.amount_gross, ae.currency,
                  invoice.invoice_number, ei.external_invoice_number, o.order_number,
                  rcpt.value ->> 'name' AS recipient_name
           FROM accounting_entries ae
           LEFT JOIN invoices invoice ON invoice.id = ae.source_invoice_id
           LEFT JOIN LATERAL (
               SELECT {INVOICE_RECIPIENT_VALUE} AS value WHERE invoice.id IS NOT NULL
           ) rcpt ON true
           LEFT JOIN external_invoices ei ON ei.id = ae.source_external_invoice_id
           LEFT JOIN orders o ON o.id = ae.order_id
           WHERE ae.patient_id = $1
             AND ($6::text IS NULL OR invoice_recipient_identity(rcpt.value) = $6)
             AND ($7::text IS NULL OR UPPER(ae.currency) = $7)
             AND ($2::date IS NULL OR ae.entry_date >= $2)
             AND ($3::date IS NULL OR ae.entry_date <= $3)
             AND ($4::uuid IS NULL OR ae.order_id = $4)
             AND ($5::uuid IS NULL OR EXISTS (
                    SELECT 1
                    FROM patient_service_packages psp
                    WHERE psp.patient_id = ae.patient_id
                      AND psp.package_id = $5
                      AND (
                            psp.order_id = ae.order_id
                            OR EXISTS (
                                SELECT 1
                                FROM service_package_consumptions spc
                                WHERE spc.patient_service_package_id = psp.id
                                  AND (
                                        spc.order_id = ae.order_id
                                        OR spc.invoice_id = ae.source_invoice_id
                                  )
                            )
                      )
             ))
           ORDER BY ae.entry_date DESC, ae.created_at DESC"#,
    )))
    .bind(patient_id)
    .bind(from)
    .bind(to)
    .bind(query.order_id)
    .bind(query.package_id)
    .bind(
        query
            .payer
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    )
    .bind(currency)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "export patient financial ledger");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to export patient financial ledger",
            );
        }
    };

    let mut csv = String::from(
        "\u{feff}Buchungsdatum;Buchungsart;Zahlungswirksam;Einnahme/Ausgabe;Kategorie;Buchungstext;Auftrag;Rechnung;Gegenrechnung;Eingangsrechnung;Netto;USt.;Brutto;Währung;Rechnungsempfänger\n",
    );
    for row in rows {
        let direction = row.try_get::<String, _>("direction").unwrap_or_default();
        if direction == "expense" && !margin_allowed {
            continue;
        }
        let entry_date = row
            .try_get::<NaiveDate, _>("entry_date")
            .unwrap_or_else(|_| gmed_doc_engine::app_time::today());
        let entry_kind = row.try_get::<String, _>("entry_kind").unwrap_or_default();
        let description = row.try_get::<String, _>("description").unwrap_or_default();
        let metadata = row
            .try_get::<Option<Value>, _>("metadata")
            .unwrap_or_default()
            .unwrap_or(Value::Null);
        let invoice_number = row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default();
        let external_invoice_number = row
            .try_get::<Option<String>, _>("external_invoice_number")
            .unwrap_or_default()
            .unwrap_or_default();
        let entry = crate::invoices::ledger_text::LedgerEntry {
            entry_kind: &entry_kind,
            description: &description,
            metadata: &metadata,
            invoice_number: Some(invoice_number.as_str()).filter(|value| !value.is_empty()),
            external_invoice_number: Some(external_invoice_number.as_str())
                .filter(|value| !value.is_empty()),
        };
        let booking = crate::invoices::ledger_text::german_booking(&entry);
        let cash_effective = if crate::invoices::ledger_text::is_cash_effective(&entry) {
            "ja".to_string()
        } else {
            "nein".to_string()
        };
        let counter_invoice = if crate::invoices::ledger_text::is_credit_transfer(&entry) {
            metadata
                .get("payment_reference")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };
        let fields = [
            crate::invoices::ledger_text::german_date(entry_date),
            booking.kind,
            cash_effective,
            crate::invoices::ledger_text::german_direction(&direction).to_string(),
            crate::invoices::ledger_text::german_category(
                &row.try_get::<String, _>("category").unwrap_or_default(),
            ),
            booking.text,
            row.try_get::<Option<String>, _>("order_number")
                .unwrap_or_default()
                .unwrap_or_default(),
            invoice_number,
            counter_invoice,
            external_invoice_number,
            crate::invoices::ledger_text::german_amount(
                row.try_get::<Decimal, _>("amount_net")
                    .unwrap_or(Decimal::ZERO),
            ),
            crate::invoices::ledger_text::german_amount(
                row.try_get::<Decimal, _>("amount_vat")
                    .unwrap_or(Decimal::ZERO),
            ),
            crate::invoices::ledger_text::german_amount(
                row.try_get::<Decimal, _>("amount_gross")
                    .unwrap_or(Decimal::ZERO),
            ),
            row.try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            row.try_get::<Option<String>, _>("recipient_name")
                .unwrap_or_default()
                .unwrap_or_default(),
        ];
        csv.push_str(
            &fields
                .iter()
                .map(|field| crate::invoices::ledger_text::csv_field(field))
                .collect::<Vec<_>>()
                .join(";"),
        );
        csv.push('\n');
    }

    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"patient-financial-ledger.csv\"",
            ),
        ],
        csv,
    )
        .into_response()
}
