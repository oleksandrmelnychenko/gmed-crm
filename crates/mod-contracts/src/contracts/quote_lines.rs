use super::*;

pub(super) fn quote_validity_passed(valid_until: Option<NaiveDate>, today: NaiveDate) -> bool {
    valid_until.is_some_and(|date| date < today)
}

pub(super) const QUOTE_EXPIRY_CHECK_INTERVAL_SECS: u64 = 60 * 60;

#[derive(Debug, Default)]
pub struct QuoteExpiryRunSummary {
    pub expired: u64,
}

pub async fn run_quote_expiry_once(state: &AppState) -> Result<QuoteExpiryRunSummary, sqlx::Error> {
    let today = gmed_doc_engine::app_time::today();
    let mut summary = QuoteExpiryRunSummary::default();
    let candidates = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT quote.id
           FROM quotes quote
           WHERE quote.status IN ('draft', 'sent')
             AND quote.valid_until < $1
             AND NOT EXISTS (
                 SELECT 1 FROM invoices invoice
                 WHERE invoice.quote_id = quote.id AND invoice.status <> 'cancelled'
             )
           ORDER BY quote.valid_until, quote.id"#,
    )
    .bind(today)
    .fetch_all(&state.db)
    .await?;

    for quote_id in candidates {
        let mut tx = state.db.begin().await?;
        let row = sqlx::query(
            r#"UPDATE quotes quote
               SET status = 'expired'
               FROM quotes previous
               WHERE previous.id = quote.id
                 AND quote.id = $1
                 AND quote.status IN ('draft', 'sent')
                 AND quote.valid_until < $2
                 AND NOT EXISTS (
                     SELECT 1 FROM invoices invoice
                     WHERE invoice.quote_id = quote.id AND invoice.status <> 'cancelled'
                 )
               RETURNING quote.order_id, quote.quote_number, previous.status AS previous_status,
                         quote.total_net, quote.total_vat, quote.total_gross, quote.valid_until,
                         quote_recorded_cash_paid(quote.id) AS paid_amount,
                         quote_recorded_cash_received_at(quote.id) AS paid_at,
                         quote.line_items, quote.notes"#,
        )
        .bind(quote_id)
        .bind(today)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            continue;
        };
        let order_id = row.try_get::<Uuid, _>("order_id")?;
        let quote_number = row.try_get::<String, _>("quote_number")?;
        let previous_status = row.try_get::<String, _>("previous_status")?;
        let valid_until = row.try_get::<Option<NaiveDate>, _>("valid_until")?;
        insert_quote_version_snapshot(
            &mut tx,
            &QuoteVersionSnapshotInput {
                quote_id,
                order_id,
                quote_number: quote_number.clone(),
                status: "expired".to_string(),
                total_net: row.try_get::<Decimal, _>("total_net")?,
                total_vat: row.try_get::<Decimal, _>("total_vat")?,
                total_gross: row.try_get::<Decimal, _>("total_gross")?,
                valid_until,
                paid_amount: row
                    .try_get::<Option<Decimal>, _>("paid_amount")?
                    .unwrap_or(Decimal::ZERO),
                paid_at: row.try_get::<Option<DateTime<Utc>>, _>("paid_at")?,
                line_items: row.try_get::<Value, _>("line_items")?,
                notes: row.try_get::<Option<String>, _>("notes")?,
                change_reason: Some("expired".to_string()),
                created_by: None,
            },
        )
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "auto_expire_quote",
                None,
                "quote",
                Some(quote_id),
                json!({
                    "quote_number": quote_number,
                    "order_id": order_id,
                    "previous_status": previous_status,
                    "status": "expired",
                    "valid_until": valid_until.map(|date| date.to_string()),
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        summary.expired += 1;
        gmed_server_core::realtime::publish_quote_event(
            state,
            None,
            "quote.status_changed",
            quote_id,
            json!({
                "status": "expired",
                "previous_status": previous_status,
                "order_id": order_id,
                "reason": "valid_until_passed",
            }),
        )
        .await;
    }
    Ok(summary)
}

pub fn spawn_quote_expiry_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            QUOTE_EXPIRY_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            match run_quote_expiry_once(&state).await {
                Ok(summary) if summary.expired > 0 => {
                    tracing::info!(
                        expired = summary.expired,
                        "Quote expiry scheduler expired quotes"
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::error!(error = %error, "Quote expiry scheduler failed");
                }
            }
        }
    });
}

pub(super) fn is_valid_quote_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "sent" | "accepted" | "rejected" | "expired" | "superseded"
    )
}

pub(super) fn quote_decimal_value(value: Option<&Value>) -> Decimal {
    value
        .and_then(|value| match value {
            Value::String(value) => value.parse::<Decimal>().ok(),
            Value::Number(value) => value.to_string().parse::<Decimal>().ok(),
            _ => None,
        })
        .unwrap_or(Decimal::ZERO)
}

pub(super) fn strict_quote_decimal_value(value: Option<&Value>) -> Option<Decimal> {
    value.and_then(|value| match value {
        Value::String(value) => value.parse::<Decimal>().ok(),
        Value::Number(value) => value.to_string().parse::<Decimal>().ok(),
        _ => None,
    })
}

pub(super) fn quote_line_signature(
    description: &str,
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
    is_cost_passthrough: bool,
    discount_percent: Decimal,
    tax_profile_id: Option<Uuid>,
) -> String {
    json!([
        description.trim(),
        quantity_to_string(quantity),
        decimal_to_string(unit_price),
        decimal_to_string(vat_rate),
        is_cost_passthrough,
        decimal_to_string(discount_percent),
        tax_profile_id.map(|id| id.to_string()),
    ])
    .to_string()
}

pub(super) fn normalized_quote_line_signatures(
    items: &[QuoteLineItem],
    include_tax_profile: bool,
) -> Vec<String> {
    let mut signatures = items
        .iter()
        .filter_map(|item| {
            Some(quote_line_signature(
                &item.description,
                item.quantity.parse::<Decimal>().ok()?,
                item.unit_price.parse::<Decimal>().ok()?,
                item.vat_rate.parse::<Decimal>().ok()?,
                item.is_cost_passthrough,
                item.discount_percent
                    .as_deref()
                    .map_or(Some(Decimal::ZERO), |value| value.parse::<Decimal>().ok())?,
                include_tax_profile.then_some(item.tax_profile_id).flatten(),
            ))
        })
        .collect::<Vec<_>>();
    signatures.sort();
    signatures
}

pub(super) fn stored_quote_line_signatures(value: &Value) -> Option<(Vec<String>, bool)> {
    let items = value.as_array()?;
    let mut signatures = Vec::with_capacity(items.len());
    let mut has_tax_profile = false;
    for item in items {
        let item = item.as_object()?;
        let tax_profile_id = item
            .get("tax_profile_id")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw).ok());
        if tax_profile_id.is_some() {
            has_tax_profile = true;
        }
        signatures.push(quote_line_signature(
            item.get("description")?.as_str()?,
            strict_quote_decimal_value(item.get("quantity"))?,
            strict_quote_decimal_value(item.get("unit_price"))?,
            strict_quote_decimal_value(item.get("vat_rate"))?,
            gmed_shared::money::json_line_pass_through(&item),
            money::json_discount_percent(&Value::Object(item.clone())),
            tax_profile_id,
        ));
    }
    signatures.sort();
    Some((signatures, has_tax_profile))
}

pub(super) fn quote_lines_match_persisted(value: &Value, persisted: &[QuoteLineItem]) -> bool {
    let Some((stored, compare_tax_profiles)) = stored_quote_line_signatures(value) else {
        return false;
    };
    !stored.is_empty()
        && stored == normalized_quote_line_signatures(persisted, compare_tax_profiles)
}

pub(super) fn line_source_order_leistung_id(item: &Value) -> Option<Uuid> {
    item.get("source_order_leistung_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
}

pub(super) fn invoiceable_quote_lines(row: &sqlx::postgres::PgRow) -> (Value, Value) {
    let line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| json!([]));
    let facts = gmed_mod_invoices::invoices::final_delivery::parse_facts(
        &row.try_get::<Value, _>("order_service_facts")
            .unwrap_or_else(|_| json!([])),
    );
    let closed = row
        .try_get::<Vec<i32>, _>("final_closed_lines")
        .unwrap_or_default();
    let cancelled_source_line_ids = row
        .try_get::<Vec<Uuid>, _>("cancelled_source_line_ids")
        .unwrap_or_default()
        .into_iter()
        .collect::<BTreeSet<_>>();
    build_invoiceable_quote_lines(
        line_items,
        &row.try_get::<Value, _>("invoiced_quantities")
            .unwrap_or_else(|_| json!({})),
        &row.try_get::<Value, _>("service_quantities")
            .unwrap_or_else(|_| json!({})),
        &row.try_get::<Value, _>("invoiced_amounts")
            .unwrap_or_else(|_| json!({})),
        &facts,
        &closed,
        &cancelled_source_line_ids,
    )
}

pub(super) fn build_invoiceable_quote_lines(
    line_items: Value,
    invoiced_quantities: &Value,
    service_quantities: &Value,
    invoiced_amounts: &Value,
    facts: &[gmed_mod_invoices::invoices::final_delivery::OrderServiceFact],
    closed: &[i32],
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> (Value, Value) {
    let plan = gmed_mod_invoices::invoices::final_delivery::delivery_plan(
        line_items.as_array().map(Vec::as_slice).unwrap_or_default(),
        facts,
        None,
    );
    let extras = plan
        .extras
        .iter()
        .map(gmed_mod_invoices::invoices::final_delivery::extra_service_json)
        .collect::<Vec<_>>();
    let mut lines = add_remaining_quote_quantities(
        line_items,
        invoiced_quantities,
        service_quantities,
        invoiced_amounts,
        cancelled_source_line_ids,
    );
    for (index, item) in lines.as_array_mut().into_iter().flatten().enumerate() {
        let quoted = quote_decimal_value(item.get("quantity")).round_commercial(2);
        let invoiced = quote_decimal_value(item.get("invoiced_quantity"));
        let source_service_cancelled = line_source_order_leistung_id(item)
            .is_some_and(|service_id| cancelled_source_line_ids.contains(&service_id));
        let delivery = plan.lines.get(index).cloned().unwrap_or_default();
        let closed_by_final = i32::try_from(index).is_ok_and(|index| closed.contains(&index));
        let Some(map) = item.as_object_mut() else {
            continue;
        };
        complete_legacy_quote_line_amounts(map);
        map.insert(
            "service_cancelled".to_string(),
            json!(source_service_cancelled),
        );
        let line_value = Value::Object(map.clone());
        let interim_blocked = if source_service_cancelled {
            Some("service_cancelled")
        } else if gmed_mod_invoices::invoices::final_delivery::is_estimated_outlays_line(
            &line_value,
        ) {
            Some("estimated_outlays")
        } else if money::json_line_pass_through(&line_value)
            && delivery.linked_quantity.is_some()
            && delivery.linked_actual.is_none()
        {
            Some("pass_through_not_incurred")
        } else {
            None
        };
        map.insert("interim_blocked".to_string(), json!(interim_blocked));
        map.insert("terms_outdated".to_string(), json!(delivery.terms_changed));
        if closed_by_final {
            map.insert("remaining_quantity".to_string(), json!("0"));
            map.insert("fully_invoiced".to_string(), json!(true));
        }
        map.insert(
            "delivery_basis".to_string(),
            json!(if source_service_cancelled || delivery.tracked() {
                "actual"
            } else {
                "estimate"
            }),
        );
        map.insert(
            "final_quantity".to_string(),
            Value::String(decimal_to_string(if source_service_cancelled {
                Decimal::ZERO
            } else {
                (delivery.final_total(quoted) - invoiced).max(Decimal::ZERO)
            })),
        );
        let tracked = !source_service_cancelled
            && (delivery.linked_quantity.is_some() || delivery.tracked_by_siblings);
        let credit_quantity = if tracked {
            (invoiced - delivery.final_total(quoted)).max(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        if credit_quantity > Decimal::ZERO {
            let billed = money::LineAmounts {
                net: quote_decimal_value(map.get("invoiced_net")),
                vat: quote_decimal_value(map.get("invoiced_gross"))
                    - quote_decimal_value(map.get("invoiced_net")),
                gross: quote_decimal_value(map.get("invoiced_gross")),
            };
            if let Some((_, amounts)) =
                gmed_mod_invoices::invoices::final_delivery::not_delivered_credit_line(
                    &Value::Object(map.clone()),
                    index,
                    invoiced,
                    credit_quantity,
                    billed,
                )
            {
                map.insert(
                    "not_delivered_credit_quantity".to_string(),
                    json!(decimal_to_string(credit_quantity)),
                );
                map.insert(
                    "not_delivered_credit_net".to_string(),
                    json!(decimal_to_string(-amounts.net)),
                );
                map.insert(
                    "not_delivered_credit_gross".to_string(),
                    json!(decimal_to_string(-amounts.gross)),
                );
            }
        }
    }
    (lines, Value::Array(extras))
}

pub(super) fn complete_legacy_quote_line_amounts(map: &mut serde_json::Map<String, Value>) {
    let present = |map: &serde_json::Map<String, Value>, key: &str| {
        map.get(key)
            .is_some_and(|value| !value.is_null() && value.as_str() != Some(""))
    };
    if !present(map, "vat_rate") {
        map.insert("vat_rate".to_string(), json!("0"));
    }
    if present(map, "line_net") && present(map, "line_vat") && present(map, "line_gross") {
        return;
    }
    let quantity = quote_decimal_value(map.get("quantity"));
    let unit_price = quote_decimal_value(map.get("unit_price")).round_cents();
    let vat_rate = quote_decimal_value(map.get("vat_rate")).round_commercial(2);
    let discount = map
        .get("discount_percent")
        .map(|value| money::json_discount_percent(&json!({ "discount_percent": value })))
        .unwrap_or(Decimal::ZERO);
    let amounts = gmed_shared::money::line_amounts(quantity, unit_price, vat_rate, discount);
    for (key, value) in [
        ("line_net", amounts.net),
        ("line_vat", amounts.vat),
        ("line_gross", amounts.gross),
    ] {
        if !present(map, key) {
            map.insert(key.to_string(), json!(decimal_to_string(value)));
        }
    }
}

pub(super) fn add_remaining_quote_quantities(
    mut line_items: Value,
    allocated_quantities: &Value,
    service_quantities: &Value,
    invoiced_amounts: &Value,
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> Value {
    let Some(items) = line_items.as_array_mut() else {
        return line_items;
    };
    for (index, item) in items.iter_mut().enumerate() {
        let source_service_cancelled = line_source_order_leistung_id(item)
            .is_some_and(|service_id| cancelled_source_line_ids.contains(&service_id));
        let quoted = quote_decimal_value(item.get("quantity"));
        let allocated = quote_decimal_value(allocated_quantities.get(index.to_string().as_str()));
        let actual = if source_service_cancelled {
            Some(Decimal::ZERO)
        } else {
            item.get("source_order_leistung_id")
                .and_then(Value::as_str)
                .and_then(|service_id| service_quantities.get(service_id))
                .map(|quantity| quote_decimal_value(Some(quantity)))
        };
        let billable = if source_service_cancelled {
            Decimal::ZERO
        } else {
            actual.map_or(quoted, |quantity| quantity.min(quoted))
        };
        let remaining = (billable - allocated)
            .max(Decimal::ZERO)
            .round_commercial(2);
        if let Some(map) = item.as_object_mut() {
            if let Some(actual) = actual.filter(|quantity| *quantity != quoted) {
                map.insert(
                    "actual_quantity".to_string(),
                    Value::String(decimal_to_string(actual)),
                );
            }
            map.insert(
                "service_cancelled".to_string(),
                json!(source_service_cancelled),
            );
            map.insert(
                "invoiced_quantity".to_string(),
                Value::String(decimal_to_string(allocated)),
            );
            let billed = invoiced_amounts.get(index.to_string().as_str());
            for (field, key) in [("invoiced_net", "net"), ("invoiced_gross", "gross")] {
                map.insert(
                    field.to_string(),
                    Value::String(decimal_to_string(quote_decimal_value(
                        billed.and_then(|amounts| amounts.get(key)),
                    ))),
                );
            }
            map.insert(
                "remaining_quantity".to_string(),
                Value::String(decimal_to_string(remaining)),
            );
            map.insert(
                "fully_invoiced".to_string(),
                json!(remaining <= Decimal::ZERO),
            );
        }
    }
    line_items
}

pub(super) async fn insert_quote_version_snapshot(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    snapshot: &QuoteVersionSnapshotInput,
) -> Result<i32, sqlx::Error> {
    sqlx::query("SELECT id FROM quotes WHERE id = $1 FOR UPDATE")
        .bind(snapshot.quote_id)
        .execute(&mut **tx)
        .await?;

    let version_number: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version_number), 0) + 1 FROM quote_versions WHERE quote_id = $1",
    )
    .bind(snapshot.quote_id)
    .fetch_one(&mut **tx)
    .await?;

    sqlx::query(
        r#"INSERT INTO quote_versions (
                quote_id, version_number, order_id, quote_number, status,
                total_net, total_vat, total_gross, valid_until, paid_amount, paid_at,
                line_items, notes, change_reason, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11,
                $12, $13, $14, $15
           )"#,
    )
    .bind(snapshot.quote_id)
    .bind(version_number)
    .bind(snapshot.order_id)
    .bind(snapshot.quote_number.as_str())
    .bind(snapshot.status.as_str())
    .bind(snapshot.total_net)
    .bind(snapshot.total_vat)
    .bind(snapshot.total_gross)
    .bind(snapshot.valid_until)
    .bind(snapshot.paid_amount)
    .bind(snapshot.paid_at)
    .bind(snapshot.line_items.clone())
    .bind(snapshot.notes.clone())
    .bind(snapshot.change_reason.clone())
    .bind(snapshot.created_by)
    .execute(&mut **tx)
    .await?;

    Ok(version_number)
}

pub async fn close_open_order_quotes_for_cancelled_order_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    actor_user_id: Uuid,
) -> Result<Vec<ClosedOrderQuote>, sqlx::Error> {
    let rows = sqlx::query(
        r#"UPDATE quotes quote
           SET status = 'rejected'
           FROM quotes previous
           WHERE previous.id = quote.id
             AND quote.order_id = $1
             AND quote.status NOT IN ('rejected', 'expired', 'superseded')
             AND NOT EXISTS (
                 SELECT 1 FROM invoices final_invoice
                 WHERE final_invoice.quote_id = quote.id
                   AND final_invoice.invoice_type = 'final'
                   AND final_invoice.status <> 'cancelled'
             )
           RETURNING quote.id, quote.quote_number, previous.status AS previous_status,
                     quote.total_net, quote.total_vat, quote.total_gross, quote.valid_until,
                     quote_recorded_cash_paid(quote.id) AS paid_amount,
                     quote_recorded_cash_received_at(quote.id) AS paid_at,
                     quote.line_items, quote.notes"#,
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut closed = Vec::with_capacity(rows.len());
    for row in rows {
        let quote_id = row.try_get::<Uuid, _>("id")?;
        let quote_number = row.try_get::<String, _>("quote_number")?;
        let snapshot = QuoteVersionSnapshotInput {
            quote_id,
            order_id,
            quote_number: quote_number.clone(),
            status: "rejected".to_string(),
            total_net: row.try_get::<Decimal, _>("total_net")?,
            total_vat: row.try_get::<Decimal, _>("total_vat")?,
            total_gross: row.try_get::<Decimal, _>("total_gross")?,
            valid_until: row.try_get::<Option<NaiveDate>, _>("valid_until")?,
            paid_amount: row
                .try_get::<Option<Decimal>, _>("paid_amount")?
                .unwrap_or(Decimal::ZERO),
            paid_at: row.try_get::<Option<DateTime<Utc>>, _>("paid_at")?,
            line_items: row.try_get::<Value, _>("line_items")?,
            notes: row.try_get::<Option<String>, _>("notes")?,
            change_reason: Some("order_cancelled".to_string()),
            created_by: Some(actor_user_id),
        };
        insert_quote_version_snapshot(tx, &snapshot).await?;
        closed.push(ClosedOrderQuote {
            id: quote_id,
            quote_number,
            previous_status: row.try_get::<String, _>("previous_status")?,
        });
    }
    closed.sort_by(|a, b| a.quote_number.cmp(&b.quote_number));
    Ok(closed)
}

pub(super) const ESTIMATE_QUOTE_NUMBER: &str = r#"COALESCE(
    d.generated_bindings->>'_quote_number',
    (SELECT original.generated_bindings->>'_quote_number' FROM documents original
     WHERE original.id = d.replaces_document_id))"#;

pub(super) fn estimate_names_quote(printed: Option<&str>, number: &str) -> bool {
    printed.is_none_or(|printed| printed == number)
}

pub(super) async fn newest_estimate_document_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
) -> Result<Option<(bool, Option<bool>, Option<String>)>, sqlx::Error> {
    sqlx::query_as::<_, (bool, Option<bool>, Option<String>)>(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.signed_at IS NOT NULL, document_terms_current(d.id),
                  {ESTIMATE_QUOTE_NUMBER}
           FROM documents d
           WHERE d.order_id = $1
             AND d.generated_template_id = 'order_cost_estimate'
             AND d.status = 'active'
             AND d.file_deleted_at IS NULL
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT 1"#
    )))
    .bind(order_id)
    .fetch_optional(&mut **tx)
    .await
}

pub(super) async fn quote_of_signed_estimate_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    document_id: Uuid,
) -> Result<Result<Option<QuoteToAccept>, &'static str>, sqlx::Error> {
    lock_open_order_quotes_tx(tx, order_id).await?;
    let Some(quote) = sqlx::query(
        r#"SELECT q.id, q.status, q.total_gross, q.line_items, q.valid_until, q.quote_number,
                  COALESCE(order_service_total_gross(o.id), o.total_estimated) AS total_estimated
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.order_id = $1 AND q.status <> 'superseded'
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 1
           FOR UPDATE OF q, o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(Ok(None));
    };
    let previous_status: String = quote.try_get("status")?;
    match previous_status.as_str() {
        "accepted" => return Ok(Ok(None)),
        "expired" => return Ok(Err("quote_expired")),
        "rejected" => return Ok(Err("quote_rejected")),
        _ => {}
    }
    if quote_validity_passed(
        quote.try_get::<Option<NaiveDate>, _>("valid_until")?,
        gmed_doc_engine::app_time::today(),
    ) {
        return Ok(Err("quote_expired"));
    }
    let persisted =
        matching_order_quote_lines_tx(tx, order_id, &quote.try_get::<Value, _>("line_items")?)
            .await?;
    let current_total = compute_quote_totals(&persisted).total_gross;
    if persisted.is_empty()
        || !quote_lines_match_persisted(&quote.try_get::<Value, _>("line_items")?, &persisted)
        || quote.try_get::<Decimal, _>("total_gross")? != current_total
        || quote
            .try_get::<Option<Decimal>, _>("total_estimated")?
            .is_none_or(|total| total < current_total)
    {
        return Ok(Err("quote_outdated"));
    }
    let (current, printed): (Option<bool>, Option<String>) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT document_terms_current(d.id), {ESTIMATE_QUOTE_NUMBER} FROM documents d WHERE d.id = $1"
    )))
    .bind(document_id)
    .fetch_one(&mut **tx)
    .await?;
    if current == Some(false)
        || !estimate_names_quote(
            printed.as_deref(),
            &quote.try_get::<String, _>("quote_number")?,
        )
    {
        return Ok(Err("estimate_document_outdated"));
    }
    Ok(Ok(Some(QuoteToAccept {
        id: quote.try_get("id")?,
        previous_status,
    })))
}

pub async fn signed_estimate_quote_blocker_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    document_id: Uuid,
) -> Result<Option<&'static str>, sqlx::Error> {
    Ok(quote_of_signed_estimate_tx(tx, order_id, document_id)
        .await?
        .err())
}

pub async fn accept_quote_of_signed_estimate_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    document_id: Uuid,
    source: &str,
    actor: Option<Uuid>,
) -> Result<Result<Option<Uuid>, &'static str>, sqlx::Error> {
    let quote = match quote_of_signed_estimate_tx(tx, order_id, document_id).await? {
        Ok(Some(quote)) => quote,
        Ok(None) => return Ok(Ok(None)),
        Err(code) => return Ok(Err(code)),
    };
    let row = sqlx::query(
        r#"UPDATE quotes SET status = 'accepted' WHERE id = $1
           RETURNING quote_number, total_net, total_vat, total_gross, valid_until,
                     quote_recorded_cash_paid(id) AS paid_amount,
                     quote_recorded_cash_received_at(id) AS paid_at, line_items, notes"#,
    )
    .bind(quote.id)
    .fetch_one(&mut **tx)
    .await?;
    insert_quote_version_snapshot(
        tx,
        &QuoteVersionSnapshotInput {
            quote_id: quote.id,
            order_id,
            quote_number: row.try_get("quote_number")?,
            status: "accepted".to_string(),
            total_net: row.try_get("total_net")?,
            total_vat: row.try_get("total_vat")?,
            total_gross: row.try_get("total_gross")?,
            valid_until: row.try_get("valid_until")?,
            paid_amount: row
                .try_get::<Option<Decimal>, _>("paid_amount")?
                .unwrap_or(Decimal::ZERO),
            paid_at: row.try_get("paid_at")?,
            line_items: row.try_get("line_items")?,
            notes: row.try_get("notes")?,
            change_reason: Some("estimate_signed".to_string()),
            created_by: actor,
        },
    )
    .await?;
    gmed_server_core::audit::write_in_transaction(
        tx,
        &gmed_server_core::audit::domain_event(
            "update_quote_status",
            actor,
            "quote",
            Some(quote.id),
            serde_json::json!({
                "previous_status": quote.previous_status,
                "status": "accepted",
                "source": source,
                "signed_document_id": document_id,
                "order_id": order_id,
            }),
        ),
    )
    .await?;
    Ok(Ok(Some(quote.id)))
}

pub async fn lock_open_order_quotes_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"SELECT id FROM quotes
           WHERE order_id = $1
             AND status NOT IN ('rejected', 'expired', 'superseded')
           ORDER BY id
           FOR UPDATE"#,
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn supersede_open_order_quotes_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    new_quote_id: Uuid,
    actor_user_id: Uuid,
) -> Result<Vec<SupersededQuote>, sqlx::Error> {
    let rows = sqlx::query(
        r#"UPDATE quotes quote
           SET status = 'superseded',
               superseded_by_quote_id = $2,
               superseded_at = now()
           FROM quotes previous
           WHERE previous.id = quote.id
             AND quote.order_id = $1
             AND quote.id <> $2
             AND quote.status NOT IN ('rejected', 'expired', 'superseded')
             AND NOT EXISTS (
                 SELECT 1 FROM invoices final_invoice
                 WHERE final_invoice.quote_id = quote.id
                   AND final_invoice.invoice_type = 'final'
                   AND final_invoice.status <> 'cancelled'
             )
           RETURNING quote.id, quote.quote_number, previous.status AS previous_status,
                     quote.total_net, quote.total_vat, quote.total_gross, quote.valid_until,
                     quote_recorded_cash_paid(quote.id) AS paid_amount,
                     quote_recorded_cash_received_at(quote.id) AS paid_at,
                     quote.line_items, quote.notes"#,
    )
    .bind(order_id)
    .bind(new_quote_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut superseded = Vec::with_capacity(rows.len());
    for row in rows {
        let quote_id = row.try_get::<Uuid, _>("id")?;
        let quote_number = row.try_get::<String, _>("quote_number")?;
        let snapshot = QuoteVersionSnapshotInput {
            quote_id,
            order_id,
            quote_number: quote_number.clone(),
            status: "superseded".to_string(),
            total_net: row.try_get::<Decimal, _>("total_net")?,
            total_vat: row.try_get::<Decimal, _>("total_vat")?,
            total_gross: row.try_get::<Decimal, _>("total_gross")?,
            valid_until: row.try_get::<Option<NaiveDate>, _>("valid_until")?,
            paid_amount: row
                .try_get::<Option<Decimal>, _>("paid_amount")?
                .unwrap_or(Decimal::ZERO),
            paid_at: row.try_get::<Option<DateTime<Utc>>, _>("paid_at")?,
            line_items: row.try_get::<Value, _>("line_items")?,
            notes: row.try_get::<Option<String>, _>("notes")?,
            change_reason: Some("superseded".to_string()),
            created_by: Some(actor_user_id),
        };
        insert_quote_version_snapshot(tx, &snapshot).await?;
        superseded.push(SupersededQuote {
            id: quote_id,
            quote_number,
            previous_status: row.try_get::<String, _>("previous_status")?,
        });
    }
    superseded.sort_by(|a, b| a.quote_number.cmp(&b.quote_number));
    Ok(superseded)
}

pub(super) fn compute_quote_totals(items: &[QuoteLineItem]) -> QuoteTotals {
    let mut total_net = Decimal::ZERO;
    let mut total_vat = Decimal::ZERO;
    let mut total_gross = Decimal::ZERO;

    for item in items {
        total_net += Decimal::from_str_exact(&item.line_net).unwrap_or(Decimal::ZERO);
        total_vat += Decimal::from_str_exact(&item.line_vat).unwrap_or(Decimal::ZERO);
        total_gross += Decimal::from_str_exact(&item.line_gross).unwrap_or(Decimal::ZERO);
    }

    QuoteTotals {
        total_net: total_net.round_cents(),
        total_vat: total_vat.round_cents(),
        total_gross: total_gross.round_cents(),
    }
}

pub(super) async fn load_order_access_context(
    state: &AppState,
    order_id: Uuid,
) -> Result<Option<OrderAccessContext>, axum::response::Response> {
    let row = sqlx::query(
        "SELECT patient_id, source_lead_id, contract_id, order_number FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "load order access context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order access",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(OrderAccessContext {
        patient_id: row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        lead_id: row
            .try_get::<Option<Uuid>, _>("source_lead_id")
            .unwrap_or_default(),
        contract_id: row
            .try_get::<Option<Uuid>, _>("contract_id")
            .unwrap_or_default(),
        order_number: row.try_get::<String, _>("order_number").unwrap_or_default(),
    }))
}

pub(super) fn normalize_custom_line_items(
    items: &[QuoteLineItemInput],
) -> Result<Vec<QuoteLineItem>, &'static str> {
    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        if item.description.trim().is_empty() {
            return Err("Line item description is required");
        }
        if item.quantity <= 0.0 {
            return Err("Line item quantity must be greater than zero");
        }
        if item.unit_price < 0.0 {
            return Err("Line item unit_price must be non-negative");
        }

        let quantity = Decimal::try_from(item.quantity)
            .map_err(|_| "Invalid line item quantity")?
            .round_commercial(4);
        if quantity <= Decimal::ZERO {
            return Err("Line item quantity is below the supported precision");
        }
        let unit_price =
            Decimal::try_from(item.unit_price).map_err(|_| "Invalid line item unit_price")?;
        let is_cost_passthrough = item.is_cost_passthrough.unwrap_or(false);
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            Decimal::try_from(item.vat_rate.unwrap_or(19.0))
                .map_err(|_| "Invalid line item vat_rate")?
        };
        if vat_rate < Decimal::ZERO || vat_rate > Decimal::new(100, 0) {
            return Err("Line item vat_rate must be between 0 and 100");
        }
        let discount_percent = money::discount_percent_input(item.discount_percent.as_ref())?;
        if is_cost_passthrough && discount_percent > Decimal::ZERO {
            return Err("A pass-through cost cannot have a discount");
        }
        let money::LineAmounts {
            net: line_net,
            vat: line_vat,
            gross: line_gross,
        } = money::line_amounts(quantity, unit_price, vat_rate, discount_percent);
        let (discount_percent, discount_amount) =
            line_discount_fields(quantity, unit_price, discount_percent);

        normalized.push(QuoteLineItem {
            description_items: item
                .description_items
                .clone()
                .map(gmed_doc_engine::service_description::normalize_items)
                .transpose()?
                .map(|items| json!(items)),
            description: item.description.trim().to_string(),
            quantity: quantity_to_string(quantity),
            unit_price: decimal_to_string(unit_price),
            vat_rate: decimal_to_string(vat_rate),
            is_cost_passthrough,
            discount_percent,
            discount_amount,
            line_net: decimal_to_string(line_net),
            line_vat: decimal_to_string(line_vat),
            line_gross: decimal_to_string(line_gross),
            source_order_leistung_id: item.source_order_leistung_id,
            external_document_id: item.external_document_id,
            provider_id: item.provider_id,
            doctor_id: item.doctor_id,
            notes: item.notes.clone(),
            tax_profile_id: item.tax_profile_id,
            vat_category: None,
        });
    }

    Ok(normalized)
}

pub(super) fn quote_line_items_from_order_rows(
    rows: Vec<sqlx::postgres::PgRow>,
) -> Vec<QuoteLineItem> {
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let quantity = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(4);
        let unit_price = row
            .try_get::<Decimal, _>("unit_price")
            .unwrap_or(Decimal::ZERO);
        let tax_profile_id = row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default();
        let vat_category = row
            .try_get::<Option<String>, _>("tax_profile_category")
            .unwrap_or_default()
            .filter(|_| tax_profile_id.is_some());
        let is_cost_passthrough = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false)
            || vat_category.as_deref() == Some("pass_through");
        let profile_rate = row
            .try_get::<Option<Decimal>, _>("tax_profile_vat_rate")
            .unwrap_or_default()
            .filter(|_| tax_profile_id.is_some());
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else if let Some(rate) = profile_rate {
            rate
        } else {
            row.try_get::<Decimal, _>("vat_rate")
                .unwrap_or(Decimal::ZERO)
        };
        let discount_percent = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            row.try_get::<Decimal, _>("discount_percent")
                .unwrap_or(Decimal::ZERO)
        };
        let money::LineAmounts {
            net: line_net,
            vat: line_vat,
            gross: line_gross,
        } = money::line_amounts(quantity, unit_price, vat_rate, discount_percent);
        let (discount_percent, discount_amount) =
            line_discount_fields(quantity, unit_price, discount_percent);

        let catalog_description = row
            .try_get::<Option<String>, _>("agency_service_description_snapshot")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let operator_notes = row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let notes = match (catalog_description, operator_notes) {
            (Some(description), Some(notes)) if description != notes => {
                Some(format!("{description}\n{notes}"))
            }
            (Some(description), _) => Some(description),
            (_, notes) => notes,
        };

        items.push(QuoteLineItem {
            description_items: row
                .try_get::<Option<Value>, _>("agency_service_description_items_snapshot")
                .unwrap_or_default(),
            description: row.try_get::<String, _>("description").unwrap_or_default(),
            quantity: quantity_to_string(quantity),
            unit_price: decimal_to_string(unit_price),
            vat_rate: decimal_to_string(vat_rate),
            is_cost_passthrough,
            discount_percent,
            discount_amount,
            line_net: decimal_to_string(line_net),
            line_vat: decimal_to_string(line_vat),
            line_gross: decimal_to_string(line_gross),
            source_order_leistung_id: Some(row.try_get::<Uuid, _>("id").unwrap_or_default()),
            external_document_id: row
                .try_get::<Option<Uuid>, _>("external_document_id")
                .unwrap_or_default(),
            provider_id: row
                .try_get::<Option<Uuid>, _>("provider_id")
                .unwrap_or_default(),
            doctor_id: row
                .try_get::<Option<Uuid>, _>("doctor_id")
                .unwrap_or_default(),
            notes,
            tax_profile_id,
            vat_category,
        });
    }

    items
}

pub(super) async fn matching_order_quote_lines_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    stored: &Value,
) -> Result<Vec<QuoteLineItem>, sqlx::Error> {
    let open = load_order_quote_lines_tx(tx, order_id, false).await?;
    if quote_lines_match_persisted(stored, &open) {
        return Ok(open);
    }
    let whole = load_order_quote_lines_tx(tx, order_id, true).await?;
    if quote_lines_match_persisted(stored, &whole) {
        return Ok(whole);
    }
    Ok(open)
}

pub(super) async fn load_order_quote_lines_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    include_invoiced: bool,
) -> Result<Vec<QuoteLineItem>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT line.id, line.description, line.agency_service_description_snapshot,
                  line.agency_service_description_items_snapshot,
                  line.quantity, line.unit_price_snapshot AS unit_price,
                  line.vat_rate_snapshot AS vat_rate, line.is_cost_passthrough, line.discount_percent,
                  line.external_document_id, line.provider_id, line.doctor_id, line.notes,
                  line.tax_profile_id, profile.vat_category AS tax_profile_category,
                  profile.vat_rate AS tax_profile_vat_rate
           FROM order_leistungen line
           LEFT JOIN tax_profiles profile ON profile.id = line.tax_profile_id
           WHERE line.order_id = $1
             AND line.status <> 'cancelled'
             AND ($2 OR line.status <> 'invoiced')
             -- «Erfasst, nicht berechnen» (order basket): work the patient is
             -- never billed for is no part of an estimate. The order total
             -- leaves it out as well, so a quote listing it could not be
             -- accepted (`quote_outdated`).
             AND line.patient_billable
             -- Basket items are delivered actuals billed at the end, not terms
             -- the client signs (client 2026-12-01, owner 2026-12-03): an
             -- estimate version leaves them out and invoices bill them beside
             -- the estimate. An order holding nothing but basket items keeps
             -- listing them: its invoices are made from a quote.
             AND (line.basket_added_at IS NULL
                  OR NOT EXISTS (
                      SELECT 1 FROM order_leistungen planned
                      WHERE planned.order_id = line.order_id
                        AND planned.basket_added_at IS NULL
                        AND planned.status <> 'cancelled'
                        AND planned.patient_billable))
           ORDER BY (line.is_cost_passthrough AND line.description = 'Voraussichtliche Auslagen'),
                    line.created_at, line.id
           FOR SHARE OF line"#,
    )
    .bind(order_id)
    .bind(include_invoiced)
    .fetch_all(&mut **tx)
    .await?;

    Ok(quote_line_items_from_order_rows(rows))
}
