use super::*;

pub(super) async fn lock_expense_for_scope(
    transaction: &mut Transaction<'_, Postgres>,
    scope: ExpenseScope,
    expense_id: Uuid,
) -> Result<LockedExpense, Response> {
    match sqlx::query(
        r#"SELECT id, patient_id, order_id, order_leistung_id, receipt_document_id,
                  vendor_name, expense_date, amount_net, amount_vat, amount_gross,
                  currency, paid_by, paid_by_submitter, paid_account_id,
                  service_delivered, note
           FROM concierge_expense_submissions
           WHERE id = $3
             AND (($1::uuid IS NOT NULL AND concierge_service_id = $1)
               OR ($2::uuid IS NOT NULL AND task_id = $2))
           FOR UPDATE"#,
    )
    .bind(scope.service_id())
    .bind(scope.task_id())
    .bind(expense_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => Ok(LockedExpense {
            id: row
                .try_get("id")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            patient_id: row
                .try_get("patient_id")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            submitted_order_id: row.try_get("order_id").unwrap_or_default(),
            submitted_order_leistung_id: row.try_get("order_leistung_id").unwrap_or_default(),
            receipt_document_id: row.try_get("receipt_document_id").unwrap_or_default(),
            vendor_name: row.try_get("vendor_name").unwrap_or_default(),
            expense_date: row
                .try_get("expense_date")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            amount_net: row
                .try_get("amount_net")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            amount_vat: row
                .try_get("amount_vat")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            amount_gross: row
                .try_get("amount_gross")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            paid_by: row
                .try_get("paid_by")
                .unwrap_or_else(|_| "unpaid".to_string()),
            paid_by_submitter: row.try_get("paid_by_submitter").unwrap_or(false),
            paid_account_id: row.try_get("paid_account_id").unwrap_or_default(),
            service_delivered: row.try_get("service_delivered").unwrap_or(false),
            note: row.try_get("note").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Expense not found")),
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "lock concierge expense");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load expense",
            ))
        }
    }
}

pub(super) async fn review_request_replay(
    transaction: &mut Transaction<'_, Postgres>,
    expense_id: Uuid,
    request_id: Uuid,
    expected_action: &str,
    payload_hash: &str,
) -> Result<Option<bool>, Response> {
    let row = sqlx::query(
        r#"SELECT action, payload_hash
           FROM concierge_expense_review_events
           WHERE expense_id = $1 AND request_id = $2
           FOR UPDATE"#,
    )
    .bind(expense_id)
    .bind(request_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, expense_id = %expense_id, "load concierge expense review replay");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to review expense")
    })?;
    let Some(row) = row else {
        return Ok(None);
    };
    let same = row.try_get::<String, _>("action").unwrap_or_default() == expected_action
        && row.try_get::<String, _>("payload_hash").unwrap_or_default() == payload_hash;
    Ok(Some(same))
}

pub(super) async fn has_initial_review(
    transaction: &mut Transaction<'_, Postgres>,
    expense_id: Uuid,
) -> Result<bool, Response> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM concierge_expense_review_events
               WHERE expense_id = $1 AND action IN ('posted', 'rejected')
           )"#,
    )
    .bind(expense_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, expense_id = %expense_id, "check concierge expense initial review");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to review expense")
    })
}

pub(super) fn concierge_external_invoice_number_on(posted_on: NaiveDate, seq: i64) -> String {
    format!("CON-{:04}-{seq:04}", posted_on.year())
}

pub(super) async fn next_concierge_external_invoice_number(
    transaction: &mut Transaction<'_, Postgres>,
    posted_on: NaiveDate,
) -> Result<String, sqlx::Error> {
    let year = posted_on.year();
    let seq: i64 = sqlx::query_scalar(
        r#"INSERT INTO concierge_expense_invoice_number_counters (year, last_value)
           VALUES ($1, 1)
           ON CONFLICT (year) DO UPDATE
               SET last_value = concierge_expense_invoice_number_counters.last_value + 1
           RETURNING last_value"#,
    )
    .bind(year)
    .fetch_one(&mut **transaction)
    .await?;
    Ok(concierge_external_invoice_number_on(posted_on, seq))
}

pub(super) async fn post_expense<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<PostExpenseRequest>, JsonRejection>,
    deps: D,
) -> Response {
    post_expense_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        expense_id,
        body,
        deps,
    )
    .await
}

pub(super) async fn post_task_expense<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<PostExpenseRequest>, JsonRejection>,
    deps: D,
) -> Response {
    post_expense_for_scope(
        state,
        auth,
        ExpenseScope::Task(task_id),
        expense_id,
        body,
        deps,
    )
    .await
}

pub(super) async fn post_expense_for_scope<D: ConciergeExpensesDeps>(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    body: Result<Json<PostExpenseRequest>, JsonRejection>,
    deps: D,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let payment_method = match normalize_payment_method(body.payment_method.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let payment_reference = clean_text(body.payment_reference.clone(), 500);
    let payload_hash = hash_json(&json!({
        "action": "posted",
        "order_id": body.order_id,
        "order_leistung_id": body.order_leistung_id,
        "provider_id": body.provider_id,
        "financial_account_id": body.financial_account_id,
        "paid_on": body.paid_on,
        "payment_method": payment_method,
        "payment_reference": payment_reference,
    }));
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge expense post");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
        }
    };
    let context = match lock_financial_context(&mut transaction, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let expense = match lock_expense_for_scope(&mut transaction, scope, expense_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if context.patient_id != Some(expense.patient_id) || context.currency != expense.currency {
        return err(
            StatusCode::CONFLICT,
            "Task financial context changed after the expense was submitted",
        );
    }
    // A receipt the concierge paid himself is booked on its own day against
    // the clearing account: Billing names no date and no bank account here,
    // the bank moves only with the payout.
    let agency_paid_on = if expense.paid_by_submitter {
        Some(expense.expense_date)
    } else if expense.paid_by == "agency" {
        match body.paid_on {
            Some(value) if value >= expense.expense_date && value <= app_time::today() => {
                Some(value)
            }
            Some(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "paid_on must be between the expense date and today",
                );
            }
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "paid_on is required for an agency-paid expense",
                );
            }
        }
    } else {
        None
    };
    match review_request_replay(
        &mut transaction,
        expense_id,
        body.request_id,
        "posted",
        &payload_hash,
    )
    .await
    {
        Ok(Some(true)) => {
            drop(transaction);
            return expense_mutation_response_for_scope(
                &state,
                &auth,
                scope,
                expense_id,
                true,
                StatusCode::OK,
            )
            .await;
        }
        Ok(Some(false)) => {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        Ok(None) => {}
        Err(response) => return response,
    }
    match has_initial_review(&mut transaction, expense_id).await {
        Ok(false) => {}
        Ok(true) => return err(StatusCode::CONFLICT, "Expense was already reviewed"),
        Err(response) => return response,
    }
    if expense
        .submitted_order_id
        .is_some_and(|value| Some(value) != body.order_id)
        || expense
            .submitted_order_leistung_id
            .is_some_and(|value| Some(value) != body.order_leistung_id)
    {
        return err(
            StatusCode::CONFLICT,
            "Finance mapping cannot replace an order mapping captured with the receipt",
        );
    }
    if let Some(order_id) = body.order_id {
        let order = match sqlx::query(
            r#"SELECT patient_id, UPPER(currency) AS currency, status,
                      EXISTS (
                          SELECT 1 FROM order_leistungen pass_through
                          WHERE pass_through.order_id = orders.id
                            AND pass_through.is_cost_passthrough
                            AND pass_through.status <> 'cancelled'
                      ) AS has_pass_through
               FROM orders WHERE id = $1 FOR UPDATE"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"),
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "load finance-mapped expense order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        if order.try_get::<Uuid, _>("patient_id").ok() != Some(expense.patient_id)
            || order.try_get::<String, _>("currency").unwrap_or_default() != expense.currency
            || order.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be active, belong to the same patient, and match the expense currency",
            );
        }
        if body.order_leistung_id.is_none()
            && order
                .try_get::<bool, _>("has_pass_through")
                .unwrap_or(false)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": deps.external_invoice_service_required(),
                    "code": deps.external_invoice_service_required(),
                    "field": "order_leistung_id",
                    "message": "Choose the order service this supplier invoice belongs to",
                })),
            )
                .into_response();
        }
    } else if body.order_leistung_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order service cannot be selected without an order",
        );
    }

    let line_provider_id = if let Some(order_leistung_id) = body.order_leistung_id {
        let order_id = body
            .order_id
            .expect("order presence validated for selected order service");
        let row = match sqlx::query(
            r#"SELECT provider_id FROM order_leistungen
               WHERE id = $1 AND order_id = $2 AND UPPER(currency) = $3
                 AND status <> 'cancelled'
               FOR UPDATE"#,
        )
        .bind(order_leistung_id)
        .bind(order_id)
        .bind(&expense.currency)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order service must belong to the selected order and currency",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, order_leistung_id = %order_leistung_id, "load finance-mapped order service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        row.try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default()
    } else {
        None
    };
    if context.provider_id.is_some()
        && line_provider_id.is_some()
        && context.provider_id != line_provider_id
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Concierge partner and order service provider must match",
        );
    }
    let context_provider_id = match context.provider_id {
        Some(partner_id) if line_provider_id.is_none() => {
            match sqlx::query_scalar::<_, bool>(
                r#"SELECT btrim($2) = ''
                          OR EXISTS(
                              SELECT 1 FROM providers
                              WHERE id = $1 AND lower(btrim(name)) = lower(btrim($2))
                          )"#,
            )
            .bind(partner_id)
            .bind(&expense.vendor_name)
            .fetch_one(&mut *transaction)
            .await
            {
                Ok(true) => Some(partner_id),
                Ok(false) => None,
                Err(error) => {
                    tracing::error!(error = %error, provider_id = %partner_id, "compare Concierge expense vendor with the partner");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
                }
            }
        }
        other => other,
    };
    // The reviewer names the partner where the position has none and the
    // task has none or the receipt names another vendor (owner 2026-12-20).
    // The task's own partner is never booked for a receipt it is not named on.
    let reviewer_provider_id = if line_provider_id.is_none()
        && context_provider_id.is_none()
        && (context.provider_id.is_none() || expense.paid_by == "unpaid")
        && body.provider_id != context.provider_id
    {
        body.provider_id
    } else {
        None
    };
    let provider_id = line_provider_id
        .or(context_provider_id)
        .or(reviewer_provider_id);
    if provider_id.is_none() && expense.paid_by == "unpaid" && context.provider_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The unpaid receipt names another vendor than the partner of this service: register that vendor as a partner first",
        );
    }
    if provider_id.is_none()
        && (expense.paid_by == "unpaid"
            || (expense.paid_by == "agency" && expense.vendor_name.trim().is_empty()))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A non-medical partner or service provider is required before posting",
        );
    }
    if let Some(provider_id) = provider_id {
        let valid = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM providers
                   WHERE id = $1 AND provider_type = 'non_medical' AND is_active
               )"#,
        )
        .bind(provider_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, provider_id = %provider_id, "validate Concierge expense provider");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        if !valid {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Expense provider must be an active non-medical partner",
            );
        }
    }

    let financial_account_id = if expense.paid_by_submitter {
        match sqlx::query_scalar::<_, Uuid>("SELECT concierge_expense_clearing_account($1, $2)")
            .bind(&expense.currency)
            .bind(auth.user_id)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(value) => Some(value),
            Err(error) => {
                tracing::error!(error = %error, expense_id = %expense_id, "resolve concierge clearing account");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        }
    } else if expense.paid_by == "agency" {
        let account_id = if let Some(value) = body.financial_account_id.or(expense.paid_account_id)
        {
            value
        } else {
            match sqlx::query_scalar::<_, Uuid>(
                r#"SELECT id FROM company_financial_accounts
                   WHERE currency = $1 AND is_default AND is_active
                   ORDER BY created_at, id LIMIT 1
                   FOR SHARE"#,
            )
            .bind(&expense.currency)
            .fetch_optional(&mut *transaction)
            .await
            {
                Ok(Some(value)) => value,
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "An active financial account is required for an agency-paid expense",
                    );
                }
                Err(error) => {
                    tracing::error!(error = %error, "resolve expense financial account");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
                }
            }
        };
        let account = match sqlx::query(
            r#"SELECT currency, opening_balance_on, is_active, account_type
               FROM company_financial_accounts WHERE id = $1 FOR UPDATE"#,
        )
        .bind(account_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Financial account not found",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, "load expense financial account");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        if account.try_get::<String, _>("currency").unwrap_or_default() != expense.currency
            || !account.try_get::<bool, _>("is_active").unwrap_or(false)
            || account
                .try_get::<NaiveDate, _>("opening_balance_on")
                .is_ok_and(|date| agency_paid_on.is_some_and(|paid_on| paid_on < date))
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Financial account must be active, use the same currency, and cover the expense date",
            );
        }
        if account
            .try_get::<String, _>("account_type")
            .unwrap_or_default()
            == "cash"
        {
            let balance =
                match company_financial_accounts::account_balance(&mut transaction, account_id)
                    .await
                {
                    Ok(value) => value,
                    Err(error) => {
                        tracing::error!(error = %error, "load expense cash account balance");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
                    }
                };
            if balance - expense.amount_gross < Decimal::ZERO {
                return company_financial_accounts::cash_account_insufficient_balance(balance);
            }
        }
        Some(account_id)
    } else {
        None
    };

    let external_invoice_id = Uuid::new_v4();
    let external_invoice_number = match next_concierge_external_invoice_number(
        &mut transaction,
        app_time::today(),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "assign Concierge external invoice number");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
        }
    };
    let initial_status = match expense.paid_by.as_str() {
        "patient" => "paid",
        "agency" => "approved",
        _ if expense.service_delivered => "approved",
        _ => "received",
    };
    let initial_paid_by = if expense.paid_by == "patient" {
        "patient"
    } else {
        "unpaid"
    };
    let paid_at = if expense.paid_by == "patient" {
        Some(expense.expense_date)
    } else {
        None
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO external_invoices (
               id, order_id, patient_id, provider_id, order_leistung_id,
               source_concierge_expense_id, source_document_id,
               external_invoice_number, invoice_date,
               amount_net, amount_vat, amount_gross, currency,
               status, paid_by, service_delivered, received_at, paid_at,
               notes, created_by, supplier_name
           ) VALUES (
               $1, $2, $3, $4, $5,
               $6, $7,
               $8, $9,
               $10, $11, $12, $13,
               $14, $15, $16, now(), $17::date + TIME '12:00',
               $18, $19, $20
           )"#,
    )
    .bind(external_invoice_id)
    .bind(body.order_id)
    .bind(expense.patient_id)
    .bind(provider_id)
    .bind(body.order_leistung_id)
    .bind(expense.id)
    .bind(expense.receipt_document_id)
    .bind(&external_invoice_number)
    .bind(expense.expense_date)
    .bind(expense.amount_net)
    .bind(expense.amount_vat)
    .bind(expense.amount_gross)
    .bind(&expense.currency)
    .bind(initial_status)
    .bind(initial_paid_by)
    .bind(expense.service_delivered)
    .bind(paid_at)
    .bind(format!(
        "Concierge-Beleg - {}{}",
        expense.vendor_name,
        expense
            .note
            .as_deref()
            .map(|value| format!(" - {value}"))
            .unwrap_or_default(),
    ))
    .bind(auth.user_id)
    .bind(
        provider_id
            .is_none()
            .then(|| expense.vendor_name.trim().to_string()),
    )
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert canonical external invoice for Concierge expense");
        return err(StatusCode::CONFLICT, "Expense could not be posted");
    }

    let mut provider_payment_transaction_id = None;
    if expense.paid_by == "agency" {
        let account_id = financial_account_id.expect("agency financial account validated");
        let payment_id = Uuid::new_v4();
        if let Err(error) = sqlx::query(
            r#"INSERT INTO external_invoice_provider_payment_transactions (
                   id, external_invoice_id, financial_account_id, transaction_type,
                   request_id, amount_gross, currency, paid_on, payment_method,
                   reference, note, created_by
               ) VALUES (
                   $1, $2, $3, 'payment',
                   $4, $5, $6, $7, $8,
                   $9, $10, $11
               )"#,
        )
        .bind(payment_id)
        .bind(external_invoice_id)
        .bind(account_id)
        .bind(body.request_id)
        .bind(expense.amount_gross)
        .bind(&expense.currency)
        .bind(agency_paid_on.expect("agency payment date validated"))
        .bind(&payment_method)
        .bind(payment_reference.as_deref())
        .bind(Some(format!("Concierge expense {}", expense.id)))
        .bind(auth.user_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge provider payment");
            return err(StatusCode::CONFLICT, "Provider payment was rejected");
        }
        if let Err(error) = sqlx::query(
            r#"INSERT INTO accounting_entries (
                   entry_kind, direction, category, source_external_invoice_id,
                   source_external_provider_payment_transaction_id,
                   order_id, patient_id, entry_date, description,
                   amount_net, amount_vat, amount_gross, currency, metadata,
                   created_by, financial_account_id
               ) VALUES (
                   'external_invoice_payment', 'expense', 'provider_expense', $1,
                   $2, $3, $4, $5, $6,
                   $7, $8, $9, $10, $11,
                   $12, $13
               )"#,
        )
        .bind(external_invoice_id)
        .bind(payment_id)
        .bind(body.order_id)
        .bind(expense.patient_id)
        .bind(agency_paid_on.expect("agency payment date validated"))
        .bind(format!(
            "Concierge partner payment {external_invoice_number}"
        ))
        .bind(expense.amount_net)
        .bind(expense.amount_vat)
        .bind(expense.amount_gross)
        .bind(&expense.currency)
        .bind(json!({
            "concierge_expense_id": expense.id,
            "external_invoice_number": external_invoice_number,
            "provider_payment_transaction_id": payment_id,
            "payment_method": payment_method,
            "payment_reference": payment_reference,
        }))
        .bind(auth.user_id)
        .bind(account_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(error = %error, expense_id = %expense_id, "insert Concierge expense accounting entry");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
        }
        if let Err(error) = sqlx::query(
            r#"UPDATE external_invoices
               SET provider_settlement_base_status = 'approved',
                   status = 'paid', paid_by = 'agency',
                   paid_at = $2::date + TIME '12:00', updated_at = now()
               WHERE id = $1"#,
        )
        .bind(external_invoice_id)
        .bind(agency_paid_on.expect("agency payment date validated"))
        .execute(&mut *transaction)
        .await
        {
            tracing::warn!(error = %error, expense_id = %expense_id, "settle Concierge external invoice");
            return err(StatusCode::CONFLICT, "Expense settlement was rejected");
        }
        provider_payment_transaction_id = Some(payment_id);
    }

    let review_event_id = Uuid::new_v4();
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_expense_review_events (
               id, expense_id, request_id, action, external_invoice_id,
               provider_payment_transaction_id, payload_hash, decided_by
           ) VALUES ($1, $2, $3, 'posted', $4, $5, $6, $7)"#,
    )
    .bind(review_event_id)
    .bind(expense_id)
    .bind(body.request_id)
    .bind(external_invoice_id)
    .bind(provider_payment_transaction_id)
    .bind(&payload_hash)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge expense post review");
        return err(StatusCode::CONFLICT, "Expense review was rejected");
    }
    let notification_deliveries = match insert_decision_notifications_for_scope(
        &mut transaction,
        scope,
        expense_id,
        auth.user_id,
        "concierge_expense_posted",
        "Concierge expense approved",
        &expense_notification_body(
            &expense.vendor_name,
            expense.amount_gross,
            &expense.currency,
        ),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense approval notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify Concierge about the review",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "post_concierge_expense",
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": scope.task_id(),
                "review_event_id": review_event_id,
                "external_invoice_id": external_invoice_id,
                "external_invoice_number": external_invoice_number,
                "source_document_id": expense.receipt_document_id,
                "provider_payment_transaction_id": provider_payment_transaction_id,
                "patient_id": expense.patient_id,
                "order_id": body.order_id,
                "amount_gross": expense.amount_gross.to_string(),
                "currency": expense.currency,
                "paid_by": expense.paid_by,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit Concierge expense post");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
    }
    if let Err(error) = transaction.commit().await {
        if let Some(response) =
            company_financial_accounts::cash_account_insufficient_balance_response(&error)
        {
            return response;
        }
        tracing::error!(error = %error, expense_id = %expense_id, "commit Concierge expense post");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.posted",
                service_id,
                json!({
                    "expense_id": expense_id,
                    "external_invoice_id": external_invoice_id,
                    "status": "posted",
                }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_posted",
                task_id,
                json!({
                    "expense_id": expense_id,
                    "external_invoice_id": external_invoice_id,
                    "status": "posted",
                }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;
    expense_mutation_response_for_scope(&state, &auth, scope, expense_id, false, StatusCode::OK)
        .await
}
