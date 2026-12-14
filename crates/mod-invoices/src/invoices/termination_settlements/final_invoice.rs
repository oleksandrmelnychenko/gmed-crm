use super::*;

pub(super) async fn create_termination_final_invoice<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match load_settlement_patient(&state, order_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return response;
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %order_id, "create termination final invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create final invoice",
        )
    };

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => return failed(error),
    };
    let locked = match sqlx::query(
        r#"SELECT settlement.id, settlement.status, settlement.final_invoice_id,
                  final_invoice.status AS final_invoice_status,
                  settled_order.cancellation_reason
           FROM order_termination_settlements settlement
           JOIN orders settled_order ON settled_order.id = settlement.order_id
           LEFT JOIN invoices final_invoice ON final_invoice.id = settlement.final_invoice_id
           WHERE settlement.order_id = $1
           FOR UPDATE OF settlement"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(StatusCode::NOT_FOUND, "Order has no termination settlement");
        }
        Err(error) => return failed(error),
    };
    let settlement_id = locked.try_get::<Uuid, _>("id").unwrap_or_default();
    if locked.try_get::<String, _>("status").unwrap_or_default() == "settled" {
        return err(
            StatusCode::CONFLICT,
            "The termination settlement is already closed",
        );
    }
    if let Some(existing_invoice_id) = locked
        .try_get::<Option<Uuid>, _>("final_invoice_id")
        .unwrap_or_default()
        && locked
            .try_get::<Option<String>, _>("final_invoice_status")
            .unwrap_or_default()
            .as_deref()
            == Some("draft")
    {
        drop(transaction);
        return match load_invoice_detail(&state, existing_invoice_id, &auth, &deps).await {
            Ok(Some(mut invoice)) => {
                invoice["idempotent_replay"] = json!(true);
                invoice["termination_settlement_id"] = json!(settlement_id);
                Json(invoice).into_response()
            }
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(response) => response,
        };
    }

    let settlement = match compute_order_settlement(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error),
    };

    let mut remaining = settlement
        .lines
        .iter()
        .filter(|line| line.source == "order_service" && line.uninvoiced_quantity > Decimal::ZERO)
        .filter_map(|line| {
            line.order_leistung_id
                .map(|service_id| (service_id, line.uninvoiced_quantity))
        })
        .collect::<BTreeMap<_, _>>();

    let anchor_quote_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT quote.id
           FROM quotes quote
           WHERE quote.order_id = $1
             AND quote.status NOT IN ('rejected', 'expired', 'superseded')
             AND NOT EXISTS (
                 SELECT 1 FROM invoices invoice
                 WHERE invoice.quote_id = quote.id
                   AND invoice.invoice_type = 'final'
                   AND invoice.status <> 'cancelled'
                   AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
             )
           ORDER BY quote.created_at DESC, quote.id DESC
           LIMIT 1
           FOR UPDATE OF quote"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => return failed(error),
    };

    let mut snapshot = InvoiceCreationSnapshot {
        total_net: Decimal::ZERO,
        total_vat: Decimal::ZERO,
        total_gross: Decimal::ZERO,
        line_items: Value::Array(Vec::new()),
        allocations: Vec::new(),
        consumption_ids: Vec::new(),
    };
    let mut invoice_quote_id = None;
    if let Some(quote_id) = anchor_quote_id {
        let context = match load_quote_invoice_context_on(&mut transaction, quote_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::CONFLICT, "Quote changed; reload and try again"),
            Err(response) => return response,
        };
        let allocated = match load_allocated_quote_quantities_on(&mut transaction, quote_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        let mut selections = Vec::new();
        for (line_index, item) in context
            .line_items
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let Some(service_id) = item
                .get("source_order_leistung_id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            else {
                continue;
            };
            let Some(service_remaining) = remaining.get_mut(&service_id) else {
                continue;
            };
            let quoted = invoice_json_decimal(item, "quantity")
                .unwrap_or(Decimal::ZERO)
                .round_commercial(2);
            let quote_remaining = (quoted
                - allocated
                    .get(&line_index)
                    .copied()
                    .unwrap_or(Decimal::ZERO)
                    .round_commercial(2))
            .max(Decimal::ZERO);
            let quantity = service_remaining.round_commercial(2).min(quote_remaining);
            if quantity <= Decimal::ZERO {
                continue;
            }
            *service_remaining = (*service_remaining - quantity).max(Decimal::ZERO);
            selections.push(CreateInvoiceLineSelection {
                line_index,
                quantity: MoneyInput::String(decimal_to_string(quantity)),
                comment: None,
                discount_percent: None,
            });
        }
        if !selections.is_empty() {
            snapshot = match build_selected_invoice_snapshot_on(
                &mut transaction,
                &context,
                "final",
                Some(selections.as_slice()),
            )
            .await
            {
                Ok(value) => value,
                Err(response) => return response,
            };
            invoice_quote_id = Some(quote_id);
        }
    }

    let mut invoiced_service_ids = snapshot
        .allocations
        .iter()
        .filter_map(|allocation| allocation.order_leistung_id)
        .collect::<Vec<_>>();
    let mut external_allocations = Vec::new();
    {
        let Some(line_items) = snapshot.line_items.as_array_mut() else {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create final invoice",
            );
        };
        for line in &settlement.lines {
            match line.source {
                "order_service" => {
                    let Some(service_id) = line.order_leistung_id else {
                        continue;
                    };
                    let quantity = remaining.get(&service_id).copied().unwrap_or_default();
                    if quantity <= Decimal::ZERO {
                        continue;
                    }
                    let (line_net, line_vat, line_gross) = compute_invoice_line_parts(
                        quantity,
                        line.unit_price,
                        line.vat_rate,
                        line.discount_percent,
                    );
                    let mut item = json!({
                        "description": line.description,
                        "quantity": decimal_to_string(quantity),
                        "unit": line.unit_label.clone().unwrap_or_else(|| "unit".to_string()),
                        "unit_price": decimal_to_string(line.unit_price),
                        "vat_rate": decimal_to_string(line.vat_rate),
                        "line_net": decimal_to_string(line_net),
                        "line_vat": decimal_to_string(line_vat),
                        "line_gross": decimal_to_string(line_gross),
                        "is_cost_passthrough": line.is_cost_passthrough,
                        "source": TERMINATION_ORDER_SERVICE_SOURCE,
                        "source_order_leistung_id": service_id,
                    });
                    if line.discount_percent > Decimal::ZERO
                        && let Some(map) = item.as_object_mut()
                    {
                        map.insert(
                            "discount_percent".to_string(),
                            json!(decimal_to_string(line.discount_percent)),
                        );
                    }
                    gmed_shared::money::store_line_discount_amount(
                        &mut item,
                        quantity,
                        line.unit_price,
                        line_net,
                    );
                    line_items.push(item);
                    snapshot.total_net = (snapshot.total_net + line_net).round_cents();
                    snapshot.total_vat = (snapshot.total_vat + line_vat).round_cents();
                    snapshot.total_gross = (snapshot.total_gross + line_gross).round_cents();
                    invoiced_service_ids.push(service_id);
                }
                "third_party_cost" => {
                    let Some(external_id) = line.external_invoice_id else {
                        continue;
                    };
                    if !line.billable_now || line.remaining_receivable_gross <= Decimal::ZERO {
                        continue;
                    }
                    let amount = line.remaining_receivable_gross;
                    line_items.push(json!({
                        "description": line.description,
                        "quantity": "1",
                        "unit": "invoice",
                        "unit_price": decimal_to_string(amount),
                        "vat_rate": "0",
                        "line_net": decimal_to_string(amount),
                        "line_vat": "0",
                        "line_gross": decimal_to_string(amount),
                        "is_cost_passthrough": true,
                        "source": "external_invoice",
                        "source_external_invoice_id": external_id,
                        "source_document_id": line.source_document_id,
                        "source_order_id": order_id,
                        "source_invoice_date": line.source_invoice_date,
                    }));
                    snapshot.total_net = (snapshot.total_net + amount).round_cents();
                    snapshot.total_gross = (snapshot.total_gross + amount).round_cents();
                    external_allocations.push((external_id, amount));
                }
                _ => {}
            }
        }
    }
    if !invoice_snapshot_has_package_overage(&snapshot) {
        let line_items = snapshot.line_items.as_array().cloned().unwrap_or_default();
        let with_overages = match build_invoice_snapshot_with_approved_package_overages_on(
            &mut transaction,
            patient_id,
            order_id,
            None,
            (
                snapshot.total_net,
                snapshot.total_vat,
                snapshot.total_gross,
                line_items,
            ),
        )
        .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        snapshot = InvoiceCreationSnapshot {
            allocations: snapshot.allocations,
            ..with_overages
        };
    }
    if snapshot.line_items.as_array().is_none_or(Vec::is_empty) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "nothing_to_invoice",
                "message": "Everything that accrued is already invoiced or not yet billable",
            })),
        )
            .into_response();
    }
    invoiced_service_ids.sort();
    invoiced_service_ids.dedup();
    gmed_doc_engine::order_document_texts::germanize_legacy_catalog_lines(&mut snapshot.line_items);

    let payer =
        match payer::inherited_invoice_payer(&mut transaction, Some(order_id), patient_id, &deps)
            .await
        {
            Ok(value) => value,
            Err(error) => return failed(error),
        };
    let invoice_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoices (
                quote_id, order_id, patient_id, invoice_type, status,
                total_net, total_vat, total_gross, line_items, notes, created_by
           ) VALUES ($1, $2, $3, 'final', 'draft', $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(invoice_quote_id)
    .bind(order_id)
    .bind(patient_id)
    .bind(snapshot.total_net)
    .bind(snapshot.total_vat)
    .bind(snapshot.total_gross)
    .bind(snapshot.line_items.clone())
    .bind(
        if locked
            .try_get::<Option<String>, _>("cancellation_reason")
            .unwrap_or_default()
            .as_deref()
            == Some(CONTRACT_TERMINATED_REASON)
        {
            FINAL_INVOICE_NOTE
        } else {
            CANCELLED_ORDER_FINAL_INVOICE_NOTE
        },
    )
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) if super::super::invoice_line_profile_conflict(&error).is_some() => {
            return super::super::invoice_line_profile_conflict(&error)
                .unwrap_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return err(
                StatusCode::CONFLICT,
                "Invoices of this order changed; reload and try again",
            );
        }
        Err(error) => return failed(error),
    };
    if let Err(error) =
        payer::store_invoice_payer(&mut transaction, invoice_id, &payer.record, None).await
    {
        return failed(error);
    }

    if let Some(quote_id) = invoice_quote_id {
        for allocation in &snapshot.allocations {
            if let Err(error) = sqlx::query(
                r#"INSERT INTO invoice_order_line_allocations (
                       invoice_id, quote_id, quote_line_index, order_leistung_id, quantity,
                       description_snapshot, unit_price_net_snapshot, vat_rate_snapshot,
                       amount_net_snapshot, amount_vat_snapshot, amount_gross_snapshot,
                       discount_percent_snapshot)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
            )
            .bind(invoice_id)
            .bind(quote_id)
            .bind(allocation.quote_line_index)
            .bind(allocation.order_leistung_id)
            .bind(allocation.quantity)
            .bind(&allocation.description)
            .bind(allocation.unit_price_net)
            .bind(allocation.vat_rate)
            .bind(allocation.amount_net)
            .bind(allocation.amount_vat)
            .bind(allocation.amount_gross)
            .bind(allocation.discount_percent)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(%error, %invoice_id, "insert termination final invoice allocation");
                return err(
                    StatusCode::CONFLICT,
                    "Invoice quantities changed; reload and try again",
                );
            }
        }
    }
    for (external_id, amount) in &external_allocations {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO external_invoice_patient_invoice_allocations
                  (external_invoice_id, patient_invoice_id, amount_gross, created_by, request_id)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(external_id)
        .bind(invoice_id)
        .bind(amount)
        .bind(auth.user_id)
        .bind(Uuid::new_v4())
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(%error, %invoice_id, %external_id, "reserve termination third-party cost");
            return err(
                StatusCode::CONFLICT,
                "A third-party invoice was billed by another draft; reload and try again",
            );
        }
    }
    if !snapshot.consumption_ids.is_empty()
        && let Err(response) =
            link_package_consumptions_tx(&mut transaction, invoice_id, &snapshot.consumption_ids)
                .await
    {
        return response;
    }
    if let Err(error) =
        sqlx::query("UPDATE order_termination_settlements SET final_invoice_id = $2 WHERE id = $1")
            .bind(settlement_id)
            .bind(invoice_id)
            .execute(&mut *transaction)
            .await
    {
        return failed(error);
    }

    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "create_termination_final_invoice",
        invoice_id,
        json!({
            "order_id": order_id,
            "patient_id": patient_id,
            "quote_id": invoice_quote_id,
            "termination_settlement_id": settlement_id,
            "service_line_count": invoiced_service_ids.len(),
            "external_invoice_count": external_allocations.len(),
            "total_gross": decimal_to_string(snapshot.total_gross),
        }),
    )
    .await
    {
        return failed(error);
    }
    if let Err(error) = transaction.commit().await {
        return failed(error);
    }
    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.created",
        invoice_id,
        json!({
            "invoice_number": null,
            "invoice_type": "final",
            "order_id": order_id,
            "patient_id": patient_id,
            "status": "draft",
            "termination_settlement_id": settlement_id,
        }),
    )
    .await;
    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(mut invoice)) => {
            invoice["idempotent_replay"] = json!(false);
            invoice["termination_settlement_id"] = json!(settlement_id);
            (StatusCode::CREATED, Json(invoice)).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

#[derive(Deserialize)]
pub(super) struct SettleTerminationSettlementRequest {
    note: Option<String>,
    force: Option<bool>,
}

pub(super) async fn settle_termination_settlement<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    body: super::super::JsonBody<SettleTerminationSettlementRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match super::super::read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let patient_id = match load_settlement_patient(&state, order_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return response;
    }
    let force = body.force.unwrap_or(false);
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if note
        .as_ref()
        .is_some_and(|value| value.chars().count() > 1000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The settlement note cannot exceed 1000 characters",
        );
    }
    if force && note.as_ref().is_none_or(|value| value.chars().count() < 3) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A note of at least 3 characters is required to settle with an open balance",
        );
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %order_id, "settle termination settlement");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to settle termination settlement",
        )
    };
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => return failed(error),
    };
    let (settlement_id, status) = match sqlx::query(
        "SELECT id, status FROM order_termination_settlements WHERE order_id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => (
            row.try_get::<Uuid, _>("id").unwrap_or_default(),
            row.try_get::<String, _>("status").unwrap_or_default(),
        ),
        Ok(None) => {
            return err(StatusCode::NOT_FOUND, "Order has no termination settlement");
        }
        Err(error) => return failed(error),
    };
    if status == "settled" {
        return err(
            StatusCode::CONFLICT,
            "The termination settlement is already closed",
        );
    }
    let current = match compute_order_settlement(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error),
    };
    let balanced = current.is_balanced();
    if !balanced && !force {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "termination_settlement_not_balanced",
                "message": "Balance and uninvoiced amount must be zero; settle with force and a note to write off the difference",
                "current": current.amounts_json(),
            })),
        )
            .into_response();
    }
    let forced = !balanced;
    if let Err(error) = sqlx::query(
        r#"UPDATE order_termination_settlements
           SET status = 'settled',
               settled_at = now(),
               settled_by = $2,
               settlement_note = $3,
               settlement_forced = $4,
               settled_balance_gross = $5
           WHERE id = $1"#,
    )
    .bind(settlement_id)
    .bind(auth.user_id)
    .bind(&note)
    .bind(forced)
    .bind(current.balance_gross())
    .execute(&mut *transaction)
    .await
    {
        return failed(error);
    }
    let payload = json!({
        "termination_settlement_id": settlement_id,
        "forced": forced,
        "balance_gross": decimal_to_string(current.balance_gross()),
        "uninvoiced_gross": decimal_to_string(current.uninvoiced_gross()),
        "to_credit_gross": decimal_to_string(current.to_credit_gross()),
        "has_note": note.is_some(),
    });
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "settle_order_termination_settlement",
            Some(auth.user_id),
            "order",
            Some(order_id),
            payload.clone(),
        ),
    )
    .await
    {
        return failed(error);
    }
    if let Err(error) = transaction.commit().await {
        return failed(error);
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.termination_settlement_settled",
        order_id,
        payload,
    )
    .await;

    match load_order_settlement_payload(&state, order_id).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Order has no termination settlement"),
        Err(response) => response,
    }
}
