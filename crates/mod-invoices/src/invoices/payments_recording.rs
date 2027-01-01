use super::*;

/// Parses a requested payment split; `Err` names the first invalid part.
pub(super) fn parse_payment_category_split(
    parts: &[PaymentCategorySplitPart],
) -> Result<Vec<(advance_rows::Category, Decimal)>, &'static str> {
    parts
        .iter()
        .map(|part| {
            let rate = match &part.vat_rate {
                Some(value) => value.parse_decimal().ok_or("Invalid split VAT rate")?,
                None => Decimal::ZERO,
            };
            let key = match part.kind.as_str() {
                "taxed" if rate > Decimal::ZERO => advance_rows::category_for(false, rate),
                "zero_rated" => advance_rows::category_for(false, Decimal::ZERO),
                "passthrough" => advance_rows::category_for(true, Decimal::ZERO),
                _ => return Err("Invalid split VAT category"),
            };
            let gross = part
                .amount_gross
                .parse_decimal()
                .ok_or("Invalid split amount")?;
            Ok((key, gross))
        })
        .collect()
}

/// Validates a requested split of a payment on an advance inside the
/// payment transaction: only an advance, only before its money is deducted
/// on a settlement invoice, never with an overpayment.
#[allow(clippy::too_many_arguments)]
pub(super) async fn checked_payment_category_split(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    invoice_type: &str,
    amount_gross: Decimal,
    overpayment_gross: Decimal,
    parts: &[PaymentCategorySplitPart],
    exclude_payment_id: Option<Uuid>,
) -> Result<Vec<document::VatBreakdownRow>, axum::response::Response> {
    if invoice_type != "advance" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a payment on an advance invoice takes a VAT split",
        ));
    }
    if overpayment_gross > Decimal::ZERO {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A split payment cannot exceed the open amount",
        ));
    }
    let parts = parse_payment_category_split(parts)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, "validate payment VAT split");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    };
    let deducted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1)",
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(failed)?;
    if deducted {
        return Err(coded_err(
            StatusCode::CONFLICT,
            "advance_split_frozen",
            "The advance is already deducted on a final invoice; its split is fixed",
            json!({}),
        ));
    }
    let (rows, paid) =
        advance_rows::advance_paid_excluding(transaction, invoice_id, exclude_payment_id)
            .await
            .map_err(failed)?;
    advance_rows::validate_payment_split(&rows, &paid, amount_gross, &parts)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))
}

pub(super) async fn store_payment_category_split(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    payment_id: Uuid,
    rows: &[document::VatBreakdownRow],
    manual: bool,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO invoice_payment_category_splits (
                payment_transaction_id, invoice_id, rows, created_by, manual
           ) VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(payment_id)
    .bind(invoice_id)
    .bind(advance_rows::rows_to_json(rows))
    .bind(actor_id)
    .bind(manual)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub(super) fn invoice_payment_row_payload(row: &sqlx::postgres::PgRow, staff_view: bool) -> Value {
    let transaction_type = row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default();
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let effective_amount_gross = if transaction_type == "reversal" {
        -amount_gross
    } else {
        amount_gross
    };
    let mut payload = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_default(),
        "transaction_type": transaction_type,
        "reverses_transaction_id": row.try_get::<Option<Uuid>, _>("reverses_transaction_id").unwrap_or_default(),
        "corrects_transaction_id": row.try_get::<Option<Uuid>, _>("corrects_transaction_id").unwrap_or_default(),
        "corrected_by_transaction_id": row.try_get::<Option<Uuid>, _>("corrected_by_transaction_id").unwrap_or_default(),
        "reversed_by_transaction_id": row.try_get::<Option<Uuid>, _>("reversed_by_transaction_id").unwrap_or_default(),
        "is_reversed": row.try_get::<bool, _>("is_reversed").unwrap_or(false),
        "amount_gross": decimal_to_string(amount_gross),
        "effective_amount_gross": decimal_to_string(effective_amount_gross),
        "payment_method": row.try_get::<String, _>("payment_method").unwrap_or_default(),
        "payment_reference": row.try_get::<Option<String>, _>("payment_reference").unwrap_or_default(),
        "received_on": row.try_get::<NaiveDate, _>("received_on").map(|value| value.to_string()).unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    if staff_view && let Some(map) = payload.as_object_mut() {
        map.insert(
            "note".to_string(),
            serde_json::json!(row.try_get::<Option<String>, _>("note").unwrap_or_default()),
        );
        map.insert(
            "payer_name".to_string(),
            serde_json::json!(
                row.try_get::<Option<String>, _>("payer_name")
                    .unwrap_or_default()
            ),
        );
        map.insert(
            "created_by".to_string(),
            serde_json::json!(row.try_get::<Uuid, _>("created_by").unwrap_or_default()),
        );
        map.insert(
            "created_by_name".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_name")
                    .unwrap_or_default()
            ),
        );
        map.insert(
            "created_by_role".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_role")
                    .unwrap_or_default()
            ),
        );
        // The VAT split staff set by hand on a payment of an advance (QA
        // 2026-11-16 S3-3); a pro rata split is not shown.
        map.insert(
            "category_split".to_string(),
            row.try_get::<Option<Value>, _>("category_split")
                .unwrap_or_default()
                .and_then(|value| advance_rows::rows_from_json(&value))
                .map(|rows| {
                    Value::Array(
                        rows.iter()
                            .map(|row| {
                                json!({
                                    "kind": advance_rows::kind_key(row.kind),
                                    "vat_rate": decimal_to_string(row.rate),
                                    "amount_gross": decimal_to_string(row.gross),
                                })
                            })
                            .collect(),
                    )
                })
                .unwrap_or(Value::Null),
        );
    }
    payload
}

pub(super) async fn load_invoice_payment_history(
    state: &AppState,
    invoice_id: Uuid,
    staff_view: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query(
        r#"SELECT payment.id, payment.invoice_id, payment.transaction_type,
                  payment.reverses_transaction_id, payment.amount_gross,
                  payment.payment_method, payment.payment_reference, payment.payer_name,
                  payment.received_on, payment.note, payment.created_by,
                  payment.created_at, creator.name AS created_by_name,
                  creator.role AS created_by_role,
                  payment.corrects_transaction_id,
                  correction.id AS corrected_by_transaction_id,
                  reversal.id AS reversed_by_transaction_id,
                  (reversal.id IS NOT NULL) AS is_reversed,
                  split.rows AS category_split
           FROM invoice_payment_transactions payment
           JOIN users creator ON creator.id = payment.created_by
           LEFT JOIN invoice_payment_category_splits split
             ON split.payment_transaction_id = payment.id AND split.manual
           LEFT JOIN invoice_payment_transactions correction
             ON correction.corrects_transaction_id = payment.id
           LEFT JOIN invoice_payment_transactions reversal
             ON reversal.reverses_transaction_id = payment.id
            AND reversal.transaction_type = 'reversal'
           WHERE payment.invoice_id = $1
           ORDER BY payment.received_on DESC, payment.created_at DESC, payment.id DESC"#,
    )
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| invoice_payment_row_payload(&row, staff_view))
            .collect()
    })
}

pub(super) async fn list_invoice_payments<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payment access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    match load_invoice_payment_history(&state, invoice_id, true).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice payments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            )
        }
    }
}

pub(super) async fn list_my_invoice_payments<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };
    let invoice = match sqlx::query(
        r#"SELECT patient_id, status, released_at, portal_visible, hide_amounts_from_patient
           FROM invoices
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load portal invoice payment access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            );
        }
    };
    if invoice
        .try_get::<Uuid, _>("patient_id")
        .map(|value| value != patient_id)
        .unwrap_or(true)
        || invoice
            .try_get::<Option<DateTime<Utc>>, _>("released_at")
            .unwrap_or_default()
            .is_none()
        || !invoice
            .try_get::<bool, _>("portal_visible")
            .unwrap_or(false)
        || !invoice_is_patient_visible(&invoice.try_get::<String, _>("status").unwrap_or_default())
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if invoice
        .try_get::<bool, _>("hide_amounts_from_patient")
        .unwrap_or(true)
    {
        return err(
            StatusCode::FORBIDDEN,
            "Invoice payment amounts are hidden from patient",
        );
    }

    match load_invoice_payment_history(&state, invoice_id, false).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list portal invoice payments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice payments",
            )
        }
    }
}

/// Once a receipt settles the invoice, reimbursed financial documents follow.
/// The receipt is already committed, so a failure is audited, not returned.
pub(super) async fn run_paid_invoice_follow_up(
    state: &AppState,
    auth: &AuthUser,
    invoice_id: Uuid,
    payment_id: Uuid,
) {
    match sqlx::query("SELECT status, paid_at FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(settlement))
            if settlement
                .try_get::<String, _>("status")
                .unwrap_or_default()
                == "paid" =>
        {
            if let Some(paid_at) = settlement
                .try_get::<Option<DateTime<Utc>>, _>("paid_at")
                .unwrap_or_default()
                && let Err(resp) = sync_reimbursed_financial_documents_for_paid_invoice(
                    state,
                    invoice_id,
                    auth.user_id,
                    paid_at,
                )
                .await
            {
                tracing::error!(
                    invoice_id = %invoice_id,
                    payment_id = %payment_id,
                    status = %resp.status(),
                    "payment committed but reimbursed document follow-up failed"
                );
                state.audit_sender.try_send(audit::domain_event(
                    "payment_follow_up_failed",
                    Some(auth.user_id),
                    "invoice",
                    Some(invoice_id),
                    serde_json::json!({
                        "payment_transaction_id": payment_id,
                        "follow_up": "reimbursed_financial_documents",
                    }),
                ));
            }
        }
        Ok(_) => {}
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load settlement for payment follow-up");
        }
    }
}

/// One receipt on an invoice, as recorded by billing or by the release of a
/// draft that notes money received before it (owner 2026-11-17).
pub(super) struct PaymentReceipt<'a> {
    pub(super) request_id: Uuid,
    pub(super) amount_gross: Decimal,
    pub(super) payment_method: &'a str,
    pub(super) payment_reference: Option<String>,
    pub(super) received_on: NaiveDate,
    pub(super) note: Option<String>,
    pub(super) accept_overpayment: bool,
    pub(super) payer_name: Option<String>,
    pub(super) category_split: Option<&'a [PaymentCategorySplitPart]>,
    /// The GMED account that received the money; `None` = default account.
    pub(super) financial_account_id: Option<Uuid>,
}

pub(super) struct RecordedPayment {
    pub(super) payment_id: Uuid,
    pub(super) overpayment_gross: Decimal,
    pub(super) applied_advances: Vec<advance_application::AppliedAdvance>,
}

/// Records a payment on the locked, released invoice of `context` inside the
/// caller's transaction: the overpayment confirmation, the VAT split of an
/// advance, the journal and accounting entries, the settlement status, the
/// advances it lets a final invoice credit, and the audit rows. The caller
/// commits and runs the follow-ups.
pub(super) async fn record_invoice_payment_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    invoice_type: &str,
    receipt: &PaymentReceipt<'_>,
    actor_id: Uuid,
) -> Result<RecordedPayment, axum::response::Response> {
    let invoice_id = context.invoice_id;
    let amount_gross = receipt.amount_gross;
    let failed = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    };
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return Err(err(
            StatusCode::CONFLICT,
            "Payments require an active released invoice",
        ));
    }
    let current_cash_paid: Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(
                  CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
               ), 0)
           FROM invoice_payment_transactions
           WHERE invoice_id = $1"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "sum invoice payments");
        failed()
    })?;
    let current_cash_refunded: Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(
                  CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END
               ), 0)
           FROM invoice_refund_transactions
           WHERE invoice_id = $1"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "sum invoice refunds");
        failed()
    })?;
    let balance_due = (context.total_gross
        - context.credited_amount
        - context.prepayment_applied_amount
        - (current_cash_paid - current_cash_refunded))
        .max(Decimal::ZERO);
    let overpayment_gross = (amount_gross - balance_due).max(Decimal::ZERO);
    if overpayment_gross > Decimal::ZERO && !receipt.accept_overpayment {
        return Err(payment_exceeds_balance(balance_due, overpayment_gross));
    }
    let category_split = match receipt.category_split {
        Some(parts) => Some(
            checked_payment_category_split(
                transaction,
                invoice_id,
                invoice_type,
                amount_gross,
                overpayment_gross,
                parts,
                None,
            )
            .await?,
        ),
        None => None,
    };

    // Who remitted the money when it was not the recipient (e.g. a grandparent
    // paying the parents' invoice); informational, not a recipient change.
    if receipt
        .payer_name
        .as_ref()
        .is_some_and(|name| name.chars().count() > 200)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payer name is too long (max 200)",
        ));
    }
    if let Some(account_id) = receipt.financial_account_id {
        check_receipt_account(
            transaction,
            account_id,
            &context.currency,
            receipt.received_on,
        )
        .await?;
    }
    let payment_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, request_id, amount_gross, payment_method,
                payment_reference, received_on, note, created_by, payer_name
           ) VALUES ($1, 'payment', $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(receipt.request_id)
    .bind(amount_gross)
    .bind(receipt.payment_method)
    .bind(receipt.payment_reference.clone())
    .bind(receipt.received_on)
    .bind(receipt.note.clone())
    .bind(actor_id)
    .bind(receipt.payer_name.clone())
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(payment_id) => payment_id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            return Err(err(
                StatusCode::CONFLICT,
                "Payments require an active released invoice",
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "insert invoice payment");
            return Err(failed());
        }
    };
    if let Some(rows) = category_split.as_deref()
        && let Err(e) =
            store_payment_category_split(transaction, invoice_id, payment_id, rows, true, actor_id)
                .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "store payment VAT split");
        return Err(failed());
    }
    if let Err(e) = insert_invoice_receipt_accounting_entries(
        transaction,
        context,
        payment_id,
        amount_gross,
        receipt.payment_method,
        receipt.payment_reference.as_deref(),
        receipt.received_on,
        actor_id,
        receipt.financial_account_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert payment accounting entries");
        return Err(failed());
    }
    if let Err(e) = recompute_invoice_settlement_status(transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after payment");
        return Err(failed());
    }
    // An advance paid after the final invoice was released settles it now.
    let applied_advances = match apply_advances_to_open_final_invoices(
        transaction,
        invoice_id,
        actor_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "apply paid advance to final invoice");
            return Err(failed());
        }
    };
    if let Err(error) = write_invoice_audit_tx(
        transaction,
        actor_id,
        "payment_recorded",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "request_id": receipt.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "overpayment_gross": decimal_to_string(overpayment_gross),
            "payment_method": receipt.payment_method,
            "payment_reference": receipt.payment_reference,
            "payer_name": receipt.payer_name,
            "received_on": receipt.received_on.to_string(),
            "patient_id": context.patient_id,
            "category_split": category_split.as_deref().map(advance_rows::rows_to_json),
            "financial_account_id": receipt.financial_account_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit payment_recorded");
        return Err(failed());
    }
    if let Err(error) = advance_application::audit_applied_advances_tx(
        transaction,
        actor_id,
        "advance_paid",
        &applied_advances,
    )
    .await
    {
        tracing::error!(%error, "audit advances applied by payment");
        return Err(failed());
    }
    Ok(RecordedPayment {
        payment_id,
        overpayment_gross,
        applied_advances,
    })
}

/// The release of a draft that notes money received before it (owner
/// 2026-11-17): the payment is recorded with that receipt day by the payment
/// path, inside the release, after the advances the release credits.
pub(super) async fn record_received_payment_at_release(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    accept_overpayment: bool,
    actor_id: Uuid,
) -> Result<Option<RecordedPayment>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number, invoice.status,
                  invoice.invoice_type, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency, invoice.payment_received_on,
                  invoice.payment_received_amount, invoice.payment_received_method,
                  invoice.payment_received_transaction_id
           FROM invoices invoice
           WHERE invoice.id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "load the payment received before the invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    })?;
    let (Some(received_on), typed_amount, Some(payment_method)) = (
        row.try_get::<Option<NaiveDate>, _>("payment_received_on")
            .unwrap_or_default(),
        row.try_get::<Option<Decimal>, _>("payment_received_amount")
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("payment_received_method")
            .unwrap_or_default(),
    ) else {
        return Ok(None);
    };
    if row
        .try_get::<Option<Uuid>, _>("payment_received_transaction_id")
        .unwrap_or_default()
        .is_some()
    {
        return Ok(None);
    }
    if received_on > gmed_doc_engine::app_time::today() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid payment date",
        ));
    }
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row.try_get("order_id").unwrap_or_default(),
        patient_id: row.try_get("patient_id").unwrap_or_default(),
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default(),
        invoice_status: row.try_get("status").unwrap_or_default(),
        total_vat: row.try_get("total_vat").unwrap_or(Decimal::ZERO),
        total_gross: row.try_get("total_gross").unwrap_or(Decimal::ZERO),
        credited_amount: row.try_get("credited_amount").unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| json!([])),
    };
    let failed = |error: sqlx::Error, what: &str| {
        tracing::error!(%error, %invoice_id, what, "resolve the payment received before the invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    };
    // No amount typed: the money received is what the invoice leaves to pay
    // now, after the advances this release credited and the advance rests it
    // set off as payments (QA verify2 B-2, fix-103: in `paid` below). It is
    // fixed on the invoice once, before the payment and the document.
    let amount_gross = match typed_amount {
        Some(amount) => amount,
        None => {
            let paid: Decimal = sqlx::query_scalar(
                r#"SELECT COALESCE(SUM(
                          CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
                       ), 0)
                   FROM invoice_payment_transactions
                   WHERE invoice_id = $1"#,
            )
            .bind(invoice_id)
            .fetch_one(&mut **transaction)
            .await
            .map_err(|error| failed(error, "sum payments"))?;
            let due = (context.total_gross
                - context.credited_amount
                - context.prepayment_applied_amount
                - paid)
                .max(Decimal::ZERO)
                .round_cents();
            if due.is_zero() {
                // Nothing left to pay: no payment, and the invoice states none.
                sqlx::query(
                    r#"UPDATE invoices
                       SET payment_received_on = NULL, payment_received_method = NULL
                       WHERE id = $1"#,
                )
                .bind(invoice_id)
                .execute(&mut **transaction)
                .await
                .map_err(|error| failed(error, "drop the note"))?;
                return Ok(None);
            }
            sqlx::query("UPDATE invoices SET payment_received_amount = $2 WHERE id = $1")
                .bind(invoice_id)
                .bind(due)
                .execute(&mut **transaction)
                .await
                .map_err(|error| failed(error, "fix the amount"))?;
            due
        }
    };
    let recorded = record_invoice_payment_tx(
        transaction,
        &context,
        &row.try_get::<String, _>("invoice_type").unwrap_or_default(),
        &PaymentReceipt {
            request_id: Uuid::new_v4(),
            amount_gross,
            payment_method: &payment_method,
            payment_reference: None,
            received_on,
            note: None,
            accept_overpayment,
            payer_name: None,
            category_split: None,
            financial_account_id: None,
        },
        actor_id,
    )
    .await?;
    sqlx::query("UPDATE invoices SET payment_received_transaction_id = $2 WHERE id = $1")
        .bind(invoice_id)
        .bind(recorded.payment_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| {
            tracing::error!(%error, %invoice_id, "link the payment received before the invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            )
        })?;
    Ok(Some(recorded))
}

pub(super) async fn create_invoice_payment<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateInvoicePaymentRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(amount_gross) = body.amount_gross.parse_decimal() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment amount");
    };
    // Money moves in cents: 0,005 € is a typing slip, not a payment of 0,01 €
    // (QA 2026-10-31, R3-15).
    if amount_gross != amount_gross.round_cents() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment amount");
    }
    let amount_gross = amount_gross.round_cents();
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment amount must be greater than zero",
        );
    }
    let payment_method = body.payment_method.trim();
    if !is_valid_invoice_payment_method(payment_method) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment method");
    }
    let received_on = match parse_optional_date(Some(body.received_on.as_str())) {
        Ok(Some(value)) if value <= gmed_doc_engine::app_time::today() => value,
        _ => {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment date");
        }
    };
    let (patient_id, order_id) = match sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
        "SELECT patient_id, order_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payment context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice payment transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    // The order's advance lock before the invoice row: the release of a
    // final invoice takes them in the same order (C-S2-2).
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for payment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        );
    }
    let row = match sqlx::query(
        r#"SELECT invoice.id, invoice.order_id, invoice.patient_id,
                  invoice.invoice_number, invoice.status, invoice.invoice_type,
                  invoice.total_vat, invoice.total_gross, invoice.credited_amount,
                  invoice.prepayment_applied_amount, invoice.line_items,
                  invoice.currency
           FROM invoices invoice
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for payment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    let payment_reference = normalize_optional(body.payment_reference.as_deref());
    let note = normalize_optional(body.note.as_deref());
    let existing_request = match sqlx::query(
        r#"SELECT id, amount_gross, payment_method, payment_reference, received_on, note
           FROM invoice_payment_transactions
           WHERE invoice_id = $1
             AND request_id = $2
             AND transaction_type = 'payment'"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load payment idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
    };
    if let Some(existing) = existing_request {
        let payment_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        let same_request = existing
            .try_get::<Decimal, _>("amount_gross")
            .map(|value| value == amount_gross)
            .unwrap_or(false)
            && existing
                .try_get::<String, _>("payment_method")
                .map(|value| value == payment_method)
                .unwrap_or(false)
            && existing
                .try_get::<Option<String>, _>("payment_reference")
                .map(|value| value == payment_reference)
                .unwrap_or(false)
            && existing
                .try_get::<NaiveDate, _>("received_on")
                .map(|value| value == received_on)
                .unwrap_or(false)
            && existing
                .try_get::<Option<String>, _>("note")
                .map(|value| value == note)
                .unwrap_or(false);
        // A repeated request names the account the receipt was booked on.
        let same_account = match body.financial_account_id {
            None => true,
            Some(account_id) => match sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS (
                       SELECT 1 FROM accounting_entries
                       WHERE source_invoice_payment_transaction_id = $1
                         AND financial_account_id = $2
                   )"#,
            )
            .bind(payment_id)
            .bind(account_id)
            .fetch_one(&mut *transaction)
            .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load replayed payment account");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to record payment",
                    );
                }
            },
        };
        if !same_request || !same_account {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another payment",
            );
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "commit payment replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record payment",
            );
        }
        return match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "payment_transaction_id": payment_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }
    let payer_name = normalize_optional(body.payer_name.as_deref());
    let recorded = match record_invoice_payment_tx(
        &mut transaction,
        &context,
        &row.try_get::<String, _>("invoice_type").unwrap_or_default(),
        &PaymentReceipt {
            request_id: body.request_id,
            amount_gross,
            payment_method,
            payment_reference: payment_reference.clone(),
            received_on,
            note: note.clone(),
            accept_overpayment: body.accept_overpayment.unwrap_or(false),
            payer_name,
            category_split: body.category_split.as_deref(),
            financial_account_id: body.financial_account_id,
        },
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let RecordedPayment {
        payment_id,
        overpayment_gross,
        applied_advances,
    } = recorded;
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice payment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        );
    }

    run_paid_invoice_follow_up(&state, &auth, invoice_id, payment_id).await;
    advance_application::follow_up_applied_advances(
        &state,
        &auth,
        "advance_paid",
        &applied_advances,
    )
    .await;

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payment_recorded",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "request_id": body.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;
    // The patient learns that the money arrived (owner 2026-11-10).
    patient_notices::notify_patient(
        &state,
        invoice_id,
        patient_notices::PatientInvoiceNotice::PaymentRecorded { amount_gross },
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "payment_transaction_id": payment_id,
                "overpayment_gross": decimal_to_string(overpayment_gross),
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// After cash reaches an advance invoice: credit the order's paid advances
/// against its released final invoices that still ask for money.
pub(super) async fn apply_advances_to_open_final_invoices(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    advance_invoice_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<advance_application::AppliedAdvance>, sqlx::Error> {
    let mut applied = Vec::new();
    for final_invoice_id in
        advance_application::open_final_invoices_for_advance_tx(transaction, advance_invoice_id)
            .await?
    {
        let credited = advance_application::apply_available_advances_tx(
            transaction,
            final_invoice_id,
            actor_id,
        )
        .await?;
        if !credited.is_empty() {
            recompute_invoice_settlement_status(transaction, final_invoice_id).await?;
        }
        applied.extend(credited);
    }
    Ok(applied)
}
