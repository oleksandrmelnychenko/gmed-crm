use super::*;

/// Staff-only internal note of an invoice (`POST /invoices/{id}/internal-note`).
/// Not part of the issued document, so it is editable in every status,
/// including released and cancelled invoices; the old and new text are
/// audited in the same transaction. Who prepares or settles invoices (CEO,
/// Billing, patient managers) may write it.
pub(super) async fn update_invoice_internal_note<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<UpdateInvoiceInternalNoteRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) && !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let internal_note = match normalize_internal_note(body.internal_note.as_deref()) {
        Ok(value) => value,
        Err(_) => return internal_note_too_long(),
    };

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin invoice internal note update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    let current = match sqlx::query(
        "SELECT patient_id, invoice_number, internal_note FROM invoices WHERE id = $1 FOR UPDATE",
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "lock invoice for internal note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    };
    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(response) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await
    {
        return response;
    }
    let previous = current
        .try_get::<Option<String>, _>("internal_note")
        .unwrap_or_default();
    if previous != internal_note {
        if let Err(error) = sqlx::query("UPDATE invoices SET internal_note = $2 WHERE id = $1")
            .bind(invoice_id)
            .bind(&internal_note)
            .execute(&mut *transaction)
            .await
        {
            tracing::error!(%error, %invoice_id, "update invoice internal note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
        let event = audit::AuditEvent {
            user_id: Some(auth.user_id),
            action: "update_invoice_internal_note".to_string(),
            entity_type: "invoice".to_string(),
            entity_id: Some(invoice_id),
            context: json!({
                "patient_id": patient_id,
                "invoice_number": current.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            }),
            old_value: Some(json!({ "internal_note": previous })),
            new_value: Some(json!({ "internal_note": internal_note })),
            ip_hash: None,
        };
        if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
            tracing::error!(%error, %invoice_id, "audit invoice internal note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            );
        }
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit invoice internal note");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        );
    }
    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

pub(super) async fn update_invoice_visibility<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<UpdateInvoiceVisibilityRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_visibility(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin invoice visibility update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice visibility",
            );
        }
    };
    let current = match sqlx::query(
        r#"SELECT patient_id, portal_visible, hide_amounts_from_patient,
                  line_items_visible_to_patient, pdf_visible_to_patient
           FROM invoices
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice visibility context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice visibility",
            );
        }
    };

    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }
    if patient_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Portal visibility is only available for patient invoices",
        );
    }

    let portal_visible = body
        .portal_visible
        .unwrap_or_else(|| current.try_get::<bool, _>("portal_visible").unwrap_or(true));
    let hide_amounts = body.hide_amounts_from_patient.unwrap_or_else(|| {
        current
            .try_get::<bool, _>("hide_amounts_from_patient")
            .unwrap_or(false)
    });
    let line_items_visible = if !portal_visible || hide_amounts {
        false
    } else {
        body.line_items_visible_to_patient.unwrap_or_else(|| {
            current
                .try_get::<bool, _>("line_items_visible_to_patient")
                .unwrap_or(true)
        })
    };
    let pdf_visible = if !portal_visible || hide_amounts {
        false
    } else {
        body.pdf_visible_to_patient.unwrap_or_else(|| {
            current
                .try_get::<bool, _>("pdf_visible_to_patient")
                .unwrap_or(true)
        })
    };
    let visibility_note = normalize_optional(body.visibility_note.as_deref());

    match sqlx::query(
        r#"UPDATE invoices
           SET portal_visible = $2,
               hide_amounts_from_patient = $3,
               line_items_visible_to_patient = $4,
               pdf_visible_to_patient = $5,
               visibility_note = $6,
               visibility_updated_by = $7,
               visibility_updated_at = now()
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(portal_visible)
    .bind(hide_amounts)
    .bind(line_items_visible)
    .bind(pdf_visible)
    .bind(visibility_note.clone())
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            if let Err(e) = write_invoice_audit_tx(
                &mut transaction,
                auth.user_id,
                "invoice_visibility_changed",
                invoice_id,
                serde_json::json!({
                    "patient_id": patient_id,
                    "portal_visible": portal_visible,
                    "hide_amounts_from_patient": hide_amounts,
                    "line_items_visible_to_patient": line_items_visible,
                    "pdf_visible_to_patient": pdf_visible,
                    "visibility_note": visibility_note,
                }),
            )
            .await
            {
                tracing::error!(error = %e, invoice_id = %invoice_id, "audit invoice visibility change");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice visibility",
                );
            }
            if let Err(e) = transaction.commit().await {
                tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice visibility change");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice visibility",
                );
            }

            gmed_server_core::realtime::publish_invoice_event(
                &state,
                Some(auth.user_id),
                "invoice.visibility_changed",
                invoice_id,
                serde_json::json!({
                    "patient_id": patient_id,
                    "portal_visibility": invoice_portal_visibility_payload(
                        portal_visible,
                        hide_amounts,
                        line_items_visible,
                        pdf_visible,
                    ),
                }),
            )
            .await;

            match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
                Ok(Some(invoice)) => Json(invoice).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "update invoice visibility");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice visibility",
            )
        }
    }
}

pub(super) async fn record_legacy_status_payment_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    patient_id: Option<Uuid>,
    actor_id: Uuid,
    existing_paid_amount: Decimal,
    requested_paid_amount: Decimal,
) -> Result<Uuid, axum::response::Response> {
    let payment_row = match sqlx::query(
        r#"SELECT invoices.order_id, invoices.patient_id, invoices.invoice_number,
                  invoices.status, invoices.total_vat, invoices.total_gross,
                  invoices.credited_amount, invoices.prepayment_applied_amount,
                  invoices.line_items, invoices.currency,
                  COALESCE((
                      SELECT SUM(
                          CASE
                              WHEN payment.transaction_type = 'payment' THEN payment.amount_gross
                              ELSE -payment.amount_gross
                          END
                      )
                      FROM invoice_payment_transactions payment
                      WHERE payment.invoice_id = invoices.id
                  ), 0) - COALESCE((
                      SELECT SUM(
                          CASE
                              WHEN refund.transaction_type = 'refund' THEN refund.amount_gross
                              ELSE -refund.amount_gross
                          END
                      )
                      FROM invoice_refund_transactions refund
                      WHERE refund.invoice_id = invoices.id
                  ), 0) AS journal_paid_amount
           FROM invoices
           LEFT JOIN orders ON orders.id = invoices.order_id
           WHERE invoices.id = $1
           FOR UPDATE OF invoices"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for legacy payment status update");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    };
    let locked_paid_amount = payment_row
        .try_get::<Decimal, _>("journal_paid_amount")
        .unwrap_or(Decimal::ZERO);
    if locked_paid_amount != existing_paid_amount {
        return Err(err(
            StatusCode::CONFLICT,
            "Invoice payment state changed; reload and try again",
        ));
    }
    let payment_context = InvoicePaymentContext {
        invoice_id,
        order_id: payment_row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: payment_row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: payment_row
            .try_get::<String, _>("status")
            .unwrap_or_default(),
        total_vat: payment_row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: payment_row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: payment_row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: payment_row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: payment_row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: payment_row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    if matches!(
        payment_context.invoice_status.as_str(),
        "draft" | "cancelled"
    ) {
        return Err(err(
            StatusCode::CONFLICT,
            "Payments require an active released invoice",
        ));
    }
    // The deprecated paid_amount field never records an overpayment:
    // receipts above the balance go through the payment journal.
    if requested_paid_amount + payment_context.prepayment_applied_amount
        > payment_context.total_gross - payment_context.credited_amount
    {
        return Err(err(StatusCode::CONFLICT, "Payment exceeds invoice balance"));
    }
    let payment_delta = requested_paid_amount - existing_paid_amount;
    let payment_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, amount_gross, payment_method,
                payment_reference, received_on, note, created_by
           ) VALUES (
                $1, 'payment', $2, 'legacy_import', 'legacy-status-api',
                $4, 'Imported from deprecated invoice status payment field', $3
           )
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(payment_delta)
    .bind(actor_id)
    .bind(gmed_doc_engine::app_time::today())
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(payment_id) => payment_id,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("P0001") => {
            return Err(err(StatusCode::CONFLICT, "Payment exceeds invoice balance"));
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "record legacy status payment transaction");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    };
    if let Err(e) = insert_invoice_payment_accounting_entries(
        transaction,
        &payment_context,
        payment_id,
        "payment",
        payment_delta,
        "legacy_import",
        Some("legacy-status-api"),
        gmed_doc_engine::app_time::today(),
        actor_id,
    )
    .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, payment_id = %payment_id, "record legacy status payment accounting");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        ));
    }
    Ok(payment_id)
}

pub(super) async fn validate_draft_release_tx(
    state: &AppState,
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    locked_invoice_type: &str,
    locked_counterparty: bool,
    locked_total_gross: Decimal,
) -> Result<(), axum::response::Response> {
    // A counterparty invoice without an amount is no invoice: it took a
    // number and read «Оплачен» at once (QA 2026-12-08 T5-27). Only the
    // counterparty scope: a patient final whose advances cover it all
    // bills nothing more and stays releasable.
    if locked_counterparty && locked_total_gross <= Decimal::ZERO {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            counterparty::ZERO_TOTAL_RELEASE,
            "A counterparty invoice without an amount cannot be released",
            json!({}),
        ));
    }
    if locked_invoice_type == "advance" {
        match release::advance_on_closed_order(transaction, invoice_id).await {
            Ok(false) => {}
            Ok(true) => {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    release::ADVANCE_ON_CLOSED_ORDER,
                    "The order is already cancelled or completed; cancel this advance draft",
                    json!({}),
                ));
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the order status of an advance");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        }
        // A draft advance left behind when the final invoice was made
        // would bill the amount twice (QA 2026-11-01, X1 N1).
        match release::active_final_invoice_on_quote(transaction, invoice_id).await {
            Ok(false) => {}
            Ok(true) => {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    release::ADVANCE_BESIDE_FINAL,
                    "A final invoice already bills this quote; cancel this advance draft",
                    json!({}),
                ));
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the final invoice beside an advance");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        }
        // Each VAT share of a prepayment advance (also a manual split)
        // within what its group has open now, beside interim invoices
        // and the order's other advances (money QA 2026-11-15, C-S3-2).
        match advance_shares_exceed_open_groups(state, transaction, invoice_id).await {
            Ok(false) => {}
            Ok(true) => {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    ADVANCE_SHARE_OVER_OPEN,
                    "A share exceeds what its VAT group has left to bill",
                    json!({}),
                ));
            }
            Err(response) => return Err(response),
        }
        // The same for an interim invoice made after the draft.
        match release::advance_exceeds_unbilled_quote(transaction, invoice_id).await {
            Ok(false) => {}
            Ok(true) => {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    release::ADVANCE_OVER_BILLED,
                    "The advance exceeds what this quote has left to bill",
                    json!({}),
                ));
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the unbilled quote of an advance");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        }
    }
    if locked_invoice_type == "interim" {
        // An advance released after the draft was made asks for the same lines.
        match release::interim_exceeds_open_advance(transaction, invoice_id).await {
            Ok(false) => {}
            Ok(true) => return Err(interim_over_open_advance()),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the open advance beside an interim invoice");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        }
    }
    match release::passthrough_lines_with_vat(transaction, invoice_id).await {
        Ok(lines) if lines.is_empty() => {}
        Ok(lines) => {
            return Err(coded_err(
                StatusCode::CONFLICT,
                release::PASSTHROUGH_WITH_VAT,
                "A pass-through cost is billed with VAT; cancel the draft and make a new invoice",
                json!({ "services_label": lines.join(", ") }),
            ));
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "check the pass-through lines of a draft");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    if locked_invoice_type != "advance" {
        match release::cancelled_services_on_draft(transaction, invoice_id).await {
            Ok(services) if services.is_empty() => {}
            Ok(services) => {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    release::BILLS_CANCELLED_SERVICE,
                    "The draft bills cancelled services; cancel the draft and make a new invoice",
                    json!({ "cancelled_services_label": services.join(", ") }),
                ));
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the services of a draft");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        }
        match release::services_billed_above_actuals(transaction, invoice_id).await {
            Ok(services) if services.is_empty() => {}
            Ok(services) => {
                return Err(coded_err(
                    StatusCode::CONFLICT,
                    release::BILLS_ABOVE_ACTUALS,
                    "The draft bills more than was actually delivered; cancel the draft and make a new invoice",
                    json!({ "services_label": services.join(", ") }),
                ));
            }
            Err(error) => {
                tracing::error!(%error, %invoice_id, "check the quantities of a draft");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        }
    }
    // Every allocated external invoice / concierge expense on this draft
    // must still be active (never reversed or cancelled after draft creation).
    match sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN external_invoices external ON external.id = allocation.external_invoice_id
           WHERE allocation.patient_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND external.status = 'cancelled'"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(0) => {}
        Ok(_) => {
            return Err(coded_err(
                StatusCode::CONFLICT,
                "draft_has_cancelled_external_invoice",
                "An allocated expense or partner invoice on this draft was cancelled; cancel the draft and make a new invoice",
                json!({}),
            ));
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "check allocated external invoices before draft release");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    // A concierge service the draft bills must still be ready at the price
    // of the draft (F-C8); the rows stay locked until the release commits.
    match concierge_lines::changed_services_on_draft(transaction, invoice_id).await {
        Ok(services) if services.is_empty() => {}
        Ok(services) => {
            return Err(coded_err(
                StatusCode::CONFLICT,
                concierge_lines::RELEASE_BLOCKED,
                "A concierge service of the draft changed after the draft was made; cancel the draft and make a new invoice",
                json!({ "services_label": services.join(", ") }),
            ));
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "check the concierge services of a draft");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    // One billing path per concierge cost (QA D-02): no sale price next
    // to a re-billed receipt of the same service, here or elsewhere.
    match concierge_lines::billed_twice_on_draft(transaction, invoice_id).await {
        Ok(services) if services.is_empty() => {}
        Ok(services) => return Err(concierge_lines::billed_twice(&services)),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "check concierge services billed twice");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    match release::issuer_tax_registration_configured(transaction).await {
        Ok(true) => {}
        Ok(false) => {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                release::ISSUER_TAX_REGISTRATION_MISSING,
                "GMED's tax number or VAT ID is missing; set it in the system settings before releasing invoices",
                json!({}),
            ));
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load issuer tax registration");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    // A draft built from lines with the former English catalogue texts
    // is issued with the German ones.
    if let Err(error) = release::refresh_draft_catalog_texts(transaction, invoice_id).await {
        if let Some(response) = invoice_line_profile_conflict(&error) {
            return Err(response);
        }
        tracing::error!(%error, %invoice_id, "refresh draft catalogue texts");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        ));
    }
    Ok(())
}

pub(super) async fn sync_invoice_status_services_tx<D: InvoicesDeps>(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    actor_id: Uuid,
    requested_status: &str,
    locked_invoice_type: &str,
    releasing: bool,
    deps: &D,
) -> Result<(), axum::response::Response> {
    if requested_status == "cancelled"
        && let Err(e) = sqlx::query(
            // A service billed ahead of delivery (e.g. an advance)
            // returns to the stage it had really reached, not to
            // `approved`: otherwise it would count as owed work.
            r#"UPDATE order_leistungen service
               SET status = CASE
                       WHEN service.approved_at IS NOT NULL
                            OR service.approved_by IS NOT NULL THEN 'approved'
                       WHEN service.delivered_at IS NOT NULL THEN 'delivered'
                       ELSE 'planned'
                   END
               WHERE service.status = 'invoiced'
                 AND service.id IN (
                     SELECT order_leistung_id
                     FROM invoice_order_line_allocations
                     WHERE invoice_id = $1
                       AND order_leistung_id IS NOT NULL
                     UNION
                     -- Termination final invoices and orderless patient
                     -- invoices bill services outside any quote directly
                     -- from the order line.
                     SELECT (item.value ->> 'source_order_leistung_id')::UUID
                     FROM invoices cancelled_invoice
                     CROSS JOIN LATERAL jsonb_array_elements(
                         CASE WHEN jsonb_typeof(cancelled_invoice.line_items) = 'array'
                              THEN cancelled_invoice.line_items ELSE '[]'::jsonb END
                     ) AS item(value)
                     WHERE cancelled_invoice.id = $1
                       AND item.value ->> 'source' IN ('termination_order_service', 'final_order_service')
                       AND COALESCE(item.value ->> 'source_order_leistung_id', '')
                           ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                 )
                 AND NOT EXISTS (
                     SELECT 1
                     FROM invoice_order_line_allocations allocation
                     JOIN invoices active_invoice ON active_invoice.id = allocation.invoice_id
                     JOIN quotes quote ON quote.id = allocation.quote_id
                     WHERE allocation.order_leistung_id = service.id
                       AND active_invoice.status <> 'cancelled'
                       AND active_invoice.released_at IS NOT NULL
                       AND active_invoice.invoice_type <> 'advance'
                       AND NOT invoice_quote_line_credited(
                           active_invoice.id,
                           allocation.quote_line_index
                       )
                     GROUP BY allocation.quote_id, allocation.quote_line_index,
                              quote.line_items
                     HAVING SUM(allocation.quantity) >= COALESCE(
                         NULLIF(quote.line_items -> allocation.quote_line_index ->> 'quantity', '')::NUMERIC,
                         0
                     )
                 )
                 AND NOT EXISTS (
                     SELECT 1
                     FROM invoice_service_billings billing
                     JOIN invoices active_invoice ON active_invoice.id = billing.invoice_id
                     WHERE billing.order_leistung_id = service.id
                       AND billing.quote_line_index IS NULL
                       AND billing.quantity > 0
                       AND active_invoice.id <> $1
                       AND active_invoice.status <> 'cancelled'
                       AND active_invoice.released_at IS NOT NULL
                       AND active_invoice.invoice_type <> 'advance'
                       AND (active_invoice.total_gross <= 0
                            OR active_invoice.credited_amount < active_invoice.total_gross)
                     GROUP BY billing.order_leistung_id
                     HAVING SUM(billing.quantity) >= round(service.quantity, 2)
                 )"#,
        )
        .bind(invoice_id)
        .execute(&mut **transaction)
        .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "release cancelled invoice services");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release cancelled invoice services",
        ));
    }

    // Package overages the cancelled invoice billed are open again:
    // the next closing invoice takes only unlinked ones (QA 2026-10-31).
    if requested_status == "cancelled"
        && let Err(e) = sqlx::query(
            "UPDATE service_package_consumptions SET invoice_id = NULL WHERE invoice_id = $1",
        )
        .bind(invoice_id)
        .execute(&mut **transaction)
        .await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "release cancelled invoice package consumption");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release cancelled invoice services",
        ));
    }

    // Order services become `invoiced` when the invoice billing them
    // is released; the draft only reserved them.
    if releasing
        && locked_invoice_type != "advance"
        && let Err(e) = mark_released_invoice_services(transaction, invoice_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "mark released invoice services");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        ));
    }
    // A released final invoice settles the order's leftovers: not
    // billed planned estimate lines are cancelled, not billed
    // delivered services are waived (owner 2026-11-17).
    if releasing && locked_invoice_type == "final" {
        let settled = match final_delivery::settle_leftovers_tx(transaction, invoice_id, actor_id)
            .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "settle final invoice leftovers");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        };
        if (!settled.cancelled.is_empty() || !settled.waived.is_empty())
            && let Err(e) = write_invoice_audit_tx(
                transaction,
                actor_id,
                "settle_final_invoice_leftovers",
                invoice_id,
                json!({
                    "cancelled_order_leistung_ids": settled.cancelled,
                    "waived_order_leistung_ids": settled.waived,
                }),
            )
            .await
        {
            tracing::error!(error = %e, invoice_id = %invoice_id, "audit final invoice leftovers");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    if requested_status == "cancelled" {
        let reopened = match final_delivery::reopen_leftovers_tx(transaction, invoice_id).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "reopen final invoice leftovers");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        };
        if (!reopened.cancelled.is_empty() || !reopened.waived.is_empty())
            && let Err(e) = write_invoice_audit_tx(
                transaction,
                actor_id,
                "reopen_final_invoice_leftovers",
                invoice_id,
                json!({
                    "replanned_order_leistung_ids": reopened.cancelled,
                    "unwaived_order_leistung_ids": reopened.waived,
                }),
            )
            .await
        {
            tracing::error!(error = %e, invoice_id = %invoice_id, "audit reopened final invoice leftovers");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    // The release or Storno of a final invoice changes which services
    // the order sum counts (settled leftovers, basket items): keep the
    // stored estimate in step (QA 2026-12-11).
    if locked_invoice_type == "final" && (releasing || requested_status == "cancelled") {
        let order_id = match sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT order_id FROM invoices WHERE id = $1",
        )
        .bind(invoice_id)
        .fetch_one(&mut **transaction)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load final invoice order");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                ));
            }
        };
        if let Some(order_id) = order_id
            && let Err(e) = deps.sync_order_total_estimated(transaction, order_id).await
        {
            tracing::error!(error = %e, invoice_id = %invoice_id, "sync order total after a final invoice");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update invoice",
            ));
        }
    }
    // Concierge services move to `billed` with the release and back
    // to `ready` when a released invoice is cancelled (F-C8).
    if releasing
        && let Err(e) = concierge_lines::mark_billed(transaction, invoice_id, actor_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "mark released concierge services");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        ));
    }
    if requested_status == "cancelled"
        && let Err(e) =
            concierge_lines::reopen_after_cancellation(transaction, invoice_id, actor_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "reopen concierge services of a cancelled invoice");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release cancelled invoice services",
        ));
    }
    Ok(())
}

pub(super) struct StatusUpdatePublishContext<'a> {
    pub(super) invoice_id: Uuid,
    pub(super) patient_id: Option<Uuid>,
    pub(super) effective_status: &'a str,
    pub(super) effective_paid_amount: Decimal,
    pub(super) effective_due_date: Option<NaiveDate>,
    pub(super) paid_at: Option<DateTime<Utc>>,
    pub(super) releasing: bool,
    pub(super) applied_advances: &'a [advance_application::AppliedAdvance],
    pub(super) legacy_applied_advances: &'a [advance_application::AppliedAdvance],
    pub(super) advance_credit_notes: &'a [IssuedCreditNote],
    pub(super) release_rests: &'a advance_settlement::ReleaseRests,
    pub(super) storno_reversed_transfers: &'a [Value],
    pub(super) storno_reversed_credits: &'a [advance_settlement::ReversedReleaseCredit],
    pub(super) received_payment: Option<&'a RecordedPayment>,
}

pub(super) async fn publish_invoice_status_events(
    state: &AppState,
    auth: &AuthUser,
    ctx: StatusUpdatePublishContext<'_>,
) {
    let paid_at_payload = ctx.paid_at.as_ref().map(|value| value.to_rfc3339());
    advance_application::publish_applied_advances(
        state,
        auth.user_id,
        "final_invoice_released",
        ctx.applied_advances,
    )
    .await;
    if !ctx.legacy_applied_advances.is_empty() {
        advance_application::follow_up_applied_advances(
            state,
            auth,
            "advance_paid",
            ctx.legacy_applied_advances,
        )
        .await;
    }
    for credit in ctx.advance_credit_notes {
        credit.publish(state, auth.user_id).await;
    }
    for transfer in &ctx.release_rests.transfers {
        for (id, event) in [
            (
                transfer.advance_invoice_id,
                "invoice.credit_transferred_out",
            ),
            (ctx.invoice_id, "invoice.credit_transferred_in"),
        ] {
            gmed_server_core::realtime::publish_invoice_event(
                state,
                Some(auth.user_id),
                event,
                id,
                transfer.payload.clone(),
            )
            .await;
        }
    }
    for payload in ctx.storno_reversed_transfers {
        for key in ["source_invoice_id", "target_invoice_id"] {
            if let Some(id) = payload
                .get(key)
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            {
                gmed_server_core::realtime::publish_invoice_event(
                    state,
                    Some(auth.user_id),
                    "invoice.credit_transfer_reversed",
                    id,
                    payload.clone(),
                )
                .await;
            }
        }
    }
    for credit in ctx.storno_reversed_credits {
        gmed_server_core::realtime::publish_invoice_event(
            state,
            Some(auth.user_id),
            "invoice.credit_note_reversed",
            credit.advance_invoice_id,
            serde_json::json!({
                "credit_note_transaction_id": credit.credit_note_id,
                "reversal_transaction_id": credit.reversal_id,
                "amount_gross": decimal_to_string(credit.amount_gross),
                "patient_id": credit.patient_id,
            }),
        )
        .await;
    }
    if let Some(payment) = ctx.received_payment {
        advance_application::follow_up_applied_advances(
            state,
            auth,
            "advance_paid",
            &payment.applied_advances,
        )
        .await;
        gmed_server_core::realtime::publish_invoice_event(
            state,
            Some(auth.user_id),
            "invoice.payment_recorded",
            ctx.invoice_id,
            serde_json::json!({
                "payment_transaction_id": payment.payment_id,
                "overpayment_gross": decimal_to_string(payment.overpayment_gross),
                "patient_id": ctx.patient_id,
            }),
        )
        .await;
    }
    if let Some(paid_at) = ctx.paid_at
        && let Err(resp) = sync_reimbursed_financial_documents_for_paid_invoice(
            state,
            ctx.invoice_id,
            auth.user_id,
            paid_at,
        )
        .await
    {
        tracing::error!(
            invoice_id = %ctx.invoice_id,
            status = %resp.status(),
            "invoice status committed, but reimbursed financial document follow-up failed"
        );
    }

    gmed_server_core::realtime::publish_invoice_event(
        state,
        Some(auth.user_id),
        "invoice.status_changed",
        ctx.invoice_id,
        serde_json::json!({
            "patient_id": ctx.patient_id,
            "status": ctx.effective_status,
            "paid_amount": decimal_to_string(ctx.effective_paid_amount),
            "due_date": ctx.effective_due_date.map(|value| value.to_string()),
            "paid_at": paid_at_payload,
            "released": ctx.releasing,
        }),
    )
    .await;
    if ctx.releasing {
        patient_notices::notify_patient(
            state,
            ctx.invoice_id,
            patient_notices::PatientInvoiceNotice::Issued,
        )
        .await;
    }
}
