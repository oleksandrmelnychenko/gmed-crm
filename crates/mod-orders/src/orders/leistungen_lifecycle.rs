use super::*;

pub(super) const MAX_DELIVERY_CHUNKS: usize = 50;

pub(super) const LEISTUNG_SPLIT_NOT_ALLOWED: &str = "leistung_split_not_allowed";

#[derive(Deserialize)]
pub(super) struct DeliveryChunkRequest {
    pub(super) service_date: String,
    pub(super) quantity: serde_json::Value,
}

#[derive(Deserialize, Default)]
pub(super) struct DeliverLeistungRequest {
    #[serde(default)]
    pub(super) service_date: Option<String>,
    #[serde(default)]
    pub(super) deliveries: Option<Vec<DeliveryChunkRequest>>,
    #[serde(default)]
    pub(super) close_remainder: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlannedDeliveryChunk {
    pub(super) service_date: chrono::NaiveDate,
    pub(super) quantity: rust_decimal::Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DeliveryExecutionPlan {
    SingleInPlace {
        service_date: chrono::NaiveDate,
    },
    PartialKeepRemainder {
        remaining_quantity: rust_decimal::Decimal,
        chunks: Vec<PlannedDeliveryChunk>,
    },
    DeliverInPlaceAndSplit {
        first: PlannedDeliveryChunk,
        extra: Vec<PlannedDeliveryChunk>,
        closed_remainder_quantity: rust_decimal::Decimal,
        excess_quantity: rust_decimal::Decimal,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DeliveryPlanError {
    Unprocessable(String),
    SplitNotAllowed(&'static str),
}

pub(super) fn delivery_quantity_string(value: rust_decimal::Decimal) -> String {
    value.round_commercial(4).normalize().to_string()
}

pub(super) fn parse_delivery_chunks(
    raw: &[DeliveryChunkRequest],
    today: chrono::NaiveDate,
) -> Result<Vec<PlannedDeliveryChunk>, DeliveryPlanError> {
    if raw.is_empty() {
        return Err(DeliveryPlanError::Unprocessable(
            "deliveries must contain at least one entry".to_string(),
        ));
    }
    if raw.len() > MAX_DELIVERY_CHUNKS {
        return Err(DeliveryPlanError::Unprocessable(format!(
            "At most {MAX_DELIVERY_CHUNKS} delivery dates can be submitted at once"
        )));
    }
    let max_quantity = rust_decimal::Decimal::from(1_000_000);
    let mut chunks = Vec::with_capacity(raw.len());
    let mut total = rust_decimal::Decimal::ZERO;
    for entry in raw {
        let day_raw = entry.service_date.trim();
        let service_date = match chrono::NaiveDate::parse_from_str(day_raw, "%Y-%m-%d") {
            Ok(day) if day <= today => day,
            Ok(_) => {
                return Err(DeliveryPlanError::Unprocessable(
                    "The service date cannot lie in the future".to_string(),
                ));
            }
            Err(_) => {
                return Err(DeliveryPlanError::Unprocessable(
                    "Invalid service_date (YYYY-MM-DD)".to_string(),
                ));
            }
        };
        let quantity = match basket::quantity_input(Some(&entry.quantity), "quantity") {
            Ok(Some(value)) if value > rust_decimal::Decimal::ZERO => value.round_commercial(4),
            Ok(_) => {
                return Err(DeliveryPlanError::Unprocessable(
                    "Each delivery quantity must be greater than zero".to_string(),
                ));
            }
            Err(message) => return Err(DeliveryPlanError::Unprocessable(message)),
        };
        if quantity > max_quantity {
            return Err(DeliveryPlanError::Unprocessable(
                "Delivery quantity exceeds maximum allowed value".to_string(),
            ));
        }
        total += quantity;
        if total > max_quantity {
            return Err(DeliveryPlanError::Unprocessable(
                "Total delivered quantity exceeds maximum allowed value".to_string(),
            ));
        }
        chunks.push(PlannedDeliveryChunk {
            service_date,
            quantity,
        });
    }
    Ok(chunks)
}

pub(super) fn plan_service_delivery(
    planned_quantity: rust_decimal::Decimal,
    unit_price_snapshot: rust_decimal::Decimal,
    can_split: bool,
    fallback_service_date: chrono::NaiveDate,
    chunks: Option<Vec<PlannedDeliveryChunk>>,
    close_remainder: bool,
) -> Result<DeliveryExecutionPlan, DeliveryPlanError> {
    let Some(chunks) = chunks else {
        return Ok(DeliveryExecutionPlan::SingleInPlace {
            service_date: fallback_service_date,
        });
    };
    let total = chunks
        .iter()
        .map(|chunk| chunk.quantity)
        .sum::<rust_decimal::Decimal>();
    let max_line_total = rust_decimal::Decimal::new(999_999_999_999, 2);
    if total * unit_price_snapshot > max_line_total {
        return Err(DeliveryPlanError::Unprocessable(
            "Total delivered amount exceeds maximum allowed value".to_string(),
        ));
    }
    let modifies_or_splits = chunks.len() > 1 || total != planned_quantity || close_remainder;
    if modifies_or_splits && !can_split {
        return Err(DeliveryPlanError::SplitNotAllowed(
            "Partial, excess, or multi-date delivery is only allowed for unbilled planned services outside a service group",
        ));
    }
    if chunks.len() == 1 && total == planned_quantity {
        return Ok(DeliveryExecutionPlan::SingleInPlace {
            service_date: chunks[0].service_date,
        });
    }
    if total < planned_quantity && !close_remainder {
        return Ok(DeliveryExecutionPlan::PartialKeepRemainder {
            remaining_quantity: (planned_quantity - total).round_commercial(4),
            chunks,
        });
    }
    let closed_remainder_quantity = if total < planned_quantity {
        (planned_quantity - total).round_commercial(4)
    } else {
        rust_decimal::Decimal::ZERO
    };
    let excess_quantity = if total > planned_quantity {
        (total - planned_quantity).round_commercial(4)
    } else {
        rust_decimal::Decimal::ZERO
    };
    let mut iter = chunks.into_iter();
    let first = iter.next().ok_or_else(|| {
        DeliveryPlanError::Unprocessable("deliveries must contain at least one entry".to_string())
    })?;
    Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
        first,
        extra: iter.collect(),
        closed_remainder_quantity,
        excess_quantity,
    })
}

pub(super) async fn insert_delivered_split_line(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_id: Uuid,
    chunk: &PlannedDeliveryChunk,
) -> Result<Uuid, sqlx::Error> {
    let delivered_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, agency_service_price_version_id,
               description, quantity, unit_price, currency, vat_rate, discount_percent,
               is_cost_passthrough, tax_profile_id, vat_source, provider_id, doctor_id,
               notes, external_document_id, status, delivered_at, service_date,
               invoice_note, performed_by, patient_billable, not_billable_reason,
               split_from_leistung_id, added_keeping_signature_at
           )
           SELECT parent.order_id, parent.patient_id, parent.agency_service_id,
                  parent.agency_service_price_version_id, parent.description, $2,
                  parent.unit_price_snapshot, parent.currency_snapshot, parent.vat_rate_snapshot,
                  parent.discount_percent, parent.is_cost_passthrough, parent.tax_profile_id,
                  parent.vat_source, parent.provider_id, parent.doctor_id,
                  parent.notes, parent.external_document_id, 'delivered', now(), $3,
                  parent.invoice_note, parent.performed_by, parent.patient_billable,
                  parent.not_billable_reason,
                  COALESCE(parent.split_from_leistung_id, parent.id),
                  parent.added_keeping_signature_at
           FROM order_leistungen parent
           WHERE parent.id = $1
           RETURNING id"#,
    )
    .bind(parent_id)
    .bind(chunk.quantity)
    .bind(chunk.service_date)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(
        r#"UPDATE order_leistungen delivered
           SET agency_service_key_snapshot = planned.agency_service_key_snapshot,
               agency_service_name_snapshot = planned.agency_service_name_snapshot,
               agency_service_description_snapshot = planned.agency_service_description_snapshot,
               agency_service_unit_label_snapshot = planned.agency_service_unit_label_snapshot,
               agency_service_description_items_snapshot = planned.agency_service_description_items_snapshot
           FROM order_leistungen planned
           WHERE delivered.id = $1 AND planned.id = $2"#,
    )
    .bind(delivered_id)
    .bind(parent_id)
    .execute(&mut **tx)
    .await?;
    Ok(delivered_id)
}

pub(super) async fn deliver_leistung<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    body: axum::body::Bytes,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::PatientManager, Role::Concierge]) {
        return e;
    }
    let request = if body.iter().all(u8::is_ascii_whitespace) {
        DeliverLeistungRequest::default()
    } else {
        match serde_json::from_slice::<DeliverLeistungRequest>(&body) {
            Ok(request) => request,
            Err(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid request body"),
        }
    };
    let today = gmed_doc_engine::app_time::today();
    let parsed_chunks = match request.deliveries.as_deref() {
        Some(raw) => match parse_delivery_chunks(raw, today) {
            Ok(chunks) => Some(chunks),
            Err(DeliveryPlanError::Unprocessable(message)) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
            }
            Err(DeliveryPlanError::SplitNotAllowed(message)) => {
                return coded_err(StatusCode::CONFLICT, LEISTUNG_SPLIT_NOT_ALLOWED, message);
            }
        },
        None => None,
    };
    let fallback_service_date = if parsed_chunks.is_some() {
        today
    } else {
        match stated_service_date(request.service_date.as_deref(), today) {
            Ok(day) => day.unwrap_or(today),
            Err(response) => return response,
        }
    };
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if auth.role == Role::Concierge {
        let sql = format!(
            r#"SELECT {CONCIERGE_SERVICE_LINE_SQL}
               FROM order_leistungen ol
               LEFT JOIN providers pr ON pr.id = ol.provider_id
               LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
               WHERE ol.id = $1 AND ol.order_id = $2"#
        );
        match sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(leistung_id)
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(true)) => {}
            Ok(Some(false)) => {
                return err(
                    StatusCode::FORBIDDEN,
                    "A concierge can mark only service and logistics lines as delivered, not medical services",
                );
            }
            Ok(None) => {
                return err(
                    StatusCode::NOT_FOUND,
                    "Leistung not found or already delivered",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, %order_id, %leistung_id, "classify leistung for concierge delivery");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, "begin deliver leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, %order_id, %leistung_id, "lock order terms for deliver leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let select_sql = format!(
        r#"SELECT line.status,
                  line.quantity,
                  line.unit_price_snapshot,
                  line.source_service_group_id,
                  {billed} AS billed,
                  {billed_quantity} AS billed_quantity
           FROM order_leistungen line
           WHERE line.id = $2
             AND line.order_id = $1
             AND line.delivered_at IS NULL
             AND line.status <> 'cancelled'
             -- Estimated outlays an invoice billed are a placeholder, never a
             -- delivered cost (QA3 C S1-1).
             AND NOT (line.status = 'invoiced' AND line.is_cost_passthrough
                      AND btrim(line.description) = 'Voraussichtliche Auslagen')
             -- Pre-invoiced interpreter hour pools are settled from approved
             -- interpreter reports (`order_prepaid_interpreter_hours`); manually
             -- marking the pool delivered breaks unused-hours credit and causes
             -- duplicate billing on subsequent reports.
             AND NOT (
                 line.status = 'invoiced'
                 AND line.delivered_at IS NULL
                 AND line.approved_at IS NULL
                 AND line.source_medical_appointment_id IS NULL
                 -- '' for a line without a service key: a NULL here would
                 -- turn the whole NOT (...) into NULL and hide the line.
                 AND (
                     COALESCE(
                         line.agency_service_key_snapshot,
                         (SELECT c.service_key FROM agency_service_catalog c WHERE c.id = line.agency_service_id),
                         ''
                     ) = 'interpreter_hours'
                     OR EXISTS (
                         SELECT 1 FROM agency_service_catalog c
                         WHERE c.id = line.agency_service_id AND c.service_key = 'interpreter_hours'
                     )
                 )
             )
           FOR UPDATE OF line"#,
        billed = basket::LINE_BILLED_SQL,
        billed_quantity = basket::LINE_BILLED_QUANTITY_SQL,
    );
    let target = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&select_sql))
        .bind(order_id)
        .bind(leistung_id)
        .fetch_optional(&mut *transaction)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "Leistung not found or already delivered",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, %order_id, %leistung_id, "load leistung for delivery");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let previous_status = target.try_get::<String, _>("status").unwrap_or_default();
    let planned_quantity = target
        .try_get::<rust_decimal::Decimal, _>("quantity")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let unit_price_snapshot = target
        .try_get::<rust_decimal::Decimal, _>("unit_price_snapshot")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let has_service_group = target
        .try_get::<Option<Uuid>, _>("source_service_group_id")
        .unwrap_or_default()
        .is_some();
    let billed = target.try_get::<bool, _>("billed").unwrap_or(false);
    let billed_quantity = target
        .try_get::<rust_decimal::Decimal, _>("billed_quantity")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let can_split = previous_status == "planned"
        && !billed
        && billed_quantity <= rust_decimal::Decimal::ZERO
        && !has_service_group;

    let plan = match plan_service_delivery(
        planned_quantity,
        unit_price_snapshot,
        can_split,
        fallback_service_date,
        parsed_chunks,
        request.close_remainder,
    ) {
        Ok(plan) => plan,
        Err(DeliveryPlanError::Unprocessable(message)) => {
            return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
        }
        Err(DeliveryPlanError::SplitNotAllowed(message)) => {
            return coded_err(StatusCode::CONFLICT, LEISTUNG_SPLIT_NOT_ALLOWED, message);
        }
    };

    let mut delivered_entries: Vec<(Uuid, chrono::NaiveDate, rust_decimal::Decimal)> = Vec::new();
    let mut remaining_id: Option<Uuid> = None;
    let mut remaining_quantity = rust_decimal::Decimal::ZERO;
    let mut closed_remainder_quantity = rust_decimal::Decimal::ZERO;
    let mut excess_quantity = rust_decimal::Decimal::ZERO;
    let mut line_modified_or_split = false;
    let final_status: String;

    match plan {
        DeliveryExecutionPlan::SingleInPlace { service_date } => {
            final_status = if previous_status == "planned" {
                "delivered".to_string()
            } else {
                previous_status.clone()
            };
            if let Err(e) = sqlx::query(
                "UPDATE order_leistungen
                 SET status = $2,
                     delivered_at = now(),
                     service_date = $3
                 WHERE id = $1",
            )
            .bind(leistung_id)
            .bind(&final_status)
            .bind(service_date)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(error = %e, %order_id, %leistung_id, "deliver leistung in place");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            delivered_entries.push((leistung_id, service_date, planned_quantity));
        }
        DeliveryExecutionPlan::PartialKeepRemainder {
            remaining_quantity: rem_qty,
            chunks,
        } => {
            line_modified_or_split = true;
            final_status = "planned".to_string();
            remaining_id = Some(leistung_id);
            remaining_quantity = rem_qty;
            if let Err(e) = sqlx::query(
                "UPDATE order_leistungen SET quantity = $2 WHERE id = $1 AND status = 'planned'",
            )
            .bind(leistung_id)
            .bind(rem_qty)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(error = %e, %order_id, %leistung_id, "update remaining planned quantity");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            for chunk in &chunks {
                match insert_delivered_split_line(&mut transaction, leistung_id, chunk).await {
                    Ok(delivered_id) => {
                        delivered_entries.push((delivered_id, chunk.service_date, chunk.quantity));
                    }
                    Err(e) => {
                        tracing::error!(error = %e, %order_id, %leistung_id, "insert partial delivery split line");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
        DeliveryExecutionPlan::DeliverInPlaceAndSplit {
            first,
            extra,
            closed_remainder_quantity: closed_qty,
            excess_quantity: over_qty,
        } => {
            line_modified_or_split = true;
            final_status = "delivered".to_string();
            closed_remainder_quantity = closed_qty;
            excess_quantity = over_qty;
            if let Err(e) = sqlx::query(
                "UPDATE order_leistungen
                 SET status = 'delivered',
                     delivered_at = now(),
                     service_date = $2,
                     quantity = $3
                 WHERE id = $1 AND status = 'planned'",
            )
            .bind(leistung_id)
            .bind(first.service_date)
            .bind(first.quantity)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(error = %e, %order_id, %leistung_id, "deliver first split chunk");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            delivered_entries.push((leistung_id, first.service_date, first.quantity));
            for chunk in &extra {
                match insert_delivered_split_line(&mut transaction, leistung_id, chunk).await {
                    Ok(delivered_id) => {
                        delivered_entries.push((delivered_id, chunk.service_date, chunk.quantity));
                    }
                    Err(e) => {
                        tracing::error!(error = %e, %order_id, %leistung_id, "insert extra delivery split line");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
    }

    if line_modified_or_split {
        if let Err(e) = sync_order_total_estimated(&mut transaction, order_id).await {
            tracing::error!(error = %e, %order_id, %leistung_id, "sync order total after delivery");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(e) = client_terms::keep_signature_for_actual(
            &mut transaction,
            order_id,
            &terms_before,
            Some(auth.user_id),
            leistung_id,
            "keep_order_client_signature_on_service_delivery",
        )
        .await
        {
            tracing::error!(error = %e, %order_id, %leistung_id, "keep order signature after delivery");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    let delivered_quantity = delivered_entries
        .iter()
        .map(|(_, _, quantity)| *quantity)
        .sum::<rust_decimal::Decimal>();
    let closed_remainder = closed_remainder_quantity > rust_decimal::Decimal::ZERO;
    let first_service_date = delivered_entries
        .first()
        .map(|(_, day, _)| day.to_string())
        .unwrap_or_default();
    let delivered_ids: Vec<Uuid> = delivered_entries.iter().map(|(id, _, _)| *id).collect();
    let audit_deliveries: Vec<serde_json::Value> = delivered_entries
        .iter()
        .map(|(id, day, quantity)| {
            serde_json::json!({
                "id": id,
                "service_date": day.to_string(),
                "quantity": delivery_quantity_string(*quantity),
            })
        })
        .collect();

    if let Err(e) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "deliver_order_service",
            Some(auth.user_id),
            "order_leistung",
            Some(leistung_id),
            serde_json::json!({
                "order_id": order_id,
                "previous_status": previous_status,
                "status": final_status,
                "service_date": first_service_date,
                "planned_quantity": delivery_quantity_string(planned_quantity),
                "delivered_quantity": delivery_quantity_string(delivered_quantity),
                "remaining_quantity": delivery_quantity_string(remaining_quantity),
                "closed_remainder_quantity": delivery_quantity_string(closed_remainder_quantity),
                "excess_quantity": delivery_quantity_string(excess_quantity),
                "close_remainder": closed_remainder,
                "remaining_id": remaining_id,
                "deliveries": audit_deliveries,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, %order_id, %leistung_id, "audit deliver leistung");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, %order_id, %leistung_id, "commit deliver leistung");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_delivered",
        order_id,
        serde_json::json!({
            "leistung_id": leistung_id,
            "delivered_ids": delivered_ids,
            "remaining_id": remaining_id,
        }),
    )
    .await;
    Json(serde_json::json!({
        "ok": true,
        "planned_quantity": delivery_quantity_string(planned_quantity),
        "delivered_quantity": delivery_quantity_string(delivered_quantity),
        "remaining_quantity": delivery_quantity_string(remaining_quantity),
        "excess_quantity": delivery_quantity_string(excess_quantity),
        "closed_remainder": closed_remainder,
        "remaining_id": remaining_id,
        "delivered_ids": delivered_ids,
    }))
    .into_response()
}

pub(super) fn stated_service_date(
    raw: Option<&str>,
    today: chrono::NaiveDate,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    match chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        Ok(day) if day <= today => Ok(Some(day)),
        Ok(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The service date cannot lie in the future",
        )),
        Err(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid service_date (YYYY-MM-DD)",
        )),
    }
}

pub(super) async fn set_leistung_service_date<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DeliverLeistungRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let today = gmed_doc_engine::app_time::today();
    let service_date = match stated_service_date(body.service_date.as_deref(), today) {
        Ok(Some(day)) => day,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "service_date is required"),
        Err(response) => return response,
    };
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, "begin set service date");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let updated = sqlx::query(
        "UPDATE order_leistungen line
         SET service_date = $3
         FROM order_leistungen previous
         WHERE previous.id = line.id
           AND line.id = $2 AND line.order_id = $1
           AND line.delivered_at IS NOT NULL
           AND line.status IN ('delivered', 'approved')
           AND line.source_interpreter_report_id IS NULL
           AND line.source_medical_appointment_id IS NULL
           AND line.source_service_group_id IS NULL
           AND (line.service_date_to IS NULL OR line.service_date_to >= $3)
           AND NOT EXISTS (
               SELECT 1
               FROM invoice_order_line_allocations allocation
               JOIN invoices invoice ON invoice.id = allocation.invoice_id
               WHERE allocation.order_leistung_id = line.id
                 AND invoice.released_at IS NOT NULL
           )
         RETURNING previous.service_date AS previous_service_date",
    )
    .bind(order_id)
    .bind(leistung_id)
    .bind(service_date)
    .fetch_optional(&mut *transaction)
    .await;
    let previous = match updated {
        Ok(Some(row)) => row
            .try_get::<Option<chrono::NaiveDate>, _>("previous_service_date")
            .unwrap_or_default(),
        Ok(None) => {
            let after_period = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM order_leistungen
                                WHERE id = $2 AND order_id = $1 AND service_date_to < $3)",
            )
            .bind(order_id)
            .bind(leistung_id)
            .bind(service_date)
            .fetch_one(&mut *transaction)
            .await
            .unwrap_or(false);
            if after_period {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "service_date_after_period",
                    "The day lies after the last day of the service period: change the period in the basket",
                );
            }
            return err(
                StatusCode::CONFLICT,
                "The service date can be set only for a service delivered by hand that is on no issued invoice",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, %order_id, %leistung_id, "set service date");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "set_order_service_date",
            Some(auth.user_id),
            "order_leistung",
            Some(leistung_id),
            serde_json::json!({
                "order_id": order_id,
                "previous_service_date": previous.map(|day| day.to_string()),
                "service_date": service_date.to_string(),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, %order_id, %leistung_id, "audit set service date");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, %order_id, %leistung_id, "commit set service date");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_delivered",
        order_id,
        serde_json::json!({ "leistung_id": leistung_id }),
    )
    .await;
    Json(serde_json::json!({ "ok": true, "service_date": service_date.to_string() }))
        .into_response()
}

pub(super) async fn approve_leistung<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, "begin approve leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let approved = sqlx::query(
        "UPDATE order_leistungen SET status = 'approved', approved_by = $3, approved_at = now()
         WHERE id = $2 AND order_id = $1 AND status = 'delivered'",
    )
    .bind(order_id)
    .bind(leistung_id)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await;
    if let Ok(result) = &approved
        && result.rows_affected() > 0
    {
        if let Err(e) = audit::write_in_transaction(
            &mut transaction,
            &audit::domain_event(
                "approve_order_service",
                Some(auth.user_id),
                "order_leistung",
                Some(leistung_id),
                serde_json::json!({
                    "order_id": order_id,
                    "previous_status": "delivered",
                    "status": "approved",
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %e, %order_id, %leistung_id, "audit approve leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, %order_id, %leistung_id, "commit approve leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    match approved {
        Ok(r) if r.rows_affected() > 0 => {
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.leistung_approved",
                order_id,
                serde_json::json!({
                    "leistung_id": leistung_id,
                }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(
            StatusCode::NOT_FOUND,
            "Leistung not found or not in delivered status",
        ),
        Err(e) => {
            tracing::error!(error = %e, "approve leistung");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) fn can_cancel_order_services(auth: &AuthUser) -> bool {
    auth.role.can(Capability::OrdersEdit) || auth.role.can(Capability::InvoicesFinance)
}

pub(super) async fn leistung_cancellation_preview<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if !can_cancel_order_services(&auth) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "acquire cancellation preview");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    match deps
        .preview_order_service_reversal(&mut conn, leistung_id)
        .await
    {
        Ok(Some(preview)) if preview.order_id == order_id => {
            let mut body = preview.to_json();
            if let Some(map) = body.as_object_mut() {
                map.insert(
                    "can_issue_credit_note".to_string(),
                    serde_json::json!(service_reversal::can_issue_credit_notes(&auth)),
                );
                match sqlx::query(
                    r#"SELECT prepayment_amount,
                              COALESCE(order_service_total_gross(id), 0) AS total
                       FROM orders
                       WHERE id = $1 AND prepayment_required"#,
                )
                .bind(order_id)
                .fetch_optional(&mut *conn)
                .await
                {
                    Ok(Some(row)) => {
                        let prepayment = row
                            .try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount")
                            .unwrap_or_default();
                        let total = row
                            .try_get::<rust_decimal::Decimal, _>("total")
                            .unwrap_or_default();
                        let new_total = if preview.status == "cancelled" {
                            total
                        } else {
                            total - preview.line_gross
                        };
                        if let Some(prepayment) = prepayment.filter(|amount| *amount > new_total) {
                            map.insert(
                                "prepayment_above_total".to_string(),
                                serde_json::json!({
                                    "prepayment": money::money_string(prepayment),
                                    "new_total": money::money_string(new_total),
                                }),
                            );
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        tracing::error!(%error, %order_id, "load prepayment for cancellation preview");
                    }
                }
            }
            Json(body).into_response()
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order service not found"),
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "order service cancellation preview");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn cancel_leistung<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CancelLeistungRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_cancel_order_services(&auth) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let reason = body.reason.as_deref().map(str::trim).unwrap_or_default();
    if !service_reversal::is_valid_reason(reason) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancellation reason of 3 to 1000 characters is required",
        );
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "begin cancel order service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "lock order terms to cancel a service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    let leistung_sql = format!(
        "SELECT line.order_id, line.status,
                (line.basket_added_at IS NOT NULL AND line.is_cost_passthrough) AS basket_outlay,
                {billing_actual} AS billing_actual
         FROM order_leistungen line WHERE line.id = $1",
        billing_actual = client_terms::BILLING_ACTUAL_LINE_SQL,
    );
    let leistung_row = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&leistung_sql))
        .bind(leistung_id)
        .fetch_optional(&mut *transaction)
        .await
    {
        Ok(Some(row)) if row.try_get::<Uuid, _>("order_id").ok() == Some(order_id) => row,
        Ok(_) => return err(StatusCode::NOT_FOUND, "Order service not found"),
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "load order service to cancel");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    let leistung_status = leistung_row
        .try_get::<String, _>("status")
        .unwrap_or_default();
    if matches!(leistung_status.as_str(), "delivered" | "approved")
        && leistung_row
            .try_get::<bool, _>("basket_outlay")
            .unwrap_or(false)
    {
        return coded_err(
            StatusCode::CONFLICT,
            "basket_outlay_cancel_in_basket",
            "A Kostenübernahme is removed in the order basket, together with its supplier invoice",
        );
    }
    let allows_closed_order_credit_reversal =
        leistung_status == "invoiced" && body.issue_credit_note.unwrap_or(false);
    if !allows_closed_order_credit_reversal
        && let Err(resp) = ensure_order_steps_open(&state, order_id).await
    {
        return resp;
    }
    let mut reversal = match deps
        .reverse_order_service_in_tx(
            &mut transaction,
            &ReverseServiceRequest {
                leistung_id,
                reason,
                allow_credit_note: body.issue_credit_note.unwrap_or(false),
                actor: &auth,
                origin: "order_service",
                origin_id: None,
            },
        )
        .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(error) = sync_order_total_estimated(&mut transaction, order_id).await {
        tracing::error!(error = %error, %order_id, %leistung_id, "sync order total after a cancelled service");
        drop(transaction);
        deps.discard_reversal_documents(&mut reversal).await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to cancel order service",
        );
    }
    let terms_result = if leistung_row
        .try_get::<bool, _>("billing_actual")
        .unwrap_or(false)
    {
        client_terms::keep_signature_for_actual(
            &mut transaction,
            order_id,
            &terms_before,
            Some(auth.user_id),
            leistung_id,
            "keep_order_client_signature_on_service_cancellation",
        )
        .await
        .map(|()| client_terms::TermsChange::Unchanged)
        .map_err(client_terms::TermsError::Database)
    } else {
        client_terms::settle(
            &mut transaction,
            order_id,
            &terms_before,
            body.confirm_signature_reset,
            Some(auth.user_id),
            "order_service_cancellation",
        )
        .await
    };
    let terms_change = match terms_result {
        Ok(change) => change,
        Err(client_terms::TermsError::Refused(response)) => {
            drop(transaction);
            deps.discard_reversal_documents(&mut reversal).await;
            return response;
        }
        Err(client_terms::TermsError::Database(error)) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "check signed order terms to cancel a service");
            drop(transaction);
            deps.discard_reversal_documents(&mut reversal).await;
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, %order_id, %leistung_id, "commit cancel order service");
        deps.discard_reversal_documents(&mut reversal).await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to cancel order service",
        );
    }
    deps.publish_reversal(&state, auth.user_id, &reversal).await;

    let mut response = deps.reversal_to_json(&reversal);
    if let Some(map) = response.as_object_mut() {
        map.insert("cancelled_by".to_string(), serde_json::json!(auth.user_id));
        map.insert(
            "signature_reset".to_string(),
            serde_json::json!(terms_change.signature_reset()),
        );
    }
    Json(response).into_response()
}

pub(super) async fn validate_provider_doctor_context(
    state: &AppState,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    match (provider_id, doctor_id) {
        (None, Some(_)) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "doctor_id requires provider_id",
        )),
        (Some(provider_id), Some(doctor_id)) => {
            let row = sqlx::query(
                r#"SELECT doctor_id
                   FROM provider_doctor_links
                   WHERE provider_id = $1 AND doctor_id = $2"#,
            )
                .bind(provider_id)
                .bind(doctor_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to validate provider doctor");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate provider doctor")
                })?;

            if row.is_some() {
                Ok(())
            } else {
                Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor does not belong to provider",
                ))
            }
        }
        (Some(provider_id), None) => {
            let row = sqlx::query("SELECT id FROM providers WHERE id = $1")
                .bind(provider_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate provider");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate provider")
                })?;

            if row.is_some() {
                Ok(())
            } else {
                Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"))
            }
        }
        (None, None) => Ok(()),
    }
}

pub(super) async fn resolve_external_document_id_for_leistung(
    state: &AppState,
    order_id: Uuid,
    is_cost_passthrough: bool,
    requested_document_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    if let Some(document_id) = requested_document_id {
        let exists = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                    SELECT 1
                    FROM documents
                    WHERE id = $1
                      AND order_id = $2
                      AND status <> 'archived'
                      AND file_deleted_at IS NULL
               )"#,
        )
        .bind(document_id)
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, order_id = %order_id, document_id = %document_id, "validate order supporting document");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate supporting document",
            )
        })?;

        if !exists {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Supporting document must belong to the same order and stay active",
            ));
        }

        return Ok(Some(document_id));
    }

    if !is_cost_passthrough {
        return Ok(None);
    }

    let candidates = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT d.id
           FROM documents d
           WHERE d.order_id = $1
             AND d.status <> 'archived'
             AND d.file_deleted_at IS NULL
             AND (
                    lower(COALESCE(d.art, '')) IN ('receipt', 'payment_proof', 'invoice_document')
                 OR lower(COALESCE(d.category, '')) IN ('receipt', 'payment', 'invoice')
                 OR lower(COALESCE(d.auto_name, '')) LIKE ANY($2)
                 OR lower(COALESCE(d.original_filename, '')) LIKE ANY($2)
             )
           ORDER BY d.created_at DESC
           LIMIT 2"#,
    )
    .bind(order_id)
    .bind(vec![
        "%receipt%".to_string(),
        "%payment proof%".to_string(),
        "%invoice%".to_string(),
        "%beleg%".to_string(),
        "%rechnung%".to_string(),
        "%quittung%".to_string(),
    ])
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, "load supporting document candidates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve supporting document",
        )
    })?;

    if candidates.len() == 1 {
        Ok(candidates.into_iter().next())
    } else {
        Ok(None)
    }
}
