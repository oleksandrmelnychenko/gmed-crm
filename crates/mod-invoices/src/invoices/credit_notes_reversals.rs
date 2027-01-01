use super::*;

/// A credit-note reversal written in a transaction that has not committed.
pub(super) struct ReversedCreditNote {
    pub(super) reversal_id: Uuid,
    pub(super) amount_gross: Decimal,
    pub(super) document: credit_note_pdf::IssuedCorrectionDocument,
}

/// Reverses a credit note (CNR-…, numbered, archived with its e-invoice,
/// audited) inside the caller's transaction. The caller commits, discards
/// the document when the commit fails and publishes the event.
#[allow(clippy::too_many_arguments)]
pub(super) async fn reverse_credit_note_tx<D: InvoicesDeps>(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    credit_note_id: Uuid,
    reason: &str,
    issued_on: NaiveDate,
    actor_id: Uuid,
    patient_id: Option<Uuid>,
    deps: &D,
) -> Result<ReversedCreditNote, axum::response::Response> {
    // The reversal is a numbered correction document as well (QA D2-09).
    release::ensure_issuer_tax_registration(transaction).await?;
    let row = match sqlx::query(
        r#"SELECT credit.amount_net, credit.amount_vat, credit.amount_gross,
                  credit.issued_on AS credit_issued_on,
                  credit.currency, credit.transaction_type, credit.portal_visible,
                  credit.credit_mode, credit.line_items AS credit_line_items,
                  credit.source_order_leistung_id,
                  invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency AS order_currency,
                  EXISTS (
                      SELECT 1 FROM invoice_credit_note_transactions reversal
                      WHERE reversal.reverses_transaction_id = credit.id
                        AND reversal.transaction_type = 'reversal'
                  ) AS already_reversed,
                  -- Lines this credit note gave back and another invoice billed
                  -- again: the reversal would bill them twice (R3-7). Read
                  -- from the quantities, not from which row is newer: a
                  -- clock that steps back between the credit note and the
                  -- new invoice made the reversal pass (QA 2026-11-16).
                  EXISTS (
                      SELECT 1
                      FROM invoice_order_line_allocations own
                      JOIN quotes quote ON quote.id = own.quote_id
                      CROSS JOIN LATERAL (
                          SELECT COALESCE(SUM(again.quantity), 0) AS quantity
                          FROM invoice_order_line_allocations again
                          JOIN invoices rebilling ON rebilling.id = again.invoice_id
                          WHERE again.quote_id = own.quote_id
                            AND again.quote_line_index = own.quote_line_index
                            AND again.invoice_id <> own.invoice_id
                            AND rebilling.status <> 'cancelled'
                            AND NOT invoice_quote_line_credited(
                                rebilling.id, again.quote_line_index)
                      ) rebilled
                      WHERE own.invoice_id = invoice.id
                        -- A final invoice may bill more than the quote line
                        -- (owner 2026-11-17): only billing again counts.
                        AND rebilled.quantity > 0
                        AND own.quantity + (
                            SELECT COALESCE(SUM(again.quantity), 0)
                            FROM invoice_order_line_allocations again
                            JOIN invoices rebilling ON rebilling.id = again.invoice_id
                            WHERE again.quote_id = own.quote_id
                              AND again.quote_line_index = own.quote_line_index
                              AND again.invoice_id <> own.invoice_id
                              AND rebilling.status <> 'cancelled'
                              AND NOT invoice_quote_line_credited(
                                  rebilling.id, again.quote_line_index)
                        ) > COALESCE(NULLIF(
                            quote.line_items -> own.quote_line_index ->> 'quantity', ''
                        )::NUMERIC, 0)
                  ) AS rebilled_since
           FROM invoice_credit_note_transactions credit
           JOIN invoices invoice ON invoice.id = credit.invoice_id
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE credit.id = $1 AND credit.invoice_id = $2
           FOR UPDATE OF credit, invoice"#,
    )
    .bind(credit_note_id)
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Err(err(StatusCode::NOT_FOUND, "Credit note not found")),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, credit_note_id = %credit_note_id, "lock credit note reversal");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    };
    if row.try_get::<bool, _>("rebilled_since").unwrap_or(false) {
        return Err(coded_err(
            StatusCode::CONFLICT,
            "credit_note_rebilled",
            "A later invoice bills these lines again; cancel or correct that invoice before reversing this credit note",
            json!({}),
        ));
    }
    if row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default()
        != "credit_note"
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Only a credit note can be reversed",
        ));
    }
    if row.try_get::<bool, _>("already_reversed").unwrap_or(true) {
        return Err(err(
            StatusCode::CONFLICT,
            "Credit note was already reversed",
        ));
    }
    // The credit note of a cancelled order service belongs to that
    // cancellation (owner decision 2026-09-29): reversing it alone would bill
    // a service that stays cancelled.
    if let Some(service_id) = row
        .try_get::<Option<Uuid>, _>("source_order_leistung_id")
        .unwrap_or_default()
    {
        return Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Conflict",
                "code": "credit_note_of_cancelled_order_service",
                "message": "This credit note belongs to the cancellation of an order service and cannot be reversed on its own",
                "order_leistung_id": service_id,
            })),
        )
            .into_response());
    }
    if issued_on
        < row
            .try_get::<NaiveDate, _>("credit_issued_on")
            .unwrap_or(issued_on)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal date cannot precede the credit-note date",
        ));
    }
    // If this credit note released supplier-receipt allocations back to the
    // Billing Builder pool, verify each supplier receipt is still open and
    // re-allocate the released amount so reversing the credit note cannot
    // cause double re-billing of the same receipt.
    let reversed_ext_allocations = match sqlx::query(
        r#"SELECT id, external_invoice_id,
                  COALESCE(reversed_released_gross, amount_gross) AS restore_gross
           FROM external_invoice_patient_invoice_allocations
           WHERE reversed_by_credit_note_id = $1
             AND patient_invoice_id = $2
           ORDER BY external_invoice_id, id"#,
    )
    .bind(credit_note_id)
    .bind(invoice_id)
    .fetch_all(&mut **transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(
                %error,
                invoice_id = %invoice_id,
                credit_note_id = %credit_note_id,
                "load supplier allocations released by credit note"
            );
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    };
    let mut supplier_restores: BTreeMap<Uuid, Decimal> = BTreeMap::new();
    for alloc_row in &reversed_ext_allocations {
        let external_id = alloc_row
            .try_get::<Uuid, _>("external_invoice_id")
            .unwrap_or_default();
        let restore_gross = alloc_row
            .try_get::<Decimal, _>("restore_gross")
            .unwrap_or(Decimal::ZERO);
        if restore_gross > Decimal::ZERO {
            *supplier_restores
                .entry(external_id)
                .or_insert(Decimal::ZERO) += restore_gross;
        }
    }
    if !supplier_restores.is_empty() {
        let external_ids: Vec<Uuid> = supplier_restores.keys().copied().collect();
        let locked_externals = match sqlx::query(
            r#"SELECT ei.id, ei.status,
                      COALESCE(bal.remaining_receivable_gross, 0) AS remaining_receivable_gross
               FROM external_invoices ei
               LEFT JOIN external_invoice_receivable_balances bal
                      ON bal.external_invoice_id = ei.id
               WHERE ei.id = ANY($1)
               ORDER BY ei.id
               FOR UPDATE OF ei"#,
        )
        .bind(&external_ids)
        .fetch_all(&mut **transaction)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(
                    %error,
                    invoice_id = %invoice_id,
                    credit_note_id = %credit_note_id,
                    "lock supplier receipts for credit-note reversal"
                );
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse credit note",
                ));
            }
        };
        let mut locked_by_id: std::collections::HashMap<Uuid, (String, Decimal)> =
            std::collections::HashMap::with_capacity(locked_externals.len());
        for ext_row in &locked_externals {
            let ext_id = ext_row.try_get::<Uuid, _>("id").unwrap_or_default();
            let status = ext_row.try_get::<String, _>("status").unwrap_or_default();
            let remaining = ext_row
                .try_get::<Decimal, _>("remaining_receivable_gross")
                .unwrap_or(Decimal::ZERO);
            locked_by_id.insert(ext_id, (status, remaining));
        }
        for (&ext_id, &restore_amount) in &supplier_restores {
            let ok = locked_by_id
                .get(&ext_id)
                .is_some_and(|(status, remaining)| {
                    status != "cancelled" && *remaining >= restore_amount
                });
            if !ok {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    "credit_note_external_invoice_rebilled",
                    "A supplier receipt released by this credit note was already re-billed, waived, or cancelled",
                    json!({ "external_invoice_id": ext_id }),
                ));
            }
        }
        for (&ext_id, &restore_amount) in &supplier_restores {
            if let Err(error) = sqlx::query(
                r#"INSERT INTO external_invoice_patient_invoice_allocations (
                       external_invoice_id, patient_invoice_id, amount_gross, created_by
                   ) VALUES ($1, $2, $3, $4)"#,
            )
            .bind(ext_id)
            .bind(invoice_id)
            .bind(restore_amount)
            .bind(actor_id)
            .execute(&mut **transaction)
            .await
            {
                tracing::error!(
                    %error,
                    invoice_id = %invoice_id,
                    external_invoice_id = %ext_id,
                    "restore supplier allocation on credit-note reversal"
                );
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    "credit_note_external_invoice_rebilled",
                    "A supplier receipt released by this credit note was already re-billed, waived, or cancelled",
                    json!({ "external_invoice_id": ext_id }),
                ));
            }
            if let Err(error) = audit::write_in_transaction(
                transaction,
                &audit::domain_event(
                    "restore_external_invoice_receivable_allocation",
                    Some(actor_id),
                    "external_invoice",
                    Some(ext_id),
                    json!({
                        "patient_invoice_id": invoice_id,
                        "credit_note_transaction_id": credit_note_id,
                        "amount_gross": decimal_to_string(restore_amount),
                        "automatic": true,
                        "trigger": "credit_note_reversal",
                    }),
                ),
            )
            .await
            {
                tracing::error!(%error, external_invoice_id = %ext_id, "audit restored supplier allocation");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse credit note",
                ));
            }
        }
    }
    // If this invoice bills F-C8 concierge services that were reopened by a
    // 100% credit note, lock them and refuse the reversal if any were
    // cancelled, waived, or re-billed (at sale price or via their receipt).
    match concierge_lines::conflicting_services_for_credit_note_reversal(transaction, invoice_id)
        .await
    {
        Ok(blocked) if blocked.is_empty() => {}
        Ok(blocked) => {
            return Err(coded_err(
                StatusCode::CONFLICT,
                concierge_lines::CREDIT_NOTE_CONCIERGE_REBILLED,
                "A concierge service released by this credit note was already re-billed, waived, or cancelled",
                json!({ "services_label": blocked.join(", ") }),
            ));
        }
        Err(error) => {
            tracing::error!(
                %error,
                invoice_id = %invoice_id,
                credit_note_id = %credit_note_id,
                "check concierge services for credit-note reversal"
            );
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    }
    let amount_net = row
        .try_get::<Decimal, _>("amount_net")
        .unwrap_or(Decimal::ZERO);
    let amount_vat = row
        .try_get::<Decimal, _>("amount_vat")
        .unwrap_or(Decimal::ZERO);
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let currency = row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let sequence = match release::next_correction_number(transaction, release::SERIES_CREDIT_NOTE)
        .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "allocate credit-note reversal number");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            ));
        }
    };
    let document_number = release::credit_note_number("CNR", issued_on, sequence);
    let reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_credit_note_transactions (
                invoice_id, transaction_type, reverses_transaction_id,
                document_number, reason, amount_net, amount_vat, amount_gross,
                currency, issued_on, portal_visible, created_by,
                credit_mode, line_items
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(credit_note_id)
    .bind(&document_number)
    .bind(reason)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(issued_on)
    .bind(row.try_get::<bool, _>("portal_visible").unwrap_or(false))
    .bind(actor_id)
    // The reversal mirrors the credited lines, so VAT per rate reverses too.
    // `credit_line_items` are the credit note's lines; the row also carries
    // the invoice's `line_items`, which must not end up on the reversal.
    .bind(
        row.try_get::<String, _>("credit_mode")
            .unwrap_or_else(|_| credit_notes::CREDIT_MODE_LEGACY.to_string()),
    )
    .bind(
        row.try_get::<Option<Value>, _>("credit_line_items")
            .unwrap_or_default(),
    )
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            let failure = match &e {
                sqlx::Error::Database(db_error) => credit_notes::classify_reversal_insert_error(
                    db_error.code().as_deref(),
                    db_error.constraint(),
                    db_error.message(),
                ),
                _ => credit_notes::ReversalInsertFailure::Unexpected,
            };
            return Err(match failure {
                credit_notes::ReversalInsertFailure::AlreadyReversed => {
                    err(StatusCode::CONFLICT, "Credit note was already reversed")
                }
                credit_notes::ReversalInsertFailure::BusinessRule(message) => {
                    tracing::warn!(error = %e, invoice_id = %invoice_id, credit_note_id = %credit_note_id, "credit-note reversal refused by an invoice rule");
                    err(StatusCode::UNPROCESSABLE_ENTITY, &message)
                }
                credit_notes::ReversalInsertFailure::Unexpected => {
                    tracing::error!(error = %e, invoice_id = %invoice_id, credit_note_id = %credit_note_id, "insert credit-note reversal");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to reverse credit note",
                    )
                }
            });
        }
    };
    if let Err(e) = recompute_invoice_settlement_status(transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after credit-note reversal");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        ));
    }
    // If reversing this credit note brings the invoice back below 100%
    // credited, restore any F-C8 concierge services it bills from `ready`
    // back to `billed` (mirroring `store_credit_note_tx` on full credit).
    let still_fully_credited: bool = sqlx::query_scalar(
        "SELECT total_gross > 0 AND COALESCE(credited_amount, 0) >= total_gross
         FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "check full credit after credit-note reversal");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        )
    })?
    .unwrap_or(false);
    if !still_fully_credited
        && let Err(e) = concierge_lines::mark_billed(transaction, invoice_id, actor_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "restore concierge services after credit-note reversal");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        ));
    }
    let mut document = match credit_note_pdf::store_issued_credit_note(
        transaction,
        invoice_id,
        reversal_id,
        actor_id,
        deps,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let audited = write_invoice_audit_tx(
        transaction,
        actor_id,
        "credit_note_reversed",
        invoice_id,
        serde_json::json!({
            "credit_note_transaction_id": credit_note_id,
            "reversal_transaction_id": reversal_id,
            "document_number": document_number,
            "document_sha256": document.sha256,
            "amount_gross": decimal_to_string(amount_gross),
            "currency": currency,
            "reason": reason,
            "patient_id": patient_id,
        }),
    )
    .await;
    if let Err(e) = audited {
        if let Some(blob) = document.blob.take() {
            blob.discard(deps).await;
        }
        tracing::error!(error = %e, invoice_id = %invoice_id, "audit credit-note reversal");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        ));
    }
    Ok(ReversedCreditNote {
        reversal_id,
        amount_gross,
        document,
    })
}

pub(super) async fn reverse_invoice_credit_note<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, credit_note_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<ReverseInvoiceCreditNoteRequest>,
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
        Some(value) if value.chars().count() <= 1000 => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Reversal reason is required",
            );
        }
    };
    let issued_on = match parse_optional_date(body.issued_on.as_deref()) {
        Ok(Some(value)) if value <= gmed_doc_engine::app_time::today() => value,
        Ok(None) => gmed_doc_engine::app_time::today(),
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid reversal date"),
    };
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
            tracing::error!(error = %e, invoice_id = %invoice_id, "load credit-note reversal access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin credit-note reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    };
    // A credit note on a final that moved released advance money onto it
    // (QA3 B S1-2): its reversal restores the set-off as it was (B S1-3) —
    // the transfers and the advance credit notes it issued are reversed, and
    // the advances are deducted again.
    let final_credit_time = match sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"SELECT credit.created_at
           FROM invoice_credit_note_transactions credit
           JOIN invoices invoice ON invoice.id = credit.invoice_id
           WHERE credit.id = $1 AND credit.invoice_id = $2
             AND invoice.invoice_type = 'final'
             AND credit.transaction_type = 'credit_note'"#,
    )
    .bind(credit_note_id)
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load credit note of a final");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    };
    if let Some(created_at) = final_credit_time
        && let Err(response) = advance_settlement::reverse_release_transfers_tx(
            &mut transaction,
            invoice_id,
            &reason,
            auth.user_id,
            Some(created_at),
        )
        .await
    {
        return response;
    }
    let reversed = match reverse_credit_note_tx(
        &mut transaction,
        invoice_id,
        credit_note_id,
        &reason,
        issued_on,
        auth.user_id,
        patient_id,
        &deps,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (reversal_id, amount_gross, mut document) = (
        reversed.reversal_id,
        reversed.amount_gross,
        reversed.document,
    );
    let mut reversed_advance_credits = Vec::new();
    if let Some(created_at) = final_credit_time {
        match advance_settlement::reverse_release_credit_notes_tx(
            &mut transaction,
            invoice_id,
            &reason,
            auth.user_id,
            Some(created_at),
            &deps,
        )
        .await
        {
            Ok(value) => reversed_advance_credits = value,
            Err(response) => {
                if let Some(blob) = document.blob.take() {
                    blob.discard(&deps).await;
                }
                return response;
            }
        }
        let reapplied = advance_application::apply_available_advances_tx(
            &mut transaction,
            invoice_id,
            auth.user_id,
        )
        .await;
        let recomputed = match reapplied {
            Ok(_) => recompute_invoice_settlement_status(&mut transaction, invoice_id).await,
            Err(error) => Err(error),
        };
        if let Err(e) = recomputed {
            tracing::error!(error = %e, invoice_id = %invoice_id, "re-apply advances after a credit-note reversal");
            if let Some(blob) = document.blob.take() {
                blob.discard(&deps).await;
            }
            for credit in &mut reversed_advance_credits {
                credit.discard_document(&deps).await;
            }
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse credit note",
            );
        }
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit credit-note reversal");
        if let Some(blob) = document.blob {
            blob.discard(&deps).await;
        }
        for credit in &mut reversed_advance_credits {
            credit.discard_document(&deps).await;
        }
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse credit note",
        );
    }
    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.credit_note_reversed",
        invoice_id,
        serde_json::json!({
            "credit_note_transaction_id": credit_note_id,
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
