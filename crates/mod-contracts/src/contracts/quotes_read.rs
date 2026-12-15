use super::*;

pub(super) async fn load_quote_subject(
    state: &AppState,
    quote_id: Uuid,
) -> Result<Option<access::RecordSubject>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT o.patient_id, o.source_lead_id
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.id = $1"#,
    )
    .bind(quote_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load quote patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate quote access",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = row
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    if let Some(patient_id) = patient_id {
        Ok(Some(access::RecordSubject::Patient(patient_id)))
    } else {
        access::RecordSubject::from_ids(None, lead_id)
            .map(Some)
            .map_err(|error| {
                tracing::error!(?error, quote_id = %quote_id, "invalid quote subject");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Quote has invalid subject",
                )
            })
    }
}

pub(super) async fn load_quote_detail(
    state: &AppState,
    quote_id: Uuid,
    auth: &AuthUser,
    deps: &impl ContractsDeps,
) -> Result<Option<Value>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT q.id, q.order_id, q.quote_number, q.total_net, q.total_vat, q.total_gross,
                  q.status, q.valid_until, quote_recorded_cash_paid(q.id) AS paid_amount, quote_recorded_cash_received_at(q.id) AS paid_at, q.line_items, q.notes,
                  q.internal_note,
                  COALESCE((
                      SELECT jsonb_object_agg(allocated.quote_line_index::text, allocated.quantity)
                      FROM quote_line_invoiced_quantities(q.id) allocated
                      WHERE allocated.quantity > 0
                  ), '{}'::jsonb) AS invoiced_quantities,
                  COALESCE((
                      SELECT jsonb_object_agg(
                                 billed.quote_line_index::text,
                                 jsonb_build_object('net', billed.net, 'gross', billed.gross)
                             )
                      FROM (
                          SELECT allocation.quote_line_index,
                                 SUM(allocation.amount_net_snapshot) AS net,
                                 SUM(allocation.amount_gross_snapshot) AS gross
                          FROM invoice_order_line_allocations allocation
                          JOIN invoices invoice ON invoice.id = allocation.invoice_id
                          WHERE allocation.quote_id = q.id
                            AND invoice.status <> 'cancelled'
                            AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
                          GROUP BY allocation.quote_line_index
                      ) billed
                  ), '{}'::jsonb) AS invoiced_amounts,
                  COALESCE((
                      SELECT jsonb_object_agg(service.id::text, service.quantity)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id AND service.status <> 'cancelled'
                  ), '{}'::jsonb) AS service_quantities,
                  ARRAY(SELECT service.id FROM order_leistungen service
                        WHERE service.order_id = q.order_id AND service.status = 'cancelled')
                      AS cancelled_source_line_ids,
                  ARRAY(SELECT DISTINCT invoice.invoice_type FROM invoices invoice
                        WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                          AND (invoice.invoice_type <> 'final' OR invoice.total_gross <= 0
                               OR invoice.credited_amount < invoice.total_gross)) AS active_invoice_types,
                  -- Unreleased drafts that reserve quantities of this quote: the
                  -- billing dialogs name them instead of dropping the quote
                  -- without a word (owner 2026-11-28).
                  COALESCE((
                      SELECT jsonb_agg(
                                 jsonb_build_object('id', draft.id,
                                                    'invoice_type', draft.invoice_type,
                                                    'line_indexes', held.line_indexes)
                                 ORDER BY draft.created_at, draft.id)
                      FROM invoices draft
                      CROSS JOIN LATERAL (
                          SELECT jsonb_agg(DISTINCT allocation.quote_line_index) AS line_indexes
                          FROM invoice_order_line_allocations allocation
                          WHERE allocation.invoice_id = draft.id
                            AND allocation.quote_id = q.id
                            AND allocation.quote_line_index IS NOT NULL
                      ) held
                      WHERE draft.quote_id = q.id
                        AND draft.status = 'draft'
                        AND held.line_indexes IS NOT NULL
                  ), '[]'::jsonb) AS draft_invoices,
                  -- An active final invoice with a credit note: why the quote
                  -- is gone from the /invoices dialog (QA 2026-11-01, X3 NEW-3).
                  EXISTS(SELECT 1 FROM invoices invoice
                         WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                           AND invoice.invoice_type = 'final' AND invoice.credited_amount > 0
                           AND invoice.credited_amount < invoice.total_gross) AS final_invoice_credited,
                  -- Delivered work no line of this quote bills: a final invoice
                  -- leaves it out (QA 2026-11-01, R3 BUG-3).
                  COALESCE((
                      SELECT jsonb_agg(
                                 COALESCE(NULLIF(BTRIM(service.agency_service_name_snapshot), ''), service.description)
                                 ORDER BY service.created_at, service.id)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id
                        AND service.status IN ('delivered', 'approved')
                        AND service.patient_billable
                        AND NOT EXISTS (
                            SELECT 1
                            FROM jsonb_array_elements(
                                CASE WHEN jsonb_typeof(q.line_items) = 'array'
                                     THEN q.line_items ELSE '[]'::jsonb END
                            ) AS quoted(value)
                            WHERE quoted.value ->> 'source_order_leistung_id' = service.id::text
                               OR (COALESCE(quoted.value ->> 'source_order_leistung_id', '') = ''
                                   AND LOWER(BTRIM(quoted.value ->> 'description'))
                                       = LOWER(BTRIM(service.description)))
                        )
                  ), '[]'::jsonb) AS services_outside_quote,
                  order_service_delivery_facts(q.order_id) AS order_service_facts,
                  quote_final_closed_lines(q.id) AS final_closed_lines,
                  -- What a settlement invoice adds on top of the quote lines
                  -- (QA 2026-11-01, T3-7): the dialog total left it out.
                  open_overage.net AS open_package_overage_net,
                  open_overage.gross AS open_package_overage_gross,
                  q.created_at, q.updated_at,
                  COALESCE((SELECT count(*)::bigint FROM quote_versions qv WHERE qv.quote_id = q.id), 0) AS version_count,
                  COALESCE((SELECT max(version_number) FROM quote_versions qv WHERE qv.quote_id = q.id), 0) AS current_version_number,
                  q.superseded_by_quote_id, q.superseded_at,
                  successor.quote_number AS superseded_by_quote_number,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object('id', replaced.id, 'quote_number', replaced.quote_number)
                          ORDER BY replaced.quote_number
                      )
                      FROM quotes replaced
                      WHERE replaced.superseded_by_quote_id = q.id
                  ), '[]'::jsonb) AS superseded_quotes,
                  o.patient_id, o.source_lead_id, o.order_number, o.currency, o.contract_id,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           LEFT JOIN quotes successor ON successor.id = q.superseded_by_quote_id
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(line.net), 0) AS net,
                      COALESCE(SUM(line.net + ROUND(line.net * line.vat_rate / 100, 2)), 0) AS gross
               FROM (
                   SELECT ROUND(consumption.overage_quantity * consumption.unit_price_net_snapshot, 2) AS net,
                          consumption.vat_rate_snapshot AS vat_rate
                   FROM service_package_consumptions consumption
                   JOIN patient_service_packages patient_package
                     ON patient_package.id = consumption.patient_service_package_id
                   WHERE COALESCE(consumption.order_id, patient_package.order_id) = q.order_id
                     AND consumption.invoice_id IS NULL
                     AND consumption.overage_quantity > 0
                     AND consumption.approval_status = 'approved'
               ) line
           ) open_overage
           LEFT JOIN patients p ON p.id = o.patient_id
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE q.id = $1"#,
    )
    .bind(quote_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load quote detail");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load quote")
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = row
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    let subject = if let Some(patient_id) = patient_id {
        access::RecordSubject::Patient(patient_id)
    } else {
        access::RecordSubject::from_ids(None, lead_id).map_err(|error| {
            tracing::error!(?error, quote_id = %quote_id, "invalid quote subject");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Quote has invalid subject",
            )
        })?
    };
    ensure_subject_access(state, auth, subject, deps).await?;
    let invoiceable = invoiceable_quote_lines(&row);

    let mut quote = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
        "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
        "contract_id": row.try_get::<Option<Uuid>, _>("contract_id").unwrap_or_default(),
        "patient_id": subject.patient_id(),
        "lead_id": subject.lead_id(),
        "patient_name": format!(
            "{} {}",
            row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
            row.try_get::<String, _>("subject_last_name").unwrap_or_default()
        ).trim().to_string(),
        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
        "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
        "total_gross": decimal_to_string(row.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
        "valid_until": row.try_get::<Option<NaiveDate>, _>("valid_until").unwrap_or_default().map(|v| v.to_string()),
        "paid_amount": decimal_to_string(row.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "active_invoice_types": row.try_get::<Vec<String>, _>("active_invoice_types").unwrap_or_default(),
        "final_invoice_credited": row.try_get::<bool, _>("final_invoice_credited").unwrap_or(false),
        "draft_invoices": row.try_get::<Value, _>("draft_invoices").unwrap_or_else(|_| json!([])),
        "services_outside_quote": row.try_get::<Value, _>("services_outside_quote").unwrap_or_else(|_| serde_json::json!([])),
        "open_package_overage_net": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_net").unwrap_or(Decimal::ZERO)),
        "open_package_overage_gross": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_gross").unwrap_or(Decimal::ZERO)),
        "line_items": invoiceable.0,
        "delivered_services_outside_quote": invoiceable.1,
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "internal_note": row.try_get::<Option<String>, _>("internal_note").unwrap_or_default(),
        "version_count": row.try_get::<i64, _>("version_count").unwrap_or(0),
        "current_version_number": row.try_get::<i32, _>("current_version_number").unwrap_or(0),
        "superseded_by_quote_id": row.try_get::<Option<Uuid>, _>("superseded_by_quote_id").unwrap_or_default(),
        "superseded_by_quote_number": row.try_get::<Option<String>, _>("superseded_by_quote_number").unwrap_or_default(),
        "superseded_at": row.try_get::<Option<DateTime<Utc>>, _>("superseded_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "superseded_quotes": row.try_get::<Value, _>("superseded_quotes").unwrap_or_else(|_| json!([])),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
    });
    attach_quote_service_days(state, std::slice::from_mut(&mut quote)).await;
    Ok(Some(quote))
}

pub(super) async fn attach_quote_service_days(state: &AppState, quotes: &mut [Value]) {
    if let Err(e) =
        gmed_mod_invoices::invoices::line_dates::attach_quote_service_days(&state.db, quotes).await
    {
        tracing::error!(error = %e, "load the service days of quote lines");
    }
}

pub(super) async fn list_quotes<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListQuotesQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(ref status) = query.status
        && !is_valid_quote_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());

    match sqlx::query(
        r#"SELECT q.id, q.order_id, q.quote_number, q.total_net, q.total_vat, q.total_gross,
                  q.status, q.valid_until, quote_recorded_cash_paid(q.id) AS paid_amount, quote_recorded_cash_received_at(q.id) AS paid_at, q.line_items, q.notes,
                  q.internal_note,
                  COALESCE((
                      SELECT jsonb_object_agg(allocated.quote_line_index::text, allocated.quantity)
                      FROM quote_line_invoiced_quantities(q.id) allocated
                      WHERE allocated.quantity > 0
                  ), '{}'::jsonb) AS invoiced_quantities,
                  COALESCE((
                      SELECT jsonb_object_agg(
                                 billed.quote_line_index::text,
                                 jsonb_build_object('net', billed.net, 'gross', billed.gross)
                             )
                      FROM (
                          SELECT allocation.quote_line_index,
                                 SUM(allocation.amount_net_snapshot) AS net,
                                 SUM(allocation.amount_gross_snapshot) AS gross
                          FROM invoice_order_line_allocations allocation
                          JOIN invoices invoice ON invoice.id = allocation.invoice_id
                          WHERE allocation.quote_id = q.id
                            AND invoice.status <> 'cancelled'
                            AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
                          GROUP BY allocation.quote_line_index
                      ) billed
                  ), '{}'::jsonb) AS invoiced_amounts,
                  COALESCE((
                      SELECT jsonb_object_agg(service.id::text, service.quantity)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id AND service.status <> 'cancelled'
                  ), '{}'::jsonb) AS service_quantities,
                  ARRAY(SELECT service.id FROM order_leistungen service
                        WHERE service.order_id = q.order_id AND service.status = 'cancelled')
                      AS cancelled_source_line_ids,
                  ARRAY(SELECT DISTINCT invoice.invoice_type FROM invoices invoice
                        WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                          AND (invoice.invoice_type <> 'final' OR invoice.total_gross <= 0
                               OR invoice.credited_amount < invoice.total_gross)) AS active_invoice_types,
                  -- Unreleased drafts that reserve quantities of this quote: the
                  -- billing dialogs name them instead of dropping the quote
                  -- without a word (owner 2026-11-28).
                  COALESCE((
                      SELECT jsonb_agg(
                                 jsonb_build_object('id', draft.id,
                                                    'invoice_type', draft.invoice_type,
                                                    'line_indexes', held.line_indexes)
                                 ORDER BY draft.created_at, draft.id)
                      FROM invoices draft
                      CROSS JOIN LATERAL (
                          SELECT jsonb_agg(DISTINCT allocation.quote_line_index) AS line_indexes
                          FROM invoice_order_line_allocations allocation
                          WHERE allocation.invoice_id = draft.id
                            AND allocation.quote_id = q.id
                            AND allocation.quote_line_index IS NOT NULL
                      ) held
                      WHERE draft.quote_id = q.id
                        AND draft.status = 'draft'
                        AND held.line_indexes IS NOT NULL
                  ), '[]'::jsonb) AS draft_invoices,
                  -- An active final invoice with a credit note: why the quote
                  -- is gone from the /invoices dialog (QA 2026-11-01, X3 NEW-3).
                  EXISTS(SELECT 1 FROM invoices invoice
                         WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                           AND invoice.invoice_type = 'final' AND invoice.credited_amount > 0
                           AND invoice.credited_amount < invoice.total_gross) AS final_invoice_credited,
                  -- Delivered work no line of this quote bills: a final invoice
                  -- leaves it out (QA 2026-11-01, R3 BUG-3).
                  COALESCE((
                      SELECT jsonb_agg(
                                 COALESCE(NULLIF(BTRIM(service.agency_service_name_snapshot), ''), service.description)
                                 ORDER BY service.created_at, service.id)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id
                        AND service.status IN ('delivered', 'approved')
                        AND service.patient_billable
                        AND NOT EXISTS (
                            SELECT 1
                            FROM jsonb_array_elements(
                                CASE WHEN jsonb_typeof(q.line_items) = 'array'
                                     THEN q.line_items ELSE '[]'::jsonb END
                            ) AS quoted(value)
                            WHERE quoted.value ->> 'source_order_leistung_id' = service.id::text
                               OR (COALESCE(quoted.value ->> 'source_order_leistung_id', '') = ''
                                   AND LOWER(BTRIM(quoted.value ->> 'description'))
                                       = LOWER(BTRIM(service.description)))
                        )
                  ), '[]'::jsonb) AS services_outside_quote,
                  order_service_delivery_facts(q.order_id) AS order_service_facts,
                  quote_final_closed_lines(q.id) AS final_closed_lines,
                  -- What a settlement invoice adds on top of the quote lines
                  -- (QA 2026-11-01, T3-7): the dialog total left it out.
                  open_overage.net AS open_package_overage_net,
                  open_overage.gross AS open_package_overage_gross,
                  quote_open_advance_rest(q.id) AS open_advance_rest,
                  -- Advances already billed for the order, and whether a
                  -- raised prepayment can be billed on this quote as the
                  -- difference (money QA 2026-11-15, S2-2).
                  COALESCE((
                      SELECT SUM(advance.total_gross - advance.credited_amount)
                      FROM invoices advance
                      WHERE advance.order_id = q.order_id
                        AND advance.invoice_type = 'advance'
                        AND advance.status <> 'cancelled'
                  ), 0) AS order_advances_billed,
                  EXISTS (
                      SELECT 1 FROM invoices invoice
                      WHERE invoice.quote_id = q.id
                        AND invoice.status <> 'cancelled'
                        AND ((invoice.invoice_type = 'final'
                              AND (invoice.total_gross <= 0
                                   OR invoice.credited_amount < invoice.total_gross))
                             OR (invoice.invoice_type = 'advance'
                                 AND (invoice.released_at IS NULL
                                      OR jsonb_typeof(invoice.line_items) <> 'array'
                                      OR jsonb_array_length(invoice.line_items) = 0
                                      OR EXISTS (
                                          SELECT 1
                                          FROM jsonb_array_elements(invoice.line_items) AS line
                                          WHERE line ->> 'source' IS DISTINCT FROM 'advance_prepayment'
                                      ))))
                  ) AS supplementary_advance_blocked,
                  q.created_at, q.updated_at,
                  q.superseded_by_quote_id, q.superseded_at,
                  successor.quote_number AS superseded_by_quote_number,
                  o.patient_id, o.source_lead_id, o.order_number, o.currency, o.contract_id,
                  o.prepayment_required, NULLIF(o.prepayment_amount, 0) AS order_prepayment_amount,
                  -- The order's planned period, as an invoice states it
                  -- (`document::ORDER_PLANNED_PERIOD_SQL`).
                  COALESCE(
                      (SELECT min(appointment.date) FROM appointments appointment
                        WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'),
                      CASE WHEN o.date_to IS NOT NULL THEN o.date_from END
                  ) AS order_period_from,
                  COALESCE(
                      (SELECT max(appointment.date) FROM appointments appointment
                        WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'),
                      CASE WHEN o.date_from IS NOT NULL THEN o.date_to END
                  ) AS order_period_to,
                  -- «Новый счёт» offers the programme and the visits as
                  -- separate pills (QA 2026-11-19 S2).
                  o.date_from AS order_programme_from,
                  o.date_to AS order_programme_to,
                  (SELECT min(appointment.date) FROM appointments appointment
                    WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'
                  ) AS order_visits_from,
                  (SELECT max(appointment.date) FROM appointments appointment
                    WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'
                  ) AS order_visits_to,
                  (SELECT value #>> '{}' FROM system_settings
                    WHERE key = 'invoice_payment_term_days') AS payment_term_days_setting,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           LEFT JOIN quotes successor ON successor.id = q.superseded_by_quote_id
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(line.net), 0) AS net,
                      COALESCE(SUM(line.net + ROUND(line.net * line.vat_rate / 100, 2)), 0) AS gross
               FROM (
                   SELECT ROUND(consumption.overage_quantity * consumption.unit_price_net_snapshot, 2) AS net,
                          consumption.vat_rate_snapshot AS vat_rate
                   FROM service_package_consumptions consumption
                   JOIN patient_service_packages patient_package
                     ON patient_package.id = consumption.patient_service_package_id
                   WHERE COALESCE(consumption.order_id, patient_package.order_id) = q.order_id
                     AND consumption.invoice_id IS NULL
                     AND consumption.overage_quantity > 0
                     AND consumption.approval_status = 'approved'
               ) line
           ) open_overage
           LEFT JOIN patients p ON p.id = o.patient_id
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE ($1::text = '%%'
                    OR de_normalize(concat_ws(' ',
                         q.quote_number, o.order_number, q.notes,
                         p.first_name, p.last_name, p.patient_id,
                         l.first_name, l.last_name, l.email, l.phone
                       )) LIKE de_normalize($1))
             AND ($2::uuid IS NULL OR q.order_id = $2)
             AND ($3::uuid IS NULL OR o.patient_id = $3)
             AND ($4::uuid IS NULL OR o.source_lead_id = $4)
             AND ($5::text IS NULL OR q.status = $5)
             AND (
                NOT $6::boolean
                OR (
                    o.patient_id IS NOT NULL
                    AND q.status NOT IN ('rejected', 'expired', 'superseded')
                    AND NOT EXISTS (
                        SELECT 1 FROM invoices final_invoice
                        WHERE final_invoice.quote_id = q.id
                          AND final_invoice.invoice_type = 'final'
                          AND final_invoice.status <> 'cancelled'
                          AND (final_invoice.total_gross <= 0
                               OR final_invoice.credited_amount < final_invoice.total_gross)
                          -- Overage approved after the final invoice still
                          -- goes on an interim invoice of this quote.
                          AND open_overage.gross <= 0
                    )
                )
             )
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 200"#,
    )
    .bind(search_pattern)
    .bind(query.order_id)
    .bind(query.patient_id)
    .bind(query.lead_id)
    .bind(query.status)
    .bind(query.invoiceable)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let patient_id = row
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .unwrap_or_default();
                let lead_id = row
                    .try_get::<Option<Uuid>, _>("source_lead_id")
                    .unwrap_or_default();
                let subject = if let Some(patient_id) = patient_id {
                    match can_access_patient(&state, &auth, patient_id, &deps).await {
                        Ok(true) => access::RecordSubject::Patient(patient_id),
                        Ok(false) => continue,
                        Err(resp) => return resp,
                    }
                } else {
                    if !auth.can(Capability::LeadsView) {
                        continue;
                    }
                    match access::RecordSubject::from_ids(None, lead_id) {
                        Ok(subject) => subject,
                        Err(error) => {
                            tracing::error!(?error, "invalid quote subject in list");
                            return err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Quote has invalid subject",
                            );
                        }
                    }
                };
                let invoiceable = invoiceable_quote_lines(&row);

                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "contract_id": row.try_get::<Option<Uuid>, _>("contract_id").unwrap_or_default(),
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "patient_name": format!(
                        "{} {}",
                        row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                        row.try_get::<String, _>("subject_last_name").unwrap_or_default()
                    ).trim().to_string(),
                    "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                    "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                    "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                    "total_gross": decimal_to_string(row.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
                    "valid_until": row.try_get::<Option<NaiveDate>, _>("valid_until").unwrap_or_default().map(|v| v.to_string()),
                    "paid_amount": decimal_to_string(row.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
                    "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "active_invoice_types": row.try_get::<Vec<String>, _>("active_invoice_types").unwrap_or_default(),
                    "final_invoice_credited": row.try_get::<bool, _>("final_invoice_credited").unwrap_or(false),
                    "draft_invoices": row.try_get::<Value, _>("draft_invoices").unwrap_or_else(|_| json!([])),
                    "services_outside_quote": row.try_get::<Value, _>("services_outside_quote").unwrap_or_else(|_| serde_json::json!([])),
                    "open_package_overage_net": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_net").unwrap_or(Decimal::ZERO)),
                    "open_package_overage_gross": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_gross").unwrap_or(Decimal::ZERO)),
                    "open_advance_rest": decimal_to_string(row.try_get::<Decimal, _>("open_advance_rest").unwrap_or(Decimal::ZERO)),
                    "order_advances_billed": decimal_to_string(row.try_get::<Decimal, _>("order_advances_billed").unwrap_or(Decimal::ZERO)),
                    "supplementary_advance_blocked": row.try_get::<bool, _>("supplementary_advance_blocked").unwrap_or(true),
                    "order_prepayment_required": row.try_get::<bool, _>("prepayment_required").unwrap_or(false),
                    "order_prepayment_amount": row
                        .try_get::<Option<Decimal>, _>("order_prepayment_amount")
                        .unwrap_or_default()
                        .map(decimal_to_string),
                    "order_period_from": row.try_get::<Option<NaiveDate>, _>("order_period_from").unwrap_or_default().map(|v| v.to_string()),
                    "order_period_to": row.try_get::<Option<NaiveDate>, _>("order_period_to").unwrap_or_default().map(|v| v.to_string()),
                    "order_programme_from": row.try_get::<Option<NaiveDate>, _>("order_programme_from").unwrap_or_default().map(|v| v.to_string()),
                    "order_programme_to": row.try_get::<Option<NaiveDate>, _>("order_programme_to").unwrap_or_default().map(|v| v.to_string()),
                    "order_visits_from": row.try_get::<Option<NaiveDate>, _>("order_visits_from").unwrap_or_default().map(|v| v.to_string()),
                    "order_visits_to": row.try_get::<Option<NaiveDate>, _>("order_visits_to").unwrap_or_default().map(|v| v.to_string()),
                    "payment_term_days": gmed_mod_invoices::invoices::payment_term_days_from(
                        row.try_get::<Option<String>, _>("payment_term_days_setting").unwrap_or_default().as_deref(),
                    ),
                    "line_items": invoiceable.0,
                    "delivered_services_outside_quote": invoiceable.1,
                    "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    "internal_note": row.try_get::<Option<String>, _>("internal_note").unwrap_or_default(),
                    "superseded_by_quote_id": row.try_get::<Option<Uuid>, _>("superseded_by_quote_id").unwrap_or_default(),
                    "superseded_by_quote_number": row.try_get::<Option<String>, _>("superseded_by_quote_number").unwrap_or_default(),
                    "superseded_at": row.try_get::<Option<DateTime<Utc>>, _>("superseded_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                }));
            }
            attach_quote_service_days(&state, &mut items).await;
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list quotes");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list quotes")
        }
    }
}

pub(super) async fn list_order_quotes<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let order_ctx = match load_order_access_context(&state, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(resp) => return resp,
    };
    let order_subject = match order_ctx.subject() {
        Ok(subject) => subject,
        Err(error) => {
            tracing::error!(?error, order_id = %order_id, "invalid quote order subject");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Order has invalid subject",
            );
        }
    };
    if let Err(resp) = ensure_subject_access(&state, &auth, order_subject, &deps).await {
        return resp;
    }

    list_quotes(
        State(state),
        Extension(auth),
        Query(ListQuotesQuery {
            search: None,
            order_id: Some(order_id),
            patient_id: None,
            lead_id: None,
            status: None,
            invoiceable: false,
        }),
        deps,
    )
    .await
}

pub(super) async fn get_quote<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match load_quote_detail(&state, quote_id, &auth, &deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn list_quote_versions<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_subject_access(&state, &auth, subject, &deps).await {
        return resp;
    }

    match sqlx::query(
        r#"SELECT qv.id, qv.version_number, qv.order_id, qv.quote_number, qv.status,
                  qv.total_net, qv.total_vat, qv.total_gross, qv.valid_until, qv.paid_amount,
                  qv.paid_at, qv.line_items, qv.notes, qv.change_reason, qv.created_at,
                  COALESCE(u.name, 'System') AS created_by_name,
                  COALESCE(u.role, 'system') AS created_by_role
           FROM quote_versions qv
           LEFT JOIN users u ON u.id = qv.created_by
           WHERE qv.quote_id = $1
           ORDER BY qv.version_number DESC, qv.created_at DESC"#,
    )
    .bind(quote_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    let line_items = row
                        .try_get::<Value, _>("line_items")
                        .unwrap_or_else(|_| serde_json::json!([]));
                    let line_item_count = line_items.as_array().map(|items| items.len()).unwrap_or(0);
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "quote_id": quote_id,
                        "version_number": row.try_get::<i32, _>("version_number").unwrap_or(0),
                        "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                        "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                        "total_gross": decimal_to_string(row.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
                        "valid_until": row.try_get::<Option<NaiveDate>, _>("valid_until").unwrap_or_default().map(|v| v.to_string()),
                        "paid_amount": decimal_to_string(row.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
                        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                        "change_reason": row.try_get::<Option<String>, _>("change_reason").unwrap_or_default(),
                        "line_items": line_items,
                        "line_item_count": line_item_count,
                        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
                        "created_by_role": row.try_get::<String, _>("created_by_role").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "list quote versions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list quote versions",
            )
        }
    }
}
