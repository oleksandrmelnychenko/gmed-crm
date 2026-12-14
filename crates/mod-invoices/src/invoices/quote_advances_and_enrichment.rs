use super::*;

pub(super) fn vat_source_explanation(
    vat_source: &str,
    tax_profile_name: Option<&str>,
    tax_profile_key: Option<&str>,
    vat_rate: Option<&str>,
) -> String {
    let profile_label = tax_profile_name
        .or(tax_profile_key)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("no tax profile");
    let rate_label = vat_rate
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("{value}%"))
        .unwrap_or_else(|| "the stored VAT rate".to_string());

    match vat_source {
        "tax_profile" => {
            format!("VAT comes from tax profile {profile_label} at {rate_label}.")
        }
        "catalog" => {
            format!("VAT was copied from the agency service catalog at {rate_label}.")
        }
        "manual" => {
            format!("VAT was entered manually for this service line at {rate_label}.")
        }
        "legacy" => {
            format!("VAT is a legacy snapshot on this service line at {rate_label}.")
        }
        "quote" => format!("VAT comes from the quote at {rate_label}."),
        "pass_through" => {
            format!("Pass-through cost re-billed from a receipt at {rate_label}.")
        }
        _ => format!("VAT source is not classified; invoice uses {rate_label}."),
    }
}

/// The VAT source of a line without an order service behind it: an advance
/// line or a line copied from the quote takes the quote's VAT (money QA
/// 2026-11-15, S3-2); a receipt re-billed as a pass-through cost is its own
/// source (QA 2026-11-16 B-1); only other lines are a legacy snapshot.
pub(super) fn fallback_vat_source(line: &serde_json::Map<String, Value>) -> &'static str {
    if line.get("source").and_then(Value::as_str) == Some("external_invoice") {
        return "pass_through";
    }
    // A line typed on a counterparty invoice takes the VAT of the tax profile
    // picked for it, else the rate typed in; it is no legacy snapshot (QA
    // T5-19).
    if line.get("source").and_then(Value::as_str) == Some(counterparty::COUNTERPARTY_LINE_SOURCE) {
        let has_profile = line
            .get("tax_profile_id")
            .is_some_and(|value| !value.is_null());
        return if has_profile { "tax_profile" } else { "manual" };
    }
    // The closing line of a final and the credit of a never delivered
    // quantity take the VAT of the estimate line they stand for (QA3 D S3-8).
    if line_bills_quote(line) {
        "quote"
    } else {
        "legacy"
    }
}

/// A line that stands for the estimate: copied from the quote, the credit of
/// a never delivered quantity, the closing line of a final or an advance.
pub(super) fn line_bills_quote(line: &serde_json::Map<String, Value>) -> bool {
    line.get("quote_id").is_some_and(|value| !value.is_null())
        || line
            .get("quote_line_index")
            .is_some_and(|value| !value.is_null())
        || line
            .get("credited_quote_line_index")
            .is_some_and(|value| !value.is_null())
        || line.get("source").and_then(Value::as_str) == Some(closing_final::CLOSING_LINE_SOURCE)
        || line
            .get("source")
            .and_then(Value::as_str)
            .is_some_and(|source| source.starts_with("advance"))
}

/// A line known to bill something outside the estimate: it names its own
/// source (a delivered order service, a concierge service, a receipt) and
/// none of the estimate. A line without any source is an older line of the
/// estimate and does not count here.
pub(super) fn line_outside_quote(line: &serde_json::Map<String, Value>) -> bool {
    !line_bills_quote(line)
        && line
            .get("source")
            .and_then(Value::as_str)
            .is_some_and(|source| !source.trim().is_empty())
}

/// Whether the printed invoice names its estimate («Angebot»): every invoice
/// linked to one does, except one whose lines all bill something outside the
/// estimate, like an interim of basket items (QA 2026-12-08 T3-18).
pub fn invoice_bills_quote(invoice_type: &str, line_items: &Value) -> bool {
    if invoice_type == "advance" {
        return true;
    }
    let Some(items) = line_items.as_array().filter(|items| !items.is_empty()) else {
        return true;
    };
    !items
        .iter()
        .all(|item| item.as_object().is_some_and(line_outside_quote))
}

pub(super) async fn enrich_invoice_line_items(
    state: &AppState,
    line_items: &Value,
) -> Result<Value, axum::response::Response> {
    let Some(items) = line_items.as_array() else {
        return Ok(line_items.clone());
    };
    let source_ids = extract_source_line_ids(line_items);
    if source_ids.is_empty() {
        let enriched = items
            .iter()
            .map(|item| {
                let mut item = item.clone();
                if let Some(map) = item.as_object_mut() {
                    let vat_rate = map
                        .get("vat_rate")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    let fallback = fallback_vat_source(map);
                    map.entry("vat_source".to_string())
                        .or_insert_with(|| serde_json::json!(fallback));
                    map.entry("vat_source_explanation".to_string())
                        .or_insert_with(|| {
                            serde_json::json!(vat_source_explanation(
                                fallback,
                                None,
                                None,
                                vat_rate.as_deref(),
                            ))
                        });
                }
                item
            })
            .collect::<Vec<_>>();
        return Ok(Value::Array(enriched));
    }

    let rows = sqlx::query(
        r#"SELECT ol.id, ol.vat_source, ol.tax_profile_id,
                  tp.profile_key, tp.name AS tax_profile_name, tp.vat_rate AS tax_profile_vat_rate
           FROM order_leistungen ol
           LEFT JOIN tax_profiles tp ON tp.id = ol.tax_profile_id
           WHERE ol.id = ANY($1)"#,
    )
    .bind(&source_ids)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "enrich invoice line VAT sources");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load invoice VAT sources",
        )
    })?;

    let mut meta_by_line = BTreeMap::<Uuid, Value>::new();
    for row in rows {
        let source_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let vat_source = row
            .try_get::<String, _>("vat_source")
            .unwrap_or_else(|_| "legacy".to_string());
        let tax_profile_name = row
            .try_get::<Option<String>, _>("tax_profile_name")
            .unwrap_or_default();
        let tax_profile_key = row
            .try_get::<Option<String>, _>("profile_key")
            .unwrap_or_default();
        let rate = row
            .try_get::<Option<Decimal>, _>("tax_profile_vat_rate")
            .unwrap_or_default()
            .map(decimal_to_string);
        meta_by_line.insert(source_id, serde_json::json!({
            "vat_source": vat_source,
            "tax_profile_id": row.try_get::<Option<Uuid>, _>("tax_profile_id").unwrap_or_default(),
            "tax_profile_key": tax_profile_key,
            "tax_profile_name": tax_profile_name,
            "tax_profile_vat_rate": rate,
            "vat_source_explanation": vat_source_explanation(
                &vat_source,
                tax_profile_name.as_deref(),
                tax_profile_key.as_deref(),
                rate.as_deref(),
            ),
        }));
    }

    let enriched = items
        .iter()
        .map(|item| {
            let mut item = item.clone();
            let source_id = item
                .get("source_order_leistung_id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok());
            if let Some(map) = item.as_object_mut() {
                let meta = source_id
                    .and_then(|id| meta_by_line.get(&id))
                    .and_then(Value::as_object);
                if let Some(meta) = meta {
                    // The line keeps the profile it was billed with: the
                    // service's profile of now names it only when it is the
                    // same one, or the line has none and the rates agree —
                    // never a profile with another rate (QA3 D S2-2).
                    let own_profile = map
                        .get("tax_profile_id")
                        .filter(|value| !value.is_null())
                        .cloned();
                    let line_rate = map
                        .get("vat_rate")
                        .and_then(|value| match value {
                            Value::String(text) => Decimal::from_str(text.trim()).ok(),
                            Value::Number(number) => Decimal::from_str(&number.to_string()).ok(),
                            _ => None,
                        })
                        .map(|rate| rate.round_commercial(2));
                    let meta_rate = meta
                        .get("tax_profile_vat_rate")
                        .and_then(Value::as_str)
                        .and_then(|text| Decimal::from_str(text).ok())
                        .map(|rate| rate.round_commercial(2));
                    let same_profile = match &own_profile {
                        Some(own) => meta.get("tax_profile_id") == Some(own),
                        None => meta_rate.is_none() || meta_rate == line_rate,
                    };
                    if same_profile {
                        for (key, value) in meta {
                            map.insert(key.clone(), value.clone());
                        }
                    } else {
                        let vat_rate = map
                            .get("vat_rate")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        let fallback = if own_profile.is_some() {
                            "tax_profile"
                        } else {
                            fallback_vat_source(map)
                        };
                        map.insert("vat_source".to_string(), json!(fallback));
                        map.insert(
                            "vat_source_explanation".to_string(),
                            json!(vat_source_explanation(
                                fallback,
                                map.get("tax_profile_name").and_then(Value::as_str),
                                map.get("tax_profile_key").and_then(Value::as_str),
                                vat_rate.as_deref(),
                            )),
                        );
                    }
                    // A service without a classified source, billed from the
                    // quote: the line's VAT is the quote's.
                    // A pass-through cost bills 0 %; the service's own
                    // (purchase) VAT source does not explain the line.
                    if gmed_shared::money::json_line_pass_through(&*map) {
                        let vat_rate = map
                            .get("vat_rate")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        map.insert("vat_source".to_string(), json!("pass_through"));
                        map.insert(
                            "vat_source_explanation".to_string(),
                            json!(vat_source_explanation(
                                "pass_through",
                                None,
                                None,
                                vat_rate.as_deref()
                            )),
                        );
                    } else if map.get("vat_source").and_then(Value::as_str) == Some("legacy")
                        && fallback_vat_source(map) == "quote"
                    {
                        let vat_rate = map
                            .get("vat_rate")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        map.insert("vat_source".to_string(), json!("quote"));
                        map.insert(
                            "vat_source_explanation".to_string(),
                            json!(vat_source_explanation(
                                "quote",
                                None,
                                None,
                                vat_rate.as_deref()
                            )),
                        );
                    }
                } else {
                    let vat_rate = map
                        .get("vat_rate")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    let fallback = fallback_vat_source(map);
                    map.entry("vat_source".to_string())
                        .or_insert_with(|| serde_json::json!(fallback));
                    map.entry("vat_source_explanation".to_string())
                        .or_insert_with(|| {
                            serde_json::json!(vat_source_explanation(
                                fallback,
                                None,
                                None,
                                vat_rate.as_deref(),
                            ))
                        });
                }
            }
            item
        })
        .collect::<Vec<_>>();

    Ok(Value::Array(enriched))
}

/// Advance invoice for the order's required prepayment (e.g. 500 EUR of a
/// 550 EUR quote) instead of the quote positions; without a configured
/// prepayment the whole quote is billed. It is taxed like a positions
/// advance: the amount is split over the quote's VAT groups (rate, and
/// pass-through costs without VAT), one "Anzahlung" line per group
/// referencing the quote, so the VAT of the prepayment matches the services
/// it pays for. GMED's own services are covered first, in full with their
/// VAT; only what is left goes to the expected pass-through costs (owner
/// decision 2026-11-14, see `drafts::own_services_first`). Staff can set the
/// split by hand on the draft. A single-rate quote gets a single line.
/// Advances consume no quote quantities.
/// Error code of an advance draft whose VAT share exceeds its group's open
/// gross at the release.
pub(super) const ADVANCE_SHARE_OVER_OPEN: &str = "advance_share_over_open_group";

/// Whether a prepayment advance draft asks more in a VAT group than the
/// group has open (quote less interim invoices and the order's other
/// advances), with the quote row locked so a parallel draft change waits.
pub(super) async fn advance_shares_exceed_open_groups(
    _state: &AppState,
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, "check advance shares at release");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update invoice",
        )
    };
    let Some(row) = sqlx::query("SELECT quote_id, line_items FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(failed)?
    else {
        return Ok(false);
    };
    let Some(quote_id) = row.try_get::<Option<Uuid>, _>("quote_id").map_err(failed)? else {
        return Ok(false);
    };
    let lines = row.try_get::<Value, _>("line_items").map_err(failed)?;
    let shares = lines
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|line| line.get("source").and_then(Value::as_str) == Some("advance_prepayment"))
        .map(|line| {
            let passthrough = gmed_shared::money::json_line_pass_through(&line);
            let rate = invoice_json_decimal(line, "vat_rate").unwrap_or(Decimal::ZERO);
            let gross = invoice_json_decimal(line, "line_gross").unwrap_or(Decimal::ZERO);
            (advance_rows::category_for(passthrough, rate), gross)
        })
        .collect::<Vec<_>>();
    if shares.is_empty() {
        return Ok(false);
    }
    sqlx::query("SELECT 1 FROM quotes WHERE id = $1 FOR UPDATE")
        .bind(quote_id)
        .execute(&mut **transaction)
        .await
        .map_err(failed)?;
    let Some(mut ctx) = load_quote_invoice_context_on(transaction, quote_id).await? else {
        return Ok(false);
    };
    ctx.editing_invoice_id = Some(invoice_id);
    let groups = match load_prepayment_advance_groups_on(transaction, &ctx).await {
        Ok((groups, _)) => groups,
        Err(response) if response.status() == StatusCode::CONFLICT => return Ok(true),
        Err(response) => return Err(response),
    };
    Ok(shares.iter().any(|(key, gross)| {
        let open: Decimal = groups
            .iter()
            .filter(|group| {
                advance_rows::category_for(group.is_cost_passthrough, group.vat_rate) == *key
            })
            .map(|group| group.open_gross)
            .sum();
        *gross > open
    }))
}

/// Error code of an advance refused because the order's prepayment is billed
/// in full by its advances already.
pub(super) const ADVANCE_ALREADY_BILLED: &str = "advance_prepayment_already_billed";

/// What the order's active advances bill (after their credit notes),
/// `except` a draft being rebuilt.
pub(super) async fn order_advances_billed(
    state: &AppState,
    order_id: Uuid,
    except: Option<Uuid>,
) -> Result<Decimal, axum::response::Response> {
    sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(total_gross - credited_amount), 0)
           FROM invoices
           WHERE order_id = $1
             AND invoice_type = 'advance'
             AND status <> 'cancelled'
             AND ($2::uuid IS NULL OR id <> $2)"#,
    )
    .bind(order_id)
    .bind(except)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %order_id, "load billed order advances");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the required prepayment",
        )
    })
}

/// What the order's other active advances still hold per VAT category
/// (their rows after credit notes, less what they already deducted on
/// settlement invoices): a further advance covers the rest (own services
/// first) and never bills own services twice (money QA 2026-11-15, S1-1).
pub(super) async fn order_advances_pending_rows_on(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
    except: Option<Uuid>,
) -> Result<Vec<document::VatBreakdownRow>, sqlx::Error> {
    let advance_ids = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM invoices
           WHERE order_id = $1
             AND invoice_type = 'advance'
             AND status <> 'cancelled'
             AND ($2::uuid IS NULL OR id <> $2)
           ORDER BY created_at, id"#,
    )
    .bind(order_id)
    .bind(except)
    .fetch_all(&mut *conn)
    .await?;
    let mut pending = Vec::new();
    for advance_id in advance_ids {
        let rows = advance_rows::advance_rows(&mut *conn, advance_id).await?;
        let mut deducted = Vec::new();
        for allocation in advance_rows::allocation_rows(&mut *conn, advance_id, true).await? {
            advance_rows::add_rows(&mut deducted, &allocation.rows);
        }
        advance_rows::add_rows(&mut pending, &advance_rows::subtract_rows(&rows, &deducted));
    }
    Ok(pending)
}

pub(super) async fn build_prepayment_advance_snapshot(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let required = sqlx::query_scalar::<_, Option<Decimal>>(
        "SELECT NULLIF(prepayment_amount, 0) FROM orders WHERE id = $1",
    )
    .bind(ctx.order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %ctx.order_id, "load required order prepayment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the required prepayment",
        )
    })?;

    let (groups, part_billed) = load_prepayment_advance_groups(state, ctx).await?;
    let quote_gross: Decimal = groups.iter().map(|group| group.open_gross).sum();
    // Advances already billed for the order count (money QA 2026-11-15,
    // S1-1/S2-2): a raised prepayment is billed as the difference only, on
    // this quote or on a new one.
    let billed = order_advances_billed(state, ctx.order_id, ctx.editing_invoice_id).await?;
    let amount = match required {
        Some(required) => (required - billed).round_cents(),
        None => quote_gross.round_cents(),
    };
    if amount <= Decimal::ZERO && billed > Decimal::ZERO {
        return Err(coded_err(
            StatusCode::CONFLICT,
            ADVANCE_ALREADY_BILLED,
            "The required prepayment is already billed",
            json!({ "billed_gross": decimal_to_string(billed) }),
        ));
    }
    if amount <= Decimal::ZERO {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The required prepayment must be greater than zero",
        ));
    }
    if amount > quote_gross && part_billed {
        return Err(coded_err(
            StatusCode::CONFLICT,
            release::ADVANCE_OVER_BILLED,
            "The advance exceeds what this quote has left to bill",
            json!({}),
        ));
    }
    if amount > quote_gross {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The required prepayment exceeds the quote total",
        ));
    }
    let shares = drafts::own_services_first(amount, &groups);
    Ok(prepayment_advance_snapshot(ctx, &groups, &shares, false))
}

/// The VAT groups of the quote with the gross no invoice bills yet, own
/// services first (pass-through costs last), and whether part of the quote is
/// billed already.
pub(super) async fn load_prepayment_advance_groups(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
) -> Result<(Vec<drafts::AdvanceGroup>, bool), axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|e| {
        tracing::error!(error = %e, quote_id = %ctx.quote_id, "acquire connection for prepayment advance groups");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load remaining invoice quantities",
        )
    })?;
    load_prepayment_advance_groups_on(&mut conn, ctx).await
}

pub(super) async fn load_prepayment_advance_groups_on(
    conn: &mut sqlx::PgConnection,
    ctx: &QuoteInvoiceContext,
) -> Result<(Vec<drafts::AdvanceGroup>, bool), axum::response::Response> {
    // The prepayment is measured against what no invoice bills yet: beside an
    // interim invoice the whole quote would be billed twice (QA 2026-11-01, Y2 B1).
    let allocated = load_billed_quote_lines(&mut *conn, ctx.quote_id, None)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, quote_id = %ctx.quote_id, "load billed quote line amounts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load remaining invoice quantities",
            )
        })?;
    let quote_items = ctx.line_items.as_array().cloned().unwrap_or_default();
    let mut groups = BTreeMap::<(bool, Decimal), Decimal>::new();
    for (line_index, item) in quote_items.iter().enumerate() {
        if quote_line_service_cancelled(item, &ctx.cancelled_source_line_ids) {
            continue;
        }
        let gross = unbilled_line_gross(item, allocated.get(&line_index));
        if gross <= Decimal::ZERO {
            continue;
        }
        let is_cost_passthrough = gmed_shared::money::json_line_pass_through(&item);
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            invoice_json_decimal(item, "vat_rate")
                .unwrap_or(Decimal::ZERO)
                .round_commercial(2)
        };
        if vat_rate < Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote contains invalid price or VAT data",
            ));
        }
        *groups
            .entry((is_cost_passthrough, vat_rate.normalize()))
            .or_insert(Decimal::ZERO) += gross;
    }
    let quote_gross: Decimal = groups.values().copied().sum();
    let part_billed = allocated
        .values()
        .any(|billed| billed.quantity > Decimal::ZERO);
    if quote_gross <= Decimal::ZERO && part_billed {
        return Err(err(
            StatusCode::CONFLICT,
            "This quote has no remaining quantities to invoice",
        ));
    }
    if quote_gross <= Decimal::ZERO {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Quote has no invoiceable line items",
        ));
    }
    // What the order's other advances still hold per category is no longer
    // open for a further advance (money QA 2026-11-15, S1-1).
    let pending = order_advances_pending_rows_on(&mut *conn, ctx.order_id, ctx.editing_invoice_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, quote_id = %ctx.quote_id, "load pending order advances");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the required prepayment",
            )
        })?;
    // BTreeMap order: `false` (own services) before `true` (pass-through).
    let groups: Vec<drafts::AdvanceGroup> = groups
        .into_iter()
        .map(|((is_cost_passthrough, vat_rate), open_gross)| {
            let key = advance_rows::category_for(is_cost_passthrough, vat_rate);
            let held: Decimal = pending
                .iter()
                .filter(|row| advance_rows::category_of(row) == key)
                .map(|row| row.gross)
                .sum();
            drafts::AdvanceGroup {
                is_cost_passthrough,
                vat_rate,
                open_gross: (open_gross - held).max(Decimal::ZERO),
            }
        })
        .collect();
    Ok((groups, part_billed))
}

/// The "Anzahlung" lines of a prepayment advance from the gross share of
/// each VAT group (`shares[i]` belongs to `groups[i]`); a group without a
/// share gets no line.
pub(super) fn prepayment_advance_snapshot(
    ctx: &QuoteInvoiceContext,
    groups: &[drafts::AdvanceGroup],
    shares: &[Decimal],
    manual: bool,
) -> InvoiceCreationSnapshot {
    let group_count = groups.len();
    let mut total_net = Decimal::ZERO;
    let mut total_vat = Decimal::ZERO;
    let mut total_gross = Decimal::ZERO;
    let mut line_items = Vec::with_capacity(group_count);
    for (group, share) in groups.iter().zip(shares.iter().copied()) {
        let is_cost_passthrough = group.is_cost_passthrough;
        let vat_rate = group.vat_rate;
        let group_gross = group.open_gross;
        if share <= Decimal::ZERO {
            continue;
        }
        // The share is the amount asked for: the net is worked back from it
        // and never rebuilds it a cent off, or the client pays what was
        // required and the advance stays part paid (QA 2026-11-01, W1 B1).
        let money::LineAmounts {
            net: line_net,
            vat: line_vat,
            gross: line_gross,
        } = money::line_amounts_for_gross(share, vat_rate);
        let unit_price = line_net;
        let description = if group_count == 1 {
            format!("Anzahlung gemäß Angebot {}", ctx.quote_number)
        } else if is_cost_passthrough {
            format!(
                "Anzahlung gemäß Angebot {} – Anteil Auslagen",
                ctx.quote_number
            )
        } else {
            format!(
                "Anzahlung gemäß Angebot {} – Anteil {} % USt.",
                ctx.quote_number,
                decimal_to_string(vat_rate)
            )
        };
        total_net += line_net;
        total_vat += line_vat;
        total_gross += line_gross;
        line_items.push(json!({
            "description": description,
            "quantity": "1",
            "unit_price": decimal_to_string(unit_price),
            "vat_rate": decimal_to_string(vat_rate),
            "is_cost_passthrough": is_cost_passthrough,
            "line_net": decimal_to_string(line_net),
            "line_vat": decimal_to_string(line_vat),
            "line_gross": decimal_to_string(line_gross),
            "source": "advance_prepayment",
            "quote_id": ctx.quote_id,
            "quote_number": ctx.quote_number,
            "quote_group_gross": decimal_to_string(group_gross),
            "advance_allocation": if manual { "manual" } else { "own_services_first" },
        }));
    }

    InvoiceCreationSnapshot {
        total_net: total_net.round_cents(),
        total_vat: total_vat.round_cents(),
        total_gross: total_gross.round_cents(),
        line_items: Value::Array(line_items),
        allocations: Vec::new(),
        consumption_ids: Vec::new(),
    }
}

/// The printed line of an approved package overage: German like the invoice's
/// other lines (R3-9).
pub(super) fn package_overage_description(package_name: &str, item_description: &str) -> String {
    format!("Mehrverbrauch Paket {package_name}: {item_description}")
}

/// An overage recorded without an order belongs to the order of its tariff
/// (`COALESCE(spc.order_id, psp.order_id)`): it was approved and then billed by
/// nothing (QA 2026-11-01, T3-4).
pub(super) async fn build_invoice_snapshot_with_approved_package_overages_on(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    order_id: Uuid,
    // A draft being rebuilt takes back the overages it already holds.
    editing_invoice_id: Option<Uuid>,
    (mut total_net, mut total_vat, mut total_gross, mut line_items): (
        Decimal,
        Decimal,
        Decimal,
        Vec<Value>,
    ),
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    let overage_rows = sqlx::query(
        r#"SELECT spc.id AS consumption_id,
                  spc.patient_service_package_id,
                  spc.package_item_id,
                  COALESCE(spc.order_id, psp.order_id) AS order_id,
                  spc.order_leistung_id,
                  spc.overage_quantity,
                  sp.name AS package_name,
                  spi.agency_service_id,
                  COALESCE(NULLIF(spi.description, ''), c.service_name, sp.name, 'Mehrverbrauch') AS item_description,
                  COALESCE(NULLIF(spi.unit_label, ''), 'unit') AS unit_label,
                  spc.unit_price_net_snapshot AS unit_price_net,
                  spc.vat_rate_snapshot AS vat_rate,
                  snapshot_tp.id AS tax_profile_id,
                  snapshot_tp.profile_key AS tax_profile_key,
                  snapshot_tp.name AS tax_profile_name
           FROM service_package_consumptions spc
           JOIN patient_service_packages psp ON psp.id = spc.patient_service_package_id
           JOIN service_packages sp ON sp.id = psp.package_id
           LEFT JOIN service_package_items spi ON spi.id = spc.package_item_id
           LEFT JOIN agency_service_catalog c ON c.id = spi.agency_service_id
           LEFT JOIN tax_profiles snapshot_tp ON snapshot_tp.id = spc.tax_profile_id_snapshot
           WHERE psp.patient_id = $1
             AND COALESCE(spc.order_id, psp.order_id) = $2
             AND (spc.invoice_id IS NULL OR spc.invoice_id = $3::uuid)
             AND spc.overage_quantity > 0
             AND spc.approval_status = 'approved'
           ORDER BY spc.created_at, spc.id
           FOR UPDATE OF spc"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(editing_invoice_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %order_id, "load approved package overages for invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load approved package overages",
        )
    })?;

    let mut consumption_ids = Vec::with_capacity(overage_rows.len());
    for row in overage_rows {
        let quantity = row
            .try_get::<Decimal, _>("overage_quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if quantity <= Decimal::ZERO {
            continue;
        }

        let unit_price_net = row
            .try_get::<Decimal, _>("unit_price_net")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        if unit_price_net <= Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Approved package overage is missing a charge price",
            ));
        }

        let vat_rate = row
            .try_get::<Decimal, _>("vat_rate")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        let (line_net, line_vat, line_gross) =
            compute_invoice_line_parts(quantity, unit_price_net, vat_rate, Decimal::ZERO);
        let package_name = row.try_get::<String, _>("package_name").unwrap_or_default();
        let item_description = row
            .try_get::<String, _>("item_description")
            .unwrap_or_else(|_| "Mehrverbrauch".to_string());
        let tax_profile_id = row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default();
        let tax_profile_key = row
            .try_get::<Option<String>, _>("tax_profile_key")
            .unwrap_or_default();
        let tax_profile_name = row
            .try_get::<Option<String>, _>("tax_profile_name")
            .unwrap_or_default();
        let agency_service_id = row
            .try_get::<Option<Uuid>, _>("agency_service_id")
            .unwrap_or_default();
        let vat_source = if tax_profile_id.is_some() {
            "tax_profile"
        } else if agency_service_id.is_some() {
            "catalog"
        } else {
            "manual"
        };
        let vat_rate_label = decimal_to_string(vat_rate);

        total_net = (total_net + line_net).round_cents();
        total_vat = (total_vat + line_vat).round_cents();
        total_gross = (total_gross + line_gross).round_cents();

        let consumption_id = row.try_get::<Uuid, _>("consumption_id").unwrap_or_default();
        consumption_ids.push(consumption_id);

        line_items.push(json!({
            "description": package_overage_description(&package_name, &item_description),
            "quantity": decimal_to_string(quantity),
            "unit": row.try_get::<String, _>("unit_label").unwrap_or_else(|_| "unit".to_string()),
            "unit_price": decimal_to_string(unit_price_net),
            "vat_rate": vat_rate_label,
            "line_net": decimal_to_string(line_net),
            "line_vat": decimal_to_string(line_vat),
            "line_gross": decimal_to_string(line_gross),
            "is_cost_passthrough": false,
            "source": "service_package_overage",
            "source_package_consumption_id": consumption_id,
            "patient_service_package_id": row.try_get::<Uuid, _>("patient_service_package_id").unwrap_or_default(),
            "package_item_id": row.try_get::<Option<Uuid>, _>("package_item_id").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_leistung_id": row.try_get::<Option<Uuid>, _>("order_leistung_id").unwrap_or_default(),
            "vat_source": vat_source,
            "tax_profile_id": tax_profile_id,
            "tax_profile_key": tax_profile_key,
            "tax_profile_name": tax_profile_name,
            "tax_profile_vat_rate": tax_profile_id.map(|_| vat_rate_label.clone()),
            "vat_source_explanation": vat_source_explanation(
                vat_source,
                tax_profile_name.as_deref(),
                tax_profile_key.as_deref(),
                Some(&vat_rate_label),
            ),
        }));
    }

    Ok(InvoiceCreationSnapshot {
        total_net,
        total_vat,
        total_gross,
        line_items: Value::Array(line_items),
        allocations: Vec::new(),
        consumption_ids,
    })
}

/// Why nothing can be invoiced from a quote in this status any more, if so.
/// A quote is superseded when a newer quote of the same order was created;
/// invoices already issued from it stay valid.
pub(super) fn closed_quote_invoice_message(quote_status: &str) -> Option<&'static str> {
    match quote_status {
        "rejected" | "expired" => Some("Cannot invoice a rejected or expired quote"),
        "superseded" => {
            Some("Cannot invoice a superseded quote; invoice the quote that replaced it")
        }
        _ => None,
    }
}

/// Re-checks the quote inside the invoice transaction under a row lock. A
/// newer quote created concurrently closes this one in its own transaction,
/// so the check made before the transaction alone could let an invoice from a
/// just-superseded quote through.
pub(super) async fn lock_invoiceable_quote_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    quote_id: Uuid,
) -> Result<(), axum::response::Response> {
    let status =
        sqlx::query_scalar::<_, String>("SELECT status FROM quotes WHERE id = $1 FOR UPDATE")
            .bind(quote_id)
            .fetch_optional(&mut **transaction)
            .await
            .map_err(|error| {
                tracing::error!(%error, %quote_id, "lock quote for invoice creation");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                )
            })?;
    let Some(status) = status else {
        return Err(err(StatusCode::NOT_FOUND, "Quote not found"));
    };
    if let Some(message) = closed_quote_invoice_message(&status) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }
    Ok(())
}

/// An active advance or final invoice of the quote; a final invoice credited
/// in full no longer bills anything (doc 3.3).
pub(super) const ADVANCE_BLOCKED_BY_QUOTE_INVOICE_SQL: &str = "SELECT EXISTS(
    SELECT 1
    FROM invoices
    WHERE quote_id = $1
      AND status <> 'cancelled'
      AND (invoice_type = 'advance'
           OR (invoice_type = 'final'
               AND (total_gross <= 0 OR credited_amount < total_gross)))
)";

/// What keeps a further prepayment advance off the quote: an active final
/// invoice, an advance draft not released yet, or an advance billing quote
/// positions (it would overlap).
pub(super) const SUPPLEMENTARY_ADVANCE_BLOCKED_SQL: &str = "SELECT EXISTS(
    SELECT 1
    FROM invoices
    WHERE quote_id = $1
      AND status <> 'cancelled'
      AND ((invoice_type = 'final'
            AND (total_gross <= 0 OR credited_amount < total_gross))
           OR (invoice_type = 'advance'
               AND (released_at IS NULL
                    OR jsonb_typeof(line_items) <> 'array'
                    OR jsonb_array_length(line_items) = 0
                    OR EXISTS (
                        SELECT 1 FROM jsonb_array_elements(line_items) AS line
                        WHERE line ->> 'source' IS DISTINCT FROM 'advance_prepayment'
                    ))))
)";

pub(super) fn interim_over_open_advance() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        release::INTERIM_OVER_OPEN_ADVANCE,
        "An unpaid advance already asks for what this interim invoice bills",
        json!({}),
    )
}

/// Refuses an interim invoice over an unpaid advance, inside the transaction
/// that stored its allocations; the caller's return rolls them back.
pub(super) async fn ensure_interim_leaves_open_advance(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_type: &str,
    invoice_id: Uuid,
) -> Result<(), axum::response::Response> {
    if invoice_type != "interim" {
        return Ok(());
    }
    match release::interim_exceeds_open_advance(transaction, invoice_id).await {
        Ok(false) => Ok(()),
        Ok(true) => Err(interim_over_open_advance()),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "check the open advance beside an interim invoice");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            ))
        }
    }
}

pub(super) async fn validate_invoice_creation_for_quote(
    state: &AppState,
    ctx: &QuoteInvoiceContext,
    invoice_type: &str,
    prepayment_basis: bool,
) -> Result<(), axum::response::Response> {
    if let Some(message) = closed_quote_invoice_message(&ctx.quote_status) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }

    let duplicate_exists: bool = if invoice_type == "advance" {
        // Beside a final invoice an advance bills the same amount a second
        // time: its quantity consumes nothing (QA 2026-11-01, X1 N1). A
        // raised prepayment is billed beside issued prepayment advances as
        // the difference (money QA 2026-11-15, S2-2); the amount rule is in
        // `build_prepayment_advance_snapshot`.
        let blocked: bool = sqlx::query_scalar(if prepayment_basis {
            SUPPLEMENTARY_ADVANCE_BLOCKED_SQL
        } else {
            ADVANCE_BLOCKED_BY_QUOTE_INVOICE_SQL
        })
            .bind(ctx.quote_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, quote_id = %ctx.quote_id, "check duplicate advance invoice");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate invoice duplication",
                )
            })?;
        // The same when interim invoices already bill every line.
        let allocated = load_allocated_quote_quantities(state, ctx.quote_id).await?;
        let fully_billed = ctx.line_items.as_array().is_some_and(|lines| {
            !lines.is_empty()
                && lines.iter().enumerate().all(|(line_index, line)| {
                    let quantity = invoice_json_decimal(line, "quantity").unwrap_or(Decimal::ZERO);
                    allocated
                        .get(&line_index)
                        .is_some_and(|billed| *billed >= quantity)
                })
        });
        blocked || fully_billed
    } else if invoice_type == "interim" {
        // Beside an active final invoice an interim invoice can only take the
        // quantity of a line credited in full, the quantity check guards the
        // rest; it was refused here, so that quantity had no way back onto an
        // invoice (QA 2026-11-01, R3 BUG-2).
        false
    } else {
        sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1
                FROM invoices
                WHERE quote_id = $1
                  AND invoice_type = 'final'
                  AND status <> 'cancelled'
                  -- A fully credited final invoice no longer bills anything
                  -- (doc 3.3): the quote can be invoiced again (R3-7).
                  AND (total_gross <= 0 OR credited_amount < total_gross)
            )",
        )
        .bind(ctx.quote_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, quote_id = %ctx.quote_id, "check duplicate invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate invoice duplication",
            )
        })?
    };

    if duplicate_exists {
        return Err(err(
            StatusCode::CONFLICT,
            "An active invoice already exists for this quote scope",
        ));
    }

    Ok(())
}

/// Links the exact package consumptions captured in an invoice snapshot to the
/// invoice that bills their overage; cancelling the invoice clears the link.
/// Refuses with 409 Conflict if any overage was claimed by another invoice or
/// unapproved concurrently, so the caller's transaction rolls back cleanly.
pub(super) async fn link_package_consumptions_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    consumption_ids: &[Uuid],
) -> Result<(), axum::response::Response> {
    if consumption_ids.is_empty() {
        return Ok(());
    }
    let mut unique_ids = consumption_ids.to_vec();
    unique_ids.sort_unstable();
    unique_ids.dedup();
    let result = sqlx::query(
        r#"UPDATE service_package_consumptions
           SET invoice_id = $1
           WHERE id = ANY($2)
             AND invoice_id IS NULL
             AND approval_status = 'approved'
             AND overage_quantity > 0"#,
    )
    .bind(invoice_id)
    .bind(&unique_ids)
    .execute(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "link package consumption to invoice");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link package consumption to invoice",
        )
    })?;
    if result.rows_affected() as usize != unique_ids.len() {
        return Err(err(
            StatusCode::CONFLICT,
            "Package overage was already billed by another invoice or changed; reload and try again",
        ));
    }
    Ok(())
}

pub(super) fn invoice_snapshot_has_package_overage(snapshot: &InvoiceCreationSnapshot) -> bool {
    snapshot
        .line_items
        .as_array()
        .into_iter()
        .flatten()
        .any(|item| item.get("source").and_then(Value::as_str) == Some("service_package_overage"))
}
