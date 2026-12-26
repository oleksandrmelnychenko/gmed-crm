use super::*;

pub(super) async fn load_service_context(
    state: &AppState,
    service_id: Uuid,
) -> Result<ServiceContext, Response> {
    match sqlx::query(
        r#"SELECT COALESCE(task.patient_id, service.patient_id) AS patient_id,
                  service.assigned_concierge_id,
                  COALESCE(task.provider_id, service.provider_id) AS provider_id,
                  UPPER(COALESCE(task.currency, service.currency)) AS currency,
                  task.id AS task_id
           FROM concierge_services service
           LEFT JOIN LATERAL (
               SELECT candidate.id, candidate.patient_id, candidate.provider_id,
                      candidate.currency
               FROM tasks candidate
               WHERE candidate.concierge_service_id = service.id
                 AND candidate.deleted_at IS NULL
               ORDER BY (candidate.task_scope = 'concierge_operational') DESC,
                        candidate.created_at, candidate.id
               LIMIT 1
           ) task ON true
           WHERE service.id = $1"#,
    )
    .bind(service_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(ServiceContext {
            patient_id: row.try_get("patient_id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode service",
                )
            })?,
            assigned_concierge_id: row.try_get("assigned_concierge_id").unwrap_or_default(),
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            task_id: row.try_get("task_id").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Concierge service not found")),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "load concierge expense service context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load service",
            ))
        }
    }
}

pub(super) async fn lock_service_context(
    transaction: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
) -> Result<ServiceContext, Response> {
    match sqlx::query(
        r#"SELECT COALESCE(task.patient_id, service.patient_id) AS patient_id,
                  service.assigned_concierge_id,
                  COALESCE(task.provider_id, service.provider_id) AS provider_id,
                  UPPER(COALESCE(task.currency, service.currency)) AS currency,
                  task.id AS task_id
           FROM concierge_services service
           LEFT JOIN LATERAL (
               SELECT candidate.id, candidate.patient_id, candidate.provider_id,
                      candidate.currency
               FROM tasks candidate
               WHERE candidate.concierge_service_id = service.id
                 AND candidate.deleted_at IS NULL
               ORDER BY (candidate.task_scope = 'concierge_operational') DESC,
                        candidate.created_at, candidate.id
               LIMIT 1
           ) task ON true
           WHERE service.id = $1
           FOR UPDATE OF service"#,
    )
    .bind(service_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => Ok(ServiceContext {
            patient_id: row.try_get("patient_id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode service",
                )
            })?,
            assigned_concierge_id: row.try_get("assigned_concierge_id").unwrap_or_default(),
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            task_id: row.try_get("task_id").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Concierge service not found")),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "lock concierge expense service context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load service",
            ))
        }
    }
}

pub(super) async fn load_task_context(
    state: &AppState,
    task_id: Uuid,
) -> Result<TaskContext, Response> {
    match sqlx::query(
        r#"SELECT patient_id, assigned_to, assigned_by, provider_id,
                  UPPER(currency) AS currency, title
           FROM tasks
           WHERE id = $1 AND deleted_at IS NULL"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(TaskContext {
            patient_id: row.try_get("patient_id").unwrap_or_default(),
            assigned_to: row
                .try_get("assigned_to")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            assigned_by: row
                .try_get("assigned_by")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            title: row.try_get("title").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Task not found")),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "load task expense context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load task",
            ))
        }
    }
}

pub(super) async fn lock_task_context(
    transaction: &mut Transaction<'_, Postgres>,
    task_id: Uuid,
) -> Result<TaskContext, Response> {
    match sqlx::query(
        r#"SELECT patient_id, assigned_to, assigned_by, provider_id,
                  UPPER(currency) AS currency, title
           FROM tasks
           WHERE id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(task_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => Ok(TaskContext {
            patient_id: row.try_get("patient_id").unwrap_or_default(),
            assigned_to: row
                .try_get("assigned_to")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            assigned_by: row
                .try_get("assigned_by")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            title: row.try_get("title").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Task not found")),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "lock task expense context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load task",
            ))
        }
    }
}

pub(super) async fn load_financial_context(
    state: &AppState,
    scope: ExpenseScope,
) -> Result<FinancialContext, Response> {
    match scope {
        ExpenseScope::Service(id) => load_service_context(state, id).await.map(Into::into),
        ExpenseScope::Task(id) => load_task_context(state, id).await.map(|value| {
            let mut context: FinancialContext = value.into();
            context.task_id = Some(id);
            context
        }),
    }
}

pub(super) async fn lock_financial_context(
    transaction: &mut Transaction<'_, Postgres>,
    scope: ExpenseScope,
) -> Result<FinancialContext, Response> {
    match scope {
        ExpenseScope::Service(id) => {
            let service = lock_service_context(transaction, id).await?;
            let Some(task_id) = service.task_id else {
                return Ok(service.into());
            };
            let task = lock_task_context(transaction, task_id).await?;
            Ok(FinancialContext {
                patient_id: task.patient_id.or(Some(service.patient_id)),
                provider_id: task.provider_id.or(service.provider_id),
                currency: task.currency,
                assigned_to: service.assigned_concierge_id,
                assigned_by: None,
                task_id: Some(task_id),
            })
        }
        ExpenseScope::Task(id) => lock_task_context(transaction, id).await.map(|value| {
            let mut context: FinancialContext = value.into();
            context.task_id = Some(id);
            context
        }),
    }
}

pub(super) fn reads_all_expenses(auth: &AuthUser) -> bool {
    matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant)
}

pub(super) fn can_read_expenses(auth: &AuthUser, context: &ServiceContext) -> bool {
    reads_all_expenses(auth)
        || (auth.role == Role::Concierge && context.assigned_concierge_id == Some(auth.user_id))
}

pub(super) fn can_read_task_expenses(auth: &AuthUser, context: &TaskContext) -> bool {
    reads_all_expenses(auth)
        || context.assigned_to == auth.user_id
        || context.assigned_by == auth.user_id
}

pub(super) fn can_read_scope(
    auth: &AuthUser,
    scope: ExpenseScope,
    context: &FinancialContext,
) -> bool {
    match scope {
        ExpenseScope::Service(_) => {
            reads_all_expenses(auth)
                || (auth.role == Role::Concierge && context.assigned_to == Some(auth.user_id))
        }
        ExpenseScope::Task(_) => {
            reads_all_expenses(auth)
                || context.assigned_to == Some(auth.user_id)
                || context.assigned_by == Some(auth.user_id)
        }
    }
}

pub(super) fn can_submit_scope(
    auth: &AuthUser,
    scope: ExpenseScope,
    context: &FinancialContext,
) -> bool {
    match scope {
        ExpenseScope::Service(_) => {
            auth.role == Role::Ceo
                || (auth.role == Role::Concierge && context.assigned_to == Some(auth.user_id))
        }
        ExpenseScope::Task(_) => {
            matches!(auth.role, Role::Ceo | Role::Billing)
                || context.assigned_to == Some(auth.user_id)
                || context.assigned_by == Some(auth.user_id)
        }
    }
}

pub(super) fn require_finance(auth: &AuthUser) -> Result<(), Response> {
    if matches!(auth.role, Role::Ceo | Role::Billing) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) fn require_finance_read(auth: &AuthUser) -> Result<(), Response> {
    if reads_all_expenses(auth) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn get_expense_context<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    deps: D,
) -> Response {
    let context = match load_service_context(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(response) = deps.ensure_task_for_service(&state, service_id).await {
        return response;
    }
    let context = match load_service_context(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let patient = match sqlx::query(
        r#"SELECT id, patient_id, first_name, last_name
           FROM patients WHERE id = $1"#,
    )
    .bind(context.patient_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "display_name": format!(
                "{} {}",
                row.try_get::<String, _>("first_name").unwrap_or_default(),
                row.try_get::<String, _>("last_name").unwrap_or_default(),
            ).trim(),
            "pid": row.try_get::<String, _>("patient_id").unwrap_or_default(),
        }),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %context.patient_id, "load concierge expense patient context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
        }
    };
    let service = match sqlx::query(
        r#"SELECT id, title, UPPER(currency) AS currency, provider_id
           FROM concierge_services WHERE id = $1"#,
    )
    .bind(service_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        }),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "load concierge expense service display context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
        }
    };

    let mut orders: Vec<Value> = Vec::new();
    if matches!(auth.role, Role::Ceo | Role::Billing) {
        let rows = match sqlx::query(
        r#"SELECT order_row.id AS order_id, order_row.order_number,
                  UPPER(order_row.currency) AS currency, order_row.status,
                  service.id AS service_id,
                  COALESCE(service.agency_service_name_snapshot, service.description) AS service_name,
                  COALESCE(service.agency_service_description_snapshot, service.description) AS service_description,
                  service.provider_id,
                  COALESCE(service.is_cost_passthrough AND service.status <> 'cancelled', false) AS is_cost_passthrough
           FROM orders order_row
           LEFT JOIN order_leistungen service
             ON service.order_id = order_row.id
            AND UPPER(service.currency) = UPPER(order_row.currency)
           WHERE order_row.patient_id = $1
             AND order_row.status <> 'cancelled'
           ORDER BY order_row.created_at DESC, service.created_at, service.id"#,
    )
        .bind(context.patient_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %context.patient_id, "load concierge expense order context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        };
        for row in rows {
            let order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
            let order_id_text = order_id.to_string();
            if orders
                .last()
                .and_then(|value| value.get("id"))
                .and_then(Value::as_str)
                != Some(order_id_text.as_str())
            {
                orders.push(json!({
                    "id": order_id,
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "leistungen": [],
                }));
            }
            if let Some(order_service_id) = row
                .try_get::<Option<Uuid>, _>("service_id")
                .unwrap_or_default()
                && let Some(leistungen) = orders
                    .last_mut()
                    .and_then(|value| value.get_mut("leistungen"))
                    .and_then(Value::as_array_mut)
            {
                leistungen.push(json!({
                    "id": order_service_id,
                    "name": row.try_get::<String, _>("service_name").unwrap_or_default(),
                    "description": row.try_get::<String, _>("service_description").unwrap_or_default(),
                    "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                    "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                }));
            }
        }
    }

    let linked_order = if orders.is_empty() {
        None
    } else {
        match linked_expense_order_id(&state, Some(service_id), context.task_id).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, service_id = %service_id, "load service expense linked order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        }
    };

    let partners = match expense_partners(&state).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (purchase, own_advance, own_cards) =
        match receipt_money_hints(&state, &auth, context.task_id, &context.currency).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    Json(json!({
        "patient": patient,
        "service": service,
        "mapped_order": mapped_order_from(linked_order, &orders),
        "eligible_orders": orders,
        "partners": partners,
        "purchase": purchase,
        "own_advance": own_advance,
        "own_cards": own_cards,
    }))
    .into_response()
}

/// Whether a role outside finance may name this order on a receipt: the order
/// of the task or service itself, else one it opens on the order pages.
pub(super) async fn can_name_order<D: ConciergeExpensesDeps>(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    linked_order: Option<Uuid>,
    deps: &D,
) -> Result<bool, Response> {
    if matches!(auth.role, Role::Ceo | Role::Billing) || linked_order == Some(order_id) {
        return Ok(true);
    }
    deps.can_access_order(state, auth, order_id).await
}

pub(super) async fn get_task_expense_context<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
    deps: D,
) -> Response {
    let context = match load_task_context(&state, task_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_task_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let patient = if let Some(patient_id) = context.patient_id {
        match sqlx::query(
            r#"SELECT id, patient_id, first_name, last_name
               FROM patients WHERE id = $1"#,
        )
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "display_name": format!(
                    "{} {}",
                    row.try_get::<String, _>("first_name").unwrap_or_default(),
                    row.try_get::<String, _>("last_name").unwrap_or_default(),
                ).trim(),
                "pid": row.try_get::<String, _>("patient_id").unwrap_or_default(),
            }),
            Ok(None) => Value::Null,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_id, "load task expense patient context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        }
    } else {
        Value::Null
    };

    // The concierge picks only the order his receipt belongs to (a patient
    // with several orders); the order positions stay with CEO and Billing.
    let names_positions = matches!(auth.role, Role::Ceo | Role::Billing);
    let mut orders: Vec<Value> = Vec::new();
    if (names_positions || auth.role == Role::Concierge)
        && let Some(patient_id) = context.patient_id
    {
        let rows = match sqlx::query(
            r#"SELECT order_row.id AS order_id, order_row.order_number,
                      UPPER(order_row.currency) AS currency, order_row.status,
                      service.id AS service_id,
                      COALESCE(service.agency_service_name_snapshot, service.description) AS service_name,
                      COALESCE(service.agency_service_description_snapshot, service.description) AS service_description,
                      service.provider_id,
                      COALESCE(service.is_cost_passthrough AND service.status <> 'cancelled', false) AS is_cost_passthrough
               FROM orders order_row
               LEFT JOIN order_leistungen service
                 ON service.order_id = order_row.id
                AND UPPER(service.currency) = UPPER(order_row.currency)
               WHERE order_row.patient_id = $1
                 AND order_row.status <> 'cancelled'
               ORDER BY order_row.created_at DESC, service.created_at, service.id"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_id, "load task expense order context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        };
        for row in rows {
            let order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
            let order_id_text = order_id.to_string();
            if orders
                .last()
                .and_then(|value| value.get("id"))
                .and_then(Value::as_str)
                != Some(order_id_text.as_str())
            {
                orders.push(json!({
                    "id": order_id,
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "leistungen": [],
                }));
            }
            if names_positions
                && let Some(order_service_id) = row
                    .try_get::<Option<Uuid>, _>("service_id")
                    .unwrap_or_default()
                && let Some(leistungen) = orders
                    .last_mut()
                    .and_then(|value| value.get_mut("leistungen"))
                    .and_then(Value::as_array_mut)
            {
                leistungen.push(json!({
                    "id": order_service_id,
                    "name": row.try_get::<String, _>("service_name").unwrap_or_default(),
                    "description": row.try_get::<String, _>("service_description").unwrap_or_default(),
                    "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                    "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                }));
            }
        }
    }

    let linked_order = if orders.is_empty() {
        None
    } else {
        match linked_expense_order_id(&state, None, Some(task_id)).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, task_id = %task_id, "load task expense linked order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        }
    };
    if !names_positions {
        let mut offered = Vec::with_capacity(orders.len());
        for order in orders {
            let order_id = order
                .get("id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
                .unwrap_or_default();
            match can_name_order(&state, &auth, order_id, linked_order, &deps).await {
                Ok(true) => offered.push(order),
                Ok(false) => {}
                Err(response) => return response,
            }
        }
        orders = offered;
    }

    let partners = match expense_partners(&state).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (purchase, own_advance, own_cards) =
        match receipt_money_hints(&state, &auth, Some(task_id), &context.currency).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    Json(json!({
        "patient": patient,
        "partners": partners,
        "task": {
            "id": task_id,
            "title": context.title,
            "currency": context.currency,
            "provider_id": context.provider_id,
            "assigned_to": context.assigned_to,
            "assigned_by": context.assigned_by,
        },
        "service": Value::Null,
        "mapped_order": mapped_order_from(linked_order, &orders),
        "eligible_orders": orders,
        "purchase": purchase,
        "own_advance": own_advance,
        "own_cards": own_cards,
    }))
    .into_response()
}

/// What the receipt form compares the sum with: the purchase limit of the
/// task with the receipts already on it, and the advance the reader holds.
async fn receipt_money_hints(
    state: &AppState,
    auth: &AuthUser,
    task_id: Option<Uuid>,
    currency: &str,
) -> Result<(Value, Value, Vec<Value>), Response> {
    let mut cards = own_cards(state, auth.user_id).await.map_err(|error| {
        tracing::error!(error = %error, "load own company cards");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context")
    })?;
    cards.retain(|card| card["currency"] == currency);
    let row = sqlx::query(
        r#"SELECT task.purchase_limit,
                  CASE WHEN task.purchase_limit IS NOT NULL
                       THEN concierge_task_receipts_total(task.id) END AS receipts_total,
                  advance.issued, advance.balance, advance.pending
           FROM (SELECT 1) anchor
           LEFT JOIN tasks task ON task.id = $1
           LEFT JOIN concierge_advance_balances advance
             ON advance.concierge_user_id = $2 AND advance.currency = $3"#,
    )
    .bind(task_id)
    .bind(auth.user_id)
    .bind(currency)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "load Concierge receipt money hints");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context")
    })?;
    let amount = |column: &str| {
        row.try_get::<Option<Decimal>, _>(column)
            .unwrap_or_default()
            .map(|value| format!("{:.2}", value.round_cents()))
    };
    let limit = amount("purchase_limit").filter(|_| access::reads_concierge_work(auth.role));
    let purchase = limit.map_or(
        Value::Null,
        |limit| json!({ "limit": limit, "receipts_total": amount("receipts_total") }),
    );
    let own_advance = amount("balance").map_or(
        Value::Null,
        |balance| json!({ "balance": balance, "pending": amount("pending") }),
    );
    Ok((purchase, own_advance, cards))
}

/// The non-medical partners a receipt can name: the concierge picks the
/// vendor from them, the reviewer picks the creditor of an unpaid invoice.
async fn expense_partners(state: &AppState) -> Result<Vec<Value>, Response> {
    sqlx::query(
        r#"SELECT id, name FROM providers
           WHERE provider_type = 'non_medical' AND is_active
           ORDER BY lower(name), id"#,
    )
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.iter()
            .map(|row| {
                json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                })
            })
            .collect()
    })
    .map_err(|error| {
        tracing::error!(error = %error, "load Concierge expense partners");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context")
    })
}
