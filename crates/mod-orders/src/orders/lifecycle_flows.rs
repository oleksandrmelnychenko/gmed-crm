use super::*;

pub(super) async fn update_status<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<StatusRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEdit) {
        return response;
    }
    let requested_status = body.status.trim().to_lowercase();
    let discards_draft = requested_status == "cancelled"
        && match deps.can_discard_draft(&state, &auth, order_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    if !discards_draft {
        match can_access_order(&state, &auth, order_id, None, &deps).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(response) => return response,
        }
    }

    if !is_valid_order_status(&requested_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid order status");
    }

    let context = match sqlx::query(
        r#"SELECT phase, status,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order status context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order status",
            );
        }
    };
    let current_status: String = context.try_get("status").unwrap_or_default();
    let current_phase: String = context.try_get("phase").unwrap_or_default();
    if current_status == requested_status {
        return Json(serde_json::json!({"ok": true})).into_response();
    }
    if !allowed_order_statuses(&current_status).contains(&requested_status.as_str()) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("Order status cannot change from {current_status} to {requested_status}"),
        );
    }

    if requested_status == "cancelled" {
        let reason = match normalize_order_cancellation_reason(
            body.reason.as_deref().or(body.note.as_deref()),
        ) {
            Ok(value) => value,
            Err(response) => return response,
        };
        return cancel_order(&state, &auth, order_id, &reason, &deps).await;
    }

    let pause_reason = if requested_status == "paused" {
        let reason = body
            .reason
            .as_deref()
            .or(body.note.as_deref())
            .map(str::trim)
            .unwrap_or_default();
        if !(3..=1000).contains(&reason.chars().count()) {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_pause_reason_length",
                "A pause reason of 3 to 1000 characters is required",
            );
        }
        Some(reason.to_string())
    } else {
        None
    };

    if requested_status == "completed" {
        if current_phase != "followup" {
            return lifecycle_gate_err(
                "completed",
                &["Order must reach the follow-up phase before completion".to_string()],
            );
        }
        let patient_id = context
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let Some(patient_id) = patient_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be linked to a patient before completion",
            );
        };
        let process_gates =
            match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
                Ok(value) => value,
                Err(response) => return response,
            };
        let blockers = match load_order_completion_blockers(&state, order_id, &process_gates).await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !blockers.is_empty() {
            return lifecycle_gate_err("completed", &blockers);
        }
    }

    let note = pause_reason.or_else(|| {
        body.note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    });
    let payload = serde_json::json!({
        "from_status": current_status,
        "status": requested_status,
        "phase": current_phase,
        "note": note,
    });
    let failed = |error: sqlx::Error, step: &str| {
        tracing::error!(error = %error, order_id = %order_id, step, "update order status");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin"),
    };
    let locked = match sqlx::query(
        r#"SELECT o.phase, o.status,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1
           FOR NO KEY UPDATE OF o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock"),
    };
    let locked_status: String = locked.try_get("status").unwrap_or_default();
    let locked_phase: String = locked.try_get("phase").unwrap_or_default();
    if locked_status != current_status || locked_phase != current_phase {
        return err(
            StatusCode::CONFLICT,
            "The order status changed meanwhile; reload the order and try again",
        );
    }
    if requested_status == "completed" {
        let Some(locked_patient_id) = locked
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default()
        else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be linked to a patient before completion",
            );
        };
        let process_gates =
            match load_order_process_readiness(&state, order_id, Some(locked_patient_id)).await {
                Ok(value) => value,
                Err(response) => return response,
            };
        let blockers = match load_order_completion_blockers(&state, order_id, &process_gates).await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !blockers.is_empty() {
            return lifecycle_gate_err("completed", &blockers);
        }
    }
    let updated = match sqlx::query(
        r#"UPDATE orders
           SET status = $2
           WHERE id = $1 AND status = $3 AND phase = $4"#,
    )
    .bind(order_id)
    .bind(&requested_status)
    .bind(&current_status)
    .bind(&current_phase)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected() > 0,
        Err(error) => return failed(error, "update"),
    };
    if updated {
        if let Err(error) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "update_order_status",
                Some(auth.user_id),
                "order",
                Some(order_id),
                payload.clone(),
            ),
        )
        .await
        {
            return failed(error, "audit");
        }
        let subscription_change = match (current_status.as_str(), requested_status.as_str()) {
            ("active", "paused") => Some(("active", "paused", "pause_patient_service_package")),
            ("paused", "active") => Some(("paused", "active", "resume_patient_service_package")),
            _ => None,
        };
        if let Some((from, to, action)) = subscription_change {
            let changed = match sqlx::query_as::<_, (Uuid, Uuid)>(
                r#"UPDATE patient_service_packages
                   SET status = $3, updated_at = now()
                   WHERE order_id = $1 AND status = $2
                   RETURNING id, patient_id"#,
            )
            .bind(order_id)
            .bind(from)
            .bind(to)
            .fetch_all(&mut *tx)
            .await
            {
                Ok(rows) => rows,
                Err(error) => return failed(error, "subscription"),
            };
            for (patient_service_package_id, patient_id) in changed {
                if let Err(error) = audit::write_in_transaction(
                    &mut tx,
                    &audit::domain_event(
                        action,
                        Some(auth.user_id),
                        "patient",
                        Some(patient_id),
                        serde_json::json!({
                            "patient_service_package_id": patient_service_package_id,
                            "order_id": order_id,
                            "from_status": from,
                            "status": to,
                        }),
                    ),
                )
                .await
                {
                    return failed(error, "subscription audit");
                }
            }
        }
        if let Err(error) = tx.commit().await {
            return failed(error, "commit");
        }
    }
    if !updated {
        return err(
            StatusCode::CONFLICT,
            "The order status changed meanwhile; reload the order and try again",
        );
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.status_changed",
        order_id,
        payload,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) struct OrderCancellation {
    pub(super) previous_status: String,
    pub(super) phase: String,
    pub(super) cancelled_services: Vec<serde_json::Value>,
    pub(super) cancelled_service_ids: Vec<Uuid>,
    pub(super) cancelled_appointment_ids: Vec<Uuid>,
    pub(super) cancelled_past_appointment_ids: Vec<Uuid>,
    pub(super) kept_past_appointment_ids: Vec<Uuid>,
    pub(super) cancelled_concierge_service_ids: Vec<Uuid>,
    pub(super) kept_concierge_service_ids: Vec<Uuid>,
    pub(super) concierge_decision_notifications:
        Vec<gmed_mod_concierge::concierge_service_tasks::PendingBookingDecisionNotification>,
    pub(super) closed_quotes: Vec<gmed_mod_contracts::contracts::ClosedOrderQuote>,
    pub(super) rejected_amendment_ids: Vec<Uuid>,
    pub(super) settlement: Option<serde_json::Value>,
    pub(super) checklist_changes: Vec<gmed_mod_concierge::workflow_checklists::ChecklistItemSync>,
    pub(super) draft_invoices: Vec<serde_json::Value>,
}

impl OrderCancellation {
    pub(super) fn summary_json(&self, reason: Option<&str>) -> serde_json::Value {
        serde_json::json!({
            "reason": reason,
            "previous_status": self.previous_status,
            "phase": self.phase,
            "cancelled_services": self.cancelled_services,
            "cancelled_appointment_ids": self.cancelled_appointment_ids,
            "cancelled_past_appointment_ids": self.cancelled_past_appointment_ids,
            "kept_past_appointment_ids": self.kept_past_appointment_ids,
            "cancelled_concierge_service_ids": self.cancelled_concierge_service_ids,
            "kept_concierge_service_ids": self.kept_concierge_service_ids,
            "closed_quotes": self
                .closed_quotes
                .iter()
                .map(|quote| serde_json::json!({
                    "id": quote.id,
                    "quote_number": quote.quote_number,
                    "previous_status": quote.previous_status,
                }))
                .collect::<Vec<_>>(),
            "rejected_amendment_ids": self.rejected_amendment_ids,
            "settlement": self.settlement,
            "draft_invoices": self.draft_invoices,
        })
    }
}

pub(super) fn normalize_order_cancellation_reason(
    reason: Option<&str>,
) -> Result<String, axum::response::Response> {
    let reason = reason.map(str::trim).unwrap_or_default();
    let reason_len = reason.chars().count();
    if !(3..=1000).contains(&reason_len)
        || reason
            == gmed_mod_invoices::invoices::termination_settlements::CONTRACT_TERMINATED_REASON
        || reason == LEAD_ARCHIVED_CANCELLATION_REASON
        || reason == LEAD_DELETED_CANCELLATION_REASON
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancellation reason of 3 to 1000 characters is required",
        ));
    }
    Ok(reason.to_string())
}

pub(super) async fn draft_invoices_of_planned_services(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
) -> Result<Vec<serde_json::Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT invoice.id, invoice.total_gross, UPPER(invoice.currency) AS currency
           FROM invoices invoice
           WHERE invoice.status = 'draft'
             AND (
                 (invoice.invoice_type = 'advance' AND invoice.order_id = $1)
                 OR (
                     invoice.invoice_type <> 'advance'
                     AND EXISTS (
                         SELECT 1
                         FROM order_leistungen service
                         WHERE service.order_id = $1
                           AND service.status = 'planned'
                           AND (
                               EXISTS (
                                   SELECT 1
                                   FROM invoice_order_line_allocations allocation
                                   WHERE allocation.invoice_id = invoice.id
                                     AND allocation.order_leistung_id = service.id
                               )
                               OR invoice.line_items @> jsonb_build_array(
                                   jsonb_build_object('source_order_leistung_id', service.id::text)
                               )
                           )
                     )
                 )
             )
           ORDER BY invoice.created_at, invoice.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "total_gross": row
                    .try_get::<rust_decimal::Decimal, _>("total_gross")
                    .map(money::money_string)
                    .unwrap_or_default(),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) async fn cancel_order_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    actor_id: Uuid,
    reason: &str,
    deps: &impl OrdersDeps,
) -> Result<OrderCancellation, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, "cancel order");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        )
    };

    let order = sqlx::query("SELECT status, phase FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(failed)?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;
    let previous_status: String = order.try_get("status").unwrap_or_default();
    let phase: String = order.try_get("phase").unwrap_or_default();
    if !allowed_order_statuses(&previous_status).contains(&"cancelled") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("Order status cannot change from {previous_status} to cancelled"),
        ));
    }

    gmed_mod_contracts::contracts::lock_open_order_quotes_tx(tx, order_id)
        .await
        .map_err(failed)?;
    let draft_invoices = draft_invoices_of_planned_services(tx, order_id)
        .await
        .map_err(failed)?;

    let service_rows = sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = $3
           WHERE order_id = $1
             AND status = 'planned'
           RETURNING id,
                     COALESCE(NULLIF(BTRIM(agency_service_name_snapshot), ''), description) AS description,
                     quantity, unit_price_snapshot, vat_rate_snapshot, is_cost_passthrough,
                     discount_percent, UPPER(currency) AS currency"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .bind(reason)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;
    let mut cancelled_service_ids = Vec::with_capacity(service_rows.len());
    let mut cancelled_services = Vec::with_capacity(service_rows.len());
    for row in &service_rows {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let quantity = row
            .try_get::<rust_decimal::Decimal, _>("quantity")
            .unwrap_or_default();
        let vat_rate = if row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false)
        {
            rust_decimal::Decimal::ZERO
        } else {
            row.try_get::<rust_decimal::Decimal, _>("vat_rate_snapshot")
                .unwrap_or_default()
        };
        let amounts = money::line_amounts(
            quantity,
            row.try_get::<rust_decimal::Decimal, _>("unit_price_snapshot")
                .unwrap_or_default(),
            vat_rate,
            row.try_get::<rust_decimal::Decimal, _>("discount_percent")
                .unwrap_or_default(),
        );
        cancelled_service_ids.push(id);
        cancelled_services.push(serde_json::json!({
            "id": id,
            "description": row.try_get::<String, _>("description").unwrap_or_default(),
            "quantity": quantity.normalize().to_string(),
            "gross": money::money_string(amounts.gross),
            "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
        }));
    }

    let appointments = deps
        .cancel_open_order_appointments_in_tx(tx, order_id, actor_id)
        .await?;

    let (cancelled_concierge_service_ids, kept_concierge_service_ids, closed_concierge) =
        if reason == LEAD_ARCHIVED_CANCELLATION_REASON {
            Default::default()
        } else {
            gmed_mod_concierge::concierge_service_tasks::close_services_of_cancelled_order_in_tx(
                tx, order_id, actor_id,
            )
            .await
            .map_err(failed)?
        };

    let mut checklist_changes =
        gmed_mod_concierge::workflow_checklists::resolve_items_of_cancelled_order_in_tx(
            tx, order_id, actor_id,
        )
        .await
        .map_err(failed)?;
    checklist_changes.extend(closed_concierge.checklist_changes);

    if reason != LEAD_ARCHIVED_CANCELLATION_REASON {
        sqlx::query(
            r#"UPDATE tasks
               SET status = 'cancelled', updated_at = now()
               WHERE order_id = $1
                 AND concierge_service_id IS NULL
                 AND status NOT IN ('completed', 'cancelled')
                 AND deleted_at IS NULL"#,
        )
        .bind(order_id)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    }

    let closed_quotes =
        gmed_mod_contracts::contracts::close_open_order_quotes_for_cancelled_order_tx(
            tx, order_id, actor_id,
        )
        .await
        .map_err(failed)?;

    let rejected_amendment_ids = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE order_amendments
           SET status = 'rejected', decided_by = $2, decided_at = now(), decision_note = $3
           WHERE order_id = $1 AND status = 'pending'
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .bind(format!("Auftrag storniert: {reason}"))
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;

    sqlx::query(
        r#"UPDATE orders
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = $3,
               total_estimated = COALESCE(order_service_total_gross(id), total_estimated)
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;

    let settlement =
        gmed_mod_invoices::invoices::termination_settlements::compute_order_settlement(
            tx, order_id,
        )
        .await
        .map_err(failed)?
        .map(|settlement| settlement.preview_json());

    Ok(OrderCancellation {
        previous_status,
        phase,
        cancelled_services,
        cancelled_service_ids,
        cancelled_appointment_ids: appointments.cancelled,
        cancelled_past_appointment_ids: appointments.cancelled_past,
        kept_past_appointment_ids: appointments.kept_past,
        cancelled_concierge_service_ids,
        kept_concierge_service_ids,
        concierge_decision_notifications: closed_concierge.decision_notifications,
        closed_quotes,
        rejected_amendment_ids,
        settlement,
        checklist_changes,
        draft_invoices,
    })
}

pub(super) async fn cancel_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    reason: &str,
    deps: &impl OrdersDeps,
) -> axum::response::Response {
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, %order_id, "begin order cancellation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order status",
            );
        }
    };
    let cancellation = match cancel_order_in_tx(&mut tx, order_id, auth.user_id, reason, deps).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if !cancellation.draft_invoices.is_empty() {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "order_services_on_draft_invoice",
                "message": "Planned services of the order are on a draft invoice; cancel the draft invoice first, then the order",
                "draft_invoices": cancellation.draft_invoices,
            })),
        )
            .into_response();
    }
    if let Err(error) =
        gmed_mod_invoices::invoices::termination_settlements::open_cancelled_order_settlement_tx(
            &mut tx,
            order_id,
            auth.user_id,
        )
        .await
    {
        tracing::error!(error = %error, %order_id, "open cancelled order settlement");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        );
    }
    let mut audit_events = vec![audit::domain_event(
        "cancel_order",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({
            "from_status": cancellation.previous_status,
            "status": "cancelled",
            "phase": cancellation.phase,
            "reason": reason,
            "cancelled_service_ids": cancellation.cancelled_service_ids,
            "cancelled_appointment_ids": cancellation.cancelled_appointment_ids,
            "cancelled_concierge_service_ids": cancellation.cancelled_concierge_service_ids,
            "kept_concierge_service_ids": cancellation.kept_concierge_service_ids,
            "closed_quote_ids": cancellation
                .closed_quotes
                .iter()
                .map(|quote| quote.id)
                .collect::<Vec<_>>(),
            "rejected_amendment_ids": cancellation.rejected_amendment_ids,
            "accrued_gross": cancellation.settlement.as_ref().map(|value| value["accrued_gross"].clone()),
            "invoiced_gross": cancellation.settlement.as_ref().map(|value| value["invoiced_gross"].clone()),
            "paid_gross": cancellation.settlement.as_ref().map(|value| value["paid_gross"].clone()),
            "balance_gross": cancellation.settlement.as_ref().map(|value| value["balance_gross"].clone()),
        }),
    )];
    audit_events.extend(cancellation.closed_quotes.iter().map(|quote| {
        audit::domain_event(
            "close_quote_for_cancelled_order",
            Some(auth.user_id),
            "quote",
            Some(quote.id),
            serde_json::json!({
                "quote_number": quote.quote_number,
                "previous_status": quote.previous_status,
                "status": "rejected",
                "order_id": order_id,
            }),
        )
    }));
    audit_events.extend(cancellation.cancelled_service_ids.iter().map(|service_id| {
        audit::domain_event(
            "cancel_order_service",
            Some(auth.user_id),
            "order_leistung",
            Some(*service_id),
            serde_json::json!({
                "order_id": order_id,
                "previous_status": "planned",
                "reason": reason,
                "cause": "order_cancelled",
            }),
        )
    }));
    audit_events.extend(
        cancellation
            .rejected_amendment_ids
            .iter()
            .map(|amendment_id| {
                audit::domain_event(
                    "reject_order_amendment",
                    Some(auth.user_id),
                    "order_amendment",
                    Some(*amendment_id),
                    serde_json::json!({
                        "order_id": order_id,
                        "previous_status": "pending",
                        "status": "rejected",
                        "cause": "order_cancelled",
                    }),
                )
            }),
    );
    for event in &audit_events {
        if let Err(error) = audit::write_in_transaction(&mut tx, event).await {
            tracing::error!(error = %error, %order_id, action = %event.action, "audit order cancellation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order status",
            );
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, %order_id, "commit order cancellation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        );
    }

    for quote in &cancellation.closed_quotes {
        gmed_server_core::realtime::publish_quote_event(
            state,
            Some(auth.user_id),
            "quote.status_changed",
            quote.id,
            serde_json::json!({
                "status": "rejected",
                "previous_status": quote.previous_status,
                "order_id": order_id,
                "reason": "order_cancelled",
            }),
        )
        .await;
    }
    gmed_server_core::realtime::publish_order_event(
        state,
        Some(auth.user_id),
        "order.status_changed",
        order_id,
        serde_json::json!({
            "from_status": cancellation.previous_status,
            "status": "cancelled",
            "phase": cancellation.phase,
            "note": reason,
        }),
    )
    .await;
    deps.publish_cancelled_order_appointments(
        state,
        auth.user_id,
        order_id,
        &cancellation.cancelled_appointment_ids,
        "order_cancelled",
    )
    .await;
    gmed_mod_concierge::workflow_checklists::publish_checklist_item_changes(
        state,
        auth.user_id,
        &cancellation.checklist_changes,
    )
    .await;
    gmed_mod_concierge::concierge_service_tasks::publish_booking_decision_notifications(
        state,
        &cancellation.concierge_decision_notifications,
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "status": "cancelled",
        "cancellation": cancellation.summary_json(Some(reason)),
    }))
    .into_response()
}

pub const LEAD_ARCHIVED_CANCELLATION_REASON: &str = "lead_archived";

pub const LEAD_DELETED_CANCELLATION_REASON: &str = "lead_deleted";

pub struct WithdrawnLeadOrder {
    pub(super) order_id: Uuid,
    pub(super) reason: &'static str,
    pub(super) cancellation: OrderCancellation,
}

pub async fn withdraw_lead_orders_in_tx_with_deps(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor_id: Uuid,
    reason: &'static str,
    lead_reason: &str,
    deps: &impl OrdersDeps,
) -> Result<Vec<WithdrawnLeadOrder>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %lead_id, "withdraw lead orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to withdraw the lead's order",
        )
    };
    let order_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM orders
           WHERE source_lead_id = $1
             AND status IN ('active', 'paused')
             AND (patient_id IS NULL OR intake_state = 'draft')
           ORDER BY created_at, id
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;
    if order_ids.is_empty() {
        return Ok(Vec::new());
    }

    let invoiced: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
                   SELECT 1 FROM invoices
                   WHERE order_id = ANY($1) AND status <> 'cancelled'
               ) OR EXISTS (
                   SELECT 1 FROM external_invoices
                   WHERE order_id = ANY($1) AND status <> 'cancelled'
               )"#,
    )
    .bind(&order_ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(failed)?;
    if invoiced {
        return Err(err(
            StatusCode::CONFLICT,
            "The lead's order already has invoices; settle or cancel the order in the order card before closing the lead",
        ));
    }

    let mut withdrawn = Vec::with_capacity(order_ids.len());
    for order_id in order_ids {
        let cancellation = cancel_order_in_tx(tx, order_id, actor_id, reason, deps).await?;
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "cancel_order",
                Some(actor_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "from_status": cancellation.previous_status,
                    "status": "cancelled",
                    "phase": cancellation.phase,
                    "reason": reason,
                    "source_lead_id": lead_id,
                    "lead_reason": lead_reason,
                    "cancelled_service_ids": cancellation.cancelled_service_ids,
                    "cancelled_appointment_ids": cancellation.cancelled_appointment_ids,
                    "closed_quote_ids": cancellation
                        .closed_quotes
                        .iter()
                        .map(|quote| quote.id)
                        .collect::<Vec<_>>(),
                    "rejected_amendment_ids": cancellation.rejected_amendment_ids,
                }),
            ),
        )
        .await
        .map_err(failed)?;
        for quote in &cancellation.closed_quotes {
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    "close_quote_for_cancelled_order",
                    Some(actor_id),
                    "quote",
                    Some(quote.id),
                    serde_json::json!({
                        "quote_number": quote.quote_number,
                        "previous_status": quote.previous_status,
                        "status": "rejected",
                        "order_id": order_id,
                        "source_lead_id": lead_id,
                    }),
                ),
            )
            .await
            .map_err(failed)?;
        }
        withdrawn.push(WithdrawnLeadOrder {
            order_id,
            reason,
            cancellation,
        });
    }
    Ok(withdrawn)
}

pub async fn publish_withdrawn_lead_orders_with_deps(
    state: &AppState,
    actor_id: Uuid,
    withdrawn: &[WithdrawnLeadOrder],
    deps: &impl OrdersDeps,
) {
    for order in withdrawn {
        for quote in &order.cancellation.closed_quotes {
            gmed_server_core::realtime::publish_quote_event(
                state,
                Some(actor_id),
                "quote.status_changed",
                quote.id,
                serde_json::json!({
                    "status": "rejected",
                    "previous_status": quote.previous_status,
                    "order_id": order.order_id,
                    "reason": "order_cancelled",
                }),
            )
            .await;
        }
        gmed_server_core::realtime::publish_order_event(
            state,
            Some(actor_id),
            "order.status_changed",
            order.order_id,
            serde_json::json!({
                "from_status": order.cancellation.previous_status,
                "status": "cancelled",
                "phase": order.cancellation.phase,
                "note": order.reason,
            }),
        )
        .await;
        deps.publish_cancelled_order_appointments(
            state,
            actor_id,
            order.order_id,
            &order.cancellation.cancelled_appointment_ids,
            "order_cancelled",
        )
        .await;
    }
}

pub async fn reopen_withdrawn_lead_orders_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<Uuid>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %lead_id, "reopen lead orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reopen the lead's order",
        )
    };
    let orders = sqlx::query(
        r#"SELECT id, cancelled_at, cancelled_by
           FROM orders
           WHERE source_lead_id = $1
             AND status = 'cancelled'
             AND cancellation_reason = $2
             AND (patient_id IS NULL OR intake_state = 'draft')
           ORDER BY created_at, id
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .bind(LEAD_ARCHIVED_CANCELLATION_REASON)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;

    let mut reopened = Vec::with_capacity(orders.len());
    for order in orders {
        let order_id: Uuid = order.try_get("id").map_err(failed)?;
        let cancelled_at: Option<chrono::DateTime<chrono::Utc>> =
            order.try_get("cancelled_at").map_err(failed)?;
        let restored_service_ids: Vec<Uuid> = sqlx::query_scalar(
            r#"UPDATE order_leistungen
               SET status = 'planned',
                   cancelled_at = NULL,
                   cancelled_by = NULL,
                   cancellation_reason = NULL
               WHERE order_id = $1
                 AND status = 'cancelled'
                 AND cancellation_reason = $2
                 AND cancelled_at IS NOT DISTINCT FROM $3
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(LEAD_ARCHIVED_CANCELLATION_REASON)
        .bind(cancelled_at)
        .fetch_all(&mut **tx)
        .await
        .map_err(failed)?;
        sqlx::query(
            r#"UPDATE orders
               SET status = 'active',
                   cancelled_at = NULL,
                   cancelled_by = NULL,
                   cancellation_reason = NULL,
                   total_estimated = COALESCE(order_service_total_gross(id), total_estimated)
               WHERE id = $1"#,
        )
        .bind(order_id)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "reopen_lead_order",
                Some(actor_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "from_status": "cancelled",
                    "status": "active",
                    "source_lead_id": lead_id,
                    "previous_reason": LEAD_ARCHIVED_CANCELLATION_REASON,
                    "previous_cancelled_at": cancelled_at,
                    "previous_cancelled_by": order
                        .try_get::<Option<Uuid>, _>("cancelled_by")
                        .unwrap_or_default(),
                    "restored_service_ids": restored_service_ids,
                }),
            ),
        )
        .await
        .map_err(failed)?;
        reopened.push(order_id);
    }
    Ok(reopened)
}

pub(super) async fn preview_order_cancellation<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEdit) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, %order_id, "begin order cancellation preview");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to preview order cancellation",
            );
        }
    };
    let result = cancel_order_in_tx(&mut tx, order_id, auth.user_id, "Vorschau", &deps).await;
    if let Err(error) = tx.rollback().await {
        tracing::error!(error = %error, %order_id, "roll back order cancellation preview");
    }
    match result {
        Ok(cancellation) => Json(cancellation.summary_json(None)).into_response(),
        Err(response) => response,
    }
}
