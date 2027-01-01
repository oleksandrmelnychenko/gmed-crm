use super::*;

pub(super) async fn update_invoice_status<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<UpdateInvoiceStatusRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if !is_valid_invoice_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice status");
    }
    let current = match sqlx::query(
        r#"SELECT invoice.patient_id, invoice.invoice_type, invoice.status, invoice.order_id,
                  invoice.released_at IS NOT NULL AS released,
                  COALESCE((
                      SELECT SUM(
                          CASE
                              WHEN payment.transaction_type = 'payment' THEN payment.amount_gross
                              ELSE -payment.amount_gross
                          END
                      )
                      FROM invoice_payment_transactions payment
                      WHERE payment.invoice_id = invoice.id
                  ), 0) - COALESCE((
                      SELECT SUM(
                          CASE
                              WHEN refund.transaction_type = 'refund' THEN refund.amount_gross
                              ELSE -refund.amount_gross
                          END
                      )
                      FROM invoice_refund_transactions refund
                      WHERE refund.invoice_id = invoice.id
                  ), 0) AS journal_paid_amount
           FROM invoices invoice
           WHERE invoice.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice update context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };

    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }
    if body
        .line_items
        .as_ref()
        .is_some_and(|lines| !lines.is_null())
    {
        return if current.try_get::<bool, _>("released").unwrap_or(false) {
            err(
                StatusCode::CONFLICT,
                "The lines of a released invoice cannot change; issue a credit note",
            )
        } else {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The lines of a draft change in the draft editor",
            )
        };
    }

    let due_date = match parse_optional_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let existing_paid_amount = current
        .try_get::<Decimal, _>("journal_paid_amount")
        .unwrap_or(Decimal::ZERO);
    let requested_paid_amount = match body.paid_amount.as_ref() {
        Some(value) => match value.parse_decimal() {
            Some(value) if value >= existing_paid_amount => Some(value.round_cents()),
            Some(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Recorded payments can only be reduced through reversals",
                );
            }
            None => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid paid_amount"),
        },
        None => None,
    };
    let current_status = current.try_get::<String, _>("status").unwrap_or_default();
    if body.paid_amount.is_none()
        && matches!(body.status.as_str(), "paid" | "partially_paid")
        && body.status != current_status
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment status is derived from payment transactions and prepayments",
        );
    }
    let requested_status = body.status.clone();
    // Advance money the release of a final moved onto it is given back by
    // its Storno (verify2-A S2-3): it is no payment the patient made here.
    let release_rest_paid = if requested_status == "cancelled" {
        match state.db.acquire().await {
            Ok(mut conn) => {
                match advance_settlement::release_rest_transfers_gross(&mut conn, invoice_id).await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "load release rest transfers");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                }
            }
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load release rest transfers");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
    } else {
        Decimal::ZERO
    };
    if requested_status == "cancelled"
        && requested_paid_amount.unwrap_or(existing_paid_amount) - release_rest_paid > Decimal::ZERO
    {
        return err(
            StatusCode::CONFLICT,
            "Recorded payments must be reversed before cancellation",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice status transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    // The order's advance lock before the invoice row, as the payment of an
    // advance takes it (C-S2-2): the release of a final invoice and that
    // payment never miss each other's money and never deadlock.
    if let Some(order_id) = current
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
        && let Err(e) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "lock order advances for status");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        );
    }

    let locked_invoice = match sqlx::query(
        r#"SELECT invoice.status, invoice.invoice_type, invoice.due_date, invoice.notes,
                  invoice.invoice_number, invoice.released_at IS NOT NULL AS released,
                  invoice.prepayment_applied_amount, invoice.credited_amount,
                  invoice.invoice_scope = 'counterparty' AS counterparty, invoice.total_gross,
                  COALESCE((
                      SELECT SUM(
                          CASE WHEN payment.transaction_type = 'payment'
                               THEN payment.amount_gross ELSE -payment.amount_gross END
                      )
                      FROM invoice_payment_transactions payment
                      WHERE payment.invoice_id = invoice.id
                  ), 0) - COALESCE((
                      SELECT SUM(
                          CASE WHEN refund.transaction_type = 'refund'
                               THEN refund.amount_gross ELSE -refund.amount_gross END
                      )
                      FROM invoice_refund_transactions refund
                      WHERE refund.invoice_id = invoice.id
                  ), 0) AS journal_paid_amount
           FROM invoices invoice
           WHERE invoice.id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice status update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    let locked_status = locked_invoice
        .try_get::<String, _>("status")
        .unwrap_or_default();
    let locked_invoice_type = locked_invoice
        .try_get::<String, _>("invoice_type")
        .unwrap_or_default();
    let locked_paid_amount = locked_invoice
        .try_get::<Decimal, _>("journal_paid_amount")
        .unwrap_or(Decimal::ZERO);
    let locked_prepayment_amount = locked_invoice
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO);
    let locked_credited_amount = locked_invoice
        .try_get::<Decimal, _>("credited_amount")
        .unwrap_or(Decimal::ZERO);
    let locked_due_date = locked_invoice
        .try_get::<Option<NaiveDate>, _>("due_date")
        .unwrap_or_default();
    let locked_invoice_number = locked_invoice
        .try_get::<Option<String>, _>("invoice_number")
        .unwrap_or_default();
    let locked_released = locked_invoice
        .try_get::<bool, _>("released")
        .unwrap_or(false);
    let locked_notes = locked_invoice
        .try_get::<Option<String>, _>("notes")
        .unwrap_or_default();
    let locked_counterparty = locked_invoice
        .try_get::<bool, _>("counterparty")
        .unwrap_or(false);
    let locked_total_gross = locked_invoice
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    // Cancelling a released invoice issues its cancellation document
    // (Stornorechnung); a draft cancelled before release gets none. The
    // document prints why: like every other reversal it needs a reason of 3
    // to 1000 characters, checked before anything is written (QA T4-14); the
    // invoice's own remark is no «Grund» (QA 2026-10-31).
    let cancelling_released =
        requested_status == "cancelled" && locked_status != "cancelled" && locked_released;
    let storno_reason = if cancelling_released {
        match dunning_blocks::normalize_block_reason(body.reason.as_deref()) {
            Some(reason) => Some(reason),
            None => {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    STORNO_REASON_REQUIRED,
                    "A reason of 3 to 1000 characters is required to cancel a released invoice",
                    json!({}),
                );
            }
        }
    } else {
        None
    };
    // The Storno of a released final first gives back the advance money its
    // release moved onto it (verify2-A S2-3); real payments still block.
    let mut locked_paid_amount = locked_paid_amount;
    let mut storno_reversed_transfers: Vec<Value> = Vec::new();
    let reverses_release_rests = requested_status == "cancelled"
        && locked_status != "cancelled"
        && locked_released
        && locked_invoice_type == "final"
        && release_rest_paid > Decimal::ZERO;
    if reverses_release_rests {
        let reason = format!(
            "Stornierung der Rechnung {}",
            locked_invoice_number.clone().unwrap_or_default()
        );
        storno_reversed_transfers = match advance_settlement::reverse_release_transfers_tx(
            &mut transaction,
            invoice_id,
            &reason,
            auth.user_id,
            None,
        )
        .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        locked_paid_amount = match sqlx::query_scalar::<_, Decimal>(
            r#"SELECT COALESCE((
                       SELECT SUM(CASE WHEN payment.transaction_type = 'payment'
                                       THEN payment.amount_gross ELSE -payment.amount_gross END)
                       FROM invoice_payment_transactions payment
                       WHERE payment.invoice_id = $1
                   ), 0) - COALESCE((
                       SELECT SUM(CASE WHEN refund.transaction_type = 'refund'
                                       THEN refund.amount_gross ELSE -refund.amount_gross END)
                       FROM invoice_refund_transactions refund
                       WHERE refund.invoice_id = $1
                   ), 0)"#,
        )
        .bind(invoice_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "reload paid amount after release transfers");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        };
    }
    if locked_status == "cancelled" && requested_status != "cancelled" {
        return err(
            StatusCode::CONFLICT,
            "Cancelled invoices cannot be reactivated",
        );
    }
    // The cancellation document is final: a second request, with or without a
    // reason, changes nothing and must not read as done (QA 2026-11-01).
    if locked_status == "cancelled" {
        return err(StatusCode::CONFLICT, "The invoice is already cancelled");
    }
    // A draft becomes an invoice only by being released (sent).
    if locked_status == "draft"
        && !matches!(requested_status.as_str(), "draft" | "sent" | "cancelled")
    {
        return err(
            StatusCode::CONFLICT,
            "A draft invoice must be released before it can be settled",
        );
    }
    let settles_through_payment = requested_paid_amount.is_some()
        || matches!(requested_status.as_str(), "paid" | "partially_paid");
    // The Storno of an issued final invoice releases the advances deducted
    // on it (they cannot be released alone, money QA 2026-11-15 S1-2); a
    // final settled by advances alone may therefore be cancelled from
    // `paid`. Cash and credit notes still have to be reversed first.
    let storno_releases_advances = requested_status == "cancelled"
        && locked_invoice_type == "final"
        && locked_released
        && (locked_prepayment_amount > Decimal::ZERO || reverses_release_rests);
    if !settles_through_payment
        && !is_valid_invoice_status_transition(&locked_status, &requested_status)
        && !(storno_releases_advances && locked_status == "paid")
    {
        return err(
            StatusCode::CONFLICT,
            "Invoice status cannot move from the current status to the requested one",
        );
    }
    if requested_status == "draft" && (locked_status != "draft" || locked_released) {
        return err(
            StatusCode::CONFLICT,
            "A released invoice cannot return to draft; cancel it and issue a new invoice",
        );
    }
    // The due date is part of the issued invoice; a dunning letter sets a new
    // payment deadline instead. Released invoices without one may get it.
    if locked_released
        && locked_due_date.is_some()
        && due_date.is_some()
        && due_date != locked_due_date
    {
        return err(
            StatusCode::CONFLICT,
            "The due date of a released invoice cannot change; a payment reminder sets a new deadline",
        );
    }
    // The printed remark is part of the issued document (§ 14 UStG, GoBD,
    // QA 2026-10-31); the same text, e.g. a form's prefill, is no change.
    if locked_released && changes_released_notes(body.notes.as_deref(), locked_notes.as_deref()) {
        return err(
            StatusCode::CONFLICT,
            "The remark of a released invoice cannot change; cancel the invoice and issue a new one",
        );
    }
    let releasing = locked_status == "draft" && requested_status == "sent";
    // An overdue invoice goes back to `sent` only under a dunning block
    // (Mahnsperre) with its reason; otherwise the hourly scheduler would mark
    // it overdue again at once. The printed remark is no reason (QA 2026-10-31).
    let unblocking_overdue =
        locked_status == "overdue" && requested_status == "sent" && !settles_through_payment;
    let block_reason = if unblocking_overdue {
        match dunning_blocks::normalize_block_reason(body.reason.as_deref()) {
            Some(reason) => Some(reason),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "A reason of 3 to 1000 characters is required to move an overdue invoice back to sent; it blocks automatic dunning",
                );
            }
        }
    } else {
        None
    };
    // The cancellation document names the issuer like the invoice (QA D2-09).
    if cancelling_released
        && let Err(response) = release::ensure_issuer_tax_registration(&mut transaction).await
    {
        return response;
    }
    let invoice_date = invoice_document_date(Utc::now());
    if locked_released && due_date.is_some_and(|value| Some(value) != locked_due_date) {
        return err(
            StatusCode::CONFLICT,
            "Due date cannot be changed after the invoice is released",
        );
    }
    let release_due_date = if releasing {
        let payment_term_days =
            match release::load_invoice_payment_term_days(&mut transaction).await {
                Ok(days) => days,
                Err(error) => {
                    tracing::error!(%error, %invoice_id, "load invoice payment term");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            };
        match release::release_due_date(invoice_date, due_date, locked_due_date, payment_term_days)
        {
            Ok(value) => Some(value),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    } else {
        None
    };
    if requested_status == "overdue" && locked_status != "overdue" {
        let effective_due_date = due_date.or(locked_invoice
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default());
        if effective_due_date.is_some_and(|value| value >= gmed_doc_engine::app_time::today()) {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice is not past its due date",
            );
        }
    }
    if let Some(requested_paid_amount) = requested_paid_amount
        && requested_paid_amount < locked_paid_amount
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Recorded payments can only be reduced through reversals",
        );
    }
    if requested_status == "cancelled"
        && (requested_paid_amount.unwrap_or(locked_paid_amount) > Decimal::ZERO
            || (locked_prepayment_amount > Decimal::ZERO && !storno_releases_advances)
            || locked_credited_amount > Decimal::ZERO)
    {
        return err(
            StatusCode::CONFLICT,
            "Payments, prepayments and credit notes must be reversed or released before cancellation",
        );
    }

    // A repeated request (double click, parallel issue calls) waits for the
    // row lock above and then finds nothing to change: it answers with the
    // invoice as it is and writes no second audit row (QA 2026-11-15, A-6).
    let changes_notes = !locked_released
        && body
            .notes
            .as_deref()
            .is_some_and(|notes| Some(notes) != locked_notes.as_deref());
    if requested_status == locked_status
        && requested_paid_amount.is_none_or(|amount| amount == locked_paid_amount)
        && due_date.is_none_or(|value| Some(value) == locked_due_date)
        && !changes_notes
    {
        // A reason explains a status change; sent with the status the
        // invoice already has, nothing would be done and a 200 read as done
        // (QA 2026-11-19, S2-2: a Storno form reset by a reload).
        if body
            .reason
            .as_deref()
            .is_some_and(|reason| !reason.trim().is_empty())
        {
            return coded_err(
                StatusCode::CONFLICT,
                "invoice_status_unchanged",
                "The invoice already has this status; nothing was changed",
                json!({ "status": locked_status }),
            );
        }
        drop(transaction);
        return match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
            Ok(Some(invoice)) => Json(invoice).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }

    let legacy_payment_transaction_id = if let Some(requested_paid_amount) = requested_paid_amount
        && requested_paid_amount > existing_paid_amount
    {
        match Box::pin(record_legacy_status_payment_tx(
            &mut transaction,
            invoice_id,
            patient_id,
            auth.user_id,
            existing_paid_amount,
            requested_paid_amount,
        ))
        .await
        {
            Ok(payment_id) => Some(payment_id),
            Err(response) => return response,
        }
    } else {
        None
    };

    if requested_status == "cancelled" && locked_invoice_type == "advance" {
        let allocation_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM invoice_prepayment_allocations
                WHERE advance_invoice_id = $1
            )",
        )
        .bind(invoice_id)
        .fetch_one(&mut *transaction)
        .await
        .unwrap_or(true);
        if allocation_exists {
            return err(
                StatusCode::CONFLICT,
                "Applied advance payment must be released before cancellation",
            );
        }
    }

    if requested_status == "cancelled"
        && let Err(error) = sqlx::query(
            "SELECT set_config('gmed.accounting_actor_id', $1, true),
                    set_config('gmed.prepayment_release_context', 'storno', true)",
        )
        .bind(auth.user_id.to_string())
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(%error, "set cancelled invoice allocation release actor");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release invoice prepayment",
        );
    }
    // The cancellation document states the advances the final deducted (the
    // Storno releases them), read before they are released (QA 2026-11-16
    // S2-3).
    let storno_deducted_advances = if cancelling_released
        && locked_prepayment_amount > Decimal::ZERO
    {
        match document::load_deducted_advances(&mut transaction, invoice_id).await {
            Ok(advances) => advances,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load advances deducted on the cancelled invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to release invoice prepayment",
                );
            }
        }
    } else {
        Vec::new()
    };
    if requested_status == "cancelled"
        && let Err(e) =
            sqlx::query("DELETE FROM invoice_prepayment_allocations WHERE target_invoice_id = $1")
                .bind(invoice_id)
                .execute(&mut *transaction)
                .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "release invoice prepayment allocations");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release invoice prepayment",
        );
    }

    // The issuer's own tax registration (§ 14 Abs. 4 Nr. 2 UStG) must be on
    // the invoice; a released invoice is immutable, so it is never numbered
    // without it.
    if releasing
        && let Err(response) = Box::pin(validate_draft_release_tx(
            &state,
            &mut transaction,
            invoice_id,
            &locked_invoice_type,
            locked_counterparty,
            locked_total_gross,
        ))
        .await
    {
        return response;
    }

    // The recipient is checked and frozen with the release (§ 14 Abs. 4
    // UStG, GoBD): full postal address, minor patient, contracting party,
    // advances of another recipient.
    let release_recipient = if releasing {
        match payer::release_recipient_snapshot(
            &mut transaction,
            invoice_id,
            body.confirmations,
            auth.user_id,
            &deps,
        )
        .await
        {
            Ok(snapshot) => Some(snapshot),
            Err(block) => return block.into_response(invoice_id),
        }
    } else {
        None
    };

    // The number is taken last, right before the release is written, so the
    // counter row stays locked only briefly. Drafts numbered before numbers
    // moved to release keep theirs.
    let release_number = if releasing && locked_invoice_number.is_none() {
        match release::next_invoice_number(&mut transaction, invoice_date).await {
            Ok(number) => Some(number),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "assign invoice number");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
        }
    } else {
        None
    };

    match sqlx::query(
        // A draft is not issued yet: the invoice date is the day it is
        // released, not the day the draft was prepared, and it is numbered
        // then.
        r#"UPDATE invoices
           SET status = $2,
               issued_at = CASE
                   WHEN status = 'draft' AND $2 = 'sent' THEN now()
                   ELSE issued_at
               END,
               released_at = CASE
                   WHEN status = 'draft' AND $2 = 'sent' THEN now()
                   ELSE released_at
               END,
               invoice_number = COALESCE(invoice_number, $5),
               due_date = COALESCE($3, due_date),
               notes = COALESCE($4, notes),
               recipient_snapshot = COALESCE(recipient_snapshot, $6)
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(requested_status.clone())
    .bind(release_due_date.or(due_date))
    .bind(body.notes.clone().filter(|_| !locked_released))
    .bind(release_number.clone())
    .bind(release_recipient.clone())
    .execute(&mut *transaction)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            if let Err(response) = Box::pin(sync_invoice_status_services_tx(
                &mut transaction,
                invoice_id,
                auth.user_id,
                &requested_status,
                &locked_invoice_type,
                releasing,
                &deps,
            ))
            .await
            {
                return response;
            }

            let dunning_block_id = match &block_reason {
                Some(reason) => {
                    match dunning_blocks::set_block_tx(
                        &mut transaction,
                        invoice_id,
                        reason,
                        auth.user_id,
                    )
                    .await
                    {
                        Ok(value) => value,
                        Err(e) => {
                            tracing::error!(error = %e, invoice_id = %invoice_id, "set dunning block for overdue invoice");
                            return err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to update invoice",
                            );
                        }
                    }
                }
                None => None,
            };

            if let Err(e) = recompute_invoice_settlement_status(&mut transaction, invoice_id).await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after status update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            let legacy_applied_advances = if legacy_payment_transaction_id.is_some()
                && locked_invoice_type == "advance"
            {
                match apply_advances_to_open_final_invoices(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(applied) => applied,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "apply legacy advance payment to open final invoices");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                }
            } else {
                Vec::new()
            };

            // With the final cancelled and its deductions released, the
            // Storno reverses the credit notes its release issued on its
            // advances (unpaid rest, unused rest): each advance asks again
            // for what it asked before the final (verify2-A S2-3).
            let mut storno_reversed_credits =
                if cancelling_released && locked_invoice_type == "final" {
                    match advance_settlement::reverse_release_credit_notes_tx(
                        &mut transaction,
                        invoice_id,
                        &format!(
                            "Stornierung der Schlussrechnung {}",
                            locked_invoice_number.clone().unwrap_or_default()
                        ),
                        auth.user_id,
                        None,
                        &deps,
                    )
                    .await
                    {
                        Ok(value) => value,
                        Err(response) => return response,
                    }
                } else {
                    Vec::new()
                };

            let issued_storno = match &storno_reason {
                Some(reason) => {
                    match storno::issue_storno_tx(
                        &mut transaction,
                        invoice_id,
                        reason,
                        &storno_deducted_advances,
                        auth.user_id,
                    )
                    .await
                    {
                        Ok(value) => Some(value),
                        Err(e) => {
                            tracing::error!(error = %e, invoice_id = %invoice_id, "issue cancellation document");
                            return err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to issue the cancellation document",
                            );
                        }
                    }
                }
                None => None,
            };
            let storno_document = match &issued_storno {
                Some(_) => match credit_note_pdf::store_issued_storno(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                    &deps,
                )
                .await
                {
                    Ok(value) => Some(value),
                    Err(resp) => return resp,
                },
                None => None,
            };

            // Releasing the final invoice credits the order's paid advances.
            let applied_advances = if locked_status == "draft"
                && requested_status == "sent"
                && locked_invoice_type == "final"
            {
                match advance_application::apply_available_advances_tx(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(applied) => applied,
                    Err(e) => {
                        tracing::error!(error = %e, invoice_id = %invoice_id, "apply advances to released final invoice");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update invoice",
                        );
                    }
                }
            } else {
                Vec::new()
            };
            if !applied_advances.is_empty()
                && let Err(e) =
                    recompute_invoice_settlement_status(&mut transaction, invoice_id).await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after applying advances");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            // The final invoice bills the whole service and deducts the advance
            // money received: what its advances asked for beyond that is closed
            // by a credit note on each advance, so nothing is asked twice
            // (QA D-56).
            let mut advance_credit_notes = if locked_status == "draft"
                && requested_status == "sent"
                && locked_invoice_type == "final"
            {
                match advance_settlement::close_settled_advances_tx(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                    &deps,
                )
                .await
                {
                    Ok(value) => value,
                    Err(response) => return response,
                }
            } else {
                Vec::new()
            };
            // Paid advance money no VAT category of the final takes is
            // corrected on the advance and set off as a payment (owner
            // 2026-11-17, verify2-A S2-1): one amount to pay.
            let mut release_rests = if locked_status == "draft"
                && requested_status == "sent"
                && locked_invoice_type == "final"
            {
                match advance_settlement::apply_advance_rests_tx(
                    &mut transaction,
                    invoice_id,
                    auth.user_id,
                    None,
                    &deps,
                )
                .await
                {
                    Ok(value) => value,
                    Err(response) => {
                        for credit in &mut advance_credit_notes {
                            credit.discard_document(&deps).await;
                        }
                        return response;
                    }
                }
            } else {
                advance_settlement::ReleaseRests::default()
            };
            advance_credit_notes.append(&mut release_rests.credit_notes);

            // Money that arrived before the invoice (owner 2026-11-17): the
            // release records it with its receipt day, after the advances it
            // credits and before the issued document is rendered.
            let received_payment = if releasing {
                match record_received_payment_at_release(
                    &mut transaction,
                    invoice_id,
                    body.confirm_overpayment,
                    auth.user_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(response) => {
                        for credit in &mut advance_credit_notes {
                            credit.discard_document(&deps).await;
                        }
                        return response;
                    }
                }
            } else {
                None
            };

            let settlement = match sqlx::query(
                r#"SELECT status, paid_amount, prepayment_applied_amount, paid_at
                   FROM invoices
                   WHERE id = $1"#,
            )
            .bind(invoice_id)
            .fetch_one(&mut *transaction)
            .await
            {
                Ok(row) => row,
                Err(e) => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load recomputed invoice settlement");
                    for credit in &mut advance_credit_notes {
                        credit.discard_document(&deps).await;
                    }
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update invoice",
                    );
                }
            };
            let effective_status = settlement
                .try_get::<String, _>("status")
                .unwrap_or(requested_status);
            let effective_paid_amount = settlement
                .try_get::<Decimal, _>("paid_amount")
                .unwrap_or(Decimal::ZERO);
            let effective_prepayment_amount = settlement
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO);
            let paid_at = settlement
                .try_get::<Option<DateTime<Utc>>, _>("paid_at")
                .unwrap_or_default();

            // GoBD: the issued document is rendered once, inside the release,
            // and kept; downloads serve this copy from now on. Anything the
            // release changes above (number, dates, credited advances) is in it.
            let stored_blob = if releasing {
                match stored_documents::store_invoice_pdf(
                    &mut transaction,
                    invoice_id,
                    stored_documents::TRIGGER_RELEASE,
                    Some(auth.user_id),
                    state.mail_config.console_url.as_deref(),
                    &deps,
                )
                .await
                {
                    Ok((_, _, blob)) => blob,
                    Err(resp) => {
                        for credit in &mut advance_credit_notes {
                            credit.discard_document(&deps).await;
                        }
                        return resp;
                    }
                }
            } else {
                None
            };
            let stored_sha256 = stored_blob.as_ref().map(|blob| blob.sha256.clone());
            let released_number = if releasing {
                release_number.clone().or(locked_invoice_number.clone())
            } else {
                None
            };
            let storno_blob = storno_document.and_then(|document| {
                document
                    .blob
                    .map(|blob| (blob, document.file_name, document.sha256))
            });
            let audited = async {
                write_invoice_audit_tx(
                    &mut transaction,
                    auth.user_id,
                    "update_invoice_status",
                    invoice_id,
                    serde_json::json!({
                        "from_status": locked_status,
                        "status": effective_status.clone(),
                        "paid_amount": decimal_to_string(effective_paid_amount),
                        "prepayment_applied_amount": decimal_to_string(effective_prepayment_amount),
                        "legacy_payment_transaction_id": legacy_payment_transaction_id,
                        "due_date": release_due_date.or(due_date).map(|value| value.to_string()),
                        "released": releasing,
                        "invoice_number": released_number,
                        "stored_document_sha256": stored_sha256,
                        "payment_received_transaction_id": received_payment
                            .as_ref()
                            .map(|payment| payment.payment_id),
                        "dunning_block_id": dunning_block_id,
                        "dunning_block_reason": block_reason,
                        "storno_document_id": issued_storno.as_ref().map(|storno| storno.id),
                        "storno_document_number": issued_storno.as_ref().map(|storno| storno.document_number.clone()),
                        "storno_issued_on": issued_storno.as_ref().map(|storno| storno.issued_on.to_string()),
                        "storno_reason": storno_reason,
                        "storno_amount_gross": issued_storno.as_ref().map(|storno| decimal_to_string(storno.amount_gross)),
                        "storno_document_sha256": storno_blob.as_ref().map(|(_, _, sha)| sha.clone()),
                        "advance_credit_notes": advance_credit_notes
                            .iter()
                            .map(IssuedCreditNote::summary_json)
                            .collect::<Vec<_>>(),
                        "advance_rest_transfers": release_rests.audit_json()["advance_rest_transfers"].clone(),
                        "storno_reversed_advance_rest_transfers": storno_reversed_transfers.clone(),
                        "storno_reversed_advance_credit_notes": storno_reversed_credits
                            .iter()
                            .map(advance_settlement::ReversedReleaseCredit::audit_json)
                            .collect::<Vec<_>>(),
                    }),
                )
                .await?;
                advance_application::audit_applied_advances_tx(
                    &mut transaction,
                    auth.user_id,
                    "final_invoice_released",
                    &applied_advances,
                )
                .await?;
                advance_application::audit_applied_advances_tx(
                    &mut transaction,
                    auth.user_id,
                    "advance_paid",
                    &legacy_applied_advances,
                )
                .await
            }
            .await;
            let committed = match audited {
                Ok(()) => transaction.commit().await,
                Err(error) => Err(error),
            };
            if let Err(e) = committed {
                tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice status update");
                if let Some(blob) = stored_blob {
                    blob.discard(&deps).await;
                }
                if let Some((blob, _, _)) = storno_blob {
                    blob.discard(&deps).await;
                }
                for credit in &mut advance_credit_notes {
                    credit.discard_document(&deps).await;
                }
                for credit in &mut storno_reversed_credits {
                    credit.discard_document(&deps).await;
                }
                if let Some(response) =
                    gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                        &e,
                    )
                {
                    return response;
                }
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                );
            }
            Box::pin(publish_invoice_status_events(
                &state,
                &auth,
                StatusUpdatePublishContext {
                    invoice_id,
                    patient_id,
                    effective_status: &effective_status,
                    effective_paid_amount,
                    effective_due_date: release_due_date.or(due_date),
                    paid_at,
                    releasing,
                    applied_advances: &applied_advances,
                    legacy_applied_advances: &legacy_applied_advances,
                    advance_credit_notes: &advance_credit_notes,
                    release_rests: &release_rests,
                    storno_reversed_transfers: &storno_reversed_transfers,
                    storno_reversed_credits: &storno_reversed_credits,
                    received_payment: received_payment.as_ref(),
                },
            ))
            .await;

            match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
                Ok(Some(invoice)) => Json(invoice).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "update invoice status");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            )
        }
    }
}
