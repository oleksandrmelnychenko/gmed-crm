use super::*;

pub(super) async fn insert_accounting_entry(
    conn: &mut sqlx::PgConnection,
    entry: AccountingEntryInsert<'_>,
) -> Result<(), sqlx::Error> {
    if entry.amount_gross == Decimal::ZERO
        && entry.amount_net == Decimal::ZERO
        && entry.amount_vat == Decimal::ZERO
    {
        return Ok(());
    }

    sqlx::query(
        r#"INSERT INTO accounting_entries (
                entry_kind, direction, category, source_invoice_id, source_external_invoice_id,
                order_id, patient_id, entry_date, description,
                amount_net, amount_vat, amount_gross, currency, metadata, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9,
                $10, $11, $12, $13, $14, $15
           )"#,
    )
    .bind(entry.entry_kind)
    .bind(entry.direction)
    .bind(entry.category)
    .bind(entry.source_invoice_id)
    .bind(entry.source_external_invoice_id)
    .bind(entry.order_id)
    .bind(entry.patient_id)
    .bind(entry.entry_date)
    .bind(entry.description)
    .bind(round_accounting_money(entry.amount_net))
    .bind(round_accounting_money(entry.amount_vat))
    .bind(round_accounting_money(entry.amount_gross))
    .bind(entry.currency)
    .bind(entry.metadata)
    .bind(entry.created_by)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

pub(super) async fn load_external_invoice_accounting_context(
    conn: &mut sqlx::PgConnection,
    external_invoice_id: Uuid,
) -> Result<Option<ExternalInvoiceAccountingContext>, sqlx::Error> {
    sqlx::query(
        r#"SELECT id, order_id, patient_id, external_invoice_number, status, paid_by, paid_at,
                  amount_vat, amount_gross, currency
           FROM external_invoices
           WHERE id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_optional(&mut *conn)
    .await
    .map(|row| {
        row.map(|row| ExternalInvoiceAccountingContext {
            external_invoice_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
            order_id: row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
            patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            external_invoice_number: row
                .try_get::<String, _>("external_invoice_number")
                .unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            paid_by: row
                .try_get::<String, _>("paid_by")
                .unwrap_or_else(|_| "unpaid".to_string()),
            paid_at: row
                .try_get::<Option<DateTime<Utc>>, _>("paid_at")
                .unwrap_or_default(),
            amount_vat: row
                .try_get::<Decimal, _>("amount_vat")
                .unwrap_or(Decimal::ZERO),
            amount_gross: row
                .try_get::<Decimal, _>("amount_gross")
                .unwrap_or(Decimal::ZERO),
            currency: row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
        })
    })
}

pub(super) async fn total_accounted_external_invoice_gross(
    conn: &mut sqlx::PgConnection,
    external_invoice_id: Uuid,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(amount_gross), 0)
           FROM accounting_entries
           WHERE source_external_invoice_id = $1
             AND entry_kind = 'external_invoice_payment'"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *conn)
    .await
}

pub(super) async fn provider_payment_journal_target_gross(
    conn: &mut sqlx::PgConnection,
    external_invoice_id: Uuid,
) -> Result<Option<Decimal>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT COUNT(*)::bigint AS transaction_count,
                  COALESCE(SUM(
                      CASE WHEN transaction_type = 'payment'
                           THEN amount_gross ELSE -amount_gross END
                  ), 0) AS net_paid
           FROM external_invoice_provider_payment_transactions
           WHERE external_invoice_id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *conn)
    .await?;
    let transaction_count = row.try_get::<i64, _>("transaction_count").unwrap_or(0);
    Ok((transaction_count > 0).then(|| {
        row.try_get::<Decimal, _>("net_paid")
            .unwrap_or(Decimal::ZERO)
    }))
}

/// What the advances credited against an invoice paid for, by accounting
/// category: the gross and VAT of their pass-through share and the VAT of
/// the rest. The advance invoices' own payments were booked with this split,
/// and it is the split the settlement invoice prints for them
/// (`document::DeductedAdvance`), so both come from one source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CreditedAdvanceSplit {
    pub(super) passthrough_gross: Decimal,
    pub(super) passthrough_vat: Decimal,
    pub(super) service_vat: Decimal,
}

impl CreditedAdvanceSplit {
    pub(super) fn of(advances: &[document::DeductedAdvance]) -> Self {
        let mut split = Self::default();
        for row in advances.iter().flat_map(|advance| &advance.rows) {
            // Pass-through costs carry no VAT (durchlaufende Posten); their
            // rows are the 0 % pass-through group.
            if row.kind == document::VatGroupKind::Passthrough {
                split.passthrough_gross += row.gross;
                split.passthrough_vat += row.vat;
            } else {
                split.service_vat += row.vat;
            }
        }
        split
    }
}

/// Where the cash retained on an invoice (payments minus refunds) belongs, as
/// `(category, gross, VAT)` booking targets.
///
/// The split follows the invoice after its active credit notes: a credited
/// 0 % pass-through line no longer attracts cash, a credited 19 % line no
/// longer attracts VAT. Only cash up to what the patient still has to pay in
/// cash (adjusted total minus credited advances) is revenue; anything beyond
/// it — an overpayment, or a credit note not yet refunded — is patient credit
/// without VAT until it is refunded or moved to another invoice.
///
/// Credited advances were booked on their advance invoices with their own
/// split, so the cash of this invoice pays for what remains of each category:
/// the invoice's pass-through gross and VAT less the advances' (`credited`).
/// Summed over an order, every category then matches what was invoiced; a
/// remainder may be negative when an advance paid for services another
/// invoice billed.
pub(super) fn invoice_cash_targets(
    context: &InvoicePaymentContext,
    credits: &[credit_notes::ExistingCredit],
    credited: CreditedAdvanceSplit,
    retained_gross: Decimal,
) -> [(&'static str, Decimal, Decimal); 3] {
    let (_, passthrough_vat, passthrough_gross) = invoice_passthrough_totals(&context.line_items);
    let (mut credited_gross, mut credited_vat) = (Decimal::ZERO, Decimal::ZERO);
    let (mut credited_passthrough_gross, mut credited_passthrough_vat) =
        (Decimal::ZERO, Decimal::ZERO);
    for credit in credits {
        credited_gross += credit.gross;
        credited_vat += credit.vat;
        let (gross, vat) = credit_notes::credited_passthrough(
            credit,
            passthrough_gross,
            passthrough_vat,
            context.total_gross,
        );
        credited_passthrough_gross += gross;
        credited_passthrough_vat += vat;
    }
    let adjusted_gross = (context.total_gross - credited_gross).max(Decimal::ZERO);
    let adjusted_vat = (context.total_vat - credited_vat).max(Decimal::ZERO);
    let adjusted_passthrough_gross = (passthrough_gross - credited_passthrough_gross)
        .max(Decimal::ZERO)
        .min(adjusted_gross);
    let adjusted_passthrough_vat = (passthrough_vat - credited_passthrough_vat)
        .max(Decimal::ZERO)
        .min(adjusted_vat);
    let cash_capacity = (adjusted_gross - context.prepayment_applied_amount).max(Decimal::ZERO);
    let revenue_gross = retained_gross.min(cash_capacity);
    let open_passthrough_gross = adjusted_passthrough_gross - credited.passthrough_gross;
    let open_passthrough_vat = adjusted_passthrough_vat - credited.passthrough_vat;
    let open_service_vat = adjusted_vat - adjusted_passthrough_vat - credited.service_vat;
    let passthrough_target =
        proportional_share(revenue_gross, open_passthrough_gross, cash_capacity);
    [
        (
            "service_revenue",
            revenue_gross - passthrough_target,
            proportional_share(revenue_gross, open_service_vat, cash_capacity),
        ),
        (
            "cost_passthrough_revenue",
            passthrough_target,
            proportional_share(revenue_gross, open_passthrough_vat, cash_capacity),
        ),
        (
            "patient_credit",
            retained_gross - revenue_gross,
            Decimal::ZERO,
        ),
    ]
}

pub(super) struct InvoiceCashLine {
    pub(super) category: String,
    pub(super) amount_net: Decimal,
    pub(super) amount_vat: Decimal,
    pub(super) amount_gross: Decimal,
    pub(super) financial_account_id: Option<Uuid>,
    pub(super) currency: String,
    /// The order the reversed entries were booked on (reversal lines only).
    pub(super) order_id: Option<Uuid>,
}

pub(super) async fn invoice_cash_lines(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    is_refund: bool,
    is_reversal: bool,
    signed_gross: Decimal,
) -> Result<Vec<InvoiceCashLine>, sqlx::Error> {
    if is_reversal {
        // A reversal mirrors the original booked amounts and account, including
        // rounding. Recalculating it against today's default account is unsafe.
        let rows = sqlx::query(
            r#"SELECT entry.category, SUM(entry.amount_net) AS amount_net,
                      SUM(entry.amount_vat) AS amount_vat,
                      SUM(entry.amount_gross) AS amount_gross,
                      entry.financial_account_id, entry.currency,
                      (ARRAY_AGG(entry.order_id) FILTER (WHERE entry.order_id IS NOT NULL))[1]
                          AS order_id
               FROM accounting_entries entry
               WHERE entry.source_invoice_id = $1 AND entry.direction = 'income'
                 AND ((NOT $3 AND (
                     entry.source_invoice_payment_transaction_id = (
                         SELECT reverses_transaction_id FROM invoice_payment_transactions WHERE id = $2
                     ) OR (
                         entry.entry_kind = 'invoice_payment'
                         AND entry.source_invoice_payment_transaction_id IS NULL
                         AND EXISTS (
                             SELECT 1 FROM invoice_payment_transactions reversal
                             JOIN invoice_payment_transactions original ON original.id = reversal.reverses_transaction_id
                             WHERE reversal.id = $2 AND original.payment_method = 'legacy_import'
                               AND NOT EXISTS (SELECT 1 FROM accounting_entries linked
                                   WHERE linked.source_invoice_payment_transaction_id = original.id)
                         )
                     )
                 )) OR ($3 AND entry.source_invoice_refund_transaction_id = (
                     SELECT reverses_transaction_id FROM invoice_refund_transactions WHERE id = $2
                 )))
               GROUP BY entry.category, entry.financial_account_id, entry.currency"#,
        )
        .bind(context.invoice_id)
        .bind(transaction_id)
        .bind(is_refund)
        .fetch_all(&mut **transaction)
        .await?;
        let lines: Vec<_> = rows
            .into_iter()
            .map(|row| {
                Ok(InvoiceCashLine {
                    category: row.try_get("category")?,
                    amount_net: -row.try_get::<Decimal, _>("amount_net")?,
                    amount_vat: -row.try_get::<Decimal, _>("amount_vat")?,
                    amount_gross: -row.try_get::<Decimal, _>("amount_gross")?,
                    financial_account_id: row.try_get("financial_account_id")?,
                    currency: row.try_get("currency")?,
                    order_id: row.try_get("order_id")?,
                })
            })
            .collect::<Result<_, sqlx::Error>>()?;
        if lines.iter().map(|line| line.amount_gross).sum::<Decimal>() != signed_gross {
            return Err(sqlx::Error::Protocol(
                "Original payment accounting must be reconciled before reversal".to_string(),
            ));
        }
        return Ok(lines);
    }

    // Allocate the change in cumulative booked cash, so splitting one receipt
    // into installments cannot lose VAT cents. Invoice rows are locked by callers.
    let rows = sqlx::query(
        r#"SELECT category, COALESCE(SUM(amount_gross), 0) AS gross,
                  COALESCE(SUM(amount_vat), 0) AS vat
           FROM accounting_entries
           WHERE source_invoice_id = $1 AND direction = 'income'
             AND entry_kind IN ('invoice_payment', 'invoice_refund')
           GROUP BY category"#,
    )
    .bind(context.invoice_id)
    .fetch_all(&mut **transaction)
    .await?;
    let mut booked = BTreeMap::new();
    let mut previous_gross = Decimal::ZERO;
    for row in rows {
        let gross: Decimal = row.try_get("gross")?;
        previous_gross += gross;
        booked.insert(
            row.try_get::<String, _>("category")?,
            (gross, row.try_get::<Decimal, _>("vat")?),
        );
    }
    let retained_gross = previous_gross + signed_gross;
    let credited = if context.prepayment_applied_amount > Decimal::ZERO {
        CreditedAdvanceSplit::of(
            &document::load_deducted_advances(transaction, context.invoice_id).await?,
        )
    } else {
        CreditedAdvanceSplit::default()
    };
    // An advance books what each VAT category received by the splits frozen
    // on its payments (owner 2026-11-15, QA 2026-11-16 S1-1); otherwise pro
    // rata as before.
    let targets = match advance_rows::advance_booking_rows(transaction, context.invoice_id).await? {
        Some(paid) => advance_rows::advance_cash_targets(&paid, retained_gross),
        None => invoice_cash_targets(
            context,
            &credit_notes::load_active_credits(transaction, context.invoice_id).await?,
            credited,
            retained_gross,
        ),
    };
    Ok(targets
        .into_iter()
        .map(|(category, target_gross, target_vat)| {
            let (old_gross, old_vat) = booked.get(category).copied().unwrap_or_default();
            let amount_gross = target_gross - old_gross;
            let amount_vat = target_vat - old_vat;
            InvoiceCashLine {
                category: category.to_string(),
                amount_gross,
                amount_vat,
                amount_net: amount_gross - amount_vat,
                financial_account_id: None,
                currency: context.currency.clone(),
                order_id: None,
            }
        })
        .filter(|line| line.amount_gross != Decimal::ZERO || line.amount_vat != Decimal::ZERO)
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_invoice_cash_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    transaction_type: &str,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
    is_refund: bool,
    receipt_account_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let is_reversal = transaction_type == "reversal";
    let signed_gross = if is_refund != is_reversal {
        -amount_gross
    } else {
        amount_gross
    };
    let entry_kind = if is_refund {
        "invoice_refund"
    } else {
        "invoice_payment"
    };
    if !is_refund && !is_reversal {
        advance_rows::freeze_advance_payment(transaction, context.invoice_id, transaction_id)
            .await?;
    }
    let lines = invoice_cash_lines(
        transaction,
        context,
        transaction_id,
        is_refund,
        is_reversal,
        signed_gross,
    )
    .await?;
    // A reversal stays on the accounts of the entries it reverses; a new
    // receipt goes to the account billing chose (QA T5-02), else the trigger
    // books it on the default account of the currency.
    let receipt_account_id = if is_reversal {
        None
    } else {
        receipt_account_id
    };
    // A counterparty invoice has no order of its own (`invoices.order_id` is
    // empty); its cash is booked on the order it names internally, so the
    // accounting register shows that order (QA T5-11). A reversal keeps the
    // order of the entries it reverses, also when the link changed since.
    let related_order_id = if context.order_id.is_none() && !is_reversal {
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT related_order_id FROM invoices WHERE id = $1")
            .bind(context.invoice_id)
            .fetch_optional(&mut **transaction)
            .await?
            .flatten()
    } else {
        None
    };
    for line in lines {
        let order_id = context.order_id.or(if is_reversal {
            line.order_id
        } else {
            related_order_id
        });
        sqlx::query(
            r#"INSERT INTO accounting_entries (
                entry_kind, direction, category, source_invoice_id,
                source_invoice_payment_transaction_id, source_invoice_refund_transaction_id,
                order_id, patient_id, entry_date, description,
                amount_net, amount_vat, amount_gross, currency, metadata, created_by, financial_account_id
            ) VALUES ($1, 'income', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)"#,
        )
        .bind(entry_kind).bind(&line.category).bind(context.invoice_id)
        .bind((!is_refund).then_some(transaction_id)).bind(is_refund.then_some(transaction_id))
        .bind(order_id).bind(context.patient_id).bind(entry_date)
        .bind(format!("{} {} {}", entry_kind, transaction_type, context.invoice_number))
        .bind(line.amount_net).bind(line.amount_vat).bind(line.amount_gross).bind(line.currency)
        .bind(json!({
            "invoice_number": context.invoice_number,
            "invoice_payment_transaction_id": (!is_refund).then_some(transaction_id),
            "invoice_refund_transaction_id": is_refund.then_some(transaction_id),
            "payment_transaction_type": (!is_refund).then_some(transaction_type),
            "refund_transaction_type": is_refund.then_some(transaction_type),
            "payment_method": payment_method, "payment_reference": payment_reference,
        }))
        .bind(actor_id).bind(line.financial_account_id.or(receipt_account_id))
        .execute(&mut **transaction).await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_invoice_payment_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    transaction_type: &str,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    insert_invoice_cash_accounting_entries(
        transaction,
        context,
        transaction_id,
        transaction_type,
        amount_gross,
        payment_method,
        payment_reference,
        entry_date,
        actor_id,
        false,
        None,
    )
    .await
}

/// A new receipt booked on the GMED account billing chose (QA T5-02);
/// `None` books it on the default account of the currency.
#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_invoice_receipt_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
    financial_account_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    insert_invoice_cash_accounting_entries(
        transaction,
        context,
        transaction_id,
        "payment",
        amount_gross,
        payment_method,
        payment_reference,
        entry_date,
        actor_id,
        false,
        financial_account_id,
    )
    .await
}

/// Checks the GMED account a receipt is booked on (QA T5-02): an active
/// account of the invoice currency, opened on or before the receipt day
/// (an earlier movement would fall outside its balance).
pub(super) async fn check_receipt_account(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    account_id: Uuid,
    currency: &str,
    received_on: NaiveDate,
) -> Result<(), axum::response::Response> {
    let account = sqlx::query(
        r#"SELECT currency, is_active, opening_balance_on
           FROM company_financial_accounts
           WHERE id = $1"#,
    )
    .bind(account_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(%error, %account_id, "load the account of an invoice receipt");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    })?;
    let Some(account) = account else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment account not found",
        ));
    };
    if !account
        .try_get::<String, _>("currency")
        .unwrap_or_default()
        .eq_ignore_ascii_case(currency)
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Payment account currency does not match the invoice",
        ));
    }
    if !account.try_get::<bool, _>("is_active").unwrap_or(false) {
        return Err(err(StatusCode::CONFLICT, "Payment account is inactive"));
    }
    if account
        .try_get::<NaiveDate, _>("opening_balance_on")
        .is_ok_and(|opening_on| received_on < opening_on)
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Payment date precedes the opening balance of the payment account",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_invoice_refund_accounting_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    transaction_id: Uuid,
    transaction_type: &str,
    amount_gross: Decimal,
    payment_method: &str,
    payment_reference: Option<&str>,
    entry_date: NaiveDate,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    insert_invoice_cash_accounting_entries(
        transaction,
        context,
        transaction_id,
        transaction_type,
        amount_gross,
        payment_method,
        payment_reference,
        entry_date,
        actor_id,
        true,
        None,
    )
    .await
}

/// Locks the GMED cash accounts an invoice cash booking may take money
/// from: the default account of the invoice currency (new payments and
/// refunds are booked there) and, for a reversal or correction, the accounts
/// the original payment was booked on. See
/// [`gmed_mod_finance_ops::company_financial_accounts::CashAccountGuard`].
pub(super) async fn lock_invoice_cash_accounts(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    original_payment_id: Option<Uuid>,
) -> Result<gmed_mod_finance_ops::company_financial_accounts::CashAccountGuard, sqlx::Error> {
    let mut account_ids = Vec::new();
    if let Some(account_id) = gmed_mod_finance_ops::company_financial_accounts::default_account_id(
        transaction,
        &context.currency,
    )
    .await?
    {
        account_ids.push(account_id);
    }
    account_ids.extend(
        sqlx::query_scalar::<_, Uuid>(
            r#"SELECT DISTINCT financial_account_id
               FROM accounting_entries
               WHERE financial_account_id IS NOT NULL
                 AND (
                     ($1::uuid IS NOT NULL AND source_invoice_payment_transaction_id = $1)
                     OR (
                         source_invoice_id = $2
                         AND source_invoice_payment_transaction_id IS NULL
                     )
                 )"#,
        )
        .bind(original_payment_id)
        .bind(context.invoice_id)
        .fetch_all(&mut **transaction)
        .await?,
    );
    gmed_mod_finance_ops::company_financial_accounts::CashAccountGuard::lock(
        transaction,
        &account_ids,
    )
    .await
}

/// Synchronises `external_invoice_payment` accounting entries for an external
/// invoice inside the caller's transaction while guarding any affected GMED
/// cash accounts (`Kasse`) against going negative.
///
/// Returns `Ok(Some(available))` when the expense booking would take a guarded
/// cash account below zero (the caller must roll back or return 422), or
/// `Ok(None)` when the sync succeeded or no delta was needed.
pub async fn sync_external_invoice_accounting_entries_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    external_invoice_id: Uuid,
    actor_id: Option<Uuid>,
) -> Result<Option<Decimal>, sqlx::Error> {
    let Some(context) =
        load_external_invoice_accounting_context(&mut *tx, external_invoice_id).await?
    else {
        return Ok(None);
    };

    let already_accounted =
        total_accounted_external_invoice_gross(&mut *tx, external_invoice_id).await?;
    let target_gross =
        match provider_payment_journal_target_gross(&mut *tx, external_invoice_id).await? {
            Some(value) => value,
            None if context.status == "paid" && context.paid_by == "agency" => context.amount_gross,
            None => Decimal::ZERO,
        };
    let delta_gross = round_accounting_money(target_gross - already_accounted);
    if delta_gross == Decimal::ZERO {
        return Ok(None);
    }

    let mut account_ids = Vec::new();
    if let Some(account_id) = gmed_mod_finance_ops::company_financial_accounts::default_account_id(
        &mut *tx,
        &context.currency,
    )
    .await?
    {
        account_ids.push(account_id);
    }
    account_ids.extend(
        sqlx::query_scalar::<_, Uuid>(
            r#"SELECT DISTINCT financial_account_id
               FROM accounting_entries
               WHERE source_external_invoice_id = $1
                 AND financial_account_id IS NOT NULL"#,
        )
        .bind(external_invoice_id)
        .fetch_all(&mut **tx)
        .await?,
    );
    let cash_guard = gmed_mod_finance_ops::company_financial_accounts::CashAccountGuard::lock(
        &mut *tx,
        &account_ids,
    )
    .await?;

    let delta_vat = proportional_share(delta_gross, context.amount_vat, context.amount_gross);
    let delta_net = delta_gross - delta_vat;
    let entry_date = gmed_doc_engine::app_time::date_of(context.paid_at.unwrap_or_else(Utc::now));

    insert_accounting_entry(
        &mut *tx,
        AccountingEntryInsert {
            entry_kind: "external_invoice_payment",
            direction: "expense",
            category: "provider_expense",
            source_invoice_id: None,
            source_external_invoice_id: Some(context.external_invoice_id),
            order_id: Some(context.order_id),
            patient_id: Some(context.patient_id),
            entry_date,
            description: format!(
                "External invoice payment {}",
                context.external_invoice_number
            ),
            amount_net: delta_net,
            amount_vat: delta_vat,
            amount_gross: delta_gross,
            currency: &context.currency,
            metadata: serde_json::json!({
                "external_invoice_number": context.external_invoice_number,
                "payment_delta_gross": decimal_to_string(delta_gross),
                "paid_by": context.paid_by,
            }),
            created_by: actor_id,
        },
    )
    .await?;

    cash_guard.refused(&mut *tx).await
}

pub async fn sync_external_invoice_accounting_entries_from_current_state(
    state: &AppState,
    external_invoice_id: Uuid,
    actor_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    if let Some(available) =
        sync_external_invoice_accounting_entries_tx(&mut tx, external_invoice_id, actor_id).await?
    {
        return Err(sqlx::Error::Protocol(format!(
            "Cash account cannot go below zero (available: {available})"
        )));
    }
    tx.commit().await
}

pub(super) fn extract_source_line_ids(line_items: &Value) -> Vec<Uuid> {
    let mut ids = Vec::new();
    let Some(items) = line_items.as_array() else {
        return ids;
    };

    for item in items {
        let Some(raw) = item.get("source_order_leistung_id").and_then(Value::as_str) else {
            continue;
        };
        if let Ok(id) = Uuid::parse_str(raw) {
            ids.push(id);
        }
    }

    ids
}

pub(super) fn extract_external_document_ids(line_items: &Value) -> Vec<Uuid> {
    let mut ids = Vec::new();
    let Some(items) = line_items.as_array() else {
        return ids;
    };

    // Order service lines carry `external_document_id`; supplier invoices billed
    // on to the patient (patient billing constructor) carry the original as
    // `source_document_id`. Both are the line's supporting document.
    for item in items {
        for key in ["external_document_id", "source_document_id"] {
            if let Some(id) = item
                .get(key)
                .and_then(Value::as_str)
                .and_then(|raw| Uuid::parse_str(raw).ok())
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
    }

    ids
}

pub(super) async fn sync_reimbursed_financial_documents_for_paid_invoice(
    state: &AppState,
    invoice_id: Uuid,
    actor_user_id: Uuid,
    paid_at: DateTime<Utc>,
) -> Result<Vec<Uuid>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT order_id, patient_id, status, total_gross, credited_amount, paid_amount,
                  prepayment_applied_amount, line_items
           FROM invoices
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "load paid invoice document sync context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to sync invoice document status",
        )
    })?;

    let Some(row) = row else {
        return Ok(Vec::new());
    };

    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let total_gross = row
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    let paid_amount = row
        .try_get::<Decimal, _>("paid_amount")
        .unwrap_or(Decimal::ZERO);
    let credited_amount = row
        .try_get::<Decimal, _>("credited_amount")
        .unwrap_or(Decimal::ZERO);
    let prepayment_applied_amount = row
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO);
    if status != "paid"
        || total_gross <= Decimal::ZERO
        || paid_amount + prepayment_applied_amount < total_gross - credited_amount
    {
        return Ok(Vec::new());
    }

    let order_id = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let patient_id = row.try_get::<Uuid, _>("patient_id").unwrap_or_default();
    let line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    let direct_document_ids = extract_external_document_ids(&line_items);
    let source_line_ids = extract_source_line_ids(&line_items);
    let payment_date = gmed_doc_engine::app_time::date_of(paid_at);

    // Only the documents the invoice's lines name: paying one invoice says
    // nothing about the other documents of the order (QA 2026-10-31). What a
    // document said before is kept for `undo_reimbursed_documents_tx`.
    let updated_rows = sqlx::query(
        r#"WITH explicit_documents AS (
                SELECT unnest($1::uuid[]) AS document_id
                UNION
                SELECT ol.external_document_id AS document_id
                FROM order_leistungen ol
                WHERE ol.external_document_id IS NOT NULL
                  AND ol.id = ANY($2)
           ), marked AS (
                SELECT d.id, d.financial_status, d.payment_date, d.payment_method
                FROM documents d
                WHERE d.patient_id = $3
                  AND d.status <> 'archived'
                  AND COALESCE(d.financial_status, '') <> 'reimbursed'
                  AND d.id IN (
                      SELECT document_id
                      FROM explicit_documents
                      WHERE document_id IS NOT NULL
                  )
                FOR UPDATE
           ), recorded AS (
                INSERT INTO invoice_document_reimbursements (
                    invoice_id, document_id, previous_financial_status,
                    previous_payment_date, previous_payment_method
                )
                SELECT $4::uuid, marked.id, marked.financial_status,
                       marked.payment_date, marked.payment_method
                FROM marked
           )
           UPDATE documents d
           SET financial_status = 'reimbursed',
               access_category = COALESCE(d.access_category, 'financial'),
               payment_date = COALESCE(d.payment_date, $5),
               payment_method = COALESCE(d.payment_method, 'bank_transfer')
           FROM marked
           WHERE d.id = marked.id
           RETURNING d.id"#,
    )
    .bind(&direct_document_ids)
    .bind(&source_line_ids)
    .bind(patient_id)
    .bind(invoice_id)
    .bind(payment_date)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "sync reimbursed financial documents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to sync invoice document status",
        )
    })?;

    let updated_document_ids = updated_rows
        .into_iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect::<Vec<_>>();

    if !updated_document_ids.is_empty() {
        state.audit_sender.try_send(audit::domain_event(
            "sync_reimbursed_financial_documents",
            Some(actor_user_id),
            "invoice",
            Some(invoice_id),
            serde_json::json!({
                "order_id": order_id,
                "patient_id": patient_id,
                "document_ids": updated_document_ids,
                "payment_date": payment_date.to_string(),
            }),
        ));

        for document_id in &updated_document_ids {
            gmed_server_core::realtime::publish_document_event(
                state,
                Some(actor_user_id),
                "document.updated",
                *document_id,
                serde_json::json!({
                    "patient_id": patient_id,
                    "order_id": order_id,
                    "financial_status": "reimbursed",
                    "source_invoice_id": invoice_id,
                }),
            )
            .await;
        }
    }

    Ok(updated_document_ids)
}

/// The requested year, else the current year in Berlin: around New Year the
/// UTC year would open the wrong ledger (QA 2026-10-31).
pub(super) fn accounting_ledger_year(query: &AccountingLedgerQuery) -> i32 {
    query
        .year
        .unwrap_or_else(|| gmed_doc_engine::app_time::today().year())
}

/// `GET /invoices/issuer-tax-registration`: whether GMED's Steuernummer or
/// USt-IdNr. is set, for the warning on the billing pages and the settings
/// (no values, only the flag).
pub(super) async fn get_issuer_tax_registration(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if !auth.role.can_any(&[
        Capability::InvoicesView,
        Capability::CompanyFinanceView,
        Capability::AdminSettings,
    ]) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, "acquire issuer tax registration connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the issuer tax registration",
            );
        }
    };
    match release::issuer_tax_registration_configured(&mut conn).await {
        Ok(configured) => Json(json!({ "configured": configured })).into_response(),
        Err(error) => {
            tracing::error!(%error, "load issuer tax registration");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the issuer tax registration",
            )
        }
    }
}

pub(super) async fn get_accounting_ledger<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AccountingLedgerQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_read_accounting_ledger(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let year = accounting_ledger_year(&query);
    let currency = query
        .currency
        .as_deref()
        .unwrap_or("EUR")
        .trim()
        .to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid currency");
    }
    if let Some(patient_id) = query.patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id, &deps).await
    {
        return resp;
    }
    // Explicit patient deny rules (security review F-191): the ledger and its
    // export keep every entry and total, the denied patient's identity is
    // blanked in both.
    let patient_shown = match deps
        .patient_not_denied_sql(&state, &auth, "ae.patient_id")
        .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ae.id, ae.entry_date, ae.direction, ae.category, ae.description,
                  ae.entry_kind, ae.metadata,
                  ae.amount_net, ae.amount_vat, ae.amount_gross, ae.currency,
                  ae.source_invoice_id, ae.source_external_invoice_id,
                  ae.order_id, CASE WHEN {patient_shown} THEN ae.patient_id END AS patient_id,
                  i.invoice_number, ei.external_invoice_number, o.order_number,
                  source_document.id AS source_document_id,
                  COALESCE(
                      NULLIF(BTRIM(source_document.original_filename), ''),
                      source_document.auto_name
                  ) AS source_document_name,
                  CASE WHEN {patient_shown} THEN p.patient_id END AS patient_pid,
                  CASE WHEN {patient_shown} THEN p.first_name END AS first_name,
                  CASE WHEN {patient_shown} THEN p.last_name END AS last_name
           FROM accounting_entries ae
           LEFT JOIN invoices i ON i.id = ae.source_invoice_id
           LEFT JOIN external_invoices ei ON ei.id = ae.source_external_invoice_id
           LEFT JOIN documents source_document
                  ON source_document.id = ei.source_document_id
                 AND source_document.file_deleted_at IS NULL
           LEFT JOIN orders o ON o.id = ae.order_id
           LEFT JOIN patients p ON p.id = ae.patient_id
           WHERE EXTRACT(YEAR FROM ae.entry_date) = $1
             AND ($2::uuid IS NULL OR ae.patient_id = $2)
             AND ae.currency = $3
           ORDER BY ae.entry_date DESC, ae.created_at DESC"#
    )))
    .bind(year)
    .bind(query.patient_id)
    .bind(&currency)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, year, "load accounting ledger");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load accounting ledger",
            );
        }
    };

    let mut income_gross = Decimal::ZERO;
    let mut expense_gross = Decimal::ZERO;
    let mut service_revenue_gross = Decimal::ZERO;
    let mut cost_passthrough_revenue_gross = Decimal::ZERO;
    let mut provider_expense_gross = Decimal::ZERO;
    let mut monthly: BTreeMap<String, (Decimal, Decimal)> = BTreeMap::new();
    let mut entries = Vec::with_capacity(rows.len());

    for row in rows {
        let entry_date: NaiveDate = row
            .try_get("entry_date")
            .unwrap_or_else(|_| gmed_doc_engine::app_time::today());
        let direction: String = row.try_get("direction").unwrap_or_default();
        let category: String = row.try_get("category").unwrap_or_default();
        let amount_gross: Decimal = row.try_get("amount_gross").unwrap_or(Decimal::ZERO);
        let amount_net: Decimal = row.try_get("amount_net").unwrap_or(Decimal::ZERO);
        let amount_vat: Decimal = row.try_get("amount_vat").unwrap_or(Decimal::ZERO);
        let period = entry_date.format("%Y-%m").to_string();
        let month_bucket = monthly
            .entry(period)
            .or_insert((Decimal::ZERO, Decimal::ZERO));

        if direction == "income" {
            income_gross += amount_gross;
            month_bucket.0 += amount_gross;
        } else {
            expense_gross += amount_gross;
            month_bucket.1 += amount_gross;
        }

        match category.as_str() {
            "service_revenue" => service_revenue_gross += amount_gross,
            "cost_passthrough_revenue" => cost_passthrough_revenue_gross += amount_gross,
            "provider_expense" => provider_expense_gross += amount_gross,
            _ => {}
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

        let entry_kind = row.try_get::<String, _>("entry_kind").unwrap_or_default();
        let raw_description = row.try_get::<String, _>("description").unwrap_or_default();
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
        let ledger_entry = ledger_text::LedgerEntry {
            entry_kind: &entry_kind,
            description: &raw_description,
            metadata: &metadata,
            invoice_number: invoice_number.as_deref(),
            external_invoice_number: external_invoice_number.as_deref(),
        };

        entries.push(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "entry_date": entry_date.to_string(),
            "direction": direction,
            "category": category,
            // A credit transfer names the other invoice, not a refund or a
            // receipt (QA D3-05); the UI words it in RU/DE.
            "description": ledger_text::display_description(&ledger_entry),
            "payment_method": ledger_text::payment_method(&ledger_entry),
            "cash_effective": ledger_text::is_cash_effective(&ledger_entry),
            "amount_net": decimal_to_string(amount_net),
            "amount_vat": decimal_to_string(amount_vat),
            "amount_gross": decimal_to_string(amount_gross),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "invoice_id": row.try_get::<Option<Uuid>, _>("source_invoice_id").unwrap_or_default(),
            "external_invoice_id": row.try_get::<Option<Uuid>, _>("source_external_invoice_id").unwrap_or_default(),
            "source_document_id": row.try_get::<Option<Uuid>, _>("source_document_id").unwrap_or_default(),
            "source_document_name": row.try_get::<Option<String>, _>("source_document_name").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            "external_invoice_number": row.try_get::<Option<String>, _>("external_invoice_number").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
            "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
            "patient_name": if patient_name.is_empty() { None::<String> } else { Some(patient_name) },
        }));
    }

    let monthly_json = monthly
        .into_iter()
        .map(|(period, (income, expense))| {
            serde_json::json!({
                "period": period,
                "income_gross": decimal_to_string(income),
                "expense_gross": decimal_to_string(expense),
                "net_surplus": decimal_to_string(income - expense),
            })
        })
        .collect::<Vec<_>>();

    let available_currencies = match sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT currency FROM accounting_entries WHERE EXTRACT(YEAR FROM entry_date) = $1 AND ($2::uuid IS NULL OR patient_id = $2) ORDER BY currency"
    ).bind(year).bind(query.patient_id).fetch_all(&state.db).await {
        Ok(values) => values,
        Err(error) => {
            tracing::error!(error = %error, "load ledger currencies");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load ledger currencies");
        }
    };
    Json(serde_json::json!({
        "year": year,
        "currency": currency,
        "available_currencies": available_currencies,
        "summary": {
            "income_gross": decimal_to_string(income_gross),
            "expense_gross": decimal_to_string(expense_gross),
            "net_surplus": decimal_to_string(income_gross - expense_gross),
            "service_revenue_gross": decimal_to_string(service_revenue_gross),
            "cost_passthrough_revenue_gross": decimal_to_string(cost_passthrough_revenue_gross),
            "provider_expense_gross": decimal_to_string(provider_expense_gross),
        },
        "monthly": monthly_json,
        "entries": entries,
    }))
    .into_response()
}

pub(super) async fn export_accounting_ledger<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AccountingLedgerQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_read_accounting_ledger(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let year = accounting_ledger_year(&query);
    let currency = query
        .currency
        .as_deref()
        .unwrap_or("EUR")
        .trim()
        .to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid currency");
    }
    if let Some(patient_id) = query.patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id, &deps).await
    {
        return resp;
    }
    let patient_shown = match deps
        .patient_not_denied_sql(&state, &auth, "ae.patient_id")
        .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };
    // The recipient of a counterparty invoice may be a patient as well.
    let recipient_shown = match deps
        .patient_not_denied_sql(&state, &auth, &format!("({ADDRESSED_PATIENT_SQL})"))
        .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ae.entry_date, ae.direction, ae.category, ae.description,
                  ae.entry_kind, ae.metadata,
                  ae.amount_net, ae.amount_vat, ae.amount_gross, ae.currency,
                  i.invoice_number, ei.external_invoice_number, o.order_number,
                  CASE WHEN {patient_shown} THEN p.patient_id END AS patient_pid,
                  CASE WHEN {patient_shown} THEN p.first_name END AS first_name,
                  CASE WHEN {patient_shown} THEN p.last_name END AS last_name,
                  CASE WHEN {patient_shown} AND {recipient_shown} THEN rcpt.value ->> 'name' END AS recipient_name
           FROM accounting_entries ae
           LEFT JOIN invoices i ON i.id = ae.source_invoice_id
           LEFT JOIN LATERAL (
               SELECT COALESCE(i.recipient_snapshot, invoice_recipient_resolve(
                   i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
                   i.payer_contact_name, i.payer_contact_email,
                   i.payer_address_street, i.payer_address_zip, i.payer_address_city,
                   i.payer_address_country, i.payer_address_supplement,
                   i.recipient_provider_id, i.recipient_provider_doctor_id,
                   i.recipient_entity_type, i.recipient_entity_id,
                   i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference)) AS value
               WHERE i.id IS NOT NULL
           ) rcpt ON true
           LEFT JOIN external_invoices ei ON ei.id = ae.source_external_invoice_id
           LEFT JOIN orders o ON o.id = ae.order_id
           LEFT JOIN patients p ON p.id = ae.patient_id
           WHERE EXTRACT(YEAR FROM ae.entry_date) = $1
             AND ($2::uuid IS NULL OR ae.patient_id = $2)
             AND ae.currency = $3
           ORDER BY ae.entry_date DESC, ae.created_at DESC"#
    )))
    .bind(year)
    .bind(query.patient_id)
    .bind(&currency)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, year, "export accounting ledger");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to export accounting ledger",
            );
        }
    };

    // German bookkeeping export: German column names and booking terms,
    // DD.MM.YYYY, decimal commas and `;` (German Excel opens it as is); a
    // credit transfer is a non-cash "Guthabenumbuchung", never a refund (QA
    // D3-05). The UTF-8 BOM keeps umlauts readable in Excel.
    let mut csv = String::from(
        "\u{feff}Buchungsdatum;Buchungsart;Zahlungswirksam;Einnahme/Ausgabe;Kategorie;Buchungstext;Rechnung;Gegenrechnung;Eingangsrechnung;Auftrag;Patientennummer;Patient;Netto;USt.;Brutto;Währung;Rechnungsempfänger\n",
    );

    for row in rows {
        let text = |column: &str| {
            row.try_get::<Option<String>, _>(column)
                .unwrap_or_default()
                .unwrap_or_default()
        };
        let patient_name = [text("first_name"), text("last_name")]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let entry_date: NaiveDate = row
            .try_get("entry_date")
            .unwrap_or_else(|_| gmed_doc_engine::app_time::today());
        let amount_net: Decimal = row.try_get("amount_net").unwrap_or(Decimal::ZERO);
        let amount_vat: Decimal = row.try_get("amount_vat").unwrap_or(Decimal::ZERO);
        let amount_gross: Decimal = row.try_get("amount_gross").unwrap_or(Decimal::ZERO);
        let entry_kind = row.try_get::<String, _>("entry_kind").unwrap_or_default();
        let description = row.try_get::<String, _>("description").unwrap_or_default();
        let metadata = row
            .try_get::<Option<Value>, _>("metadata")
            .unwrap_or_default()
            .unwrap_or(Value::Null);
        let invoice_number = text("invoice_number");
        let external_invoice_number = text("external_invoice_number");
        let entry = ledger_text::LedgerEntry {
            entry_kind: &entry_kind,
            description: &description,
            metadata: &metadata,
            invoice_number: Some(invoice_number.as_str()).filter(|value| !value.is_empty()),
            external_invoice_number: Some(external_invoice_number.as_str())
                .filter(|value| !value.is_empty()),
        };
        let booking = ledger_text::german_booking(&entry);
        let counter_invoice = if ledger_text::is_credit_transfer(&entry) {
            metadata
                .get("payment_reference")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };

        let line = [
            ledger_text::german_date(entry_date),
            booking.kind,
            if ledger_text::is_cash_effective(&entry) {
                "ja".to_string()
            } else {
                "nein".to_string()
            },
            ledger_text::german_direction(
                &row.try_get::<String, _>("direction").unwrap_or_default(),
            )
            .to_string(),
            ledger_text::german_category(&row.try_get::<String, _>("category").unwrap_or_default()),
            booking.text,
            invoice_number,
            counter_invoice,
            external_invoice_number,
            text("order_number"),
            text("patient_pid"),
            patient_name,
            ledger_text::german_amount(amount_net),
            ledger_text::german_amount(amount_vat),
            ledger_text::german_amount(amount_gross),
            row.try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            text("recipient_name"),
        ]
        .iter()
        .map(|field| ledger_text::csv_field(field))
        .collect::<Vec<_>>()
        .join(";");
        csv.push_str(&line);
        csv.push('\n');
    }

    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                &format!("attachment; filename=\"accounting-ledger-{year}.csv\""),
            ),
        ],
        csv,
    )
        .into_response()
}
