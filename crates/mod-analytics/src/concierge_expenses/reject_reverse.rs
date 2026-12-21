use super::*;

pub(super) async fn reject_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<RejectExpenseRequest>, JsonRejection>,
) -> Response {
    reject_expense_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        expense_id,
        body,
    )
    .await
}

pub(super) async fn reject_task_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<RejectExpenseRequest>, JsonRejection>,
) -> Response {
    reject_expense_for_scope(state, auth, ExpenseScope::Task(task_id), expense_id, body).await
}

pub(super) async fn reject_expense_for_scope(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    body: Result<Json<RejectExpenseRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let reason = match validate_reason(&body.reason) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let payload_hash = hash_json(&json!({ "action": "rejected", "reason": reason }));
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin Concierge expense rejection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reject expense",
            );
        }
    };
    if let Err(response) = lock_financial_context(&mut transaction, scope).await {
        return response;
    }
    if let Err(response) = lock_expense_for_scope(&mut transaction, scope, expense_id).await {
        return response;
    }
    match review_request_replay(
        &mut transaction,
        expense_id,
        body.request_id,
        "rejected",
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
    let event_id = Uuid::new_v4();
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_expense_review_events (
               id, expense_id, request_id, action, reason, payload_hash, decided_by
           ) VALUES ($1, $2, $3, 'rejected', $4, $5, $6)"#,
    )
    .bind(event_id)
    .bind(expense_id)
    .bind(body.request_id)
    .bind(&reason)
    .bind(&payload_hash)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge expense rejection");
        return err(StatusCode::CONFLICT, "Expense review was rejected");
    }
    let notification_deliveries = match insert_decision_notifications_for_scope(
        &mut transaction,
        scope,
        expense_id,
        auth.user_id,
        "concierge_expense_rejected",
        "Concierge expense rejected",
        &expense_reason_notification_body(&reason),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense rejection notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify Concierge about the review",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "reject_concierge_expense",
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": scope.task_id(),
                "review_event_id": event_id,
                "reason": reason,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit Concierge expense rejection");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reject expense",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, expense_id = %expense_id, "commit Concierge expense rejection");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reject expense",
        );
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.rejected",
                service_id,
                json!({ "expense_id": expense_id, "status": "rejected" }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_rejected",
                task_id,
                json!({ "expense_id": expense_id, "status": "rejected" }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;
    expense_mutation_response_for_scope(&state, &auth, scope, expense_id, false, StatusCode::OK)
        .await
}

pub(super) async fn reverse_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<ReverseExpenseRequest>, JsonRejection>,
) -> Response {
    reverse_expense_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        expense_id,
        body,
    )
    .await
}

pub(super) async fn reverse_task_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<ReverseExpenseRequest>, JsonRejection>,
) -> Response {
    reverse_expense_for_scope(state, auth, ExpenseScope::Task(task_id), expense_id, body).await
}

pub(super) async fn reverse_expense_for_scope(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    body: Result<Json<ReverseExpenseRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let reason = match validate_reason(&body.reason) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if body.reversed_on > app_time::today() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reversed_on cannot be in the future",
        );
    }
    let payload_hash = hash_json(&json!({
        "action": "reversed",
        "reason": reason,
        "reversed_on": body.reversed_on,
    }));
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if let Err(response) = lock_financial_context(&mut transaction, scope).await {
        return response;
    }
    let expense = match lock_expense_for_scope(&mut transaction, scope, expense_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if body.reversed_on < expense.expense_date {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reversed_on cannot precede the expense date",
        );
    }
    match review_request_replay(
        &mut transaction,
        expense_id,
        body.request_id,
        "reversed",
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

    let posted = match sqlx::query(
        r#"SELECT id, external_invoice_id, provider_payment_transaction_id
           FROM concierge_expense_review_events
           WHERE expense_id = $1 AND action = 'posted'
           FOR UPDATE"#,
    )
    .bind(expense_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "Only a posted expense can be reversed",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "load posted Concierge expense review");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    let posted_event_id = posted.try_get::<Uuid, _>("id").unwrap_or_default();
    let external_invoice_id = posted
        .try_get::<Uuid, _>("external_invoice_id")
        .unwrap_or_default();
    let provider_payment_id = posted
        .try_get::<Option<Uuid>, _>("provider_payment_transaction_id")
        .unwrap_or_default();
    let already_reversed = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM concierge_expense_review_events
               WHERE reverses_event_id = $1 AND action = 'reversed'
           )"#,
    )
    .bind(posted_event_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "check Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if already_reversed {
        return err(StatusCode::CONFLICT, "Expense was already reversed");
    }
    // The concierge already has the money for it: the payout goes first.
    match sqlx::query_scalar::<_, Option<Uuid>>("SELECT concierge_expense_active_payout($1)")
        .bind(expense_id)
        .fetch_one(&mut *transaction)
        .await
    {
        Ok(None) => {}
        Ok(Some(_)) => {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "The receipt is in a concierge payout; reverse the payout first",
                    "code": "expense_in_concierge_payout",
                })),
            )
                .into_response();
        }
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "check Concierge expense payout");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    }
    let external = match sqlx::query(
        r#"SELECT order_id, patient_id, external_invoice_number, status,
                  paid_by, amount_net, amount_vat, amount_gross, currency
           FROM external_invoices WHERE id = $1 FOR UPDATE"#,
    )
    .bind(external_invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::CONFLICT, "Posted external invoice is missing"),
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "lock Concierge external invoice for reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if external.try_get::<String, _>("status").unwrap_or_default() == "cancelled" {
        return err(
            StatusCode::CONFLICT,
            "Posted external invoice is already cancelled",
        );
    }

    if let Err(error) = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT patient_invoice.id
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
           ORDER BY patient_invoice.id
           FOR UPDATE OF patient_invoice"#,
    )
    .bind(external_invoice_id)
    .fetch_all(&mut *transaction)
    .await
    {
        tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "lock patient invoices before Concierge expense reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse expense",
        );
    }
    let active_allocation_count = match sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND patient_invoice.status <> 'cancelled'"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "check Concierge expense patient allocations before reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if active_allocation_count > 0 {
        return err(
            StatusCode::CONFLICT,
            "Reverse the patient invoice allocation before reversing this expense",
        );
    }
    let uncorrected_patient_invoice_count = match sqlx::query_scalar::<_, i64>(
        r#"WITH latest_allocations AS (
               SELECT DISTINCT ON (allocation.patient_invoice_id)
                      allocation.patient_invoice_id,
                      allocation.amount_gross,
                      patient_invoice.total_gross,
                      COALESCE(patient_invoice.credited_amount, 0) AS credited_amount
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
               WHERE allocation.external_invoice_id = $1
                 AND patient_invoice.status NOT IN ('draft', 'cancelled')
               ORDER BY allocation.patient_invoice_id,
                        (allocation.reversed_at IS NULL) DESC,
                        allocation.created_at DESC,
                        allocation.id DESC
           )
           SELECT count(*)
           FROM latest_allocations
           WHERE NOT (total_gross > 0 AND credited_amount >= total_gross)
             AND credited_amount < amount_gross"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "check patient invoice correction before Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if uncorrected_patient_invoice_count > 0 {
        return err(
            StatusCode::CONFLICT,
            "Cancel or credit the patient invoice for the allocated amount before reversing this expense",
        );
    }

    let net_provider_paid = match sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(
               CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
           ), 0)
           FROM external_invoice_provider_payment_transactions
           WHERE external_invoice_id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "sum provider payments before Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if provider_payment_id.is_none() && net_provider_paid > Decimal::ZERO {
        return err(
            StatusCode::CONFLICT,
            "Reverse all provider payments before reversing this expense",
        );
    }
    if provider_payment_id.is_some()
        && net_provider_paid != expense.amount_gross
        && net_provider_paid != Decimal::ZERO
    {
        return err(
            StatusCode::CONFLICT,
            "Provider settlement changed; reverse it through the provider payment journal first",
        );
    }
    if let Some(payment_id) = provider_payment_id
        && net_provider_paid == Decimal::ZERO
    {
        let canonical_payment_reversed = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM external_invoice_provider_payment_transactions reversal
                   WHERE reversal.reverses_transaction_id = $1
                     AND reversal.transaction_type = 'reversal'
               )"#,
        )
        .bind(payment_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, payment_id = %payment_id, "verify canonical Concierge provider payment reversal");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse expense",
                );
            }
        };
        if !canonical_payment_reversed {
            return err(
                StatusCode::CONFLICT,
                "Provider settlement must be reversed through the canonical journal first",
            );
        }
    }

    let mut provider_reversal_id = None;
    if let Some(payment_id) = provider_payment_id.filter(|_| net_provider_paid > Decimal::ZERO) {
        let original_already_reversed = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM external_invoice_provider_payment_transactions reversal
                   WHERE reversal.reverses_transaction_id = $1
                     AND reversal.transaction_type = 'reversal'
               )"#,
        )
        .bind(payment_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, payment_id = %payment_id, "check Concierge provider payment reversal state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse expense",
                );
            }
        };
        if original_already_reversed {
            return err(
                StatusCode::CONFLICT,
                "Provider settlement changed; reverse it through the provider payment journal first",
            );
        }
        let payment = match sqlx::query(
            r#"SELECT financial_account_id, amount_gross, currency, paid_on,
                      payment_method, reference
               FROM external_invoice_provider_payment_transactions
               WHERE id = $1 AND external_invoice_id = $2
                 AND transaction_type = 'payment'
               FOR UPDATE"#,
        )
        .bind(payment_id)
        .bind(external_invoice_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::CONFLICT, "Provider payment is missing"),
            Err(error) => {
                tracing::error!(error = %error, payment_id = %payment_id, "load Concierge provider payment for reversal");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse expense",
                );
            }
        };
        let paid_on = payment
            .try_get::<NaiveDate, _>("paid_on")
            .unwrap_or(expense.expense_date);
        if body.reversed_on < paid_on {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "reversed_on cannot precede the provider payment",
            );
        }
        let reversal_id = Uuid::new_v4();
        let account_id = payment
            .try_get::<Uuid, _>("financial_account_id")
            .unwrap_or_default();
        let payment_method = payment
            .try_get::<String, _>("payment_method")
            .unwrap_or_else(|_| "other".to_string());
        let reference = payment
            .try_get::<Option<String>, _>("reference")
            .unwrap_or_default();
        if let Err(error) = sqlx::query(
            r#"INSERT INTO external_invoice_provider_payment_transactions (
                   id, external_invoice_id, financial_account_id, transaction_type,
                   request_id, reverses_transaction_id, amount_gross, currency,
                   paid_on, payment_method, reference, note, created_by
               ) VALUES (
                   $1, $2, $3, 'reversal',
                   $4, $5, $6, $7,
                   $8, $9, $10, $11, $12
               )"#,
        )
        .bind(reversal_id)
        .bind(external_invoice_id)
        .bind(account_id)
        .bind(body.request_id)
        .bind(payment_id)
        .bind(expense.amount_gross)
        .bind(&expense.currency)
        .bind(body.reversed_on)
        .bind(&payment_method)
        .bind(reference.as_deref())
        .bind(Some(reason.as_str()))
        .bind(auth.user_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge provider payment reversal");
            return err(
                StatusCode::CONFLICT,
                "Provider payment reversal was rejected",
            );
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
        .bind(reversal_id)
        .bind(
            external
                .try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
        )
        .bind(
            external
                .try_get::<Uuid, _>("patient_id")
                .unwrap_or_default(),
        )
        .bind(body.reversed_on)
        .bind(format!(
            "Concierge partner payment reversal {}",
            external
                .try_get::<String, _>("external_invoice_number")
                .unwrap_or_default()
        ))
        .bind(-expense.amount_net)
        .bind(-expense.amount_vat)
        .bind(-expense.amount_gross)
        .bind(&expense.currency)
        .bind(json!({
            "concierge_expense_id": expense.id,
            "provider_payment_transaction_id": reversal_id,
            "reverses_provider_payment_transaction_id": payment_id,
            "reason": reason,
        }))
        .bind(auth.user_id)
        .bind(account_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(error = %error, expense_id = %expense_id, "insert Concierge expense reversal accounting entry");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
        provider_reversal_id = Some(reversal_id);
    }

    let reversal_event_id = Uuid::new_v4();
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_expense_review_events (
               id, expense_id, request_id, action, reason, reverses_event_id,
               external_invoice_id, payload_hash, decided_by
           ) VALUES ($1, $2, $3, 'reversed', $4, $5, $6, $7, $8)"#,
    )
    .bind(reversal_event_id)
    .bind(expense_id)
    .bind(body.request_id)
    .bind(&reason)
    .bind(posted_event_id)
    .bind(external_invoice_id)
    .bind(&payload_hash)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge expense reversal review");
        return err(StatusCode::CONFLICT, "Expense reversal was rejected");
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE external_invoices
           SET status = 'cancelled', paid_by = 'unpaid', paid_at = NULL,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(external_invoice_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "cancel reversed Concierge external invoice");
        return err(
            StatusCode::CONFLICT,
            "Expense reversal could not cancel its financial record",
        );
    }
    let notification_deliveries = match insert_decision_notifications_for_scope(
        &mut transaction,
        scope,
        expense_id,
        auth.user_id,
        "concierge_expense_reversed",
        "Concierge expense reversed",
        &expense_reason_notification_body(&reason),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense reversal notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify Concierge about the reversal",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "reverse_concierge_expense",
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": scope.task_id(),
                "review_event_id": reversal_event_id,
                "reverses_review_event_id": posted_event_id,
                "external_invoice_id": external_invoice_id,
                "provider_payment_reversal_id": provider_reversal_id,
                "reason": reason,
                "reversed_on": body.reversed_on,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit Concierge expense reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse expense",
        );
    }
    if let Err(error) = transaction.commit().await {
        if let Some(response) =
            company_financial_accounts::cash_account_insufficient_balance_response(&error)
        {
            return response;
        }
        tracing::error!(error = %error, expense_id = %expense_id, "commit Concierge expense reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse expense",
        );
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.reversed",
                service_id,
                json!({ "expense_id": expense_id, "status": "reversed" }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_reversed",
                task_id,
                json!({ "expense_id": expense_id, "status": "reversed" }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;
    expense_mutation_response_for_scope(&state, &auth, scope, expense_id, false, StatusCode::OK)
        .await
}
