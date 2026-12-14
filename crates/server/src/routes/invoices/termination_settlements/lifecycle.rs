use super::*;

pub(crate) struct TerminatedOrder {
    order_id: Uuid,
    order_number: String,
    previous_status: String,
    settlement_id: Option<Uuid>,
    settlement_status: Option<&'static str>,
    accrued_gross: Decimal,
    invoiced_gross: Decimal,
    advance_invoiced_gross: Decimal,
    paid_gross: Decimal,
    balance_gross: Decimal,
    uninvoiced_gross: Decimal,
    cancelled_services: u64,
    flat_fees_due: u64,
    pub(crate) cancelled_appointment_ids: Vec<Uuid>,
    pub(crate) rejected_amendment_ids: Vec<Uuid>,
}

impl TerminatedOrder {
    pub(crate) fn order_id(&self) -> Uuid {
        self.order_id
    }

    pub fn summary_json(&self) -> Value {
        json!({
            "order_id": self.order_id,
            "order_number": self.order_number,
            "settlement_id": self.settlement_id,
            "settlement_status": self.settlement_status,
            "accrued_gross": decimal_to_string(self.accrued_gross),
            "invoiced_gross": decimal_to_string(self.invoiced_gross),
            "advance_invoiced_gross": decimal_to_string(self.advance_invoiced_gross),
            "paid_gross": decimal_to_string(self.paid_gross),
            "balance_gross": decimal_to_string(self.balance_gross),
            "uninvoiced_gross": decimal_to_string(self.uninvoiced_gross),
            "cancelled_services": self.cancelled_services,
            "flat_fees_due": self.flat_fees_due,
            "cancelled_appointment_ids": self.cancelled_appointment_ids,
            "rejected_amendment_ids": self.rejected_amendment_ids,
        })
    }
}

pub(crate) struct DetachedDraftOrder {
    order_id: Uuid,
    order_number: String,
    source_lead_id: Option<Uuid>,
}

impl DetachedDraftOrder {
    pub fn summary_json(&self) -> Value {
        json!({
            "order_id": self.order_id,
            "order_number": self.order_number,
            "source_lead_id": self.source_lead_id,
        })
    }
}

pub(crate) async fn detach_draft_orders_tx(
    transaction: &mut Transaction<'_, Postgres>,
    contract_id: Uuid,
) -> Result<Vec<DetachedDraftOrder>, sqlx::Error> {
    let rows = sqlx::query(
        r#"UPDATE orders
           SET contract_id = NULL
           WHERE contract_id = $1 AND intake_state = 'draft'
           RETURNING id, order_number, source_lead_id"#,
    )
    .bind(contract_id)
    .fetch_all(&mut **transaction)
    .await?;
    let mut detached = Vec::with_capacity(rows.len());
    for row in rows {
        detached.push(DetachedDraftOrder {
            order_id: row.try_get("id")?,
            order_number: row.try_get("order_number").unwrap_or_default(),
            source_lead_id: row.try_get("source_lead_id").unwrap_or_default(),
        });
    }
    detached.sort_by(|a, b| a.order_number.cmp(&b.order_number));
    if detached.is_empty() {
        return Ok(detached);
    }
    let order_ids: Vec<Uuid> = detached.iter().map(|order| order.order_id).collect();
    sqlx::query(
        r#"UPDATE order_intakes
           SET data = jsonb_set(data, '{contract_id}', 'null'::jsonb),
               prepared_data = CASE
                   WHEN prepared_data ? 'contract_id'
                   THEN jsonb_set(prepared_data, '{contract_id}', 'null'::jsonb)
                   ELSE prepared_data
               END,
               revision = revision + 1,
               updated_at = now()
           WHERE order_id = ANY($1)
             AND data->>'contract_id' = $2::uuid::text"#,
    )
    .bind(&order_ids)
    .bind(contract_id)
    .execute(&mut **transaction)
    .await?;
    Ok(detached)
}

fn detached_draft_payload(order: &DetachedDraftOrder, contract_id: Uuid) -> Value {
    let mut payload = order.summary_json();
    payload["contract_id"] = json!(contract_id);
    payload["reason"] = json!(CONTRACT_TERMINATED_REASON);
    payload
}

fn terminated_order_payload(order: &TerminatedOrder, contract_id: Uuid) -> Value {
    let mut payload = order.summary_json();
    payload["contract_id"] = json!(contract_id);
    payload["from_status"] = json!(order.previous_status);
    payload["status"] = json!("cancelled");
    payload["cancellation_reason"] = json!(CONTRACT_TERMINATED_REASON);
    payload
}

pub(crate) async fn audit_termination_tx(
    transaction: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    contract_id: Uuid,
    orders: &[TerminatedOrder],
    drafts: &[DetachedDraftOrder],
) -> Result<(), sqlx::Error> {
    for order in orders {
        audit::write_in_transaction(
            transaction,
            &audit::domain_event(
                "terminate_order_for_contract",
                Some(actor_user_id),
                "order",
                Some(order.order_id),
                terminated_order_payload(order, contract_id),
            ),
        )
        .await?;
    }
    for order in drafts {
        audit::write_in_transaction(
            transaction,
            &audit::domain_event(
                "detach_draft_order_from_terminated_contract",
                Some(actor_user_id),
                "order",
                Some(order.order_id),
                detached_draft_payload(order, contract_id),
            ),
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn publish_detached_draft_orders(
    state: &AppState,
    actor_user_id: Uuid,
    contract_id: Uuid,
    orders: &[DetachedDraftOrder],
) {
    for order in orders {
        let payload = detached_draft_payload(order, contract_id);
        crate::realtime::publish_order_event(
            state,
            Some(actor_user_id),
            "order.contract_detached",
            order.order_id,
            payload,
        )
        .await;
    }
}

pub(crate) async fn terminate_open_orders_tx(
    transaction: &mut Transaction<'_, Postgres>,
    contract_id: Uuid,
    actor_user_id: Uuid,
) -> Result<Vec<TerminatedOrder>, sqlx::Error> {
    let orders = sqlx::query(
        r#"SELECT id, order_number, status
           FROM orders
           WHERE contract_id = $1 AND status IN ('active', 'paused')
             AND intake_state <> 'draft'
             AND phase <> 'followup'
           ORDER BY created_at, order_number
           FOR UPDATE"#,
    )
    .bind(contract_id)
    .fetch_all(&mut **transaction)
    .await?;

    let mut terminated = Vec::with_capacity(orders.len());
    for order in orders {
        let order_id = order.try_get::<Uuid, _>("id")?;
        let previous_status = order.try_get::<String, _>("status").unwrap_or_default();

        let flat_fees_due = sqlx::query(
            r#"UPDATE order_leistungen service
               SET status = 'delivered',
                   delivered_at = COALESCE(service.delivered_at, now())
               FROM agency_service_catalog catalog
               WHERE service.order_id = $1
                 AND service.status = 'planned'
                 AND catalog.id = service.agency_service_id
                 AND catalog.due_in_full_on_termination"#,
        )
        .bind(order_id)
        .execute(&mut **transaction)
        .await?
        .rows_affected();
        let cancelled_services = sqlx::query(
            "UPDATE order_leistungen SET status = 'cancelled' WHERE order_id = $1 AND status = 'planned'",
        )
        .bind(order_id)
        .execute(&mut **transaction)
        .await?
        .rows_affected();

        let settlement = compute_order_settlement(transaction, order_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;

        sqlx::query(
            r#"UPDATE orders
               SET status = 'cancelled',
                   cancellation_reason = $2,
                   cancelled_at = now()
               WHERE id = $1"#,
        )
        .bind(order_id)
        .bind(CONTRACT_TERMINATED_REASON)
        .execute(&mut **transaction)
        .await?;

        let (settlement_id, settlement_status) =
            match insert_settlement_tx(transaction, &settlement, Some(contract_id), actor_user_id)
                .await?
            {
                Some((settlement_id, status)) => (Some(settlement_id), Some(status)),
                None => (None, None),
            };

        terminated.push(TerminatedOrder {
            order_id,
            order_number: settlement.order_number.clone(),
            previous_status,
            settlement_id,
            settlement_status,
            accrued_gross: settlement.accrued_gross,
            invoiced_gross: settlement.invoiced_gross,
            advance_invoiced_gross: settlement.advance_invoiced_gross,
            paid_gross: settlement.paid_gross,
            balance_gross: settlement.balance_gross(),
            uninvoiced_gross: settlement.uninvoiced_gross(),
            cancelled_services,
            flat_fees_due,
            cancelled_appointment_ids: Vec::new(),
            rejected_amendment_ids: Vec::new(),
        });
    }
    Ok(terminated)
}

async fn insert_settlement_tx(
    transaction: &mut Transaction<'_, Postgres>,
    settlement: &OrderSettlement,
    contract_id: Option<Uuid>,
    actor_user_id: Uuid,
) -> Result<Option<(Uuid, &'static str)>, sqlx::Error> {
    let Some(patient_id) = settlement.patient_id else {
        return Ok(None);
    };
    let nothing_to_settle = settlement.accrued_gross.is_zero()
        && settlement.invoiced_gross.is_zero()
        && settlement.draft_gross.is_zero()
        && settlement.paid_gross.is_zero();
    let status = if nothing_to_settle { "settled" } else { "open" };
    let settlement_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_termination_settlements (
               order_id, patient_id, contract_id, terminated_at, currency,
               accrued_net, accrued_gross, invoiced_gross, paid_gross,
               balance_gross, uninvoiced_gross, lines, status,
               settled_at, settled_by, settlement_note, settled_balance_gross,
               created_by, to_credit_gross
           ) VALUES (
               $1, $2, $3, now(), $4,
               $5, $6, $7, $8,
               $9, $10, $11, $12,
               CASE WHEN $12 = 'settled' THEN now() END,
               CASE WHEN $12 = 'settled' THEN $13::uuid END,
               CASE WHEN $12 = 'settled' THEN 'Nothing accrued, invoiced or paid' END,
               CASE WHEN $12 = 'settled' THEN 0::numeric END,
               $13, $14
           )
           RETURNING id"#,
    )
    .bind(settlement.order_id)
    .bind(patient_id)
    .bind(contract_id)
    .bind(&settlement.currency)
    .bind(settlement.accrued_net)
    .bind(settlement.accrued_gross)
    .bind(settlement.invoiced_gross)
    .bind(settlement.paid_gross)
    .bind(settlement.balance_gross())
    .bind(settlement.uninvoiced_gross())
    .bind(settlement.lines_json())
    .bind(status)
    .bind(actor_user_id)
    .bind(settlement.to_credit_gross())
    .fetch_one(&mut **transaction)
    .await?;
    Ok(Some((settlement_id, status)))
}

pub(crate) async fn open_cancelled_order_settlement_tx(
    transaction: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    actor_user_id: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(order) = sqlx::query("SELECT contract_id, intake_state FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&mut **transaction)
        .await?
    else {
        return Ok(());
    };
    if order
        .try_get::<String, _>("intake_state")
        .unwrap_or_default()
        == "draft"
    {
        return Ok(());
    }
    let Some(settlement) = compute_order_settlement(transaction, order_id).await? else {
        return Ok(());
    };
    let contract_id = order
        .try_get::<Option<Uuid>, _>("contract_id")
        .unwrap_or_default();
    let Some((settlement_id, status)) =
        insert_settlement_tx(transaction, &settlement, contract_id, actor_user_id).await?
    else {
        return Ok(());
    };
    audit::write_in_transaction(
        transaction,
        &audit::domain_event(
            "open_cancelled_order_settlement",
            Some(actor_user_id),
            "order",
            Some(order_id),
            json!({
                "termination_settlement_id": settlement_id,
                "status": status,
                "accrued_gross": decimal_to_string(settlement.accrued_gross),
                "invoiced_gross": decimal_to_string(settlement.invoiced_gross),
                "paid_gross": decimal_to_string(settlement.paid_gross),
                "balance_gross": decimal_to_string(settlement.balance_gross()),
            }),
        ),
    )
    .await
}

pub(crate) async fn publish_terminated_orders(
    state: &AppState,
    actor_user_id: Uuid,
    contract_id: Uuid,
    orders: &[TerminatedOrder],
) {
    for order in orders {
        let payload = terminated_order_payload(order, contract_id);
        crate::realtime::publish_order_event(
            state,
            Some(actor_user_id),
            "order.status_changed",
            order.order_id,
            payload,
        )
        .await;
        crate::routes::appointments::publish_cancelled_order_appointments(
            state,
            actor_user_id,
            order.order_id,
            &order.cancelled_appointment_ids,
            "order_cancelled",
        )
        .await;
    }
}
