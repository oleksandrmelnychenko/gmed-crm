use super::*;

pub(super) async fn load_external_invoice_allocation_workspace(
    state: &AppState,
    order_id: Uuid,
    external_invoice_id: Uuid,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    let Some(external) = sqlx::query(
        r#"SELECT external.id, external.patient_id, external.external_invoice_number,
                  external.currency, external.status, balances.patient_receivable_gross,
                  balances.allocated_receivable_gross,
                  balances.remaining_receivable_gross, balances.order_service_billed
           FROM external_invoices external
           JOIN external_invoice_receivable_balances balances
             ON balances.external_invoice_id = external.id
           WHERE external.id = $1 AND external.order_id = $2"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(None);
    };

    let patient_id = external
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default();
    let currency = external
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let allocation_rows = sqlx::query(
        r#"SELECT allocation.id, allocation.patient_invoice_id,
                  allocation.amount_gross, allocation.created_at,
                  allocation.reversed_at, allocation.reversal_note,
                  invoice.invoice_number, invoice.invoice_type, invoice.status AS invoice_status,
                  creator.name AS created_by_name,
                  reverser.name AS reversed_by_name,
                  (allocation.reversed_at IS NULL
                   AND source_external.status <> 'cancelled'
                   AND invoice.status NOT IN ('draft', 'cancelled')) AS is_effective
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
           JOIN external_invoices source_external
             ON source_external.id = allocation.external_invoice_id
           LEFT JOIN users creator ON creator.id = allocation.created_by
           LEFT JOIN users reverser ON reverser.id = allocation.reversed_by
           WHERE allocation.external_invoice_id = $1
           ORDER BY allocation.created_at DESC, allocation.id DESC"#,
    )
    .bind(external_invoice_id)
    .fetch_all(&state.db)
    .await?;
    let allocations = allocation_rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "patient_invoice_id": row.try_get::<Uuid, _>("patient_invoice_id").unwrap_or_default(),
                "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
                "invoice_status": row.try_get::<String, _>("invoice_status").unwrap_or_default(),
                "amount_gross": row.try_get::<rust_decimal::Decimal, _>("amount_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
                "is_effective": row.try_get::<bool, _>("is_effective").unwrap_or(false),
                "created_by_name": row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
                "reversed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("reversed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "reversed_by_name": row.try_get::<Option<String>, _>("reversed_by_name").unwrap_or_default(),
                "reversal_note": row.try_get::<Option<String>, _>("reversal_note").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    let candidate_rows = sqlx::query(
        r#"SELECT invoice.id, invoice.invoice_number, invoice.invoice_type,
                  invoice.status, invoice.total_gross, invoice.credited_amount, invoice.paid_amount,
                  invoice.prepayment_applied_amount,
                  COALESCE(SUM(allocation.amount_gross) FILTER (
                      WHERE allocation.reversed_at IS NULL
                        AND linked_external.status <> 'cancelled'
                  ), 0) AS allocated_source_receivable
           FROM invoices invoice
           JOIN orders ON orders.id = invoice.order_id
           LEFT JOIN external_invoice_patient_invoice_allocations allocation
                  ON allocation.patient_invoice_id = invoice.id
           LEFT JOIN external_invoices linked_external
                  ON linked_external.id = allocation.external_invoice_id
           WHERE invoice.order_id = $1
             AND invoice.patient_id = $2
             AND orders.currency = $3
             AND invoice.invoice_type <> 'advance'
             AND invoice.status NOT IN ('draft', 'cancelled')
             -- Only an invoice that bills pass-through or clinic costs
             -- re-bills a supplier invoice (QA3 C S3-6): an interpreter-only
             -- interim is no target for a clinic's costs.
             AND EXISTS (
                 SELECT 1
                 FROM jsonb_array_elements(
                     CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                          THEN invoice.line_items ELSE '[]'::jsonb END
                 ) AS item(value)
                 LEFT JOIN order_leistungen billed
                        ON billed.id::text = item.value ->> 'source_order_leistung_id'
                 WHERE item.value ->> 'is_cost_passthrough' = 'true'
                    OR item.value ->> 'vat_category' = 'pass_through'
                    OR billed.is_cost_passthrough
                    OR (billed.provider_id IS NOT NULL
                        AND billed.planned_partner_cost_gross > 0)
             )
           GROUP BY invoice.id
           HAVING invoice.total_gross - invoice.credited_amount - COALESCE(SUM(allocation.amount_gross) FILTER (
                      WHERE allocation.reversed_at IS NULL
                        AND linked_external.status <> 'cancelled'
                  ), 0) > 0
           ORDER BY invoice.issued_at DESC, invoice.created_at DESC"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(&currency)
    .fetch_all(&state.db)
    .await?;
    let candidates = candidate_rows
        .into_iter()
        .map(|row| {
            let total = row
                .try_get::<rust_decimal::Decimal, _>("total_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let paid = row
                .try_get::<rust_decimal::Decimal, _>("paid_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let credited = row
                .try_get::<rust_decimal::Decimal, _>("credited_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let prepayment = row
                .try_get::<rust_decimal::Decimal, _>("prepayment_applied_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let allocated = row
                .try_get::<rust_decimal::Decimal, _>("allocated_source_receivable")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "total_gross": total.to_string(),
                "credited_amount": credited.to_string(),
                "balance_due": (total - credited - paid - prepayment).max(rust_decimal::Decimal::ZERO).to_string(),
                "allocated_source_receivable": allocated.to_string(),
                "allocatable_capacity": (total - credited - allocated).max(rust_decimal::Decimal::ZERO).to_string(),
            })
        })
        .collect::<Vec<_>>();

    Ok(Some(serde_json::json!({
        "external_invoice_id": external_invoice_id,
        "external_invoice_number": external.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
        "status": external.try_get::<String, _>("status").unwrap_or_default(),
        "currency": currency,
        "patient_receivable_gross": external.try_get::<rust_decimal::Decimal, _>("patient_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
        "allocated_receivable_gross": external.try_get::<rust_decimal::Decimal, _>("allocated_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
        "remaining_receivable_gross": external.try_get::<rust_decimal::Decimal, _>("remaining_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
        "order_service_billed": external.try_get::<bool, _>("order_service_billed").unwrap_or(false),
        "allocations": allocations,
        "candidate_invoices": candidates,
    })))
}

pub(super) async fn get_external_invoice_allocations<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::InvoicesView) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    match load_external_invoice_allocation_workspace(&state, order_id, external_invoice_id).await {
        Ok(Some(workspace)) => Json(workspace).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "External invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "load external invoice allocations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice allocations",
            )
        }
    }
}

pub(super) async fn create_external_invoice_allocation<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreateExternalInvoiceAllocationRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEconomics) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let amount = match rust_decimal::Decimal::from_str(body.amount_gross.trim()) {
        Ok(value) if value > rust_decimal::Decimal::ZERO => value.round_cents(),
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Positive allocation amount is required",
            );
        }
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, "begin external invoice allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    let external = match sqlx::query(
        r#"SELECT patient_id, currency, status,
                  patient_receivable_gross - COALESCE((
                      SELECT SUM(waiver.amount_gross)
                      FROM external_invoice_rebilling_waivers waiver
                      WHERE waiver.external_invoice_id = external_invoices.id
                        AND waiver.reversed_at IS NULL
                  ), 0) AS patient_receivable_gross
           FROM external_invoices
           WHERE id = $1 AND order_id = $2
           FOR UPDATE"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "External invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, "lock external invoice allocation source");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    let external_status = external.try_get::<String, _>("status").unwrap_or_default();
    let patient_receivable = external
        .try_get::<rust_decimal::Decimal, _>("patient_receivable_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let patient_id = external
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default();
    let currency = external
        .try_get::<String, _>("currency")
        .unwrap_or_default();

    let existing_request = match sqlx::query(
        r#"SELECT id, patient_invoice_id, amount_gross
           FROM external_invoice_patient_invoice_allocations
           WHERE external_invoice_id = $1 AND request_id = $2"#,
    )
    .bind(external_invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, request_id = %body.request_id, "load external allocation idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    if let Some(existing) = existing_request {
        let allocation_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        let same_request = existing
            .try_get::<Uuid, _>("patient_invoice_id")
            .map(|value| value == body.patient_invoice_id)
            .unwrap_or(false)
            && existing
                .try_get::<rust_decimal::Decimal, _>("amount_gross")
                .map(|value| value == amount)
                .unwrap_or(false);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another receivable allocation",
            );
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "commit external allocation replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
        return Json(serde_json::json!({
            "id": allocation_id,
            "idempotent_replay": true,
        }))
        .into_response();
    }
    if external_status == "cancelled" || patient_receivable <= rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::CONFLICT,
            "External invoice has no allocatable patient receivable",
        );
    }

    let patient_invoice = match sqlx::query(
        r#"SELECT invoice.patient_id, invoice.order_id, invoice.invoice_type,
                  invoice.status, invoice.total_gross, invoice.credited_amount, orders.currency
           FROM invoices invoice
           JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(body.patient_invoice_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, "lock patient invoice allocation target");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    let invoice_status = patient_invoice
        .try_get::<String, _>("status")
        .unwrap_or_default();
    let invoice_type = patient_invoice
        .try_get::<String, _>("invoice_type")
        .unwrap_or_default();
    if patient_invoice
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default()
        != patient_id
        || patient_invoice
            .try_get::<Uuid, _>("order_id")
            .unwrap_or_default()
            != order_id
        || patient_invoice
            .try_get::<String, _>("currency")
            .unwrap_or_default()
            != currency
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoices must share order, patient and currency",
        );
    }
    if matches!(invoice_status.as_str(), "draft" | "cancelled") || invoice_type == "advance" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient invoice is not eligible for allocation",
        );
    }

    let external_allocated = match sqlx::query_scalar::<_, rust_decimal::Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices linked_invoice ON linked_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND linked_invoice.status NOT IN ('draft', 'cancelled')"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "sum external invoice allocations");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    if external_allocated + amount > patient_receivable {
        return err(
            StatusCode::CONFLICT,
            "Allocation exceeds remaining external receivable",
        );
    }
    let invoice_allocated = match sqlx::query_scalar::<_, rust_decimal::Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN external_invoices linked_external ON linked_external.id = allocation.external_invoice_id
           WHERE allocation.patient_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND linked_external.status <> 'cancelled'"#,
    )
    .bind(body.patient_invoice_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "sum patient invoice source allocations");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to allocate receivable");
        }
    };
    let invoice_total = patient_invoice
        .try_get::<rust_decimal::Decimal, _>("total_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        - patient_invoice
            .try_get::<rust_decimal::Decimal, _>("credited_amount")
            .unwrap_or(rust_decimal::Decimal::ZERO);
    if invoice_allocated + amount > invoice_total {
        return err(
            StatusCode::CONFLICT,
            "Allocation exceeds adjusted patient invoice total",
        );
    }

    let allocation_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO external_invoice_patient_invoice_allocations (
               request_id, external_invoice_id, patient_invoice_id, amount_gross, created_by
           ) VALUES ($1, $2, $3, $4, $5)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(external_invoice_id)
    .bind(body.patient_invoice_id)
    .bind(amount)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(error) => {
            tracing::warn!(error = %error, "insert external invoice allocation rejected");
            return err(
                StatusCode::CONFLICT,
                "Allocation conflicts with current balances",
            );
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, "commit external invoice allocation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to allocate receivable",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "allocate_external_invoice_receivable",
        Some(auth.user_id),
        "external_invoice",
        Some(external_invoice_id),
        serde_json::json!({
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "patient_invoice_id": body.patient_invoice_id,
            "amount_gross": amount.to_string(),
            "currency": currency,
        }),
    ));
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.external_invoice_allocation_created",
        order_id,
        serde_json::json!({
            "external_invoice_id": external_invoice_id,
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "patient_invoice_id": body.patient_invoice_id,
        }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(serde_json::json!({ "id": allocation_id })),
    )
        .into_response()
}

pub(super) async fn reverse_external_invoice_allocation<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id, allocation_id)): Path<(Uuid, Uuid, Uuid)>,
    Json(body): Json<ReverseExternalInvoiceAllocationRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEconomics) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let note = body.note.trim();
    if note.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal note is required",
        );
    }

    let result = sqlx::query(
        r#"UPDATE external_invoice_patient_invoice_allocations allocation
           SET reversed_at = now(), reversed_by = $1, reversal_note = $2
           FROM external_invoices external
           WHERE allocation.id = $3
             AND allocation.external_invoice_id = $4
             AND external.id = allocation.external_invoice_id
             AND external.order_id = $5
             AND allocation.reversed_at IS NULL"#,
    )
    .bind(auth.user_id)
    .bind(note)
    .bind(allocation_id)
    .bind(external_invoice_id)
    .bind(order_id)
    .execute(&state.db)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::CONFLICT, "Active allocation not found"),
        Err(error) => {
            tracing::error!(error = %error, "reverse external invoice allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse allocation",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "reverse_external_invoice_receivable_allocation",
        Some(auth.user_id),
        "external_invoice",
        Some(external_invoice_id),
        serde_json::json!({
            "allocation_id": allocation_id,
            "note": note,
        }),
    ));
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.external_invoice_allocation_reversed",
        order_id,
        serde_json::json!({
            "external_invoice_id": external_invoice_id,
            "allocation_id": allocation_id,
        }),
    )
    .await;

    Json(serde_json::json!({ "ok": true })).into_response()
}

pub(super) async fn update_external_invoice<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateExternalInvoiceRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let status = body
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(value) = status
        && !is_valid_external_invoice_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice status",
        );
    }

    let current = match sqlx::query(
        r#"SELECT status, paid_by, amount_net, amount_vat, amount_gross,
                  UPPER(currency) AS currency, order_leistung_id, provider_id, updated_at,
                  invoice_date, due_date
           FROM external_invoices
           WHERE id = $1 AND order_id = $2"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "External invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "load external invoice status");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    };
    let current_status = current.try_get::<String, _>("status").unwrap_or_default();
    let current_paid_by = current
        .try_get::<String, _>("paid_by")
        .unwrap_or_else(|_| "unpaid".to_string());
    if let Some(next_status) = status
        && !is_valid_external_invoice_transition(&current_status, next_status)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!(
                "External invoice status cannot change from {current_status} to {next_status}"
            ),
        );
    }
    if let Some(next_status) = status
        && next_status != current_status
        && !can_decide_external_invoice_payment(auth.role, next_status)
    {
        return external_invoice_payment_decision_forbidden();
    }
    if status == Some("cancelled") && current_status != "cancelled" {
        match external_invoice_active_allocation_count(&state.db, external_invoice_id).await {
            Ok(0) => {}
            Ok(_) => return external_invoice_allocations_block_cancellation(),
            Err(error) => {
                tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "count external invoice allocations before cancellation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        }
    }
    let mut paid_by = body
        .paid_by
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if status == Some("paid") && paid_by.is_none() && current_paid_by == "unpaid" {
        paid_by = Some("agency");
    }
    if let Some(value) = paid_by
        && !is_valid_external_invoice_paid_by(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice payer",
        );
    }
    let effective_status = status.unwrap_or(&current_status);
    let effective_paid_by = paid_by.unwrap_or(&current_paid_by);
    if !external_invoice_payment_state_is_consistent(effective_status, effective_paid_by) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Paid external invoices require patient or agency as payer",
        );
    }
    if effective_status == "paid"
        && effective_paid_by == "agency"
        && !(current_status == "paid" && current_paid_by == "agency")
    {
        return err(
            StatusCode::CONFLICT,
            "Record the provider payment in company settlements",
        );
    }
    if let Err(resp) = validate_provider_doctor_context(&state, body.provider_id, None).await {
        return resp;
    }
    let invoice_date = match parse_optional_invoice_date(body.invoice_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let due_date = match parse_optional_order_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let mut amount_net = match body
        .amount_net
        .map(|value| money_decimal_from_f64(value, "External invoice net amount"))
        .transpose()
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut amount_vat = match body
        .amount_vat
        .map(|value| money_decimal_from_f64(value, "External invoice VAT amount"))
        .transpose()
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut amount_gross = match body
        .amount_gross
        .map(|value| money_decimal_from_f64(value, "External invoice gross amount"))
        .transpose()
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_uppercase());
    let notes = body.notes.as_deref().map(str::trim).map(str::to_string);
    let effective_amount_net = amount_net.unwrap_or_else(|| {
        current
            .try_get::<rust_decimal::Decimal, _>("amount_net")
            .unwrap_or(rust_decimal::Decimal::ZERO)
    });
    if invoice_date.is_some() || due_date.is_some() {
        let stored = |column: &str| {
            current
                .try_get::<Option<chrono::NaiveDate>, _>(column)
                .unwrap_or_default()
        };
        if let Err(response) = ensure_due_not_before_invoice_date(
            invoice_date.or_else(|| stored("invoice_date")),
            due_date.or_else(|| stored("due_date")),
        ) {
            return response;
        }
    }
    let effective_amount_vat = amount_vat.unwrap_or_else(|| {
        current
            .try_get::<rust_decimal::Decimal, _>("amount_vat")
            .unwrap_or(rust_decimal::Decimal::ZERO)
    });
    let effective_amount_gross = amount_gross.unwrap_or_else(|| {
        current
            .try_get::<rust_decimal::Decimal, _>("amount_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO)
    });
    let normalized_amounts = match validate_money_components(
        effective_amount_net,
        effective_amount_vat,
        effective_amount_gross,
        "External invoice",
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    if amount_net.is_some() {
        amount_net = Some(normalized_amounts.0);
    }
    if amount_vat.is_some() {
        amount_vat = Some(normalized_amounts.1);
    }
    if amount_gross.is_some() {
        amount_gross = Some(normalized_amounts.2);
    }
    if body.clear_order_leistung.unwrap_or(false) && body.order_leistung_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose either a service or clear the service assignment",
        );
    }
    let current_order_leistung_id = current
        .try_get::<Option<Uuid>, _>("order_leistung_id")
        .unwrap_or_default();
    let effective_order_leistung_id = if body.clear_order_leistung.unwrap_or(false) {
        None
    } else {
        body.order_leistung_id.or(current_order_leistung_id)
    };
    if let Some(line_id) = current_order_leistung_id
        && ((status == Some("cancelled") && current_status != "cancelled")
            || effective_order_leistung_id != current_order_leistung_id)
    {
        match basket::outlay_supplier_invoice_leave_refusal(&state.db, line_id).await {
            Ok(None) => {}
            Ok(Some(response)) => return response,
            Err(error) => {
                tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "check the outlay of a supplier invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        }
    }
    if effective_order_leistung_id.is_none() && effective_status != "cancelled" {
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1 FROM order_leistungen
                   WHERE order_id = $1 AND is_cost_passthrough AND status <> 'cancelled'
               )"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(serde_json::json!({
                        "error": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                        "code": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                        "field": "order_leistung_id",
                        "message": "Choose the order service this supplier invoice belongs to",
                    })),
                )
                    .into_response();
            }
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "load pass-through lines for external invoice update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        }
    }
    let order_currency = match sqlx::query_scalar::<_, String>(
        "SELECT UPPER(currency) FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order currency for external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    };
    let effective_currency = currency.as_deref().unwrap_or_else(|| {
        current
            .try_get::<&str, _>("currency")
            .unwrap_or(order_currency.as_str())
    });
    if effective_currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice currency must match order currency",
        );
    }
    if let Some(service_id) = effective_order_leistung_id {
        let effective_provider_id = body.provider_id.or_else(|| {
            current
                .try_get::<Option<Uuid>, _>("provider_id")
                .unwrap_or_default()
        });
        let valid_service = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM order_leistungen
                   WHERE id = $1 AND order_id = $2 AND UPPER(currency) = $3
                     AND (provider_id IS NULL OR $4::uuid IS NULL OR provider_id = $4)
               )"#,
        )
        .bind(service_id)
        .bind(order_id)
        .bind(&order_currency)
        .bind(effective_provider_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, service_id = %service_id, "validate external invoice service update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        };
        if !valid_service {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "External invoice service must belong to the same order and currency",
            );
        }
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "begin external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    };
    let update_result = sqlx::query(
        r#"UPDATE external_invoices
           SET provider_id = COALESCE($3, provider_id),
               order_leistung_id = CASE WHEN $16 THEN NULL ELSE COALESCE($17, order_leistung_id) END,
               invoice_date = COALESCE($4, invoice_date),
               due_date = COALESCE($5, due_date),
               amount_net = COALESCE($6, amount_net),
               amount_vat = COALESCE($7, amount_vat),
               amount_gross = COALESCE($8, amount_gross),
               currency = COALESCE($9, currency),
               -- An overdue invoice whose due date moves to today or later is
               -- approved (payable) again; the scheduler marks it overdue anew
               -- once the new date passes.
               status = CASE
                   WHEN COALESCE($10, status) = 'overdue'
                        AND COALESCE($5, due_date) >= $20 THEN 'approved'
                   ELSE COALESCE($10, status)
               END,
               paid_by = COALESCE($11, paid_by),
               service_delivered = COALESCE($12, service_delivered),
               notes = CASE
                   WHEN $13 IS NULL THEN notes
                   ELSE NULLIF($13, '')
               END,
               received_at = CASE
                   WHEN COALESCE($10, status) IN ('received', 'approved', 'paid', 'overdue')
                        AND received_at IS NULL THEN now()
                   ELSE received_at
               END,
               paid_at = CASE
                   WHEN COALESCE($10, status) = 'paid' AND paid_at IS NULL THEN now()
                   WHEN COALESCE($10, status) <> 'paid' THEN NULL
                   ELSE paid_at
               END
           WHERE id = $1
             AND order_id = $2
             AND status = $14
             AND paid_by = $15
             AND order_leistung_id IS NOT DISTINCT FROM $18
             AND updated_at = $19
           RETURNING id, status"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .bind(body.provider_id)
    .bind(invoice_date)
    .bind(due_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(status)
    .bind(paid_by)
    .bind(body.service_delivered)
    .bind(notes)
    .bind(&current_status)
    .bind(&current_paid_by)
    .bind(body.clear_order_leistung.unwrap_or(false))
    .bind(body.order_leistung_id)
    .bind(current_order_leistung_id)
    .bind(
        current
            .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")
            .unwrap_or_else(|_| chrono::Utc::now()),
    )
    .bind(gmed_doc_engine::app_time::today())
    .fetch_optional(&mut *transaction)
    .await;
    if let Ok(Some(row)) = &update_result {
        let new_status = row.try_get::<String, _>("status").unwrap_or_default();
        match gmed_mod_invoices::invoices::sync_external_invoice_accounting_entries_tx(
            &mut transaction,
            external_invoice_id,
            Some(auth.user_id),
        )
        .await
        {
            Ok(None) => {}
            Ok(Some(available)) => {
                return gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(
                    available,
                );
            }
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "sync external invoice accounting entries on update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice accounting ledger",
                );
            }
        }
        if let Err(error) = audit::write_in_transaction(
            &mut transaction,
            &audit::domain_event(
                "update_external_invoice".to_string(),
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "external_invoice_id": external_invoice_id,
                    "status": status,
                    "previous_status": current_status,
                    "new_status": new_status,
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "audit external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
        if let Err(error) = transaction.commit().await {
            if let Some(response) =
                gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                    &error,
                )
            {
                return response;
            }
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "commit external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    }
    match update_result {
        Ok(Some(_)) => {
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.external_invoice_updated",
                order_id,
                serde_json::json!({
                    "external_invoice_id": external_invoice_id,
                    "status": status,
                }),
            )
            .await;
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(None) => err(
            StatusCode::CONFLICT,
            "External invoice changed concurrently; reload and try again",
        ),
        Err(error) => {
            if let Some(response) = external_invoice_guard_response(&error) {
                return response;
            }
            tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "update external invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            )
        }
    }
}
