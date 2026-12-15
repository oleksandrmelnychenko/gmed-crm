use super::*;

pub(super) struct SettlementMovement {
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) entry_date: NaiveDate,
    pub(super) occurred_at: DateTime<Utc>,
    pub(super) order_id: Option<Uuid>,
    pub(super) order_number: Option<String>,
    pub(super) document_number: Option<String>,
    pub(super) description: String,
    pub(super) debit: Decimal,
    pub(super) credit: Decimal,
    pub(super) third_party_payer: bool,
}

pub(super) async fn load_open_termination_uninvoiced_movements(
    state: &AppState,
    patients: &[Uuid],
    order_id: Option<Uuid>,
    currencies: &[String],
) -> Result<std::collections::HashMap<Uuid, Vec<SettlementMovement>>, sqlx::Error> {
    let mut by_patient = std::collections::HashMap::<Uuid, Vec<SettlementMovement>>::new();
    let settlements = sqlx::query(
        r#"SELECT settlement.patient_id, settlement.order_id, settlement.terminated_at, orders.order_number
           FROM order_termination_settlements settlement
           JOIN orders ON orders.id = settlement.order_id
           JOIN unnest($1::uuid[], $2::text[]) scope(patient_id, currency)
             ON settlement.patient_id = scope.patient_id AND UPPER(settlement.currency) = scope.currency
           WHERE settlement.status = 'open'
             AND ($3::uuid IS NULL OR settlement.order_id = $3)
           ORDER BY settlement.terminated_at, settlement.order_id"#,
    )
    .bind(patients)
    .bind(currencies)
    .bind(order_id)
    .fetch_all(&state.db)
    .await?;
    if settlements.is_empty() {
        return Ok(by_patient);
    }
    let mut connection = state.db.acquire().await?;
    for row in settlements {
        let movements = by_patient.entry(row.try_get("patient_id")?).or_default();
        let order_id = row.try_get::<Uuid, _>("order_id")?;
        let Some(settlement) = crate::invoices::termination_settlements::compute_order_settlement(
            &mut connection,
            order_id,
        )
        .await?
        else {
            continue;
        };
        let terminated_at = row.try_get::<DateTime<Utc>, _>("terminated_at")?;
        let debit = settlement.statement_uninvoiced_gross();
        if debit > Decimal::ZERO {
            movements.push(SettlementMovement {
                id: format!("termination-uninvoiced:{order_id}"),
                kind: "termination_uninvoiced".to_string(),
                entry_date: gmed_doc_engine::app_time::date_of(terminated_at),
                occurred_at: terminated_at,
                order_id: Some(order_id),
                order_number: row.try_get("order_number")?,
                document_number: None,
                description: "Termination settlement: accrued, not yet invoiced".to_string(),
                debit,
                credit: Decimal::ZERO,
                third_party_payer: false,
            });
        }
        let to_credit = settlement.to_credit_gross();
        if to_credit > Decimal::ZERO {
            movements.push(SettlementMovement {
                id: format!("termination-to-credit:{order_id}"),
                kind: "termination_to_credit".to_string(),
                entry_date: gmed_doc_engine::app_time::date_of(terminated_at),
                occurred_at: terminated_at,
                order_id: Some(order_id),
                order_number: row.try_get("order_number")?,
                document_number: None,
                description: "Termination settlement: invoiced in advance, not delivered"
                    .to_string(),
                debit: Decimal::ZERO,
                credit: to_credit,
                third_party_payer: false,
            });
        }
    }
    Ok(by_patient)
}

pub(super) struct SettlementLedger {
    pub(super) opening_balance: Decimal,
    pub(super) debit_total: Decimal,
    pub(super) credit_total: Decimal,
    pub(super) calculated_balance: Decimal,
    pub(super) third_party_net_balance: Decimal,
    pub(super) patient_own_balance: Decimal,
    pub(super) settlement_invoice_debit: Decimal,
    pub(super) external_balance: Decimal,
    pub(super) movements: Vec<Value>,
}

pub(super) fn settlement_sql(patient: &'static str, currency: &'static str) -> String {
    recipient_sql(
        r#"WITH scoped_invoices AS (
               SELECT invoice.*, orders.order_number,
                      {THIRD_PARTY_PAYER} AS third_party_payer
               FROM invoices invoice
               LEFT JOIN orders ON orders.id = invoice.order_id
               CROSS JOIN LATERAL (SELECT {INVOICE_RECIPIENT_VALUE} AS value) rcpt
               WHERE invoice.patient_id = {PATIENT}
                 -- In the portal a third party's invoice (and the other
                 -- parent's) is not the patient's own debt (owner 2026-11-12
                 -- #7, QA D-05): out of the portal balance like its totals.
                 AND NOT ($5::boolean AND ({THIRD_PARTY_PAYER} OR {OTHER_REPRESENTATIVE}))
                 AND ($3::uuid IS NULL OR invoice.order_id = $3)
                 AND ($4::uuid IS NULL OR EXISTS (
                        SELECT 1
                        FROM patient_service_packages package
                        WHERE package.patient_id = invoice.patient_id
                          AND package.package_id = $4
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
                 AND invoice.currency = {CURRENCY}
                 AND (
                        $5::boolean = false
                        OR (
                            invoice.portal_visible = true
                            AND portal_item_visible(invoice.patient_id, 'invoice', invoice.id::text)
                            AND invoice.hide_amounts_from_patient = false
                            AND invoice.released_at IS NOT NULL
                        )
                 )
           ), scoped_external AS (
               -- Supplier invoices that are a patient receivable. One that a
               -- billed order service covers is GMED's cost of that service:
               -- neither it nor a manual link of it to a patient invoice is
               -- part of the patient's account (receivable view is 0). The
               -- receivable is shown as booked; a part GMED absorbs (re-billing
               -- waiver) follows as its own credit movement.
               SELECT external.*, orders.order_number,
                      COALESCE(expense.vendor_name, provider.name) AS provider_name,
                      receivable.patient_receivable_gross
                          + receivable.waived_receivable_gross AS receivable_gross
               FROM external_invoices external
               JOIN external_invoice_receivable_balances receivable
                 ON receivable.external_invoice_id = external.id
               LEFT JOIN orders ON orders.id = external.order_id
               LEFT JOIN providers provider ON provider.id = external.provider_id
               LEFT JOIN concierge_expense_review_events expense_review
                 ON expense_review.external_invoice_id = external.id
                AND expense_review.action = 'posted'
               LEFT JOIN concierge_expense_submissions expense
                 ON expense.id = expense_review.expense_id
               WHERE external.patient_id = {PATIENT}
                 AND $5::boolean = false
                 AND external.status <> 'cancelled'
                 AND receivable.patient_receivable_gross
                     + receivable.waived_receivable_gross > 0
                 AND ($3::uuid IS NULL OR external.order_id = $3)
                 AND ($4::uuid IS NULL OR EXISTS (
                        SELECT 1
                        FROM patient_service_packages package
                        WHERE package.patient_id = external.patient_id
                          AND package.package_id = $4
                          AND package.order_id = external.order_id
                 ))
                 AND external.currency = {CURRENCY}
           ), scoped_adjustments AS (
               SELECT adjustment.*, orders.order_number
               FROM patient_balance_adjustments adjustment
               LEFT JOIN orders ON orders.id = adjustment.order_id
               WHERE adjustment.patient_id = {PATIENT}
                 AND adjustment.currency = {CURRENCY}
                 AND ($3::uuid IS NULL OR adjustment.order_id = $3)
                 AND ($4::uuid IS NULL OR EXISTS (
                        SELECT 1
                        FROM patient_service_packages package
                        WHERE package.patient_id = adjustment.patient_id
                          AND package.package_id = $4
                          AND package.order_id = adjustment.order_id
                 ))
                 -- A cabinet staff closed shows no account corrections.
                 AND ($5::boolean = false
                      OR portal_item_visible(adjustment.patient_id, 'balance_adjustment', adjustment.id::text))
           ), journal_paid AS (
               SELECT payment.invoice_id,
                      COALESCE(SUM(
                          CASE
                              WHEN payment.transaction_type = 'payment' THEN payment.amount_gross
                              ELSE -payment.amount_gross
                          END
                      ), 0) AS journal_amount
               FROM invoice_payment_transactions payment
               JOIN scoped_invoices invoice ON invoice.id = payment.invoice_id
               GROUP BY payment.invoice_id
           ), journal_refunded AS (
               SELECT refund.invoice_id,
                      COALESCE(SUM(
                          CASE
                              WHEN refund.transaction_type = 'refund' THEN refund.amount_gross
                              ELSE -refund.amount_gross
                          END
                      ), 0) AS journal_amount
               FROM invoice_refund_transactions refund
               JOIN scoped_invoices invoice ON invoice.id = refund.invoice_id
               GROUP BY refund.invoice_id
           )
           SELECT 'invoice:' || invoice.id::text AS movement_id,
                  'invoice'::text AS movement_kind,
                  (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date AS entry_date,
                  invoice.issued_at AS occurred_at,
                  invoice.order_id,
                  invoice.order_number,
                  invoice.invoice_number AS document_number,
                  'Patient invoice'::text AS description,
                  invoice.total_gross AS debit,
                  0::numeric AS credit,
                  invoice.third_party_payer
           FROM scoped_invoices invoice
           WHERE invoice.invoice_type <> 'advance'
             AND (
                    invoice.status NOT IN ('draft', 'cancelled')
                    -- A released invoice that was cancelled stays on the
                    -- account together with its cancellation document.
                    OR EXISTS (
                        SELECT 1 FROM invoice_storno_documents storno
                        WHERE storno.invoice_id = invoice.id
                    )
             )
             AND ($2::date IS NULL OR (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date <= $2)

           UNION ALL

           SELECT 'storno:' || storno.id::text,
                  'storno'::text,
                  storno.issued_on,
                  storno.created_at,
                  invoice.order_id,
                  invoice.order_number,
                  storno.document_number,
                  'Cancellation of invoice ' || storno.original_invoice_number,
                  0::numeric,
                  -storno.amount_gross,
                  invoice.third_party_payer
           FROM invoice_storno_documents storno
           JOIN scoped_invoices invoice ON invoice.id = storno.invoice_id
           WHERE invoice.invoice_type <> 'advance'
             AND ($2::date IS NULL OR storno.issued_on <= $2)

           UNION ALL

           SELECT 'credit-note:' || credit.id::text,
                  CASE
                      WHEN credit.transaction_type = 'reversal'
                          THEN 'credit_note_reversal'
                      ELSE 'credit_note'
                  END,
                  credit.issued_on,
                  credit.created_at,
                  invoice.order_id,
                  invoice.order_number,
                  CASE
                      WHEN $5::boolean = true AND credit.portal_visible = false
                          THEN invoice.invoice_number
                      ELSE credit.document_number
                  END,
                  CASE
                      WHEN $5::boolean = true AND credit.portal_visible = false
                          THEN 'Invoice adjustment'
                      ELSE credit.reason
                  END,
                  CASE
                      WHEN credit.transaction_type = 'reversal'
                          THEN credit.amount_gross
                      ELSE 0::numeric
                  END,
                  CASE
                      WHEN credit.transaction_type = 'credit_note'
                          THEN credit.amount_gross
                      ELSE 0::numeric
                  END,
                  invoice.third_party_payer
           FROM invoice_credit_note_transactions credit
           JOIN scoped_invoices invoice ON invoice.id = credit.invoice_id
           WHERE invoice.invoice_type <> 'advance'
             AND ($2::date IS NULL OR credit.issued_on <= $2)

           UNION ALL

           SELECT 'payment:' || payment.id::text,
                  -- The receiving leg of a credit transfer is no cash receipt
                  -- (QA D3-05): its own kind, not "payment".
                  CASE
                      WHEN payment.payment_method = 'credit_transfer'
                           AND payment.transaction_type = 'reversal'
                          THEN 'credit_transfer_in_reversal'
                      WHEN payment.payment_method = 'credit_transfer'
                          THEN 'credit_transfer_in'
                      WHEN payment.transaction_type = 'reversal'
                          THEN 'payment_reversal'
                      ELSE 'payment'
                  END,
                  payment.received_on,
                  payment.created_at,
                  invoice.order_id,
                  invoice.order_number,
                  invoice.invoice_number,
                  CASE
                      WHEN payment.payment_method = 'credit_transfer'
                           AND payment.transaction_type = 'reversal'
                          THEN 'Reversal of credit from invoice ' || COALESCE(payment.payment_reference, '')
                      WHEN payment.transaction_type = 'reversal'
                          THEN 'Payment reversal'
                      -- Its reference is the source invoice.
                      WHEN payment.payment_method = 'credit_transfer'
                          THEN 'Credit from invoice ' || COALESCE(payment.payment_reference, '')
                      WHEN invoice.invoice_type = 'advance'
                          THEN 'Advance payment received'
                      ELSE 'Payment received'
                  END,
                  CASE
                      WHEN payment.transaction_type = 'reversal'
                          THEN payment.amount_gross
                      ELSE 0::numeric
                  END,
                  CASE
                      WHEN payment.transaction_type = 'payment'
                          THEN payment.amount_gross
                      ELSE 0::numeric
                  END,
                  invoice.third_party_payer
           FROM invoice_payment_transactions payment
           JOIN scoped_invoices invoice ON invoice.id = payment.invoice_id
           WHERE $2::date IS NULL OR payment.received_on <= $2

           UNION ALL

           SELECT 'refund:' || refund.id::text,
                  -- The paying leg of a credit transfer moves credit to
                  -- another invoice; no money leaves GMED, so it is no
                  -- refund (QA D3-05).
                  CASE
                      WHEN refund.payment_method = 'credit_transfer'
                           AND refund.transaction_type = 'reversal'
                          THEN 'credit_transfer_out_reversal'
                      WHEN refund.payment_method = 'credit_transfer'
                          THEN 'credit_transfer_out'
                      WHEN refund.transaction_type = 'reversal'
                          THEN 'refund_reversal'
                      ELSE 'refund'
                  END,
                  refund.refunded_on,
                  refund.created_at,
                  invoice.order_id,
                  invoice.order_number,
                  invoice.invoice_number,
                  CASE
                      WHEN refund.payment_method = 'credit_transfer'
                           AND refund.transaction_type = 'reversal'
                          THEN 'Reversal of credit applied to invoice ' || COALESCE(refund.payment_reference, '')
                      WHEN refund.payment_method = 'credit_transfer'
                          THEN 'Credit applied to invoice ' || COALESCE(refund.payment_reference, '')
                      ELSE refund.reason
                  END,
                  CASE
                      WHEN refund.transaction_type = 'refund'
                          THEN refund.amount_gross
                      ELSE 0::numeric
                  END,
                  CASE
                      WHEN refund.transaction_type = 'reversal'
                          THEN refund.amount_gross
                      ELSE 0::numeric
                  END,
                  invoice.third_party_payer
           FROM invoice_refund_transactions refund
           JOIN scoped_invoices invoice ON invoice.id = refund.invoice_id
           WHERE $2::date IS NULL OR refund.refunded_on <= $2

           UNION ALL

           SELECT 'adjustment:' || adjustment.id::text,
                  CASE
                      WHEN adjustment.transaction_type = 'reversal'
                          THEN 'balance_adjustment_reversal'
                      ELSE 'balance_adjustment'
                  END,
                  adjustment.effective_on,
                  adjustment.created_at,
                  adjustment.order_id,
                  adjustment.order_number,
                  NULL::text,
                  CASE
                      WHEN $5::boolean = true AND adjustment.portal_visible = false
                          THEN 'Account adjustment'
                      ELSE adjustment.reason
                  END,
                  CASE WHEN adjustment.direction = 'debit' THEN adjustment.amount ELSE 0::numeric END,
                  CASE WHEN adjustment.direction = 'credit' THEN adjustment.amount ELSE 0::numeric END,
                  false
           FROM scoped_adjustments adjustment
           WHERE $2::date IS NULL OR adjustment.effective_on <= $2

           UNION ALL

           SELECT 'payment-balance:' || invoice.id::text,
                  'payment'::text,
                  COALESCE((invoice.paid_at AT TIME ZONE 'Europe/Berlin')::date, (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date),
                  COALESCE(invoice.paid_at, invoice.updated_at, invoice.created_at),
                  invoice.order_id,
                  invoice.order_number,
                  invoice.invoice_number,
                  CASE
                      WHEN invoice.invoice_type = 'advance'
                          THEN 'Advance payment opening balance'
                      ELSE 'Payment opening balance'
                  END,
                  0::numeric,
                  GREATEST(
                      invoice.paid_amount
                          - (
                              COALESCE(journal.journal_amount, 0)
                              - COALESCE(refunded.journal_amount, 0)
                          ),
                      0
                  ),
                  invoice.third_party_payer
           FROM scoped_invoices invoice
           LEFT JOIN journal_paid journal ON journal.invoice_id = invoice.id
           LEFT JOIN journal_refunded refunded ON refunded.invoice_id = invoice.id
           WHERE invoice.paid_amount
                 > COALESCE(journal.journal_amount, 0)
                   - COALESCE(refunded.journal_amount, 0)
             AND ($2::date IS NULL OR COALESCE((invoice.paid_at AT TIME ZONE 'Europe/Berlin')::date, (invoice.issued_at AT TIME ZONE 'Europe/Berlin')::date) <= $2)

           UNION ALL

           SELECT 'external:' || external.id::text,
                  'external_receivable'::text,
                  COALESCE(external.invoice_date, (external.created_at AT TIME ZONE 'Europe/Berlin')::date),
                  external.created_at,
                  external.order_id,
                  external.order_number,
                  external.external_invoice_number,
                  COALESCE(external.provider_name, 'External provider'),
                  external.receivable_gross,
                  0::numeric,
                  false
           FROM scoped_external external
           WHERE $2::date IS NULL
              OR COALESCE(external.invoice_date, (external.created_at AT TIME ZONE 'Europe/Berlin')::date) <= $2

           UNION ALL

           SELECT 'external-allocation:' || allocation.id::text,
                  'external_allocation'::text,
                  (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date,
                  allocation.created_at,
                  external.order_id,
                  external.order_number,
                  patient_invoice.invoice_number,
                  COALESCE(external.provider_name, 'External provider')
                      || ' -> ' || patient_invoice.invoice_number,
                  0::numeric,
                  allocation.amount_gross,
                  false
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN scoped_external external
             ON external.id = allocation.external_invoice_id
           JOIN invoices patient_invoice
             ON patient_invoice.id = allocation.patient_invoice_id
           WHERE patient_invoice.released_at IS NOT NULL
             AND ($2::date IS NULL OR (allocation.created_at AT TIME ZONE 'Europe/Berlin')::date <= $2)

           UNION ALL

           SELECT 'external-allocation-reversal:' || allocation.id::text,
                  'external_allocation_reversal'::text,
                  (allocation.reversed_at AT TIME ZONE 'Europe/Berlin')::date,
                  allocation.reversed_at,
                  external.order_id,
                  external.order_number,
                  patient_invoice.invoice_number,
                  COALESCE(NULLIF(allocation.reversal_note, ''),
                           'External receivable allocation reversed'),
                  allocation.amount_gross,
                  0::numeric,
                  false
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN scoped_external external
             ON external.id = allocation.external_invoice_id
           JOIN invoices patient_invoice
             ON patient_invoice.id = allocation.patient_invoice_id
           WHERE allocation.reversed_at IS NOT NULL
             AND patient_invoice.released_at IS NOT NULL
             AND ($2::date IS NULL OR (allocation.reversed_at AT TIME ZONE 'Europe/Berlin')::date <= $2)

           UNION ALL

           SELECT 'external-allocation-reopened:' || allocation.id::text,
                  'external_allocation_reversal'::text,
                  COALESCE(storno.issued_on, (patient_invoice.updated_at AT TIME ZONE 'Europe/Berlin')::date),
                  COALESCE(storno.created_at, patient_invoice.updated_at),
                  external.order_id,
                  external.order_number,
                  patient_invoice.invoice_number,
                  'Patient invoice cancelled; external receivable reopened'::text,
                  allocation.amount_gross,
                  0::numeric,
                  false
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN scoped_external external
             ON external.id = allocation.external_invoice_id
           JOIN invoices patient_invoice
             ON patient_invoice.id = allocation.patient_invoice_id
           LEFT JOIN invoice_storno_documents storno
             ON storno.invoice_id = patient_invoice.id
           WHERE allocation.reversed_at IS NULL
             AND patient_invoice.released_at IS NOT NULL
             AND patient_invoice.status = 'cancelled'
             AND (
                 $2::date IS NULL
                 OR COALESCE(storno.issued_on, (patient_invoice.updated_at AT TIME ZONE 'Europe/Berlin')::date) <= $2
             )

           UNION ALL

           -- GMED absorbs this part of the cost instead of re-billing it
           -- Each waiver and its reversal remain separate dated movements.
           SELECT 'external-rebilling-waiver:' || waiver.id::text,
                  'external_rebilling_waived'::text,
                  (waiver.created_at AT TIME ZONE 'Europe/Berlin')::date,
                  waiver.created_at,
                  external.order_id,
                  external.order_number,
                  external.external_invoice_number,
                  waiver.reason,
                  0::numeric,
                  waiver.amount_gross,
                  false
           FROM external_invoice_rebilling_waivers waiver
           JOIN scoped_external external
             ON external.id = waiver.external_invoice_id
           WHERE ($2::date IS NULL OR (waiver.created_at AT TIME ZONE 'Europe/Berlin')::date <= $2)

           UNION ALL

           SELECT 'external-rebilling-waiver-reversal:' || waiver.id::text,
                  'external_rebilling_waiver_reversal'::text,
                  (waiver.reversed_at AT TIME ZONE 'Europe/Berlin')::date,
                  waiver.reversed_at,
                  external.order_id,
                  external.order_number,
                  external.external_invoice_number,
                  waiver.reversal_reason,
                  waiver.amount_gross,
                  0::numeric,
                  false
           FROM external_invoice_rebilling_waivers waiver
           JOIN scoped_external external
             ON external.id = waiver.external_invoice_id
           WHERE waiver.reversed_at IS NOT NULL
             AND ($2::date IS NULL OR (waiver.reversed_at AT TIME ZONE 'Europe/Berlin')::date <= $2)

           ORDER BY entry_date, occurred_at, movement_id"#,
    )
    .replace("{THIRD_PARTY_PAYER}", THIRD_PARTY_PAYER)
    .replace(
        "{OTHER_REPRESENTATIVE}",
        &crate::invoices::payer::other_representative_payer_sql("invoice", "$7"),
    ).replace("{PATIENT}", patient).replace("{CURRENCY}", currency)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn load_patient_settlement_ledger(
    state: &AppState,
    patient_id: Uuid,
    query: &PatientFinancialQuery,
    portal_scope: bool,
    currency: &str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    viewer: Option<Uuid>,
) -> Result<SettlementLedger, sqlx::Error> {
    let sql = settlement_sql("$1", "$6");
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(patient_id)
        .bind(to)
        .bind(query.order_id)
        .bind(query.package_id)
        .bind(portal_scope)
        .bind(currency)
        .bind(viewer.filter(|_| portal_scope))
        .fetch_all(&state.db)
        .await?;

    let mut source_movements = rows
        .into_iter()
        .map(settlement_movement)
        .collect::<Vec<_>>();
    if !portal_scope && to.is_none() && query.package_id.is_none() {
        source_movements.extend(
            load_open_termination_uninvoiced_movements(
                state,
                &[patient_id],
                query.order_id,
                &[currency.to_owned()],
            )
            .await?
            .remove(&patient_id)
            .unwrap_or_default(),
        );
    }
    Ok(calculate_ledger(source_movements, from, currency, true))
}

pub(super) fn settlement_movement(row: sqlx::postgres::PgRow) -> SettlementMovement {
    SettlementMovement {
        id: row.try_get::<String, _>("movement_id").unwrap_or_default(),
        kind: row
            .try_get::<String, _>("movement_kind")
            .unwrap_or_default(),
        entry_date: row
            .try_get::<NaiveDate, _>("entry_date")
            .unwrap_or_else(|_| gmed_doc_engine::app_time::today()),
        occurred_at: row
            .try_get::<DateTime<Utc>, _>("occurred_at")
            .unwrap_or_else(|_| Utc::now()),
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        order_number: row
            .try_get::<Option<String>, _>("order_number")
            .unwrap_or_default(),
        document_number: row
            .try_get::<Option<String>, _>("document_number")
            .unwrap_or_default(),
        description: row.try_get::<String, _>("description").unwrap_or_default(),
        debit: row.try_get::<Decimal, _>("debit").unwrap_or(Decimal::ZERO),
        credit: row.try_get::<Decimal, _>("credit").unwrap_or(Decimal::ZERO),
        third_party_payer: row.try_get::<bool, _>("third_party_payer").unwrap_or(false),
    }
}

pub(super) fn calculate_ledger(
    mut source_movements: Vec<SettlementMovement>,
    from: Option<NaiveDate>,
    currency: &str,
    include_movements: bool,
) -> SettlementLedger {
    source_movements.sort_by(|left, right| {
        left.entry_date
            .cmp(&right.entry_date)
            .then_with(|| left.occurred_at.cmp(&right.occurred_at))
            .then_with(|| left.id.cmp(&right.id))
    });

    let settlement_invoice_debit = source_movements
        .iter()
        .filter(|movement| {
            matches!(
                movement.kind.as_str(),
                "invoice" | "credit_note" | "credit_note_reversal" | "storno"
            )
        })
        .fold(Decimal::ZERO, |total, movement| {
            total + movement.debit - movement.credit
        })
        .round_cents();
    let external_balance = source_movements
        .iter()
        .filter(|movement| movement.kind.starts_with("external_"))
        .fold(Decimal::ZERO, |balance, movement| {
            balance + movement.debit - movement.credit
        })
        .max(Decimal::ZERO)
        .round_cents();
    let third_party_net_balance = source_movements
        .iter()
        .filter(|movement| movement.third_party_payer)
        .fold(Decimal::ZERO, |balance, movement| {
            balance + movement.debit - movement.credit
        })
        .round_cents();
    let opening_balance = source_movements
        .iter()
        .filter(|movement| from.is_some_and(|from_date| movement.entry_date < from_date))
        .fold(Decimal::ZERO, |balance, movement| {
            balance + movement.debit - movement.credit
        })
        .round_cents();
    let mut running_balance = opening_balance;
    let mut debit_total = Decimal::ZERO;
    let mut credit_total = Decimal::ZERO;
    let mut movements = Vec::new();

    for movement in source_movements
        .into_iter()
        .filter(|movement| from.is_none_or(|from_date| movement.entry_date >= from_date))
    {
        debit_total = (debit_total + movement.debit).round_cents();
        credit_total = (credit_total + movement.credit).round_cents();
        running_balance = (running_balance + movement.debit - movement.credit).round_cents();
        if !include_movements {
            continue;
        }
        movements.push(serde_json::json!({
            "id": movement.id,
            "kind": movement.kind,
            "direction": if movement.debit > Decimal::ZERO { "debit" } else { "credit" },
            "entry_date": movement.entry_date.to_string(),
            "occurred_at": movement.occurred_at.to_rfc3339(),
            "order_id": movement.order_id,
            "order_number": movement.order_number,
            "document_number": movement.document_number,
            "description": movement.description,
            "debit": decimal_to_string(movement.debit),
            "credit": decimal_to_string(movement.credit),
            "balance_after": decimal_to_string(running_balance),
            "currency": currency,
        }));
    }

    let patient_own_balance = (running_balance - third_party_net_balance).round_cents();

    SettlementLedger {
        opening_balance,
        debit_total,
        credit_total,
        calculated_balance: running_balance,
        third_party_net_balance,
        patient_own_balance,
        settlement_invoice_debit,
        external_balance,
        movements,
    }
}
