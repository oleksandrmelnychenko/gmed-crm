use super::*;

pub(super) async fn list_orders<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListOrdersQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }

    if let Some(ref phase) = query.phase
        && !is_valid_order_phase(phase)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid phase");
    }
    if let Some(ref status) = query.status
        && !is_valid_order_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let read_scope = OrderReadScope::for_role(auth.role);
    if read_scope.is_scoped()
        && (query.provider_id.is_some()
            || query.doctor_id.is_some()
            || query.provider_taxonomy_node_id.is_some()
            || query.lead_id.is_some())
    {
        return err(
            StatusCode::FORBIDDEN,
            "This role reads only its part of the order",
        );
    }

    let own_lead_order = own_lead_order_sql("$12");
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT o.id, o.order_number, o.patient_id, o.source_lead_id, o.phase, o.status,
                  COALESCE(order_service_total_gross(o.id), o.total_estimated) AS total_estimated,
                  o.signed_patient, o.signed_agency, o.client_signed_terms, o.client_terms_changed_at,
                  o.prepayment_required, o.prepayment_amount, o.prepayment_due_at, o.date_from, o.date_to, o.created_at,
                  (SELECT jsonb_build_object('status',payment_status,'required_amount',required_amount::text,'received_amount',received_amount::text,'remaining_amount',remaining_amount::text,'currency',currency,'due_at',prepayment_due_at)
                   FROM order_payment_tracking WHERE order_id=o.id) AS payment_tracking,
                  o.case_id, cs.case_id AS case_code,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS p_pid,
                  o.intake_state = 'draft' AS is_draft,
                  COALESCE(o.patient_id, l.converted_patient_id) AS access_patient_id,
                  COALESCE(
                      o.intake_state = 'draft'
                          AND o.status = 'active'
                          AND l.repeat_patient_id = o.patient_id
                          AND l.converted_patient_id IS NULL
                          AND l.failed_outcome_status = 'none',
                      false
                  ) AS is_repeat_preparation
           FROM orders o
           LEFT JOIN patients p ON p.id = o.patient_id
           LEFT JOIN leads l ON l.id = o.source_lead_id
           LEFT JOIN cases cs ON cs.id = o.case_id
           WHERE ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       o.order_number,
                       -- The needs text and the service lines are not part of
                       -- the order-part readers' projection, so not searchable.
                       -- Readers without PatientsMedicalView also do not search clinical notes.
                       CASE WHEN $9::boolean OR $10::boolean THEN NULL ELSE o.needs_description END,
                       p.first_name, p.last_name, p.patient_id,
                       p.email, p.phone_primary, p.phone_secondary,
                       l.first_name, l.last_name, l.email, l.phone
                     )) LIKE de_normalize($1)
                  OR (NOT $10::boolean AND EXISTS (
                        SELECT 1
                        FROM order_leistungen ol
                        LEFT JOIN providers pr ON pr.id = ol.provider_id
                        LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
                        WHERE ol.order_id = o.id
                          AND de_normalize(concat_ws(' ',
                                ol.description,
                                -- Notes copied from an interpreter report are
                                -- not searchable for readers who may not see them.
                                CASE WHEN $9::boolean AND ol.source_interpreter_report_id IS NOT NULL
                                     THEN NULL ELSE ol.notes END,
                                pr.name,
                                CASE WHEN $9::boolean THEN NULL ELSE d.name END
                              )) LIKE de_normalize($1)
                  ))
           )
             AND ($2::text IS NULL OR o.phase = $2)
             AND ($3::text IS NULL OR o.status = $3)
             AND ($4::uuid IS NULL OR o.patient_id = $4)
             AND ($5::uuid IS NULL OR o.source_lead_id = $5)
             AND (
                $6::uuid IS NULL
                OR EXISTS (
                    SELECT 1
                    FROM order_leistungen ol
                    WHERE ol.order_id = o.id
                      AND ol.provider_id = $6
                )
             )
             AND (
                $7::uuid IS NULL
                OR EXISTS (
                    SELECT 1
                    FROM order_leistungen ol
                    WHERE ol.order_id = o.id
                      AND ol.doctor_id = $7
                )
             )
             AND (
                $8::uuid IS NULL
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE n.id = $8
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM order_leistungen ol
                    JOIN provider_taxonomy_assignments pta_filter
                      ON pta_filter.provider_id = ol.provider_id
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE ol.order_id = o.id
                )
             )
             AND (
                $5::uuid IS NOT NULL
                OR (
                    o.intake_state IS DISTINCT FROM 'draft'
                    AND (
                        $11::boolean
                        OR EXISTS (
                            SELECT 1
                            FROM patient_assignments assignment
                            WHERE assignment.patient_id = COALESCE(o.patient_id, l.converted_patient_id)
                              AND assignment.user_id = $12
                              AND assignment.revoked_at IS NULL
                        )
                        OR (COALESCE(o.patient_id, l.converted_patient_id) IS NULL
                            AND o.source_lead_id IS NOT NULL
                            -- A patient manager: only its own lead-stage orders.
                            AND (NOT $15::boolean OR {own_lead_order}))
                        OR ($13::boolean AND {INTERPRETER_TEAM_ORDER_SQL})
                    )
                )
             )
             -- The same rule as the PM's `active_orders` KPI (stats.rs).
             AND (
                $14::boolean IS NOT TRUE
                OR EXISTS (
                    SELECT 1
                    FROM patient_assignments mine
                    WHERE mine.patient_id = o.patient_id
                      AND mine.user_id = $12
                      AND mine.revoked_at IS NULL
                )
             )
           ORDER BY o.created_at DESC, o.id DESC
           LIMIT 200"#,
    )))
    .bind(search_pattern)
    .bind(query.phase)
    .bind(query.status)
    .bind(query.patient_id)
    .bind(query.lead_id)
    .bind(query.provider_id)
    .bind(query.doctor_id)
    .bind(query.provider_taxonomy_node_id)
    .bind(!auth.can(Capability::PatientsMedicalView))
    .bind(read_scope.is_scoped())
    .bind(reads_every_order(auth.role))
    .bind(auth.user_id)
    .bind(read_scope == OrderReadScope::InterpreterTeam)
    .bind(query.assigned_to_me.unwrap_or(false))
    .bind(reads_only_own_lead_orders(auth.role))
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let access_rows: Vec<OrderListAccessRow> = rows
                .iter()
                .map(|r| {
                    let lead_id = r
                        .try_get::<Option<Uuid>, _>("source_lead_id")
                        .unwrap_or_default();
                    OrderListAccessRow {
                        order_id: r.try_get::<Uuid, _>("id").unwrap_or_default(),
                        patient_id: r.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                        access_patient_id: r
                            .try_get::<Option<Uuid>, _>("access_patient_id")
                            .unwrap_or_default(),
                        has_source_lead: lead_id.is_some(),
                        is_draft: r.try_get::<bool, _>("is_draft").unwrap_or(false),
                        is_repeat_preparation: r
                            .try_get::<bool, _>("is_repeat_preparation")
                            .unwrap_or(false),
                    }
                })
                .collect();
            let mut access_scope = match OrderListAccessScope::load(
                &state,
                &auth,
                read_scope,
                !read_scope.is_scoped() && query.lead_id.is_some(),
                &access_rows,
                &deps,
            )
            .await
            {
                Ok(scope) => scope,
                Err(resp) => return resp,
            };

            let mut orders = Vec::with_capacity(rows.len());
            for (r, access_row) in rows.into_iter().zip(&access_rows) {
                match access_scope
                    .can_access_row(&state, &auth, access_row, &deps)
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(resp) => return resp,
                }
                let order_id = access_row.order_id;
                let patient_id = access_row.patient_id;
                let lead_id = r
                    .try_get::<Option<Uuid>, _>("source_lead_id")
                    .unwrap_or_default();

                if read_scope.is_scoped() {
                    orders.push(serde_json::json!({
                        "id": order_id,
                        "read_scope": read_scope.wire_name(),
                        "order_number": r.try_get::<String, _>("order_number").unwrap_or_default(),
                        "patient_id": patient_id,
                        "patient_name": format!(
                            "{} {}",
                            r.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                            r.try_get::<String, _>("subject_last_name").unwrap_or_default()
                        ),
                        "patient_pid": r.try_get::<String, _>("p_pid").unwrap_or_default(),
                        "phase": r.try_get::<String, _>("phase").unwrap_or_default(),
                        "status": r.try_get::<String, _>("status").unwrap_or_default(),
                        "date_from": r.try_get::<Option<chrono::NaiveDate>, _>("date_from").unwrap_or_default().map(|value| value.to_string()),
                        "date_to": r.try_get::<Option<chrono::NaiveDate>, _>("date_to").unwrap_or_default().map(|value| value.to_string()),
                        "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    }));
                    continue;
                }

                orders.push(serde_json::json!({
                    "id": order_id,
                    "order_number": r.try_get::<String, _>("order_number").unwrap_or_default(),
                    "patient_id": patient_id,
                    "lead_id": lead_id,
                    "case_id": r.try_get::<Option<Uuid>, _>("case_id").unwrap_or_default(),
                    "case_code": r.try_get::<Option<String>, _>("case_code").unwrap_or_default(),
                    "patient_name": format!(
                        "{} {}",
                        r.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                        r.try_get::<String, _>("subject_last_name").unwrap_or_default()
                    ),
                    "patient_pid": r.try_get::<String, _>("p_pid").unwrap_or_default(),
                    "phase": r.try_get::<String, _>("phase").unwrap_or_default(),
                    "status": r.try_get::<String, _>("status").unwrap_or_default(),
                    "total_estimated": r.try_get::<Option<rust_decimal::Decimal>, _>("total_estimated").unwrap_or_default(),
                    "signed_patient": r.try_get::<bool, _>("signed_patient").unwrap_or(false),
                    "signed_agency": r.try_get::<bool, _>("signed_agency").unwrap_or(false),
                    "client_signature": client_terms::signature_payload(
                        r.try_get::<bool, _>("signed_patient").unwrap_or(false),
                        r.try_get::<Option<serde_json::Value>, _>("client_signed_terms")
                            .unwrap_or_default()
                            .as_ref(),
                        r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("client_terms_changed_at")
                            .unwrap_or_default(),
                    ),
                    "prepayment_required": r.try_get::<bool, _>("prepayment_required").unwrap_or(false),
                    "prepayment_amount": r.try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount").unwrap_or_default(),
                    "prepayment_due_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepayment_due_at").unwrap_or_default(),
                    "payment_tracking": r.try_get::<Option<serde_json::Value>, _>("payment_tracking").unwrap_or_default(),
                    "date_from": r.try_get::<Option<chrono::NaiveDate>, _>("date_from").unwrap_or_default().map(|value| value.to_string()),
                    "date_to": r.try_get::<Option<chrono::NaiveDate>, _>("date_to").unwrap_or_default().map(|value| value.to_string()),
                    "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                }));
            }
            Json(orders).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list orders");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn list_debt_management_queue<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListDebtManagementQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::InvoicesView) {
        return e;
    }

    let status_filter = query
        .status
        .as_ref()
        .map(|value| value.trim().to_lowercase());
    if let Some(ref value) = status_filter
        && !gmed_mod_invoices::debt_management::is_valid_debt_management_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid debt-management status",
        );
    }

    let scope_user_id = if auth.role == Role::PatientManager {
        Some(auth.user_id)
    } else {
        None
    };
    let open_only = query.open_only.unwrap_or(true);
    let not_denied = match deps
        .patient_not_denied_sql(&state, &auth, "o.patient_id")
        .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT o.id AS order_id,
                  o.order_number,
                  UPPER(o.currency) AS order_currency,
                  o.phase,
                  o.status AS order_status,
                  p.id AS patient_id,
                  p.patient_id AS patient_code,
                  p.first_name,
                  p.last_name,
                  dm.status,
                  dm.note,
                  dm.owner_user_id,
                  owner_user.name AS owner_name,
                  dm.next_review_at,
                  dm.last_contact_at,
                  dm.resolution_note,
                  dm.resolved_at,
                  dm.updated_at,
                  COALESCE((
                    SELECT COUNT(*)
                    FROM invoices i
                    WHERE i.order_id = o.id
                      AND i.status = 'overdue'
                      AND i.total_gross - COALESCE(i.credited_amount, 0) > COALESCE(i.paid_amount, 0)
                                            + COALESCE(i.prepayment_applied_amount, 0)
                  ), 0) AS overdue_invoice_count,
                  COALESCE((
                    SELECT SUM(balance.released_remaining_receivable_gross)
                    FROM external_invoices external
                    JOIN external_invoice_receivable_balances balance
                      ON balance.external_invoice_id = external.id
                    WHERE external.order_id = o.id
                      AND UPPER(external.currency) = UPPER(o.currency)
                  ), 0) AS external_receivable
           FROM orders o
           JOIN patients p ON p.id = o.patient_id
           JOIN order_debt_management dm ON dm.order_id = o.id
           LEFT JOIN users owner_user ON owner_user.id = dm.owner_user_id
           WHERE o.status NOT IN ('completed', 'cancelled')
             AND ($1::text IS NULL OR dm.status = $1)
             AND ($2::uuid IS NULL OR dm.owner_user_id = $2)
             AND (
                    $3::bool = false
                    OR dm.status IN ('review_required', 'payment_plan', 'awaiting_payment', 'escalated')
                    OR EXISTS (
                        SELECT 1
                        FROM invoices i
                        WHERE i.order_id = o.id
                          AND i.status = 'overdue'
                          AND i.total_gross - COALESCE(i.credited_amount, 0) > COALESCE(i.paid_amount, 0)
                                                + COALESCE(i.prepayment_applied_amount, 0)
                    )
                 )
             AND (
                    $4::uuid IS NULL
                    OR EXISTS (
                        SELECT 1
                        FROM patient_assignments pa
                        WHERE pa.patient_id = o.patient_id
                          AND pa.user_id = $4
                          AND pa.revoked_at IS NULL
                    )
                 )
             AND (
                    $5::uuid IS NULL
                    OR EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $5
                            UNION ALL
                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM order_leistungen ol
                        JOIN provider_taxonomy_assignments pta_filter
                          ON pta_filter.provider_id = ol.provider_id
                        JOIN selected_taxonomy st
                          ON st.id = pta_filter.taxonomy_node_id
                        WHERE ol.order_id = o.id
                    )
                 )
             AND {not_denied}
           ORDER BY overdue_invoice_count DESC,
                    dm.next_review_at NULLS LAST,
                    dm.updated_at DESC,
                    o.created_at DESC
           LIMIT 200"#
    )))
    .bind(status_filter)
    .bind(query.owner_user_id)
    .bind(open_only)
    .bind(scope_user_id)
    .bind(query.provider_taxonomy_node_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let order_ids = rows
                .iter()
                .filter_map(|row| row.try_get::<Uuid, _>("order_id").ok())
                .collect::<Vec<_>>();
            let net_invoices = match gmed_mod_invoices::debt_management::load_net_open_order_invoices(
                &state, &order_ids,
            )
            .await
            {
                Ok(invoices) => invoices,
                Err(e) => {
                    tracing::error!(error = %e, "load net open invoices of the debt queue");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load debt-management queue",
                    );
                }
            };
            let mut net_invoices_by_order: std::collections::HashMap<Uuid, Vec<_>> =
                std::collections::HashMap::new();
            for invoice in &net_invoices {
                if let Some(order_id) = invoice.order_id {
                    net_invoices_by_order
                        .entry(order_id)
                        .or_default()
                        .push(invoice);
                }
            }
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
                let order_currency = row
                    .try_get::<String, _>("order_currency")
                    .unwrap_or_else(|_| "EUR".to_string());
                let order_invoices = net_invoices_by_order
                    .get(&order_id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let (overdue_invoice_count, open_invoices) =
                    gmed_mod_invoices::debt_management::net_debt_figures_for_currency(
                        order_invoices.iter().copied(),
                        &order_currency,
                    );
                let (_, overdue_balance) =
                    gmed_mod_invoices::debt_management::net_debt_figures_for_currency(
                        order_invoices
                            .iter()
                            .copied()
                            .filter(|invoice| invoice.overdue),
                        &order_currency,
                    );
                let outstanding_balance = open_invoices
                    + row
                        .try_get::<rust_decimal::Decimal, _>("external_receivable")
                        .unwrap_or(rust_decimal::Decimal::ZERO);
                let status: String = row
                    .try_get("status")
                    .unwrap_or_else(|_| "not_required".to_string());
                if open_only
                    && overdue_invoice_count == 0
                    && !gmed_mod_invoices::debt_management::debt_status_is_open(&status)
                {
                    continue;
                }
                let effective_status =
                    gmed_mod_invoices::debt_management::effective_status(&status, overdue_invoice_count);
                let next_review_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("next_review_at").unwrap_or_default();
                let blocking_reason = gmed_mod_invoices::debt_management::build_blocking_reason(
                    &effective_status,
                    overdue_invoice_count,
                    next_review_at,
                );

                items.push(serde_json::json!({
                    "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "currency": order_currency,
                    "phase": row.try_get::<String, _>("phase").unwrap_or_default(),
                    "order_status": row.try_get::<String, _>("order_status").unwrap_or_default(),
                    "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
                    "patient_code": row.try_get::<String, _>("patient_code").unwrap_or_default(),
                    "patient_name": format!(
                        "{} {}",
                        row.try_get::<String, _>("first_name").unwrap_or_default(),
                        row.try_get::<String, _>("last_name").unwrap_or_default(),
                    ),
                    "status": status,
                    "effective_status": effective_status,
                    "blocking_reason": blocking_reason,
                    "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
                    "owner_user_id": row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default(),
                    "owner_name": row.try_get::<Option<String>, _>("owner_name").unwrap_or_default(),
                    "next_review_at": next_review_at.map(|value| value.to_rfc3339()),
                    "last_contact_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_contact_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "resolution_note": row.try_get::<Option<String>, _>("resolution_note").unwrap_or_default(),
                    "resolved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("resolved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "updated_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("updated_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "overdue_invoice_count": overdue_invoice_count,
                    "overdue_balance": overdue_balance.round_cents().normalize().to_string(),
                    "outstanding_balance": outstanding_balance.round_cents().normalize().to_string(),
                }));
            }
            items.sort_by_key(|item| {
                std::cmp::Reverse(item["overdue_invoice_count"].as_i64().unwrap_or_default())
            });

            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list debt-management queue");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load debt-management queue",
            )
        }
    }
}

pub(super) async fn list_my_followup_milestones<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Patient]) {
        return e;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let rows = match sqlx::query(
        r#"SELECT id, order_number, phase, status
           FROM orders
           WHERE patient_id = $1
             AND status <> 'cancelled'
             AND phase IN ('closure', 'followup')
             AND portal_item_visible(patient_id, 'order', id::text)
           ORDER BY updated_at DESC
           LIMIT 50"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list my follow-up milestones");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load follow-up milestones",
            );
        }
    };

    const FOLLOWUP_MILESTONES_CONCURRENCY: usize = 6;

    let mut ordered_items: Vec<Option<serde_json::Value>> = vec![None; rows.len()];
    let mut pending = rows.into_iter().enumerate();
    let mut tasks: tokio::task::JoinSet<(
        usize,
        Result<serde_json::Value, axum::response::Response>,
    )> = tokio::task::JoinSet::new();

    let spawn_next = |tasks: &mut tokio::task::JoinSet<(
        usize,
        Result<serde_json::Value, axum::response::Response>,
    )>,
                      idx: usize,
                      row: sqlx::postgres::PgRow,
                      state: AppState| {
        let order_id: Uuid = row.try_get("id").unwrap_or_default();
        let order_number = row.try_get::<String, _>("order_number").unwrap_or_default();
        let phase = row.try_get::<String, _>("phase").unwrap_or_default();
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        tasks.spawn(async move {
            let result = load_order_followup_readiness_scoped(
                &state,
                order_id,
                FollowupVisitScope::ReleasedToPortal,
            )
            .await
            .map(|value| {
                let mut item = value.payload.as_object().cloned().unwrap_or_default();
                item.insert("order_id".to_string(), serde_json::json!(order_id));
                item.insert("order_number".to_string(), serde_json::json!(order_number));
                item.insert("phase".to_string(), serde_json::json!(phase));
                item.insert("status".to_string(), serde_json::json!(status));
                serde_json::Value::Object(item)
            });
            (idx, result)
        });
    };

    for _ in 0..FOLLOWUP_MILESTONES_CONCURRENCY {
        if let Some((idx, row)) = pending.next() {
            spawn_next(&mut tasks, idx, row, state.clone());
        } else {
            break;
        }
    }

    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((idx, Ok(value))) => {
                ordered_items[idx] = Some(value);
                if let Some((next_idx, next_row)) = pending.next() {
                    spawn_next(&mut tasks, next_idx, next_row, state.clone());
                }
            }
            Ok((_, Err(resp))) => {
                tasks.abort_all();
                return resp;
            }
            Err(error) => {
                tasks.abort_all();
                tracing::error!(%error, patient_id = %patient_id, "follow-up milestones task failed");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load follow-up milestones",
                );
            }
        }
    }

    let items: Vec<serde_json::Value> = ordered_items.into_iter().flatten().collect();

    Json(items).into_response()
}
