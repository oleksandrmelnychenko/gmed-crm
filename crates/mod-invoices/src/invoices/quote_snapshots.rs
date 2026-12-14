use super::*;

pub(super) async fn load_quote_invoice_context(
    state: &AppState,
    quote_id: Uuid,
) -> Result<Option<QuoteInvoiceContext>, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "acquire connection for invoice quote");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load quote")
    })?;
    load_quote_invoice_context_on(&mut conn, quote_id).await
}

pub(super) async fn load_quote_invoice_context_on(
    conn: &mut sqlx::PgConnection,
    quote_id: Uuid,
) -> Result<Option<QuoteInvoiceContext>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT q.id, q.order_id, q.quote_number, q.status, q.total_net, q.total_vat, q.total_gross,
                  q.line_items, q.notes, o.patient_id, o.order_number, o.contract_id,
                  (o.status = 'cancelled' AND o.cancellation_reason = 'contract_terminated')
                      AS order_contract_terminated,
                  ARRAY(SELECT service.id FROM order_leistungen service
                        WHERE service.order_id = o.id AND service.status = 'cancelled')
                      AS cancelled_source_line_ids,
                  COALESCE((
                      SELECT jsonb_object_agg(service.id::text, service.quantity)
                      FROM order_leistungen service
                      WHERE service.order_id = o.id AND service.status <> 'cancelled'
                  ), '{}'::jsonb) AS service_quantities,
                  order_service_delivery_facts(o.id) AS order_service_facts,
                  quote_final_closed_lines(q.id) AS final_closed_lines,
                  p.first_name, p.last_name, p.patient_id AS patient_pid
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           JOIN patients p ON p.id = o.patient_id
           WHERE q.id = $1"#,
    )
    .bind(quote_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load invoice quote");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load quote")
    })?;

    let Some(row) = row else {
        return Ok(None);
    };
    // Quote lines keep the wording they were created with; a new invoice
    // prints the German text of the seeded catalogue instead of its former
    // English demo texts. The quote itself is not rewritten.
    let mut line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    gmed_doc_engine::order_document_texts::germanize_legacy_catalog_lines(&mut line_items);

    Ok(Some(QuoteInvoiceContext {
        quote_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
        order_id: row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
        patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        contract_id: row
            .try_get::<Option<Uuid>, _>("contract_id")
            .unwrap_or_default(),
        quote_number: row.try_get::<String, _>("quote_number").unwrap_or_default(),
        order_number: row.try_get::<String, _>("order_number").unwrap_or_default(),
        quote_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_net: row
            .try_get::<Decimal, _>("total_net")
            .unwrap_or(Decimal::ZERO),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        line_items,
        notes: row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default(),
        order_contract_terminated: row
            .try_get::<Option<bool>, _>("order_contract_terminated")
            .unwrap_or_default()
            .unwrap_or(false),
        cancelled_source_line_ids: row
            .try_get::<Vec<Uuid>, _>("cancelled_source_line_ids")
            .unwrap_or_default()
            .into_iter()
            .collect(),
        service_quantities: row
            .try_get::<Value, _>("service_quantities")
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(id, quantity)| {
                Some((
                    Uuid::parse_str(&id).ok()?,
                    Decimal::from_str(&quantity.to_string()).ok()?,
                ))
            })
            .collect(),
        order_service_facts: final_delivery::parse_facts(
            &row.try_get::<Value, _>("order_service_facts")
                .unwrap_or_else(|_| serde_json::json!([])),
        ),
        final_closed_lines: row
            .try_get::<Vec<i32>, _>("final_closed_lines")
            .unwrap_or_default()
            .into_iter()
            .filter_map(|index| usize::try_from(index).ok())
            .collect(),
        editing_invoice_id: None,
    }))
}

pub(super) fn invoice_json_decimal(item: &Value, key: &str) -> Option<Decimal> {
    match item.get(key) {
        Some(Value::String(value)) => Decimal::from_str(value.trim()).ok(),
        Some(Value::Number(value)) => Decimal::from_str(&value.to_string()).ok(),
        _ => None,
    }
}

/// What invoices already bill of one quote line: the quantity and the amounts
/// of their allocations (same reading as `quote_line_invoiced_quantities`).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct BilledQuoteLine {
    pub(super) quantity: Decimal,
    pub(super) net: Decimal,
    pub(super) gross: Decimal,
}

/// Net, VAT and gross of a whole quote line as the quote states them; a line
/// without stored amounts is computed from quantity and unit price.
pub(super) fn quote_line_amounts(line: &Value) -> money::LineAmounts {
    let quantity = invoice_json_decimal(line, "quantity")
        .unwrap_or(Decimal::ZERO)
        .round_commercial(2);
    let unit_price = invoice_json_decimal(line, "unit_price")
        .unwrap_or(Decimal::ZERO)
        .round_cents();
    let vat_rate = invoice_json_decimal(line, "vat_rate")
        .unwrap_or(Decimal::ZERO)
        .round_commercial(2);
    let computed = money::line_amounts(
        quantity,
        unit_price,
        vat_rate,
        money::json_discount_percent(line),
    );
    match (
        invoice_json_decimal(line, "line_net"),
        invoice_json_decimal(line, "line_gross"),
    ) {
        (Some(net), Some(gross)) if net >= Decimal::ZERO && gross >= net => money::LineAmounts {
            net: net.round_cents(),
            vat: gross.round_cents() - net.round_cents(),
            gross: gross.round_cents(),
        },
        _ => computed,
    }
}

/// The gross of a quote line that no invoice bills yet: the line gross minus
/// what invoices bill of it, so it agrees to the cent with the parts billed
/// (QA 2026-11-15, A-1).
pub(super) fn unbilled_line_gross(line: &Value, billed: Option<&BilledQuoteLine>) -> Decimal {
    let amounts = quote_line_amounts(line);
    let quoted = invoice_json_decimal(line, "quantity").unwrap_or(Decimal::ZERO);
    match billed {
        Some(billed) if billed.quantity > Decimal::ZERO && quoted > Decimal::ZERO => {
            if billed.quantity >= quoted {
                Decimal::ZERO
            } else {
                // The rest is billed as a line of its own: its net plus the
                // VAT of that net (QA 2026-11-19, D S1-1).
                let rest_net = (amounts.net - billed.net).max(Decimal::ZERO);
                let vat_rate = invoice_json_decimal(line, "vat_rate")
                    .unwrap_or(Decimal::ZERO)
                    .round_commercial(2);
                rest_net + money::vat_amount(rest_net, vat_rate)
            }
        }
        _ => amounts.gross,
    }
    .round_cents()
}

/// Checked inside the transaction that stores new allocations, under the quote
/// lock: the parts of every quote line the new invoice bills stay within the
/// line total. Two parts priced at the same time from the same state would
/// each round on their own and together pass the line (QA 2026-11-15, A-1).
pub(super) async fn ensure_quote_line_parts_within_totals(
    conn: &mut sqlx::PgConnection,
    quote_id: Uuid,
    quote_lines: &Value,
    touched_lines: &[i32],
) -> Result<(), axum::response::Response> {
    if touched_lines.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query(
        r#"SELECT allocation.quote_line_index,
                  SUM(allocation.amount_net_snapshot)::NUMERIC AS net,
                  SUM(allocation.amount_gross_snapshot)::NUMERIC AS gross
           FROM invoice_order_line_allocations allocation
           JOIN invoices invoice ON invoice.id = allocation.invoice_id
           WHERE allocation.quote_id = $1
             AND allocation.quote_line_index = ANY($2)
             AND invoice.status <> 'cancelled'
             AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
           GROUP BY allocation.quote_line_index
           -- A final invoice bills the delivered quantity, also above the
           -- quote line (owner 2026-11-17).
           HAVING NOT bool_or(invoice.invoice_type = 'final')"#,
    )
    .bind(quote_id)
    .bind(touched_lines)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, %quote_id, "check billed quote line totals");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save invoice line allocation",
        )
    })?;
    for row in rows {
        let Some(line) = row
            .try_get::<i32, _>("quote_line_index")
            .ok()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| quote_lines.get(index))
        else {
            continue;
        };
        // Nets add up to the line; each part's VAT is rounded on its own net
        // (QA 2026-11-19, D S1-1), so the grosses may pass it by cents.
        let totals = quote_line_amounts(line);
        let net = row.try_get::<Decimal, _>("net").unwrap_or(Decimal::ZERO);
        if net > totals.net {
            return Err(err(
                StatusCode::CONFLICT,
                "Invoice quantity changed; reload the quote and try again",
            ));
        }
    }
    Ok(())
}

/// Quantity and amounts invoices bill per quote line: allocations of the line
/// itself plus allocations of the same order service from other quotes of the
/// order, on invoices not cancelled and lines not credited in full. The
/// allocations of `excluded_invoice` (a draft being rebuilt) are left out.
pub(super) async fn load_billed_quote_lines<'e, E>(
    executor: E,
    quote_id: Uuid,
    excluded_invoice: Option<Uuid>,
) -> Result<BTreeMap<usize, BilledQuoteLine>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let rows = sqlx::query(
        r#"SELECT line.quote_line_index,
                  COALESCE(SUM(allocation.quantity), 0)::NUMERIC AS quantity,
                  COALESCE(SUM(allocation.amount_net_snapshot), 0)::NUMERIC AS net,
                  COALESCE(SUM(allocation.amount_gross_snapshot), 0)::NUMERIC AS gross
           FROM (
               SELECT (item.ordinality - 1)::INTEGER AS quote_line_index,
                      CASE
                          WHEN COALESCE(item.value ->> 'source_order_leistung_id', '')
                               ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                              THEN (item.value ->> 'source_order_leistung_id')::UUID
                      END AS order_leistung_id
               FROM quotes quote
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(quote.line_items) = 'array'
                        THEN quote.line_items ELSE '[]'::jsonb END
               ) WITH ORDINALITY AS item(value, ordinality)
               WHERE quote.id = $1
           ) line
           JOIN invoice_order_line_allocations allocation
             ON (allocation.quote_id = $1
                 AND allocation.quote_line_index = line.quote_line_index)
             OR (allocation.quote_id <> $1
                 AND line.order_leistung_id IS NOT NULL
                 AND allocation.order_leistung_id = line.order_leistung_id)
           JOIN invoices invoice ON invoice.id = allocation.invoice_id
           WHERE invoice.status <> 'cancelled'
             AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
             AND ($2::UUID IS NULL OR allocation.invoice_id <> $2)
           GROUP BY line.quote_line_index
           HAVING COALESCE(SUM(allocation.quantity), 0) > 0"#,
    )
    .bind(quote_id)
    .bind(excluded_invoice)
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let index = usize::try_from(row.try_get::<i32, _>("quote_line_index").ok()?).ok()?;
            Some((
                index,
                BilledQuoteLine {
                    quantity: row.try_get("quantity").unwrap_or(Decimal::ZERO),
                    net: row.try_get("net").unwrap_or(Decimal::ZERO),
                    gross: row.try_get("gross").unwrap_or(Decimal::ZERO),
                },
            ))
        })
        .collect())
}

pub(super) async fn load_allocated_quote_quantities(
    state: &AppState,
    quote_id: Uuid,
) -> Result<BTreeMap<usize, Decimal>, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "acquire connection for allocated invoice quantities");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;
    load_allocated_quote_quantities_on(&mut conn, quote_id).await
}

pub(super) async fn load_allocated_quote_quantities_on(
    conn: &mut sqlx::PgConnection,
    quote_id: Uuid,
) -> Result<BTreeMap<usize, Decimal>, axum::response::Response> {
    // Includes what other quotes of the order (e.g. one this quote superseded)
    // already invoiced for the same order service.
    let rows = sqlx::query(
        r#"SELECT quote_line_index, quantity
           FROM quote_line_invoiced_quantities($1)
           WHERE quantity > 0"#,
    )
    .bind(quote_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load allocated invoice quantities");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let index = row.try_get::<i32, _>("quote_line_index").ok()?;
            let quantity = row
                .try_get::<Decimal, _>("quantity")
                .unwrap_or(Decimal::ZERO);
            usize::try_from(index).ok().map(|index| (index, quantity))
        })
        .collect())
}

pub(super) fn quote_line_service_cancelled(
    source_item: &Value,
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> bool {
    source_item
        .get("source_order_leistung_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .is_some_and(|service_id| cancelled_source_line_ids.contains(&service_id))
}

pub(super) fn check_cancelled_quote_line_request(
    source_item: &Value,
    line_index: usize,
    requested: &BTreeMap<usize, Decimal>,
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> Result<bool, &'static str> {
    if !quote_line_service_cancelled(source_item, cancelled_source_line_ids) {
        return Ok(false);
    }
    if requested.contains_key(&line_index) {
        return Err("A cancelled service cannot be invoiced");
    }
    Ok(true)
}

pub(super) async fn ensure_allocated_services_not_cancelled_tx(
    conn: &mut sqlx::PgConnection,
    allocations: &[InvoiceLineAllocationSnapshot],
) -> Result<(), axum::response::Response> {
    let mut service_ids = allocations
        .iter()
        .filter_map(|allocation| allocation.order_leistung_id)
        .collect::<Vec<_>>();
    service_ids.sort();
    service_ids.dedup();
    if service_ids.is_empty() {
        return Ok(());
    }
    let statuses: Vec<String> = sqlx::query_scalar(
        r#"SELECT status
           FROM order_leistungen
           WHERE id = ANY($1)
           ORDER BY id
           FOR SHARE"#,
    )
    .bind(&service_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, "check allocated order services not cancelled");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        )
    })?;
    if statuses.iter().any(|status| status == "cancelled") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancelled service cannot be invoiced",
        ));
    }
    Ok(())
}

pub(super) async fn build_selected_invoice_snapshot(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
    invoice_type: &str,
    requested_items: Option<&[CreateInvoiceLineSelection]>,
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %ctx.quote_id, "acquire connection for invoice snapshot");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;
    build_selected_invoice_snapshot_on(&mut conn, ctx, invoice_type, requested_items).await
}

pub(super) async fn build_selected_invoice_snapshot_on(
    conn: &mut sqlx::PgConnection,
    ctx: &QuoteInvoiceContext,
    invoice_type: &str,
    requested_items: Option<&[CreateInvoiceLineSelection]>,
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let quote_items = ctx.line_items.as_array().ok_or_else(|| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Quote has no invoiceable line items",
        )
    })?;
    if quote_items.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Quote has no invoiceable line items",
        ));
    }

    let allocated = load_allocated_quote_quantities_on(&mut *conn, ctx.quote_id).await?;
    let allocated = drafts::without_own_allocations_on(&mut *conn, ctx, allocated).await?;
    let billed_amounts = load_billed_quote_lines(&mut *conn, ctx.quote_id, ctx.editing_invoice_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, quote_id = %ctx.quote_id, "load billed quote line amounts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load remaining invoice quantities",
            )
        })?;
    // A final invoice bills what was actually delivered (owner 2026-11-17):
    // any quantity above or below the quote, a line left out or at 0 is not
    // billed. A termination settlement keeps its own rules.
    let actual_final = invoice_type == "final" && !ctx.order_contract_terminated;
    let delivery = final_delivery::delivery_plan(
        quote_items,
        &ctx.order_service_facts,
        ctx.editing_invoice_id,
    );
    let mut requested = BTreeMap::<usize, Decimal>::new();
    let mut requested_comments = BTreeMap::<usize, String>::new();
    let mut requested_discounts = BTreeMap::<usize, Decimal>::new();
    let mut dropped_lines = BTreeSet::<usize>::new();
    if let Some(items) = requested_items {
        if items.is_empty() && !actual_final {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "At least one invoice line must be selected",
            ));
        }
        for item in items {
            if item.line_index >= quote_items.len() {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected invoice line does not exist",
                ));
            }
            let Some(quantity) = item.quantity.parse_decimal() else {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid invoice line quantity",
                ));
            };
            let quantity = quantity.round_commercial(2);
            if actual_final && quantity == Decimal::ZERO {
                if !dropped_lines.insert(item.line_index)
                    || requested.contains_key(&item.line_index)
                {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invoice line was selected more than once",
                    ));
                }
                continue;
            }
            if quantity <= Decimal::ZERO {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invoice line quantity must be greater than zero",
                ));
            }
            // «Erfasst, nicht berechnen» (order basket, 2026-12-01): the
            // service the estimate line links is never billed.
            let linked_service = quote_items
                .get(item.line_index)
                .and_then(|line| line.get("source_order_leistung_id"))
                .and_then(Value::as_str)
                .and_then(|raw| Uuid::parse_str(raw).ok());
            if let Some(service_id) = linked_service
                && ctx
                    .order_service_facts
                    .iter()
                    .any(|fact| fact.id == service_id && !fact.patient_billable)
            {
                return Err(coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    final_delivery::ORDER_SERVICE_NOT_PATIENT_BILLABLE,
                    "The service is recorded as not billed to the patient",
                    json!({ "order_leistung_id": service_id, "line_index": item.line_index }),
                ));
            }
            if dropped_lines.contains(&item.line_index)
                || requested.insert(item.line_index, quantity).is_some()
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invoice line was selected more than once",
                ));
            }
            match line_comments::normalize_line_comment(item.comment.as_deref()) {
                Ok(Some(comment)) => {
                    requested_comments.insert(item.line_index, comment);
                }
                Ok(None) => {}
                Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
            }
            if item.discount_percent.is_some() {
                let discount = money::discount_percent_input(item.discount_percent.as_ref())
                    .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
                let source = &quote_items[item.line_index];
                let quoted_discount = money::json_discount_percent(source);
                if discount < quoted_discount {
                    return Err(coded_err(
                        StatusCode::CONFLICT,
                        ESTIMATE_DISCOUNT_BELOW_QUOTE,
                        "The discount of an estimate line can only be raised on the invoice",
                        json!({ "line_index": item.line_index }),
                    ));
                }
                if discount > quoted_discount {
                    if money::json_line_pass_through(source) {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "A pass-through cost cannot have a discount",
                        ));
                    }
                    requested_discounts.insert(item.line_index, discount);
                }
            }
        }
    }

    let mut total_net = Decimal::ZERO;
    let mut total_vat = Decimal::ZERO;
    let mut total_gross = Decimal::ZERO;
    let mut selected_items = Vec::new();
    let mut allocations = Vec::new();
    let mut incomplete_final_lines = BTreeSet::new();
    let mut consumed_requested_lines = BTreeSet::new();
    let mut skipped_cancelled_lines = false;
    let mut leaves_quantities_open = false;
    let mut billed_below_quote = false;

    for (line_index, source_item) in quote_items.iter().enumerate() {
        let quoted_quantity = invoice_json_decimal(source_item, "quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if quoted_quantity <= Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote contains an invalid line quantity",
            ));
        }
        // A cancelled service (by staff, an order cancellation or a contract
        // termination) is never billed, even from an older open quote.
        match check_cancelled_quote_line_request(
            source_item,
            line_index,
            &requested,
            &ctx.cancelled_source_line_ids,
        ) {
            Ok(true) => {
                skipped_cancelled_lines = true;
                continue;
            }
            Ok(false) => {}
            Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
        }
        // An interim invoice bills what was actually delivered (doc 2.4):
        // 3,5 approved hours of a line quoted with 4 are billed as 3,5, never
        // more than the quote (QA 2026-10-31, R3-1). The final invoice bills
        // the delivered quantity, above or below the quote (owner 2026-11-17).
        let service_quantity = source_item
            .get("source_order_leistung_id")
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
            .and_then(|service_id| ctx.service_quantities.get(&service_id).copied())
            .map(|quantity| quantity.round_commercial(2));
        let billable_quantity = if actual_final {
            delivery
                .lines
                .get(line_index)
                .map_or(quoted_quantity, |line| line.final_total(quoted_quantity))
        } else {
            service_quantity.map_or(quoted_quantity, |quantity| quantity.min(quoted_quantity))
        };
        let already_allocated = allocated
            .get(&line_index)
            .copied()
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        // An advance consumes no quantity, yet a line an interim invoice already
        // bills is billed twice by it (QA 2026-11-01, Y2 B1). Beside an
        // active final invoice only a line credited on it in full is open.
        let remaining = if invoice_type == "advance" {
            (quoted_quantity - already_allocated).max(Decimal::ZERO)
        } else if invoice_type == "interim" && ctx.final_closed_lines.contains(&line_index) {
            Decimal::ZERO
        } else {
            billed_below_quote |= billable_quantity != quoted_quantity;
            (billable_quantity - already_allocated).max(Decimal::ZERO)
        };
        if actual_final {
            // The final settles what was delivered against everything billed
            // before: a quantity an interim billed ahead and never delivered
            // (the estimated outlays, QA3 C S1-1) is credited back on a line
            // of its own, unless staff bill the line with a quantity.
            let tracked_by_service = delivery
                .lines
                .get(line_index)
                .is_some_and(|line| line.linked_quantity.is_some() || line.tracked_by_siblings);
            if tracked_by_service
                && already_allocated > billable_quantity
                && !requested
                    .get(&line_index)
                    .is_some_and(|quantity| *quantity > Decimal::ZERO)
            {
                let billed = billed_amounts.get(&line_index).copied().unwrap_or_default();
                let credit = final_delivery::not_delivered_credit_line(
                    source_item,
                    line_index,
                    already_allocated,
                    already_allocated - billable_quantity,
                    money::LineAmounts {
                        net: billed.net,
                        vat: billed.gross - billed.net,
                        gross: billed.gross,
                    },
                );
                if let Some((mut line, amounts)) = credit {
                    // Hours paid ahead, fewer worked: the credit names the
                    // days and hours that were worked.
                    if let Some(remark) = delivery
                        .lines
                        .get(line_index)
                        .and_then(|line| final_delivery::reported_days_remark(&line.reported_days))
                        && let Some(map) = line.as_object_mut()
                    {
                        map.insert("comment".to_string(), json!(remark));
                    }
                    total_net = (total_net + amounts.net).round_cents();
                    total_vat = (total_vat + amounts.vat).round_cents();
                    total_gross = (total_gross + amounts.gross).round_cents();
                    selected_items.push(line);
                    billed_below_quote = true;
                }
                continue;
            }
            // The delivered quantity is a proposal: staff bill what they type.
            let selected_quantity = match requested_items {
                Some(_) => requested.get(&line_index).copied(),
                None => Some(remaining).filter(|quantity| *quantity > Decimal::ZERO),
            };
            let Some(selected_quantity) = selected_quantity else {
                continue;
            };
            if delivery
                .lines
                .get(line_index)
                .is_some_and(|line| line.terms_changed)
            {
                return Err(estimate_terms_outdated(line_index));
            }
            consumed_requested_lines.insert(line_index);
            billed_below_quote |= already_allocated + selected_quantity != quoted_quantity;
            let unit_price = invoice_json_decimal(source_item, "unit_price")
                .unwrap_or(Decimal::ZERO)
                .round_cents();
            let vat_rate = invoice_json_decimal(source_item, "vat_rate")
                .unwrap_or(Decimal::ZERO)
                .round_commercial(2);
            if unit_price < Decimal::ZERO || vat_rate < Decimal::ZERO {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Quote contains invalid price or VAT data",
                ));
            }
            let billed = billed_amounts.get(&line_index).copied().unwrap_or_default();
            let raised_discount = requested_discounts.get(&line_index).copied();
            let discount_percent =
                raised_discount.unwrap_or_else(|| money::json_discount_percent(source_item));
            let raised = raised_discount_part(
                raised_discount,
                line_index,
                already_allocated,
                billed.net,
                selected_quantity,
                quoted_quantity,
                unit_price,
                vat_rate,
            )?;
            let part = raised.unwrap_or_else(|| {
                money::final_line_part_amounts(
                    selected_quantity,
                    already_allocated,
                    quoted_quantity,
                    unit_price,
                    vat_rate,
                    discount_percent,
                    quote_line_amounts(source_item),
                    money::LineAmounts {
                        net: billed.net,
                        vat: billed.gross - billed.net,
                        gross: billed.gross,
                    },
                )
            });
            let mut selected_item = source_item.clone();
            if let Some(map) = selected_item.as_object_mut() {
                if raised_discount.is_some() {
                    map.insert(
                        "discount_percent".to_string(),
                        Value::String(decimal_to_string(discount_percent)),
                    );
                }
                for (field, value) in [
                    ("quantity", selected_quantity),
                    ("line_net", part.net),
                    ("line_vat", part.vat),
                    ("line_gross", part.gross),
                    ("quoted_quantity", quoted_quantity),
                ] {
                    map.insert(field.to_string(), Value::String(decimal_to_string(value)));
                }
                map.insert("quote_line_index".to_string(), json!(line_index));
            }
            money::store_line_discount_amount(
                &mut selected_item,
                selected_quantity,
                unit_price,
                part.net,
            );
            if let Some(comment) = requested_comments.remove(&line_index) {
                line_comments::set_line_comment(&mut selected_item, Some(comment));
            }
            total_net = (total_net + part.net).round_cents();
            total_vat = (total_vat + part.vat).round_cents();
            total_gross = (total_gross + part.gross).round_cents();
            selected_items.push(selected_item);
            allocations.push(InvoiceLineAllocationSnapshot {
                quote_line_index: i32::try_from(line_index).unwrap_or(i32::MAX),
                order_leistung_id: source_item
                    .get("source_order_leistung_id")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok()),
                quantity: selected_quantity,
                description: source_item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("Invoice line")
                    .to_string(),
                unit_price_net: unit_price,
                vat_rate,
                discount_percent,
                amount_net: part.net,
                amount_vat: part.vat,
                amount_gross: part.gross,
            });
            continue;
        }
        // An interim invoice bills pass-through costs only once they are
        // incurred, and never the estimated outlays placeholder: the advance
        // covers prepayments (QA3 C S1-1).
        if invoice_type == "interim" {
            let placeholder = final_delivery::is_estimated_outlays_line(source_item);
            let undelivered_pass_through = money::json_line_pass_through(source_item)
                && delivery.lines.get(line_index).is_some_and(|line| {
                    line.linked_quantity.is_some() && line.linked_actual.is_none()
                });
            if placeholder || undelivered_pass_through {
                if requested.contains_key(&line_index) {
                    return Err(coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        INTERIM_UNDELIVERED_PASS_THROUGH,
                        if placeholder {
                            "Estimated outlays are not billed on an interim invoice; the advance covers them"
                        } else {
                            "A pass-through cost is billed on an interim invoice only once it is incurred"
                        },
                        json!({ "line_index": line_index }),
                    ));
                }
                continue;
            }
        }
        if remaining <= Decimal::ZERO {
            continue;
        }

        let selected_quantity = match requested_items {
            Some(_) => requested.get(&line_index).copied(),
            None => Some(remaining),
        };
        let Some(selected_quantity) = selected_quantity else {
            if invoice_type == "final" && !ctx.order_contract_terminated {
                incomplete_final_lines.insert(line_index);
            }
            leaves_quantities_open = true;
            continue;
        };
        if invoice_type != "advance"
            && delivery
                .lines
                .get(line_index)
                .is_some_and(|line| line.terms_changed)
        {
            return Err(estimate_terms_outdated(line_index));
        }
        consumed_requested_lines.insert(line_index);
        if selected_quantity > remaining {
            return Err(err(
                StatusCode::CONFLICT,
                "Selected quantity exceeds the remaining quote line quantity",
            ));
        }
        leaves_quantities_open |= selected_quantity < remaining;
        if invoice_type == "final"
            && !ctx.order_contract_terminated
            && selected_quantity < remaining
        {
            incomplete_final_lines.insert(line_index);
        }

        let unit_price = invoice_json_decimal(source_item, "unit_price")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let vat_rate = invoice_json_decimal(source_item, "vat_rate")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if unit_price < Decimal::ZERO || vat_rate < Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote contains invalid price or VAT data",
            ));
        }
        // The part completing the line bills exactly what is left of the line
        // total; no split bills more than the quote line (QA 2026-11-15, A-1).
        let billed = billed_amounts.get(&line_index).copied().unwrap_or_default();
        let raised_discount = requested_discounts.get(&line_index).copied();
        let discount_percent =
            raised_discount.unwrap_or_else(|| money::json_discount_percent(source_item));
        let raised = raised_discount_part(
            raised_discount,
            line_index,
            already_allocated,
            billed.net,
            selected_quantity,
            quoted_quantity,
            unit_price,
            vat_rate,
        )?;
        let part = raised.unwrap_or_else(|| {
            money::line_part_amounts(
                selected_quantity,
                already_allocated,
                quoted_quantity,
                unit_price,
                vat_rate,
                discount_percent,
                quote_line_amounts(source_item),
                money::LineAmounts {
                    net: billed.net,
                    vat: billed.gross - billed.net,
                    gross: billed.gross,
                },
            )
        });
        let (line_net, line_vat, line_gross) = (part.net, part.vat, part.gross);
        let mut selected_item = source_item.clone();
        if let Some(map) = selected_item.as_object_mut() {
            if raised_discount.is_some() {
                map.insert(
                    "discount_percent".to_string(),
                    Value::String(decimal_to_string(discount_percent)),
                );
            }
            map.insert(
                "quantity".to_string(),
                Value::String(decimal_to_string(selected_quantity)),
            );
            map.insert(
                "line_net".to_string(),
                Value::String(decimal_to_string(line_net)),
            );
            map.insert(
                "line_vat".to_string(),
                Value::String(decimal_to_string(line_vat)),
            );
            map.insert(
                "line_gross".to_string(),
                Value::String(decimal_to_string(line_gross)),
            );
            map.insert(
                "quote_line_index".to_string(),
                serde_json::json!(line_index),
            );
            map.insert(
                "quoted_quantity".to_string(),
                Value::String(decimal_to_string(quoted_quantity)),
            );
        }
        money::store_line_discount_amount(
            &mut selected_item,
            selected_quantity,
            unit_price,
            line_net,
        );
        if let Some(comment) = requested_comments.remove(&line_index) {
            line_comments::set_line_comment(&mut selected_item, Some(comment));
        }

        total_net = (total_net + line_net).round_cents();
        total_vat = (total_vat + line_vat).round_cents();
        total_gross = (total_gross + line_gross).round_cents();
        selected_items.push(selected_item);

        if invoice_type != "advance" {
            allocations.push(InvoiceLineAllocationSnapshot {
                quote_line_index: i32::try_from(line_index).unwrap_or(i32::MAX),
                order_leistung_id: source_item
                    .get("source_order_leistung_id")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok()),
                quantity: selected_quantity,
                description: source_item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("Invoice line")
                    .to_string(),
                unit_price_net: unit_price,
                vat_rate,
                discount_percent,
                amount_net: line_net,
                amount_vat: line_vat,
                amount_gross: line_gross,
            });
        }
    }

    if !incomplete_final_lines.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A final invoice must include every remaining quote line quantity",
        ));
    }
    if requested_items.is_some() && consumed_requested_lines.len() != requested.len() {
        return Err(err(
            StatusCode::CONFLICT,
            "A selected quote line has already been fully invoiced",
        ));
    }
    // A final invoice may bill only services outside the quote; the caller
    // refuses one without any line.
    if selected_items.is_empty() && !actual_final {
        // Overage approved after the quote was billed in full has no invoice
        // to land on: an interim invoice without lines bills it alone (QA
        // 2026-11-01, X3 NEW-1).
        if invoice_type == "interim" && requested_items.is_none() {
            let snapshot = build_invoice_snapshot_with_approved_package_overages_on(
                &mut *conn,
                ctx.patient_id,
                ctx.order_id,
                ctx.editing_invoice_id,
                (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO, Vec::new()),
            )
            .await?;
            if invoice_snapshot_has_package_overage(&snapshot) {
                return Ok(snapshot);
            }
        }
        return Err(err(
            StatusCode::CONFLICT,
            "This quote has no remaining quantities to invoice",
        ));
    }

    let first_settlement = allocated.is_empty();
    let selected_all_lines = requested_items.is_none();
    // Approved package overages go on the invoice that bills the last open
    // quantities of the quote, however they were picked: both billing dialogs
    // always send their lines, and nothing is invoiced from the quote after
    // it (QA 2026-10-31).
    if invoice_type != "advance" && !leaves_quantities_open && !ctx.order_contract_terminated {
        // The whole quote is billed as stored, unless a cancelled service
        // was left out, or lines were picked (with their comments): then the
        // recomputed lines and totals are the base.
        let base = if skipped_cancelled_lines
            || billed_below_quote
            || !first_settlement
            || !selected_all_lines
        {
            (total_net, total_vat, total_gross, selected_items)
        } else {
            // Every quote line is billed here, in quote order. The stored
            // lines keep their amounts and need the index a line credit note
            // gives the quantity back through (QA 2026-11-01, X3 NEW-4).
            let mut stored_lines = ctx.line_items.as_array().cloned().unwrap_or_default();
            for (line_index, line) in stored_lines.iter_mut().enumerate() {
                let quantity = line.get("quantity").cloned();
                if let Some(map) = line.as_object_mut() {
                    map.insert("quote_line_index".to_string(), json!(line_index));
                    if let Some(quantity) = quantity {
                        map.insert("quoted_quantity".to_string(), quantity);
                    }
                }
            }
            (ctx.total_net, ctx.total_vat, ctx.total_gross, stored_lines)
        };
        let mut snapshot = build_invoice_snapshot_with_approved_package_overages_on(
            &mut *conn,
            ctx.patient_id,
            ctx.order_id,
            ctx.editing_invoice_id,
            base,
        )
        .await?;
        snapshot.allocations = allocations;
        return Ok(snapshot);
    }

    Ok(InvoiceCreationSnapshot {
        total_net,
        total_vat,
        total_gross,
        line_items: Value::Array(selected_items),
        allocations,
        consumption_ids: Vec::new(),
    })
}
