use super::*;

/// Appends open delivered/approved `order_leistungen` across any non-cancelled
/// orders of `patient_id` directly to a quote-less patient invoice (including
/// consolidated orderless patient invoices with `order_id = None`). Locks each
/// selected service `FOR UPDATE` and returns the billed service IDs for
/// [`final_delivery::ensure_order_services_unbilled_tx`].
#[allow(clippy::too_many_arguments)]
pub(super) async fn append_direct_order_services_tx(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    anchor_order_id: Option<Uuid>,
    invoice_type: &str,
    currency: &mut Option<String>,
    selections: &[final_delivery::OrderServiceSelection],
    line_items: &mut Vec<Value>,
    totals: &mut (Decimal, Decimal, Decimal),
) -> Result<Vec<Uuid>, axum::response::Response> {
    if selections.is_empty() {
        return Ok(Vec::new());
    }
    if !matches!(invoice_type, "final" | "interim") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient billing invoice type",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut parsed = Vec::with_capacity(selections.len());
    for selection in selections {
        if !seen.insert(selection.order_leistung_id) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice line was selected more than once",
            ));
        }
        let Some(quantity) = selection.quantity.parse_decimal() else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid invoice line quantity",
            ));
        };
        let quantity = quantity.round_commercial(2);
        if quantity < Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice line quantity must be greater than zero",
            ));
        }
        if quantity == Decimal::ZERO {
            continue;
        }
        parsed.push((selection, quantity));
    }
    if parsed.is_empty() {
        return Ok(Vec::new());
    }
    let mut lock_ids: Vec<Uuid> = parsed.iter().map(|(s, _)| s.order_leistung_id).collect();
    lock_ids.sort_unstable();
    let rows = sqlx::query(
        r#"SELECT service.id,
                  service.order_id,
                  ord.patient_id AS order_patient_id,
                  ord.status AS order_status,
                  service.status,
                  (service.delivered_at IS NOT NULL OR service.approved_at IS NOT NULL) AS delivery_recorded,
                  service.quantity,
                  service.agency_service_id,
                  service.description,
                  COALESCE(
                      NULLIF(BTRIM(service.agency_service_name_snapshot), ''),
                      catalog.service_name,
                      service.description
                  ) AS name,
                  COALESCE(
                      service.agency_service_unit_label_snapshot,
                      catalog.unit_label
                  ) AS unit,
                  COALESCE(service.unit_price_snapshot, service.unit_price) AS unit_price,
                  COALESCE(service.vat_rate_snapshot, service.vat_rate) AS vat_rate,
                  service.discount_percent,
                  service.is_cost_passthrough,
                  service.tax_profile_id,
                  profile.vat_category,
                  profile.vat_rate AS tax_profile_vat_rate,
                  service.billing_waived_at IS NOT NULL AS waived,
                  COALESCE(service.patient_billable, true) AS patient_billable,
                  service.invoice_note,
                  UPPER(COALESCE(service.currency_snapshot, service.currency)) AS currency
           FROM order_leistungen service
           JOIN orders ord ON ord.id = service.order_id
           LEFT JOIN agency_service_catalog catalog ON catalog.id = service.agency_service_id
           LEFT JOIN tax_profiles profile ON profile.id = service.tax_profile_id
           WHERE service.id = ANY($1)
           ORDER BY service.id
           FOR UPDATE OF service"#,
    )
    .bind(&lock_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, %patient_id, "lock patient billing order services");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create invoice")
    })?;
    let by_id: BTreeMap<Uuid, sqlx::postgres::PgRow> = rows
        .into_iter()
        .map(|row| (row.try_get::<Uuid, _>("id").unwrap_or_default(), row))
        .collect();

    let mut billed = Vec::with_capacity(parsed.len());
    for (selection, quantity) in parsed {
        let Some(row) = by_id.get(&selection.order_leistung_id) else {
            return Err(coded_err(
                StatusCode::CONFLICT,
                final_delivery::ORDER_SERVICE_NOT_BILLABLE,
                "The service is not a delivered, unbilled service of this patient",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        };
        let order_patient_id = row
            .try_get::<Uuid, _>("order_patient_id")
            .unwrap_or_default();
        let service_order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
        let order_status = row.try_get::<String, _>("order_status").unwrap_or_default();
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let waived = row.try_get::<bool, _>("waived").unwrap_or(false);
        let patient_billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
        if order_patient_id != patient_id
            || anchor_order_id.is_some_and(|anchor| anchor != service_order_id)
            || order_status == "cancelled"
            || waived
            || !matches!(status.as_str(), "delivered" | "approved" | "invoiced")
        {
            return Err(coded_err(
                StatusCode::CONFLICT,
                final_delivery::ORDER_SERVICE_NOT_BILLABLE,
                "The service is not a delivered, unbilled service of this patient",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        if !patient_billable {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                final_delivery::ORDER_SERVICE_NOT_PATIENT_BILLABLE,
                "The service is recorded as not billed to the patient",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        let service_currency = row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string());
        if currency.is_none() {
            *currency = Some(service_currency.clone());
        } else if currency.as_deref() != Some(service_currency.as_str()) {
            return Err(err(
                StatusCode::CONFLICT,
                "Selected services must share one currency",
            ));
        }
        let delivered_qty = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        if delivered_qty <= Decimal::ZERO {
            return Err(coded_err(
                StatusCode::CONFLICT,
                final_delivery::ORDER_SERVICE_NOT_BILLABLE,
                "The service has no open quantity to bill",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        if quantity > delivered_qty {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_service_quantity_above_delivered",
                "The billed quantity is above the delivered quantity",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        if invoice_type == "interim" && quantity != delivered_qty {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "interim_order_service_whole",
                "An interim invoice bills a service outside the estimate with its whole delivered quantity",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        let is_cost_passthrough = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let tax_profile_id = row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default();
        let vat_category = tax_profile_id.and_then(|_| {
            row.try_get::<Option<String>, _>("vat_category")
                .unwrap_or_default()
        });
        let stored_rate = tax_profile_id
            .and_then(|_| {
                row.try_get::<Option<Decimal>, _>("tax_profile_vat_rate")
                    .unwrap_or_default()
            })
            .unwrap_or_else(|| {
                row.try_get::<Decimal, _>("vat_rate")
                    .unwrap_or(Decimal::ZERO)
            })
            .round_commercial(2);
        let invoice_note = row
            .try_get::<Option<String>, _>("invoice_note")
            .unwrap_or_default();
        let comment = match selection.comment.as_deref() {
            None => invoice_note.clone(),
            Some(comment) => line_comments::normalize_line_comment(Some(comment))
                .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?,
        };
        let fact = final_delivery::OrderServiceFact {
            id: selection.order_leistung_id,
            status,
            delivery_recorded: row.try_get::<bool, _>("delivery_recorded").unwrap_or(true),
            quantity: delivered_qty,
            reported_quantity: None,
            reported_days: Vec::new(),
            agency_service_id: row
                .try_get::<Option<Uuid>, _>("agency_service_id")
                .unwrap_or_default(),
            description: row.try_get::<String, _>("description").unwrap_or_default(),
            name: row.try_get::<String, _>("name").unwrap_or_default(),
            unit: row
                .try_get::<Option<String>, _>("unit")
                .unwrap_or_default()
                .map(|unit| unit.trim().to_string())
                .filter(|unit| !unit.is_empty()),
            unit_price: row
                .try_get::<Decimal, _>("unit_price")
                .unwrap_or(Decimal::ZERO)
                .round_cents(),
            vat_rate: money::billed_vat_rate(is_cost_passthrough, stored_rate),
            discount_percent: row
                .try_get::<Decimal, _>("discount_percent")
                .unwrap_or(Decimal::ZERO),
            is_cost_passthrough,
            tax_profile_id,
            vat_category,
            billing_invoice_ids: Vec::new(),
            credited_invoice_ids: Vec::new(),
            waived: false,
            patient_billable: true,
            invoice_note,
        };
        let (mut line, amounts) = final_delivery::extra_service_line(&fact, quantity, comment);
        if let Some(map) = line.as_object_mut() {
            map.insert("source_order_id".to_string(), json!(service_order_id));
        }
        line_items.push(line);
        totals.0 = (totals.0 + amounts.net).round_cents();
        totals.1 = (totals.1 + amounts.vat).round_cents();
        totals.2 = (totals.2 + amounts.gross).round_cents();
        billed.push(fact.id);
    }
    Ok(billed)
}

pub(super) async fn create_patient_billing_invoice<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    body: JsonBody<CreatePatientBillingInvoiceRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return response;
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    match sqlx::query_scalar::<_, Uuid>(
        "SELECT invoice_id FROM patient_billing_invoice_requests WHERE request_id = $1 AND patient_id = $2",
    )
    .bind(body.request_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(invoice_id)) => {
            return match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
                Ok(Some(invoice)) => Json(invoice).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(response) => response,
            };
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(%error, %patient_id, "check patient billing request");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create invoice");
        }
    }

    let invoice_type = body
        .invoice_type
        .clone()
        .unwrap_or_else(|| "interim".to_string());
    if !is_valid_invoice_type(&invoice_type)
        || ((!body.external_invoice_ids.is_empty()
            || !body.concierge_service_ids.is_empty()
            || !body.order_services.is_empty())
            && invoice_type == "advance")
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient billing invoice type",
        );
    }
    let due_date = match parse_optional_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let internal_note = match normalize_internal_note(body.internal_note.as_deref()) {
        Ok(value) => value,
        Err(_) => return internal_note_too_long(),
    };
    if body
        .external_invoice_descriptions
        .values()
        .any(|text| text.trim().chars().count() > REBILLED_LINE_TEXT_MAX_CHARS)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The text of a re-billed receipt line is limited to 500 characters",
        );
    }

    let quote_context = if let Some(quote_id) = body.quote_id {
        let Some(context) = (match load_quote_invoice_context(&state, quote_id).await {
            Ok(value) => value,
            Err(response) => return response,
        }) else {
            return err(StatusCode::NOT_FOUND, "Quote not found");
        };
        if context.patient_id != patient_id || Some(context.order_id) != body.order_id {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote does not belong to the selected patient order",
            );
        }
        if let Some(message) = closed_quote_invoice_message(&context.quote_status) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
        Some(context)
    } else {
        if body
            .line_items
            .as_ref()
            .is_some_and(|items| !items.is_empty())
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Quote lines require a quote",
            );
        }
        None
    };

    let external_ids = body
        .external_invoice_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let concierge_ids = body
        .concierge_service_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut extra_service_ids = Vec::new();
    let mut snapshot = if let Some(context) = quote_context.as_ref() {
        // An interim of delivered services outside the estimate only, as the
        // quote route takes it (QA3 C S3-13): the order basket bills its
        // items this way (client requirement 2026-12-01), also a concierge
        // service or a paid receipt alone.
        let only_extra_services = invoice_type == "interim"
            && (!body.order_services.is_empty()
                || !concierge_ids.is_empty()
                || !external_ids.is_empty())
            && body
                .line_items
                .as_ref()
                .is_some_and(|items| items.is_empty());
        let selected = if only_extra_services {
            Ok(InvoiceCreationSnapshot {
                total_net: Decimal::ZERO,
                total_vat: Decimal::ZERO,
                total_gross: Decimal::ZERO,
                line_items: Value::Array(Vec::new()),
                allocations: Vec::new(),
                consumption_ids: Vec::new(),
            })
        } else {
            build_selected_invoice_snapshot(
                &state,
                context,
                &invoice_type,
                body.line_items.as_deref(),
            )
            .await
        };
        let mut value = match selected {
            Ok(value) => value,
            Err(response) => return response,
        };
        match final_delivery::append_order_service_lines(
            &mut value,
            context,
            &invoice_type,
            &body.order_services,
        ) {
            Ok(ids) => extra_service_ids = ids,
            Err(response) => return response,
        }
        if let Err(response) =
            validate_invoice_creation_for_quote(&state, context, &invoice_type, false).await
        {
            return response;
        }
        value
    } else {
        InvoiceCreationSnapshot {
            total_net: Decimal::ZERO,
            total_vat: Decimal::ZERO,
            total_gross: Decimal::ZERO,
            line_items: Value::Array(Vec::new()),
            allocations: Vec::new(),
            consumption_ids: Vec::new(),
        }
    };

    // A final invoice after interim invoices billed every estimate line
    // closes the order with one informational line at 0,00 € (QA2 D S2-2).
    if invoice_type == "final"
        && snapshot.line_items.as_array().is_none_or(Vec::is_empty)
        && external_ids.is_empty()
        && concierge_ids.is_empty()
        && body.order_services.is_empty()
        && body
            .line_items
            .as_ref()
            .is_none_or(|items| items.is_empty())
        && let Some(context) = quote_context.as_ref()
    {
        match closing_final::closing_interims(&state.db, context).await {
            Ok(Some(interims)) => {
                let quote_lines = context
                    .line_items
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                snapshot.line_items = Value::Array(vec![closing_final::closing_line(
                    quote_lines,
                    &context.order_number,
                    &interims,
                )]);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %patient_id, "check a closing final invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        }
    }
    if snapshot.line_items.as_array().is_none_or(Vec::is_empty)
        && external_ids.is_empty()
        && concierge_ids.is_empty()
        && body.order_services.is_empty()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select at least one invoice item",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %patient_id, "begin patient billing invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            );
        }
    };
    let mut currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_uppercase);
    if let Some(order_id) = body.order_id {
        let anchor = match sqlx::query(
            r#"SELECT UPPER(currency) AS currency, status, cancellation_reason
               FROM orders WHERE id = $1 AND patient_id = $2 FOR UPDATE"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected order does not belong to the patient",
                );
            }
            Err(error) => {
                tracing::error!(%error, %patient_id, %order_id, "load patient billing anchor order");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        };
        // An order stopped by framework contract termination still has to be
        // settled for what accrued, so it may anchor its final billing.
        if anchor.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
            && anchor
                .try_get::<Option<String>, _>("cancellation_reason")
                .unwrap_or_default()
                .as_deref()
                != Some(termination_settlements::CONTRACT_TERMINATED_REASON)
        {
            return err(
                StatusCode::CONFLICT,
                "Cancelled orders cannot anchor a patient invoice",
            );
        }
        currency = Some(
            anchor
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
        );
        if let Some(context) = quote_context.as_ref() {
            if let Err(response) =
                lock_invoiceable_quote_tx(&mut transaction, context.quote_id).await
            {
                return response;
            }
            if let Err(response) =
                ensure_allocated_services_not_cancelled_tx(&mut transaction, &snapshot.allocations)
                    .await
            {
                return response;
            }
        }
    } else if body.quote_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A quote requires an order",
        );
    }
    if currency.as_deref().is_some_and(|value| {
        value.len() != 3 || !value.bytes().all(|byte| byte.is_ascii_uppercase())
    }) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice currency");
    }

    let mut external_allocations = Vec::new();
    let line_items = snapshot
        .line_items
        .as_array_mut()
        .expect("invoice line array");
    if quote_context.is_none() && !body.order_services.is_empty() {
        let mut service_totals = (snapshot.total_net, snapshot.total_vat, snapshot.total_gross);
        let direct_ids = match append_direct_order_services_tx(
            &mut transaction,
            patient_id,
            body.order_id,
            &invoice_type,
            &mut currency,
            &body.order_services,
            line_items,
            &mut service_totals,
        )
        .await
        {
            Ok(ids) => ids,
            Err(response) => return response,
        };
        snapshot.total_net = service_totals.0;
        snapshot.total_vat = service_totals.1;
        snapshot.total_gross = service_totals.2;
        extra_service_ids.extend(direct_ids);
    }
    if let Err(response) = final_delivery::ensure_order_services_unbilled_tx(
        &mut transaction,
        None,
        &extra_service_ids,
    )
    .await
    {
        return response;
    }
    for external_id in external_ids.iter().copied() {
        let source = match sqlx::query(
            r#"SELECT external.patient_id, external.status, external.paid_by,
                      external.invoice_scope, UPPER(external.currency) AS currency,
                      external.external_invoice_number, external.invoice_date,
                      external.source_document_id, external.order_id AS source_order_id,
                      COALESCE(NULLIF(BTRIM(provider.name), ''), external.supplier_name, 'Provider') AS provider_name,
                      settlement.remaining_provider_liability_gross,
                      COALESCE(
                          NULLIF(BTRIM(concierge_task.work_summary), ''),
                          NULLIF(BTRIM(concierge_service.title), ''),
                          NULLIF(BTRIM(task_service.title), ''),
                          NULLIF(BTRIM(concierge_task.title), '')
                      ) AS concierge_title
               FROM external_invoices external
               LEFT JOIN providers provider ON provider.id = external.provider_id
               JOIN external_invoice_provider_settlement_balances settlement
                 ON settlement.external_invoice_id = external.id
               LEFT JOIN concierge_expense_submissions concierge_expense
                 ON concierge_expense.id = external.source_concierge_expense_id
               LEFT JOIN concierge_services concierge_service
                 ON concierge_service.id = concierge_expense.concierge_service_id
               LEFT JOIN tasks concierge_task
                 ON concierge_task.id = concierge_expense.task_id
               LEFT JOIN concierge_services task_service
                 ON task_service.id = concierge_task.concierge_service_id
               WHERE external.id = $1
               FOR UPDATE OF external"#,
        )
        .bind(external_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Selected incoming invoice not found"),
            Err(error) => {
                tracing::error!(%error, %external_id, "lock patient billing source");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create invoice");
            }
        };
        let source_patient = source
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let source_status = source.try_get::<String, _>("status").unwrap_or_default();
        let source_paid_by = source.try_get::<String, _>("paid_by").unwrap_or_default();
        let source_scope = source
            .try_get::<String, _>("invoice_scope")
            .unwrap_or_default();
        let source_currency = source.try_get::<String, _>("currency").unwrap_or_default();
        let provider_remaining = source
            .try_get::<Decimal, _>("remaining_provider_liability_gross")
            .unwrap_or(Decimal::ZERO);
        if currency.is_none() {
            currency = Some(source_currency.clone());
        }
        if source_patient != Some(patient_id)
            || source_scope != "patient_order"
            || source_status != "paid"
            || source_paid_by != "agency"
            || provider_remaining != Decimal::ZERO
            || Some(source_currency.clone()) != currency
        {
            return err(
                StatusCode::CONFLICT,
                "Incoming invoice is not ready to bill to this patient",
            );
        }
        // Only a cost no billed order service covers is re-billed at cost.
        // A concierge receipt whose service a live invoice bills at its sale
        // price is not re-billed (one billing path per cost, QA D-02).
        let remaining = match sqlx::query_as::<_, (Decimal, bool, bool)>(
            r#"SELECT remaining_receivable_gross, order_service_billed, concierge_sale_billed
               FROM external_invoice_receivable_balances WHERE external_invoice_id = $1"#,
        )
        .bind(external_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some((_, _, true))) => {
                return concierge_lines::receipt_refused(
                    &source
                        .try_get::<Option<String>, _>("concierge_title")
                        .unwrap_or_default()
                        .unwrap_or_default(),
                );
            }
            Ok(Some((value, _, _))) if value > Decimal::ZERO => value.round_cents(),
            Ok(Some((_, true, _))) => {
                return err(
                    StatusCode::CONFLICT,
                    "Incoming invoice is the cost of an order service that is billed to the patient",
                );
            }
            Ok(_) => {
                return err(
                    StatusCode::CONFLICT,
                    "Incoming invoice was already included in a patient invoice",
                );
            }
            Err(error) => {
                tracing::error!(%error, %external_id, "load patient receivable balance");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        };
        let provider_name = source
            .try_get::<String, _>("provider_name")
            .unwrap_or_else(|_| "Provider".to_string());
        let source_number = source
            .try_get::<String, _>("external_invoice_number")
            .unwrap_or_default();
        // A posted Concierge receipt is named after what the concierge wrote
        // was done, else its service, on the patient's invoice, not supplier +
        // CON-<id> (QA 2026-11-12 C-4),
        // unless Billing wrote its own text for the line (QA 2026-12-08 T7-06).
        let description = match body
            .external_invoice_descriptions
            .get(&external_id)
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
        {
            Some(text) => text.to_string(),
            None => match source
                .try_get::<Option<String>, _>("concierge_title")
                .unwrap_or_default()
            {
                Some(title) => title,
                None => format!("{provider_name} · {source_number}"),
            },
        };
        line_items.push(json!({
            "description": description,
            "quantity": "1",
            "unit": "invoice",
            "unit_price": decimal_to_string(remaining),
            "vat_rate": "0",
            "line_net": decimal_to_string(remaining),
            "line_vat": "0",
            "line_gross": decimal_to_string(remaining),
            "is_cost_passthrough": true,
            // Re-billed supplier costs are «Durchlaufender Posten 0 %»
            // (owner 2026-11-19).
            "vat_category": "pass_through",
            "tax_profile_key": deps.pass_through_profile_key(),
            "source": "external_invoice",
            "source_external_invoice_id": external_id,
            "source_document_id": source.try_get::<Option<Uuid>, _>("source_document_id").unwrap_or_default(),
            "source_order_id": source.try_get::<Option<Uuid>, _>("source_order_id").unwrap_or_default(),
            "source_invoice_date": source.try_get::<Option<NaiveDate>, _>("invoice_date").unwrap_or_default(),
        }));
        snapshot.total_net = (snapshot.total_net + remaining).round_cents();
        snapshot.total_gross = (snapshot.total_gross + remaining).round_cents();
        external_allocations.push((external_id, remaining));
    }
    // Ready concierge services at their sale price (F-C8): one line each,
    // linked to the service so it is billed once and moves to `billed` with
    // the release.
    let mut concierge_totals = (snapshot.total_net, snapshot.total_vat, snapshot.total_gross);
    let concierge_links = match concierge_lines::append_lines(
        &mut transaction,
        patient_id,
        body.order_id,
        &mut currency,
        &concierge_ids,
        &external_ids,
        line_items,
        &mut concierge_totals,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    snapshot.total_net = concierge_totals.0;
    snapshot.total_vat = concierge_totals.1;
    snapshot.total_gross = concierge_totals.2;
    if line_items.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select at least one invoice item",
        );
    }
    if let Err(response) = ensure_invoice_total_not_negative(&snapshot) {
        return response;
    }
    let Some(currency) = currency else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select a currency for the patient invoice",
        );
    };

    // Drafts carry no invoice number; it is assigned when the invoice is
    // released (see `release`).
    // Invoices without an order inherit the patient's default payer (or a
    // minor's legal representatives) as well.
    let payer =
        match payer::inherited_invoice_payer(&mut transaction, body.order_id, patient_id, &deps)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, %patient_id, "load inherited invoice payer");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create invoice",
                );
            }
        };
    let notes = body.notes.clone().or_else(|| {
        quote_context
            .as_ref()
            .and_then(|context| context.notes.clone())
    });
    let invoice_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoices (
                quote_id, order_id, patient_id, invoice_type, status, currency,
                due_date, total_net, total_vat, total_gross, line_items, notes, created_by,
                internal_note
           ) VALUES ($1, $2, $3, $4, 'draft', $5, $6, $7, $8, $9, $10, $11, $12, $13)
           RETURNING id"#,
    )
    .bind(body.quote_id)
    .bind(body.order_id)
    .bind(patient_id)
    .bind(&invoice_type)
    .bind(&currency)
    .bind(due_date)
    .bind(snapshot.total_net)
    .bind(snapshot.total_vat)
    .bind(snapshot.total_gross)
    .bind(snapshot.line_items.clone())
    .bind(notes)
    .bind(auth.user_id)
    .bind(&internal_note)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            if let Some(response) = invoice_line_profile_conflict(&error) {
                return response;
            }
            tracing::error!(%error, %patient_id, "insert patient billing invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            );
        }
    };
    if let Err(error) =
        payer::store_invoice_payer(&mut transaction, invoice_id, &payer.record, None).await
    {
        tracing::error!(%error, %invoice_id, "store inherited invoice payer");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        );
    }

    if let Some(context) = quote_context.as_ref() {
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
            .bind(context.quote_id)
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
                tracing::error!(%error, %invoice_id, "insert patient billing service allocation");
                return err(
                    StatusCode::CONFLICT,
                    "Invoice quantities changed; reload and try again",
                );
            }
        }
        let touched = snapshot
            .allocations
            .iter()
            .map(|allocation| allocation.quote_line_index)
            .collect::<Vec<_>>();
        if let Err(response) = ensure_quote_line_parts_within_totals(
            &mut transaction,
            context.quote_id,
            &context.line_items,
            &touched,
        )
        .await
        {
            return response;
        }
        if let Err(response) =
            ensure_interim_leaves_open_advance(&mut transaction, &invoice_type, invoice_id).await
        {
            return response;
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
        .bind(body.request_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(%error, %invoice_id, %external_id, "reserve patient billing expense");
            if concierge_lines::is_billed_once_violation(&error) {
                return concierge_lines::billed_twice(&[]);
            }
            return err(
                StatusCode::CONFLICT,
                "An incoming invoice was selected by another draft; reload and try again",
            );
        }
    }

    if let Err(error) =
        concierge_lines::insert_links(&mut transaction, invoice_id, &concierge_links, auth.user_id)
            .await
    {
        tracing::error!(%error, %invoice_id, "link patient billing concierge services");
        if concierge_lines::is_billed_once_violation(&error) {
            return concierge_lines::billed_twice(&[]);
        }
        return err(
            StatusCode::CONFLICT,
            "A concierge service was selected by another draft; reload and try again",
        );
    }

    // The draft reserves its services through the allocations; they become
    // `invoiced` when the invoice is released.
    if !snapshot.consumption_ids.is_empty()
        && let Err(response) =
            link_package_consumptions_tx(&mut transaction, invoice_id, &snapshot.consumption_ids)
                .await
    {
        return response;
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO patient_billing_invoice_requests (request_id, patient_id, invoice_id, created_by)
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(body.request_id)
    .bind(patient_id)
    .bind(invoice_id)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %invoice_id, "persist patient billing request");
        return err(StatusCode::CONFLICT, "This billing request was already processed");
    }
    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "create_patient_billing_invoice",
        invoice_id,
        json!({
            "patient_id": patient_id,
            "order_id": body.order_id,
            "quote_id": body.quote_id,
            "external_invoice_count": external_allocations.len(),
            "concierge_service_count": concierge_links.len(),
            "concierge_service_ids": concierge_links.iter().map(|link| link.service_id).collect::<Vec<_>>(),
            "service_line_count": snapshot.allocations.len(),
            "payer_source": payer.source,
            "payer": payer.record.to_audit_json(),
            "minor_without_payer": payer.minor_without_payer,
        }),
    )
    .await
    {
        tracing::error!(%error, %invoice_id, "audit patient billing invoice");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit patient billing invoice");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create invoice",
        );
    }
    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.created",
        invoice_id,
        json!({"invoice_number": null, "patient_id": patient_id, "order_id": body.order_id, "status": "draft"}),
    )
    .await;
    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => (StatusCode::CREATED, Json(invoice)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}
