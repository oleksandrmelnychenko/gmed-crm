use super::*;

pub(super) fn invoice_refund_row_payload(row: &sqlx::postgres::PgRow, staff_view: bool) -> Value {
    let transaction_type = row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default();
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let effective_amount_gross = if transaction_type == "refund" {
        -amount_gross
    } else {
        amount_gross
    };
    let mut payload = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_default(),
        "transaction_type": transaction_type,
        "reverses_transaction_id": row.try_get::<Option<Uuid>, _>("reverses_transaction_id").unwrap_or_default(),
        "reversed_by_transaction_id": row.try_get::<Option<Uuid>, _>("reversed_by_transaction_id").unwrap_or_default(),
        "is_reversed": row.try_get::<bool, _>("is_reversed").unwrap_or(false),
        "amount_gross": decimal_to_string(amount_gross),
        "effective_amount_gross": decimal_to_string(effective_amount_gross),
        "payment_method": row.try_get::<String, _>("payment_method").unwrap_or_default(),
        "payment_reference": row.try_get::<Option<String>, _>("payment_reference").unwrap_or_default(),
        "refunded_on": row.try_get::<NaiveDate, _>("refunded_on").map(|value| value.to_string()).unwrap_or_default(),
        "reason": row.try_get::<String, _>("reason").unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    if staff_view && let Some(map) = payload.as_object_mut() {
        map.insert(
            "note".to_string(),
            serde_json::json!(row.try_get::<Option<String>, _>("note").unwrap_or_default()),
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
    }
    payload
}

pub(super) async fn load_invoice_refund_history(
    state: &AppState,
    invoice_id: Uuid,
    staff_view: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query(
        r#"SELECT refund.id, refund.invoice_id, refund.transaction_type,
                  refund.reverses_transaction_id, refund.amount_gross,
                  refund.payment_method, refund.payment_reference,
                  refund.refunded_on, refund.reason, refund.note,
                  refund.created_by, refund.created_at,
                  creator.name AS created_by_name,
                  creator.role AS created_by_role,
                  reversal.id AS reversed_by_transaction_id,
                  (reversal.id IS NOT NULL) AS is_reversed
           FROM invoice_refund_transactions refund
           JOIN users creator ON creator.id = refund.created_by
           LEFT JOIN invoice_refund_transactions reversal
             ON reversal.reverses_transaction_id = refund.id
            AND reversal.transaction_type = 'reversal'
           WHERE refund.invoice_id = $1
           ORDER BY refund.refunded_on DESC, refund.created_at DESC, refund.id DESC"#,
    )
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| invoice_refund_row_payload(&row, staff_view))
            .collect()
    })
}

pub(super) async fn list_invoice_refunds<D: InvoicesDeps>(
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
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice refund access");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds");
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }
    match load_invoice_refund_history(&state, invoice_id, true).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice refunds");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds")
        }
    }
}

pub(super) async fn list_my_invoice_refunds<D: InvoicesDeps>(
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
           FROM invoices WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load portal refund access");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds");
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
            "Invoice refund amounts are hidden from patient",
        );
    }
    match load_invoice_refund_history(&state, invoice_id, false).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list portal invoice refunds");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load refunds")
        }
    }
}

pub(super) async fn create_invoice_refund<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateInvoiceRefundRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(raw_amount_gross) = body.amount_gross.parse_decimal() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid refund amount");
    };
    let amount_gross = raw_amount_gross.round_cents();
    if raw_amount_gross != amount_gross {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Refund amount must have at most 2 decimal places",
        );
    }
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Refund amount must be greater than zero",
        );
    }
    let payment_method = body.payment_method.trim();
    if !is_valid_invoice_refund_method(payment_method) || payment_method == "legacy_import" {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid refund method");
    }
    let refunded_on = match parse_optional_date(Some(body.refunded_on.as_str())) {
        Ok(Some(value)) if value <= gmed_doc_engine::app_time::today() => value,
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid refund date"),
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(reason) => reason,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Refund reason is required",
            );
        }
    };
    let payment_reference = normalize_optional(body.payment_reference.as_deref());
    let note = normalize_optional(body.note.as_deref());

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
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice refund context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice refund transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    let row = match sqlx::query(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.paid_amount, invoice.line_items, invoice.currency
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
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for refund");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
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

    let existing_request = match sqlx::query(
        r#"SELECT id, amount_gross, payment_method, payment_reference,
                  refunded_on, reason, note
           FROM invoice_refund_transactions
           WHERE invoice_id = $1
             AND request_id = $2
             AND transaction_type = 'refund'"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load refund idempotency key");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    if let Some(existing) = existing_request {
        let refund_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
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
                .try_get::<NaiveDate, _>("refunded_on")
                .map(|value| value == refunded_on)
                .unwrap_or(false)
            && existing
                .try_get::<String, _>("reason")
                .map(|value| value == reason)
                .unwrap_or(false)
            && existing
                .try_get::<Option<String>, _>("note")
                .map(|value| value == note)
                .unwrap_or(false);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another refund",
            );
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "commit refund replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
        return match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "refund_transaction_id": refund_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Refunds require an active released invoice",
        );
    }
    let current_refundable = (row
        .try_get::<Decimal, _>("paid_amount")
        .unwrap_or(Decimal::ZERO)
        - (context.total_gross - context.credited_amount - context.prepayment_applied_amount)
            .max(Decimal::ZERO))
    .max(Decimal::ZERO);
    if amount_gross > current_refundable {
        return err(
            StatusCode::CONFLICT,
            "Refund exceeds the refundable cash credit",
        );
    }
    // The refund leaves the default account of the currency: a cash account
    // (Kasse) never pays out more than it holds.
    let cash_guard = match lock_invoice_cash_accounts(&mut transaction, &context, None).await {
        Ok(guard) => guard,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock refund cash account");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };

    let refund_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_refund_transactions (
                invoice_id, transaction_type, request_id, amount_gross,
                payment_method, payment_reference, refunded_on, reason,
                note, created_by
           ) VALUES ($1, 'refund', $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .bind(amount_gross)
    .bind(payment_method)
    .bind(payment_reference.clone())
    .bind(refunded_on)
    .bind(&reason)
    .bind(note.clone())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(
                StatusCode::CONFLICT,
                "Refund is no longer available; reload and try again",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "insert invoice refund");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    };
    if let Err(e) = insert_invoice_refund_accounting_entries(
        &mut transaction,
        &context,
        refund_id,
        "refund",
        amount_gross,
        payment_method,
        payment_reference.as_deref(),
        refunded_on,
        auth.user_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "insert refund accounting entries");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }
    match cash_guard.refused(&mut transaction).await {
        Ok(None) => {}
        Ok(Some(available)) => {
            return gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(
                available,
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "check refund cash account");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after refund");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "refund_recorded",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
            "request_id": body.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "payment_method": payment_method,
            "payment_reference": payment_reference,
            "refunded_on": refunded_on.to_string(),
            "reason": reason,
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit refund_recorded");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }
    if let Err(e) = transaction.commit().await {
        if let Some(response) =
            gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                &e,
            )
        {
            return response;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice refund");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record refund");
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.refund_recorded",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
            "request_id": body.request_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "refund_transaction_id": refund_id,
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn reverse_invoice_refund<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, refund_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<ReverseInvoiceRefundRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(reason) => reason,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Refund reversal reason is required",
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
            tracing::error!(error = %e, invoice_id = %invoice_id, "load refund reversal access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin refund reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
            );
        }
    };
    if let Some(order_id) = order_id
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    let row = match sqlx::query(
        r#"SELECT refund.amount_gross, refund.payment_method,
                  refund.payment_reference, refund.refunded_on,
                  refund.transaction_type,
                  invoice.order_id, invoice.invoice_number, invoice.status,
                  invoice.invoice_type,
                  invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency,
                  EXISTS (
                      SELECT 1 FROM invoice_refund_transactions reversal
                      WHERE reversal.reverses_transaction_id = refund.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed
           FROM invoice_refund_transactions refund
           JOIN invoices invoice ON invoice.id = refund.invoice_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE refund.id = $1 AND refund.invoice_id = $2
           FOR UPDATE OF refund, invoice"#,
    )
    .bind(refund_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Refund not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "lock refund reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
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
            "Refund reversals require an active released invoice",
        );
    }
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "refund"
    {
        return err(StatusCode::CONFLICT, "Only a refund can be reversed");
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return err(StatusCode::CONFLICT, "Refund was already reversed");
    }
    let refunded_on = row
        .try_get::<NaiveDate, _>("refunded_on")
        .unwrap_or(reversed_on);
    if reversed_on < refunded_on {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal date cannot precede the refund date",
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
            "This refund is a credit transfer; reverse the transfer instead",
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

    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_refund_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                amount_gross, payment_method, payment_reference,
                refunded_on, reason, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $7, $8)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(refund_id)
    .bind(amount_gross)
    .bind(&payment_method)
    .bind(payment_reference.clone())
    .bind(reversed_on)
    .bind(&reason)
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(StatusCode::CONFLICT, "Refund was already reversed");
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "insert refund reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse refund",
            );
        }
    };
    if let Err(e) = insert_invoice_refund_accounting_entries(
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
        tracing::error!(error = %e, invoice_id = %invoice_id, refund_id = %refund_id, "insert refund-reversal accounting entries");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    let applied_advances = if invoice_type == "advance" {
        match apply_advances_to_open_final_invoices(&mut transaction, invoice_id, auth.user_id)
            .await
        {
            Ok(applied) => applied,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "apply restored advance cash to open final invoices");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse refund",
                );
            }
        }
    } else {
        Vec::new()
    };
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "refund_reversed",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
            "reversal_transaction_id": reversal_id,
            "amount_gross": decimal_to_string(amount_gross),
            "reason": reason,
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit refund_reversed");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    if !applied_advances.is_empty()
        && let Err(error) = advance_application::audit_applied_advances_tx(
            &mut transaction,
            auth.user_id,
            "advance_refund_reversed",
            &applied_advances,
        )
        .await
    {
        tracing::error!(%error, invoice_id = %invoice_id, "audit applied advances after refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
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
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit refund reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse refund",
        );
    }
    if !applied_advances.is_empty() {
        advance_application::follow_up_applied_advances(
            &state,
            &auth,
            "advance_refund_reversed",
            &applied_advances,
        )
        .await;
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.refund_reversed",
        invoice_id,
        serde_json::json!({
            "refund_transaction_id": refund_id,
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
