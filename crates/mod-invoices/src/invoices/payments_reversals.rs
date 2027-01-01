use super::*;

pub(super) async fn reverse_invoice_payment<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, payment_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<ReverseInvoicePaymentRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let note = match normalize_optional(Some(body.note.as_str())) {
        Some(note) => note,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Reversal reason is required",
            );
        }
    };
    let reversed_on = match parse_optional_date(body.reversed_on.as_deref()) {
        Ok(Some(value)) if value <= gmed_doc_engine::app_time::today() => value,
        Ok(None) => gmed_doc_engine::app_time::today(),
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid reversal date"),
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
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice reversal access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin payment reversal transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for payment reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    let row = match sqlx::query(
        r#"SELECT payment.amount_gross, payment.payment_method, payment.received_on,
                  payment.payment_reference, payment.transaction_type,
                  invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.issued_at, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency,
                  EXISTS (
                      SELECT 1 FROM invoice_payment_transactions reversal
                      WHERE reversal.reverses_transaction_id = payment.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed
           FROM invoice_payment_transactions payment
           JOIN invoices invoice ON invoice.id = payment.invoice_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE payment.id = $1
             AND payment.invoice_id = $2
           FOR UPDATE OF payment, invoice"#,
    )
    .bind(payment_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Payment not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock invoice payment reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if matches!(
        row.try_get::<String, _>("status")
            .unwrap_or_default()
            .as_str(),
        "draft" | "cancelled"
    ) {
        return err(
            StatusCode::CONFLICT,
            "Payment reversals require an active released invoice",
        );
    }
    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "payment"
    {
        return err(StatusCode::CONFLICT, "Only a payment can be reversed");
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return err(StatusCode::CONFLICT, "Payment was already reversed");
    }
    if row
        .try_get::<NaiveDate, _>("received_on")
        .is_ok_and(|received_on| reversed_on < received_on)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal date cannot precede the original payment",
        );
    }
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let payment_method = row
        .try_get::<String, _>("payment_method")
        .unwrap_or_else(|_| "other".to_string());
    if payment_method == credit_transfers::CREDIT_TRANSFER_METHOD {
        return err(
            StatusCode::CONFLICT,
            "This receipt is a credit transfer; reverse the transfer instead",
        );
    }
    let payment_reference = row
        .try_get::<Option<String>, _>("payment_reference")
        .unwrap_or_default();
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
    let reversal_capacity = match sqlx::query(
        r#"SELECT
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_payment_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_received,
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_refund_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_refunded,
               COALESCE((
                   SELECT SUM(amount_gross)
                   FROM invoice_prepayment_allocations
                   WHERE advance_invoice_id = $1
               ), 0) AS allocated_advance"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load payment reversal capacity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to reverse payment");
        }
    };
    if reversal_capacity
        .try_get::<Decimal, _>("cash_received")
        .unwrap_or(Decimal::ZERO)
        - amount_gross
        < reversal_capacity
            .try_get::<Decimal, _>("cash_refunded")
            .unwrap_or(Decimal::ZERO)
            + reversal_capacity
                .try_get::<Decimal, _>("allocated_advance")
                .unwrap_or(Decimal::ZERO)
    {
        return err(
            StatusCode::CONFLICT,
            "Refunds and applied advances must be reversed or released before this payment can be reversed",
        );
    }
    // The reversal takes the money back out of the account it was booked on;
    // a cash account (Kasse) that spent it cannot go below zero.
    let cash_guard = match lock_invoice_cash_accounts(&mut transaction, &context, Some(payment_id))
        .await
    {
        Ok(guard) => guard,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock payment reversal cash account");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                amount_gross, payment_method, payment_reference,
                received_on, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(payment_id)
    .bind(amount_gross)
    .bind(payment_method.clone())
    .bind(payment_reference.clone())
    .bind(reversed_on)
    .bind(note.clone())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(reversal_id) => reversal_id,
        Err(sqlx::Error::Database(db_error))
            if matches!(db_error.code().as_deref(), Some("23505" | "P0001")) =>
        {
            return err(StatusCode::CONFLICT, "Payment was already reversed");
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert payment reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    };
    if let Err(e) = insert_invoice_payment_accounting_entries(
        &mut transaction,
        &context,
        reversal_id,
        "reversal",
        amount_gross,
        &payment_method,
        payment_reference.as_deref(),
        reversed_on,
        auth.user_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert reversal accounting entries");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    match cash_guard.refused(&mut transaction).await {
        Ok(None) => {}
        Ok(Some(available)) => {
            return gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(
                available,
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "check payment reversal cash account");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse payment",
            );
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "payment_reversed",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "reason": note,
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit payment_reversed");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit payment reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse payment",
        );
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payment_reversed",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(serde_json::json!({
            "reversal_transaction_id": reversal_id,
            "invoice": invoice,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// Edits a recorded payment. The journal is append-only, so the original
/// receipt is reversed and the corrected receipt is appended atomically.
pub(super) async fn correct_invoice_payment<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, payment_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<CorrectInvoicePaymentRequest>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to correct payment";
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(raw_amount_gross) = body.amount_gross.parse_decimal() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment amount");
    };
    let amount_gross = raw_amount_gross.round_cents();
    if raw_amount_gross != amount_gross {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment amount must have at most 2 decimal places",
        );
    }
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
    let today = gmed_doc_engine::app_time::today();
    let received_on = match parse_optional_date(Some(body.received_on.as_str())) {
        Ok(Some(value)) if value <= today => value,
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid payment date"),
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(value) if value.chars().count() <= 1000 => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Correction reason is required",
            );
        }
    };
    let payment_reference = normalize_optional(body.payment_reference.as_deref());
    let note = normalize_optional(body.note.as_deref());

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
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice correction access");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin payment correction transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let row = match sqlx::query(
        r#"SELECT payment.amount_gross, payment.payment_method, payment.received_on,
                  payment.payment_reference, payment.note, payment.transaction_type,
                  payment.payer_name,
                  invoice.order_id, invoice.invoice_number, invoice.status,
                  invoice.total_vat, invoice.total_gross, invoice.credited_amount,
                  invoice.prepayment_applied_amount, invoice.line_items, invoice.currency, invoice.invoice_type,
                  EXISTS (
                      SELECT 1 FROM invoice_payment_transactions reversal
                      WHERE reversal.reverses_transaction_id = payment.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed
           FROM invoice_payment_transactions payment
           JOIN invoices invoice ON invoice.id = payment.invoice_id
           WHERE payment.id = $1
             AND payment.invoice_id = $2
           FOR UPDATE OF payment, invoice"#,
    )
    .bind(payment_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Payment not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock invoice payment correction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    let replay = match sqlx::query(
        r#"SELECT id, corrects_transaction_id, amount_gross, payment_method,
                  payment_reference, received_on, note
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
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load correction idempotency key");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some(existing) = replay {
        let same_request = existing
            .try_get::<Option<Uuid>, _>("corrects_transaction_id")
            .is_ok_and(|value| value == Some(payment_id))
            && existing
                .try_get::<Decimal, _>("amount_gross")
                .is_ok_and(|value| value == amount_gross)
            && existing
                .try_get::<String, _>("payment_method")
                .is_ok_and(|value| value == payment_method)
            && existing
                .try_get::<Option<String>, _>("payment_reference")
                .is_ok_and(|value| value == payment_reference)
            && existing
                .try_get::<NaiveDate, _>("received_on")
                .is_ok_and(|value| value == received_on)
            && existing
                .try_get::<Option<String>, _>("note")
                .is_ok_and(|value| value == note);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another payment",
            );
        }
        let corrected_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        drop(transaction);
        return match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "payment_transaction_id": corrected_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }

    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "payment"
    {
        return err(StatusCode::CONFLICT, "Only a payment can be corrected");
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return err(StatusCode::CONFLICT, "Payment was already reversed");
    }
    let original_amount = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let original_method = row
        .try_get::<String, _>("payment_method")
        .unwrap_or_else(|_| "other".to_string());
    let original_reference = row
        .try_get::<Option<String>, _>("payment_reference")
        .unwrap_or_default();
    let original_received_on = row.try_get::<NaiveDate, _>("received_on").unwrap_or(today);
    let original_note = row.try_get::<Option<String>, _>("note").unwrap_or_default();
    let original_payer_name = row
        .try_get::<Option<String>, _>("payer_name")
        .unwrap_or_default();
    let payer_name = match body.payer_name.as_deref() {
        Some(value) => normalize_optional(Some(value)),
        None => original_payer_name.clone(),
    };
    if payer_name
        .as_ref()
        .is_some_and(|name| name.chars().count() > 200)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payer name is too long (max 200)",
        );
    }
    if original_method == "legacy_import" {
        return err(
            StatusCode::CONFLICT,
            "Imported opening balances cannot be corrected; reverse them instead",
        );
    }
    if original_method == credit_transfers::CREDIT_TRANSFER_METHOD {
        return err(
            StatusCode::CONFLICT,
            "A credit transfer is corrected by reversing the transfer",
        );
    }
    if original_method == "mollie" {
        return err(
            StatusCode::CONFLICT,
            "Online Mollie payments cannot be edited; reverse them instead",
        );
    }
    if original_amount == amount_gross
        && original_method == payment_method
        && original_reference == payment_reference
        && original_received_on == received_on
        && original_note == note
        && original_payer_name == payer_name
        && body.category_split.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Correction does not change the payment",
        );
    }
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
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Payments require an active released invoice",
        );
    }

    let capacity = match sqlx::query(
        r#"SELECT
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_payment_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_received,
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_refund_transactions
                   WHERE invoice_id = $1
               ), 0) AS cash_refunded,
               COALESCE((
                   SELECT SUM(amount_gross)
                   FROM invoice_prepayment_allocations
                   WHERE advance_invoice_id = $1
               ), 0) AS allocated_advance"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load payment correction capacity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let cash_after = capacity
        .try_get::<Decimal, _>("cash_received")
        .unwrap_or(Decimal::ZERO)
        - original_amount
        + amount_gross;
    let cash_refunded = capacity
        .try_get::<Decimal, _>("cash_refunded")
        .unwrap_or(Decimal::ZERO);
    let allocated_advance = capacity
        .try_get::<Decimal, _>("allocated_advance")
        .unwrap_or(Decimal::ZERO);
    if cash_after < cash_refunded + allocated_advance {
        return err(
            StatusCode::CONFLICT,
            "Refunds and applied advances must be reversed or released before this payment can be reduced",
        );
    }
    let corrected_overpayment = (cash_after - cash_refunded + context.prepayment_applied_amount
        - (context.total_gross - context.credited_amount))
        .max(Decimal::ZERO);
    if corrected_overpayment > Decimal::ZERO && !body.accept_overpayment.unwrap_or(false) {
        return payment_exceeds_balance(
            (amount_gross - corrected_overpayment).max(Decimal::ZERO),
            corrected_overpayment,
        );
    }

    // The VAT split of the corrected receipt (owner 2026-11-15), validated
    // excluding the original payment being replaced. When `category_split` is
    // omitted on a metadata-only correction (`amount_gross == original_amount`),
    // carry forward the original payment's split (rows + manual flag) instead
    // of silently dropping it to pro rata or refusing a metadata edit on a
    // deducted advance.
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let category_split: Option<(Vec<document::VatBreakdownRow>, bool)> = match body
        .category_split
        .as_deref()
    {
        Some(parts) => match checked_payment_category_split(
            &mut transaction,
            invoice_id,
            &invoice_type,
            amount_gross,
            corrected_overpayment,
            parts,
            Some(payment_id),
        )
        .await
        {
            Ok(rows) => Some((rows, true)),
            Err(response) => return response,
        },
        None => {
            let existing_split = match sqlx::query(
                r#"SELECT rows, manual
                       FROM invoice_payment_category_splits
                       WHERE payment_transaction_id = $1"#,
            )
            .bind(payment_id)
            .fetch_optional(&mut *transaction)
            .await
            {
                Ok(row) => row,
                Err(e) => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load original payment split");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
                }
            };
            if let Some(split_row) = existing_split {
                let orig_manual = split_row.try_get::<bool, _>("manual").unwrap_or(false);
                let orig_rows = split_row
                    .try_get::<Value, _>("rows")
                    .ok()
                    .and_then(|value| advance_rows::rows_from_json(&value));
                if amount_gross == original_amount {
                    orig_rows.map(|rows| (rows, orig_manual))
                } else if orig_manual {
                    let deducted: bool = match sqlx::query_scalar(
                            "SELECT EXISTS (SELECT 1 FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1)",
                        )
                        .bind(invoice_id)
                        .fetch_one(&mut *transaction)
                        .await
                        {
                            Ok(value) => value,
                            Err(e) => {
                                tracing::error!(error = %e, invoice_id = %invoice_id, "check frozen payment split");
                                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
                            }
                        };
                    if deducted {
                        return coded_err(
                            StatusCode::CONFLICT,
                            "advance_split_frozen",
                            "The advance is already deducted on a final invoice; its split is fixed",
                            json!({}),
                        );
                    }
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "A manual VAT split must be updated when the payment amount changes",
                    );
                } else {
                    None
                }
            } else {
                None
            }
        }
    };

    // A lower corrected receipt takes money back out of the account: a cash
    // account (Kasse) that spent it cannot go below zero.
    let cash_guard = match lock_invoice_cash_accounts(&mut transaction, &context, Some(payment_id))
        .await
    {
        Ok(guard) => guard,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "lock payment correction cash accounts");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    // The corrected receipt stays on the account the original one was booked
    // on (QA T5-02: a cash receipt is not moved to the default bank account)
    // while that account can still take it; otherwise the default account.
    let corrected_account_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT account.id
           FROM company_financial_accounts account
           WHERE account.id IN (
                     SELECT entry.financial_account_id FROM accounting_entries entry
                     WHERE entry.source_invoice_payment_transaction_id = $1
                 )
             AND account.is_active
             AND account.opening_balance_on <= $2
             AND UPPER(account.currency) = UPPER($3)"#,
    )
    .bind(payment_id)
    .bind(received_on)
    .bind(&context.currency)
    .fetch_all(&mut *transaction)
    .await
    {
        Ok(accounts) if accounts.len() == 1 => Some(accounts[0]),
        Ok(_) => None,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "load the account of the corrected payment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    // Insert the corrected payment BEFORE the reversal of the original payment:
    // `validate_invoice_payment_transaction` checks that `current_cash_paid -
    // original.amount_gross >= current_cash_refunded` on the reversal, so
    // appending the replacement first allows correcting a payment on an
    // invoice that already has a refund (as long as `cash_after >=
    // cash_refunded`, verified above).
    let corrected_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, request_id, corrects_transaction_id,
                amount_gross, payment_method, payment_reference, received_on, note, created_by,
                payer_name
           ) VALUES ($1, 'payment', $2, $3, $4, $5, $6, $7, $8, $9, $10)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .bind(payment_id)
    .bind(amount_gross)
    .bind(payment_method)
    .bind(payment_reference.clone())
    .bind(received_on)
    .bind(note.clone())
    .bind(auth.user_id)
    .bind(payer_name.clone())
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(corrected_id) => corrected_id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            return err(StatusCode::CONFLICT, db_error.message());
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert corrected payment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    // The reversal is dated today: the correction happens now, while the
    // corrected receipt keeps the real value date entered by billing.
    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                amount_gross, payment_method, payment_reference,
                received_on, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(payment_id)
    .bind(original_amount)
    .bind(original_method.clone())
    .bind(original_reference.clone())
    .bind(today)
    .bind(format!("Correction: {reason}"))
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(reversal_id) => reversal_id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Payment was already reversed");
        }
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            let msg = db_error.message();
            let user_message = if msg.to_ascii_lowercase().contains("refund") {
                "Refunds must be reversed before this payment can be reduced"
            } else if msg.to_ascii_lowercase().contains("advance")
                || msg.to_ascii_lowercase().contains("prepayment")
            {
                "Applied advances must be released before this payment can be corrected"
            } else {
                msg
            };
            return err(StatusCode::CONFLICT, user_message);
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert correction reversal");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some((rows, manual)) = category_split.as_ref()
        && let Err(e) = store_payment_category_split(
            &mut transaction,
            invoice_id,
            corrected_id,
            rows,
            *manual,
            auth.user_id,
        )
        .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %corrected_id, "store corrected payment VAT split");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(e) = insert_invoice_payment_accounting_entries(
        &mut transaction,
        &context,
        reversal_id,
        "reversal",
        original_amount,
        &original_method,
        original_reference.as_deref(),
        today,
        auth.user_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "insert correction reversal accounting entries");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(e) = insert_invoice_receipt_accounting_entries(
        &mut transaction,
        &context,
        corrected_id,
        amount_gross,
        payment_method,
        payment_reference.as_deref(),
        received_on,
        auth.user_id,
        corrected_account_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %corrected_id, "insert corrected payment accounting entries");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    match cash_guard.refused(&mut transaction).await {
        Ok(None) => {}
        Ok(Some(available)) => {
            return gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(
                available,
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "check payment correction cash accounts");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let applied_advances = if invoice_type == "advance" && amount_gross > original_amount {
        match apply_advances_to_open_final_invoices(&mut transaction, invoice_id, auth.user_id)
            .await
        {
            Ok(applied) => applied,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "apply increased advance payment to open final invoices");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else {
        Vec::new()
    };
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "payment_corrected",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "reversal_transaction_id": reversal_id,
            "corrected_transaction_id": corrected_id,
            "request_id": body.request_id,
            "reason": reason,
            "before": {
                "amount_gross": decimal_to_string(original_amount),
                "payment_method": original_method,
                "payment_reference": original_reference,
                "received_on": original_received_on.to_string(),
            },
            "after": {
                "amount_gross": decimal_to_string(amount_gross),
                "payment_method": payment_method,
                "payment_reference": payment_reference,
                "received_on": received_on.to_string(),
                "category_split": category_split
                    .as_ref()
                    .map(|(rows, _)| advance_rows::rows_to_json(rows)),
                "financial_account_id": corrected_account_id,
            },
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit payment_corrected");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if !applied_advances.is_empty()
        && let Err(error) = advance_application::audit_applied_advances_tx(
            &mut transaction,
            auth.user_id,
            "advance_payment_corrected",
            &applied_advances,
        )
        .await
    {
        tracing::error!(%error, invoice_id = %invoice_id, "audit applied advances after payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit payment correction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    run_paid_invoice_follow_up(&state, &auth, invoice_id, corrected_id).await;
    if !applied_advances.is_empty() {
        advance_application::follow_up_applied_advances(
            &state,
            &auth,
            "advance_payment_corrected",
            &applied_advances,
        )
        .await;
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payment_corrected",
        invoice_id,
        serde_json::json!({
            "payment_transaction_id": payment_id,
            "corrected_transaction_id": corrected_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(serde_json::json!({
            "payment_transaction_id": corrected_id,
            "reversal_transaction_id": reversal_id,
            "invoice": invoice,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}
