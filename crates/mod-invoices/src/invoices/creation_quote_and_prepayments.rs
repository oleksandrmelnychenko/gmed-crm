use super::*;

/// The prepayment advance «Создать счёт» would create from this quote, built
/// by the same code (money QA 2026-11-15, S2-1): the dialog shows exactly
/// this split. Refusals are the ones creation would answer.
pub(super) async fn preview_prepayment_advance<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let Some(ctx) = (match load_quote_invoice_context(&state, quote_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Quote not found");
    };
    if let Err(resp) = ensure_patient_access(&state, &auth, ctx.patient_id, &deps).await {
        return resp;
    }
    if let Some(message) = closed_quote_invoice_message(&ctx.quote_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let snapshot = match build_prepayment_advance_snapshot(&state, &ctx).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = validate_invoice_creation_for_quote(&state, &ctx, "advance", true).await {
        return resp;
    }
    let billed = match order_advances_billed(&state, ctx.order_id, None).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    Json(json!({
        "quote_id": ctx.quote_id,
        "billed_advances_gross": decimal_to_string(billed),
        "total_net": decimal_to_string(snapshot.total_net),
        "total_vat": decimal_to_string(snapshot.total_vat),
        "total_gross": decimal_to_string(snapshot.total_gross),
        "lines": snapshot
            .line_items
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|line| json!({
                "is_cost_passthrough": gmed_shared::money::json_line_pass_through(&line),
                "vat_rate": line.get("vat_rate").cloned().unwrap_or(json!("0")),
                "net": line.get("line_net").cloned().unwrap_or(json!("0")),
                "vat": line.get("line_vat").cloned().unwrap_or(json!("0")),
                "gross": line.get("line_gross").cloned().unwrap_or(json!("0")),
            }))
            .collect::<Vec<_>>(),
    }))
    .into_response()
}

pub(super) async fn create_invoice_from_quote<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    body: JsonBody<CreateInvoiceRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    let Some(ctx) = (match load_quote_invoice_context(&state, quote_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Quote not found");
    };

    if let Err(resp) = ensure_patient_access(&state, &auth, ctx.patient_id, &deps).await {
        return resp;
    }

    let invoice_type = body
        .invoice_type
        .clone()
        .unwrap_or_else(|| "final".to_string());
    if !is_valid_invoice_type(&invoice_type) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice type");
    }
    if let Some(message) = closed_quote_invoice_message(&ctx.quote_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }

    let due_date = match parse_optional_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    // Money received before the invoice is recorded by the roles that record
    // payments (owner 2026-11-17).
    if body.payment_received.is_some() && !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut document_terms = document_terms::DraftTerms {
        received_payment: None,
        service_period: match body
            .service_period
            .as_ref()
            .map(document_terms::parse_service_period)
        {
            Some(Ok(value)) => Some(value),
            Some(Err(message)) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
            None => None,
        },
    };

    let prepayment_basis = match body
        .advance_basis
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None | Some("positions") => false,
        Some("prepayment") => true,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "advance_basis must be prepayment or positions",
            );
        }
    };
    if prepayment_basis && invoice_type != "advance" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only an advance invoice bills the required prepayment",
        );
    }
    if !matches!(invoice_type.as_str(), "final" | "interim") && !body.order_services.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a final or an interim invoice bills services outside the quote",
        );
    }
    if prepayment_basis && body.line_items.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A prepayment advance invoice takes no position selection",
        );
    }

    // An interim invoice of delivered services outside the estimate only
    // (QA3 C S3-13): no estimate line is picked.
    let only_extra_services = invoice_type == "interim"
        && !body.order_services.is_empty()
        && body
            .line_items
            .as_ref()
            .is_some_and(|items| items.is_empty());
    let invoice_snapshot = if prepayment_basis {
        build_prepayment_advance_snapshot(&state, &ctx).await
    } else if only_extra_services {
        Ok(InvoiceCreationSnapshot {
            total_net: Decimal::ZERO,
            total_vat: Decimal::ZERO,
            total_gross: Decimal::ZERO,
            line_items: Value::Array(Vec::new()),
            allocations: Vec::new(),
            consumption_ids: Vec::new(),
        })
    } else {
        build_selected_invoice_snapshot(&state, &ctx, &invoice_type, body.line_items.as_deref())
            .await
    };
    let mut invoice_snapshot = match invoice_snapshot {
        Ok(value) => value,
        Err(resp) => return quantities_held_by_draft(&state, ctx.order_id, resp).await,
    };
    let extra_service_ids = match final_delivery::append_order_service_lines(
        &mut invoice_snapshot,
        &ctx,
        &invoice_type,
        &body.order_services,
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_invoice_total_not_negative(&invoice_snapshot) {
        return resp;
    }
    if let Err(resp) =
        validate_invoice_creation_for_quote(&state, &ctx, &invoice_type, prepayment_basis).await
    {
        return resp;
    }
    // A final invoice after interim invoices billed every estimate line
    // closes the order with one informational line at 0,00 € (QA2 D S2-2).
    if invoice_type == "final"
        && invoice_snapshot
            .line_items
            .as_array()
            .is_none_or(Vec::is_empty)
        && body.order_services.is_empty()
        && body
            .line_items
            .as_ref()
            .is_none_or(|items| items.is_empty())
    {
        match closing_final::closing_interims(&state.db, &ctx).await {
            Ok(Some(interims)) => {
                let quote_lines = ctx
                    .line_items
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                invoice_snapshot.line_items = Value::Array(vec![closing_final::closing_line(
                    quote_lines,
                    &ctx.order_number,
                    &interims,
                )]);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %quote_id, "check a closing final invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        }
    }
    if invoice_snapshot
        .line_items
        .as_array()
        .is_none_or(Vec::is_empty)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select at least one invoice item",
        );
    }
    // Without an amount the money received is what is left to pay at the
    // release, after the advances it credits (QA verify2 B-2).
    if let Some(input) = body.payment_received.as_ref() {
        match document_terms::parse_received_payment(input, gmed_doc_engine::app_time::today()) {
            Ok(value) => document_terms.received_payment = Some(value),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    }

    // Drafts carry no invoice number; it is assigned when the invoice is
    // released (see `release`). The quote's printed remark is copied, its
    // staff-only internal note is not.
    let notes = body.notes.clone().or(ctx.notes.clone());
    let internal_note = match normalize_internal_note(body.internal_note.as_deref()) {
        Ok(value) => value,
        Err(_) => return internal_note_too_long(),
    };
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "begin invoice creation transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            );
        }
    };
    if let Err(resp) = lock_invoiceable_quote_tx(&mut transaction, ctx.quote_id).await {
        return resp;
    }
    if let Err(resp) =
        ensure_allocated_services_not_cancelled_tx(&mut transaction, &invoice_snapshot.allocations)
            .await
    {
        return resp;
    }
    if let Err(resp) = final_delivery::ensure_order_services_unbilled_tx(
        &mut transaction,
        None,
        &extra_service_ids,
    )
    .await
    {
        return resp;
    }
    let payer = match payer::inherited_invoice_payer(
        &mut transaction,
        Some(ctx.order_id),
        ctx.patient_id,
        &deps,
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, quote_id = %quote_id, "load inherited invoice payer");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            );
        }
    };

    match sqlx::query(
        r#"INSERT INTO invoices (
                quote_id, order_id, patient_id, invoice_type, status,
                due_date, total_net, total_vat, total_gross, line_items, notes, created_by,
                internal_note
           ) VALUES (
                $1, $2, $3, $4, 'draft', $5, $6, $7, $8, $9, $10, $11, $12
           ) RETURNING id"#,
    )
    .bind(ctx.quote_id)
    .bind(ctx.order_id)
    .bind(ctx.patient_id)
    .bind(invoice_type.clone())
    .bind(due_date)
    .bind(invoice_snapshot.total_net)
    .bind(invoice_snapshot.total_vat)
    .bind(invoice_snapshot.total_gross)
    .bind(invoice_snapshot.line_items.clone())
    .bind(notes)
    .bind(auth.user_id)
    .bind(&internal_note)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => {
            let invoice_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            if let Err(error) =
                payer::store_invoice_payer(&mut transaction, invoice_id, &payer.record, None).await
            {
                tracing::error!(%error, %invoice_id, "store inherited invoice payer");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
            if document_terms != document_terms::DraftTerms::default()
                && let Err(error) =
                    document_terms::store(&mut transaction, invoice_id, &document_terms).await
            {
                tracing::error!(%error, %invoice_id, "store the received payment and service period");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }

            for allocation in &invoice_snapshot.allocations {
                if let Err(e) = sqlx::query(
                    r#"INSERT INTO invoice_order_line_allocations (
                            invoice_id, quote_id, quote_line_index, order_leistung_id,
                            quantity, description_snapshot, unit_price_net_snapshot,
                            vat_rate_snapshot, amount_net_snapshot, amount_vat_snapshot,
                            amount_gross_snapshot, discount_percent_snapshot
                       ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
                )
                .bind(invoice_id)
                .bind(ctx.quote_id)
                .bind(allocation.quote_line_index)
                .bind(allocation.order_leistung_id)
                .bind(allocation.quantity)
                .bind(allocation.description.clone())
                .bind(allocation.unit_price_net)
                .bind(allocation.vat_rate)
                .bind(allocation.amount_net)
                .bind(allocation.amount_vat)
                .bind(allocation.amount_gross)
                .bind(allocation.discount_percent)
                .execute(&mut *transaction)
                .await
                {
                    tracing::error!(error = %e, invoice_id = %invoice_id, quote_id = %ctx.quote_id, "persist invoice line allocation");
                    return match e {
                        sqlx::Error::Database(db_error)
                            if matches!(db_error.code().as_deref(), Some("23505" | "P0001")) =>
                        {
                            err(
                                StatusCode::CONFLICT,
                                "Invoice quantity changed; reload the quote and try again",
                            )
                        }
                        _ => err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to save invoice line allocation",
                        ),
                    };
                }
            }
            let touched = invoice_snapshot
                .allocations
                .iter()
                .map(|allocation| allocation.quote_line_index)
                .collect::<Vec<_>>();
            if let Err(response) = ensure_quote_line_parts_within_totals(
                &mut transaction,
                ctx.quote_id,
                &ctx.line_items,
                &touched,
            )
            .await
            {
                return response;
            }
            if let Err(response) =
                ensure_interim_leaves_open_advance(&mut transaction, &invoice_type, invoice_id)
                    .await
            {
                return response;
            }

            // The draft reserves its services through the allocations; they
            // become `invoiced` when the invoice is released.
            if !invoice_snapshot.consumption_ids.is_empty()
                && let Err(response) = link_package_consumptions_tx(
                    &mut transaction,
                    invoice_id,
                    &invoice_snapshot.consumption_ids,
                )
                .await
            {
                return response;
            }

            if let Err(e) = write_invoice_audit_tx(
                &mut transaction,
                auth.user_id,
                "create_invoice",
                invoice_id,
                serde_json::json!({
                    "invoice_number": null,
                    "invoice_type": invoice_type,
                    "quote_id": ctx.quote_id,
                    "order_id": ctx.order_id,
                    "patient_id": ctx.patient_id,
                    "contract_id": ctx.contract_id,
                    "quote_number": ctx.quote_number,
                    "order_number": ctx.order_number,
                    "line_allocations": invoice_snapshot.allocations.len(),
                    "payment_received": document_terms
                        .received_payment
                        .as_ref()
                        .map(document_terms::ReceivedPayment::to_json),
                    "service_period": document_terms
                        .service_period
                        .map(document_terms::ServicePeriod::to_json),
                }),
            )
            .await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "audit invoice creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
            if let Err(e) = transaction.commit().await {
                tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }

            gmed_server_core::realtime::publish_invoice_event(
                &state,
                Some(auth.user_id),
                "invoice.created",
                invoice_id,
                serde_json::json!({
                    "invoice_number": null,
                    "invoice_type": invoice_type,
                    "quote_id": ctx.quote_id,
                    "order_id": ctx.order_id,
                    "patient_id": ctx.patient_id,
                    "status": "draft",
                }),
            )
            .await;

            match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
                Ok(Some(invoice)) => (StatusCode::CREATED, Json(invoice)).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(resp) => resp,
            }
        }
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => err(
            StatusCode::CONFLICT,
            "An active invoice already exists for this quote scope",
        ),
        Err(error) if invoice_line_profile_conflict(&error).is_some() => {
            invoice_line_profile_conflict(&error).unwrap_or_else(|| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                )
            })
        }
        // The intake gate in the database: a draft (or cancelled draft) order
        // cannot be invoiced until its preparation is confirmed.
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23514") => err(
            StatusCode::CONFLICT,
            "The order behind this quote is still a draft or was cancelled; confirm the order preparation before invoicing",
        ),
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "create invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            )
        }
    }
}

/// Marks the order services a just released invoice bills as `invoiced`
/// once released invoices bill their whole quantity (quote-line allocations
/// and termination final-invoice lines). Drafts only reserve services: the
/// allocation counts against the quantity still to invoice, the status stays.
pub(super) async fn mark_released_invoice_services(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"WITH billed AS (
               SELECT allocation.order_leistung_id AS service_id
               FROM invoice_order_line_allocations allocation
               WHERE allocation.invoice_id = $1
                 AND allocation.order_leistung_id IS NOT NULL
               UNION
               SELECT (item.value ->> 'source_order_leistung_id')::UUID
               FROM invoices invoice
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                        THEN invoice.line_items ELSE '[]'::jsonb END
               ) AS item(value)
               WHERE invoice.id = $1
                 AND item.value ->> 'source' IN ('termination_order_service', 'final_order_service')
           ), released AS (
               SELECT billed.service_id,
                      COALESCE((
                          SELECT SUM(allocation.quantity)
                          FROM invoice_order_line_allocations allocation
                          JOIN invoices invoice ON invoice.id = allocation.invoice_id
                          WHERE allocation.order_leistung_id = billed.service_id
                            AND invoice.released_at IS NOT NULL
                            AND invoice.status <> 'cancelled'
                            AND invoice.invoice_type <> 'advance'
                      ), 0)
                      + COALESCE((
                          SELECT SUM(NULLIF(item.value ->> 'quantity', '')::NUMERIC)
                          FROM invoices invoice
                          CROSS JOIN LATERAL jsonb_array_elements(
                              CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                                   THEN invoice.line_items ELSE '[]'::jsonb END
                          ) AS item(value)
                          WHERE invoice.released_at IS NOT NULL
                            AND invoice.status <> 'cancelled'
                            AND item.value ->> 'source' IN ('termination_order_service', 'final_order_service')
                            AND item.value ->> 'source_order_leistung_id' = billed.service_id::text
                      ), 0) AS quantity
               FROM billed
           )
           UPDATE order_leistungen service
           SET status = 'invoiced'
           FROM released
           WHERE service.id = released.service_id
             AND service.status NOT IN ('invoiced', 'cancelled')
             AND (
                 released.quantity >= round(service.quantity, 2)
                 -- The final invoice settles what it bills, also a delivered
                 -- quantity billed lower (owner 2026-11-17).
                 OR EXISTS (
                     SELECT 1 FROM invoices final_invoice
                     WHERE final_invoice.id = $1 AND final_invoice.invoice_type = 'final'
                 )
             )"#,
    )
    .bind(invoice_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub(super) async fn recompute_invoice_settlement_status(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"WITH locked AS (
               SELECT id, status, due_date, total_gross, credited_amount,
                      prepayment_applied_amount, paid_at
               FROM invoices
               WHERE id = $1
               FOR UPDATE
           ), cash AS (
               SELECT COALESCE(SUM(
                          CASE
                              WHEN transaction_type = 'payment' THEN amount_gross
                              ELSE -amount_gross
                          END
                      ), 0) AS paid_amount,
                      MAX(
                          CASE
                              WHEN payment.transaction_type = 'payment'
                               AND NOT EXISTS (
                                   SELECT 1
                                   FROM invoice_payment_transactions reversal
                                   WHERE reversal.reverses_transaction_id = payment.id
                                     AND reversal.transaction_type = 'reversal'
                               )
                              THEN CASE
                                  WHEN payment.payment_method = 'legacy_import'
                                      THEN payment.created_at
                                  ELSE payment.received_on::timestamp AT TIME ZONE 'UTC'
                              END
                          END
                      ) AS latest_cash_received_at
               FROM invoice_payment_transactions payment
               WHERE payment.invoice_id = $1
           ), prepayment AS (
               SELECT MAX(allocation.created_at) AS latest_prepayment_at
               FROM invoice_prepayment_allocations allocation
                WHERE allocation.target_invoice_id = $1
           ), refund AS (
               SELECT COALESCE(SUM(
                          CASE
                              WHEN transaction_type = 'refund' THEN amount_gross
                              ELSE -amount_gross
                          END
                      ), 0) AS refunded_amount
               FROM invoice_refund_transactions
               WHERE invoice_id = $1
           ), credit AS (
               SELECT MAX(
                          credit_note.issued_on::timestamp AT TIME ZONE 'UTC'
                      ) AS latest_credit_at
               FROM invoice_credit_note_transactions credit_note
               WHERE credit_note.invoice_id = $1
                 AND credit_note.transaction_type = 'credit_note'
                 AND NOT EXISTS (
                     SELECT 1
                     FROM invoice_credit_note_transactions reversal
                     WHERE reversal.reverses_transaction_id = credit_note.id
                       AND reversal.transaction_type = 'reversal'
                 )
           ), computed AS (
               SELECT locked.id,
                      GREATEST(cash.paid_amount - refund.refunded_amount, 0) AS paid_amount,
                      GREATEST(
                           cash.latest_cash_received_at,
                           prepayment.latest_prepayment_at,
                           credit.latest_credit_at
                      ) AS settlement_at,
                      CASE
                          WHEN locked.status IN ('cancelled', 'draft') THEN locked.status
                           WHEN locked.total_gross - locked.credited_amount >= 0
                            AND cash.paid_amount - refund.refunded_amount + locked.prepayment_applied_amount
                                >= locked.total_gross - locked.credited_amount
                              THEN 'paid'
                          -- An overdue invoice keeps that flag after a partial payment;
                          -- paid_amount carries the partial settlement. Marking a late
                          -- invoice overdue in the first place stays with the dunning job.
                          WHEN locked.status = 'overdue'
                           AND (locked.due_date IS NULL OR locked.due_date < $2)
                              THEN 'overdue'
                          WHEN cash.paid_amount - refund.refunded_amount + locked.prepayment_applied_amount > 0
                              THEN 'partially_paid'
                          WHEN locked.status IN ('paid', 'partially_paid')
                           AND locked.due_date < $2
                           AND NOT EXISTS (
                               SELECT 1 FROM invoice_dunning_blocks block
                               WHERE block.invoice_id = locked.id AND block.cleared_at IS NULL
                           ) THEN 'overdue'
                          WHEN locked.status IN ('paid', 'partially_paid', 'overdue') THEN 'sent'
                          ELSE locked.status
                      END AS next_status
               FROM locked
                CROSS JOIN cash
                CROSS JOIN prepayment
                CROSS JOIN refund
                CROSS JOIN credit
           )
           UPDATE invoices invoice
           SET paid_amount = computed.paid_amount,
               status = computed.next_status,
               paid_at = CASE
                   WHEN computed.next_status = 'paid'
                       THEN COALESCE(computed.settlement_at, invoice.paid_at, now())
                   ELSE NULL
               END
           FROM computed
           WHERE invoice.id = computed.id"#,
    )
    .bind(invoice_id)
    .bind(gmed_doc_engine::app_time::today())
    .execute(&mut **transaction)
    .await?;
    undo_reimbursed_documents_tx(transaction, invoice_id).await
}

/// An invoice that is no longer paid (payment reversed, cash refunded) gives
/// back the documents its settlement marked reimbursed: each returns to what
/// it said before, unless staff changed it since (QA 2026-10-31).
pub(super) async fn undo_reimbursed_documents_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    let restored = sqlx::query_scalar::<_, Uuid>(
        r#"WITH undone AS (
               UPDATE invoice_document_reimbursements reimbursement
               SET undone_at = now()
               FROM invoices invoice
               WHERE reimbursement.invoice_id = $1
                 AND reimbursement.undone_at IS NULL
                 AND invoice.id = reimbursement.invoice_id
                 AND invoice.status <> 'paid'
               RETURNING reimbursement.document_id, reimbursement.previous_financial_status,
                         reimbursement.previous_payment_date,
                         reimbursement.previous_payment_method
           )
           UPDATE documents d
           SET financial_status = undone.previous_financial_status,
               payment_date = undone.previous_payment_date,
               payment_method = undone.previous_payment_method
           FROM undone
           WHERE d.id = undone.document_id
             AND d.financial_status = 'reimbursed'
           RETURNING d.id"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut **transaction)
    .await?;
    if restored.is_empty() {
        return Ok(());
    }
    write_system_invoice_audit_tx(
        transaction,
        "undo_reimbursed_financial_documents",
        invoice_id,
        serde_json::json!({ "document_ids": restored }),
    )
    .await
}

pub(super) async fn apply_invoice_prepayment<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<ApplyInvoicePrepaymentRequest>,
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
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid prepayment amount",
        );
    };
    let amount_gross = raw_amount_gross.round_cents();
    if amount_gross != raw_amount_gross {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayment amount must have at most two decimal places",
        );
    }
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayment amount must be greater than zero",
        );
    }

    let target = match sqlx::query("SELECT patient_id, order_id FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load prepayment target invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    let patient_id = target.try_get::<Uuid, _>("patient_id").unwrap_or_default();
    if target
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
        .is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayments require an invoice linked to an order",
        );
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin prepayment transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };

    if let Some(order_id) = target
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }
    let locked_invoices = match sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT id, status
           FROM invoices
           WHERE id = $1 OR id = $2
           ORDER BY id
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .bind(body.advance_invoice_id)
    .fetch_all(&mut *transaction)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoices for prepayment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    if locked_invoices.len() != 2 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Prepayment requires distinct existing invoices",
        );
    }
    // The database refuses allocations on drafts and cancelled invoices too;
    // answering here keeps that from surfacing as a balance conflict.
    if locked_invoices
        .iter()
        .any(|(_, status)| matches!(status.as_str(), "draft" | "cancelled"))
    {
        return err(
            StatusCode::CONFLICT,
            "Prepayments can only be applied between released invoices",
        );
    }

    let existing_request = match sqlx::query(
        r#"SELECT allocation_id, advance_invoice_id, amount_gross
           FROM invoice_prepayment_allocation_requests
           WHERE target_invoice_id = $1 AND request_id = $2"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "load prepayment idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    if let Some(existing) = existing_request {
        let same_request = existing
            .try_get::<Uuid, _>("advance_invoice_id")
            .map(|value| value == body.advance_invoice_id)
            .unwrap_or(false)
            && existing
                .try_get::<Decimal, _>("amount_gross")
                .map(|value| value == amount_gross)
                .unwrap_or(false);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another prepayment allocation",
            );
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "commit prepayment replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
        return match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
            Ok(Some(mut invoice)) => {
                invoice["idempotent_replay"] = serde_json::json!(true);
                Json(invoice).into_response()
            }
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }

    // Money belongs to whoever paid it (§ 14 Abs. 5 Satz 2 UStG): an advance
    // is credited only against an invoice of the same patient and the same
    // invoice recipient person (the patient's own name at another address
    // counts as the same person, `advance_names_same_person`). Owner decision
    // 2026-11-12: no confirmation overrides it any more, as for credit
    // transfers. An advance billing confirmed at the release of exactly this
    // target invoice (QA D-57, the release rule) stays creditable.
    let recipients = match sqlx::query(
        r#"SELECT invoice_recipient_identity(advance.recipient_snapshot)
                      IS NOT DISTINCT FROM invoice_recipient_identity(target.recipient_snapshot)
                  OR COALESCE(
                      target.recipient_snapshot -> 'confirmations'
                          -> 'advance_recipient_mismatch' -> 'advance_invoice_numbers',
                      '[]'::jsonb
                  ) ? COALESCE(advance.invoice_number, '') AS same_recipient,
                  advance.recipient_snapshot ->> 'name' AS advance_recipient_name,
                  advance.payer_role AS advance_payer_role,
                  advance.invoice_number AS advance_invoice_number,
                  target.recipient_snapshot ->> 'name' AS target_recipient_name,
                  target.payer_role AS target_payer_role,
                  target.invoice_number AS target_invoice_number
           FROM invoices advance, invoices target
           WHERE advance.id = $1 AND target.id = $2"#,
    )
    .bind(body.advance_invoice_id)
    .bind(invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "compare prepayment recipients");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    let advance_recipient_name = recipients
        .try_get::<Option<String>, _>("advance_recipient_name")
        .unwrap_or_default();
    let target_recipient_name = recipients
        .try_get::<Option<String>, _>("target_recipient_name")
        .unwrap_or_default();
    let same_person = recipients
        .try_get::<Option<bool>, _>("same_recipient")
        .unwrap_or_default()
        .unwrap_or(false)
        || payer::advance_names_same_person(
            advance_recipient_name.as_deref(),
            recipients
                .try_get::<Option<String>, _>("advance_payer_role")
                .unwrap_or_default()
                .as_deref(),
            target_recipient_name.as_deref().unwrap_or_default(),
            recipients
                .try_get::<Option<String>, _>("target_payer_role")
                .unwrap_or_default()
                .as_deref(),
        );
    if !same_person {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "prepayment_other_person",
            "An advance can only be credited against an invoice of the same patient and the same invoice recipient",
            serde_json::json!({
                "advance_invoice_number": recipients
                    .try_get::<Option<String>, _>("advance_invoice_number")
                    .unwrap_or_default(),
                "advance_recipient_name": advance_recipient_name,
                "target_invoice_number": recipients
                    .try_get::<Option<String>, _>("target_invoice_number")
                    .unwrap_or_default(),
                "target_recipient_name": target_recipient_name,
            }),
        );
    }

    // Per VAT category: the amount must fit what the advance holds and what
    // this invoice bills in each category (money QA 2026-11-15, S1-1).
    let plan = match advance_rows::plan_allocation_detail(
        &mut transaction,
        body.advance_invoice_id,
        invoice_id,
        amount_gross,
    )
    .await
    {
        Ok(plan) => plan,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "plan prepayment allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };
    if let Some(plan) = plan.as_ref() {
        let fits: Decimal = plan.rows.iter().map(|row| row.gross).sum();
        if amount_gross > plan.available_gross || amount_gross > plan.target_open_gross {
            return err(
                StatusCode::CONFLICT,
                "Prepayment exceeds the available advance or invoice balance",
            );
        }
        if fits < amount_gross {
            return coded_err(
                StatusCode::CONFLICT,
                "prepayment_exceeds_vat_category",
                "Prepayment exceeds what the invoice bills in the advance's VAT categories",
                json!({ "max_amount_gross": decimal_to_string(fits) }),
            );
        }
    }
    let rows = plan.map(|plan| plan.rows);
    let result = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_prepayment_allocations (
                request_id, advance_invoice_id, target_invoice_id, amount_gross, created_by,
                vat_rows
           ) VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(body.advance_invoice_id)
    .bind(invoice_id)
    .bind(amount_gross)
    .bind(auth.user_id)
    .bind(rows.as_deref().map(advance_rows::rows_to_json))
    .fetch_one(&mut *transaction)
    .await;

    let allocation_id = match result {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(
                StatusCode::CONFLICT,
                "Prepayment exceeds the available advance or invoice balance",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "apply invoice prepayment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply prepayment",
            );
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO invoice_prepayment_allocation_requests (
                target_invoice_id, request_id, advance_invoice_id, amount_gross,
                allocation_id, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6)"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .bind(body.advance_invoice_id)
    .bind(amount_gross)
    .bind(allocation_id)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %body.request_id, "persist prepayment idempotency key");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }

    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "refresh invoice status after prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }

    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "apply_invoice_prepayment",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "advance_invoice_id": body.advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit apply_invoice_prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply prepayment",
        );
    }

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
                    &state,
                    invoice_id,
                    auth.user_id,
                    paid_at,
                )
                .await
            {
                tracing::error!(
                    invoice_id = %invoice_id,
                    allocation_id = %allocation_id,
                    status = %resp.status(),
                    "prepayment committed but reimbursed document follow-up failed"
                );
                state.audit_sender.try_send(audit::domain_event(
                    "prepayment_follow_up_failed",
                    Some(auth.user_id),
                    "invoice",
                    Some(invoice_id),
                    serde_json::json!({
                        "allocation_id": allocation_id,
                        "follow_up": "reimbursed_financial_documents",
                    }),
                ));
            }
        }
        Ok(_) => {}
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, allocation_id = %allocation_id, "load settlement for prepayment follow-up");
        }
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.prepayment_applied",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "advance_invoice_id": body.advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// 409 for an advance deducted on an issued final invoice.
pub(super) fn prepayment_locked_by_final() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "prepayment_locked_by_issued_final",
        "The advance is deducted on an issued final invoice; cancel the final invoice first",
        json!({}),
    )
}

pub(super) async fn release_invoice_prepayment<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, allocation_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let allocation = match sqlx::query(
        r#"SELECT allocation.advance_invoice_id, allocation.amount_gross,
                  target.patient_id,
                  target.invoice_type = 'final'
                      AND target.released_at IS NOT NULL
                      AND target.status <> 'cancelled' AS locked_by_final
           FROM invoice_prepayment_allocations allocation
           JOIN invoices target ON target.id = allocation.target_invoice_id
           WHERE allocation.id = $1
             AND allocation.target_invoice_id = $2"#,
    )
    .bind(allocation_id)
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Prepayment allocation not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, allocation_id = %allocation_id, "load prepayment allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release prepayment",
            );
        }
    };
    let patient_id = allocation
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    // The advance deducted on an issued final invoice is part of that
    // document (GoBD, § 14 Abs. 5 UStG): only its Storno releases it
    // (money QA 2026-11-15, S1-2). The database refuses it as well.
    if allocation
        .try_get::<Option<bool>, _>("locked_by_final")
        .unwrap_or_default()
        .unwrap_or(false)
    {
        return prepayment_locked_by_final();
    }
    let advance_invoice_id = allocation
        .try_get::<Uuid, _>("advance_invoice_id")
        .unwrap_or_default();
    let amount_gross = allocation
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin prepayment release transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release prepayment",
            );
        }
    };
    if let Err(error) = sqlx::query("SELECT set_config('gmed.accounting_actor_id', $1, true)")
        .bind(auth.user_id.to_string())
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(%error, "set prepayment release actor");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }
    let deleted = sqlx::query(
        r#"DELETE FROM invoice_prepayment_allocations
           WHERE id = $1
             AND target_invoice_id = $2"#,
    )
    .bind(allocation_id)
    .bind(invoice_id)
    .execute(&mut *transaction)
    .await;
    match deleted {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Prepayment allocation not found"),
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            return prepayment_locked_by_final();
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, allocation_id = %allocation_id, "delete prepayment allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release prepayment",
            );
        }
    }
    if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after prepayment release");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "release_invoice_prepayment",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "advance_invoice_id": advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await
    {
        tracing::error!(%error, "audit release_invoice_prepayment");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit prepayment release");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release prepayment",
        );
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.prepayment_released",
        invoice_id,
        serde_json::json!({
            "allocation_id": allocation_id,
            "advance_invoice_id": advance_invoice_id,
            "amount_gross": decimal_to_string(amount_gross),
            "patient_id": patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}
