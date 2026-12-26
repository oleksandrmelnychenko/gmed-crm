use super::*;

const EXPENSE_ITEM_SELECT_SQL: &str = r#"SELECT submission.id, submission.concierge_service_id, submission.task_id,
                  submission.patient_id, submission.order_id AS submitted_order_id,
                  submission.order_leistung_id AS submitted_order_leistung_id,
                  submission.vendor_name, submission.expense_date,
                  submission.amount_net, submission.amount_vat,
                  submission.amount_gross, submission.currency,
                  submission.paid_by, submission.paid_by_submitter,
                  submission.from_advance,
                  submission.paid_account_id, paid_account.name AS paid_account_name,
                  submission.replaces_submission_id IS NOT NULL AS corrected,
                  submission.billing_suggestion,
                  receipt_task.purchase_limit,
                  CASE WHEN receipt_task.purchase_limit IS NOT NULL
                       THEN concierge_task_receipts_total(receipt_task.id)
                  END AS task_receipts_total,
                  submission.service_delivered,
                  submission.note, submission.submitted_by,
                  submission.created_at,
                  submitter.name AS submitter_name,
                  document.id AS document_id, document.original_filename,
                  document.mime_type, document.file_size,
                  initial.id AS initial_review_id,
                  initial.action AS initial_action,
                  initial.reason AS initial_reason,
                  initial.external_invoice_id,
                  initial.provider_payment_transaction_id,
                  initial.decided_by AS initial_decided_by,
                  initial.created_at AS initial_decided_at,
                  initial_actor.name AS initial_actor_name,
                  reversal.id AS reversal_id,
                  reversal.reason AS reversal_reason,
                  reversal.decided_by AS reversal_decided_by,
                  reversal.created_at AS reversal_decided_at,
                  reversal_actor.name AS reversal_actor_name,
                  external.status AS external_status,
                  external.paid_by AS external_paid_by,
                  external.service_delivered AS external_service_delivered,
                  external.source_document_id AS external_source_document_id,
                  external.order_id AS posted_order_id,
                  external.order_leistung_id AS posted_order_leistung_id,
                  receivable.patient_receivable_gross,
                  external.provider_liability_gross,
                  settlement.company_paid_gross,
                  settlement.remaining_provider_liability_gross,
                  settlement.settlement_status,
                  order_row.order_number,
                  COALESCE(service.agency_service_name_snapshot, service.description)
                      AS order_leistung_name,
                  CASE WHEN external.id IS NOT NULL
                       THEN COALESCE(receivable.order_service_billed, false)
                       ELSE COALESCE(service.status <> 'cancelled', false)
                  END AS order_service_billed
           FROM concierge_expense_submissions submission
           JOIN users submitter ON submitter.id = submission.submitted_by
           LEFT JOIN tasks receipt_task ON receipt_task.id = submission.task_id
           LEFT JOIN company_financial_accounts paid_account
             ON paid_account.id = submission.paid_account_id
           LEFT JOIN documents document ON document.id = submission.receipt_document_id
           LEFT JOIN concierge_expense_review_events initial
             ON initial.expense_id = submission.id
            AND initial.action IN ('posted', 'rejected')
           LEFT JOIN users initial_actor ON initial_actor.id = initial.decided_by
           LEFT JOIN concierge_expense_review_events reversal
             ON reversal.reverses_event_id = initial.id
            AND reversal.action = 'reversed'
           LEFT JOIN users reversal_actor ON reversal_actor.id = reversal.decided_by
           LEFT JOIN external_invoices external ON external.id = initial.external_invoice_id
           LEFT JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           LEFT JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = external.id
           LEFT JOIN orders order_row
             ON order_row.id = COALESCE(external.order_id, submission.order_id)
           LEFT JOIN order_leistungen service
             ON service.id = COALESCE(external.order_leistung_id, submission.order_leistung_id)"#;

fn row_matches_scope(row: &sqlx::postgres::PgRow, scope: ExpenseScope) -> bool {
    match scope {
        ExpenseScope::Service(service_id) => {
            row.try_get::<Option<Uuid>, _>("concierge_service_id")
                .unwrap_or_default()
                == Some(service_id)
        }
        ExpenseScope::Task(task_id) => {
            row.try_get::<Option<Uuid>, _>("task_id")
                .unwrap_or_default()
                == Some(task_id)
        }
    }
}

fn expense_item_from_row(
    row: &sqlx::postgres::PgRow,
    scope: ExpenseScope,
    expense_id: Uuid,
    reads_limit: bool,
) -> Value {
    let initial_action = row
        .try_get::<Option<String>, _>("initial_action")
        .unwrap_or_default();
    let reversed = row
        .try_get::<Option<Uuid>, _>("reversal_id")
        .unwrap_or_default()
        .is_some();
    let status = if reversed {
        "reversed"
    } else {
        initial_action.as_deref().unwrap_or("pending_review")
    };
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let paid_by = row
        .try_get::<String, _>("paid_by")
        .unwrap_or_else(|_| "unpaid".to_string());
    let service_delivered = row.try_get::<bool, _>("service_delivered").unwrap_or(false);
    let posted = status == "posted";
    let order_service_billed = row
        .try_get::<bool, _>("order_service_billed")
        .unwrap_or(false);
    let intended_receivable =
        if (paid_by == "agency" || paid_by == "unpaid") && !order_service_billed {
            amount_gross
        } else {
            Decimal::ZERO
        };
    let receivable_after_delivery =
        paid_by == "unpaid" && !service_delivered && !order_service_billed;
    let intended_company_paid = if paid_by == "agency" {
        amount_gross
    } else {
        Decimal::ZERO
    };
    let intended_liability = if paid_by == "unpaid" {
        amount_gross
    } else {
        Decimal::ZERO
    };
    let patient_receivable = if posted {
        row.try_get::<Option<Decimal>, _>("patient_receivable_gross")
            .unwrap_or_default()
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };
    let provider_liability = if posted {
        row.try_get::<Option<Decimal>, _>("remaining_provider_liability_gross")
            .unwrap_or_default()
            .or_else(|| {
                row.try_get::<Option<Decimal>, _>("provider_liability_gross")
                    .unwrap_or_default()
            })
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };
    let company_paid = if posted {
        row.try_get::<Option<Decimal>, _>("company_paid_gross")
            .unwrap_or_default()
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };

    let mut history = Vec::new();
    history.push(json!({
        "action": "submitted",
        "actor": {
            "id": row.try_get::<Uuid, _>("submitted_by").unwrap_or_default(),
            "display_name": row.try_get::<String, _>("submitter_name").unwrap_or_default(),
        },
        "reason": Value::Null,
        "created_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").ok(),
    }));
    if let Some(action) = initial_action.as_deref() {
        history.push(json!({
            "action": action,
            "actor": {
                "id": row.try_get::<Option<Uuid>, _>("initial_decided_by").unwrap_or_default(),
                "display_name": row.try_get::<Option<String>, _>("initial_actor_name").unwrap_or_default(),
            },
            "reason": row.try_get::<Option<String>, _>("initial_reason").unwrap_or_default(),
            "created_at": row.try_get::<Option<chrono::DateTime<Utc>>, _>("initial_decided_at").unwrap_or_default(),
        }));
    }
    if reversed {
        history.push(json!({
            "action": "reversed",
            "actor": {
                "id": row.try_get::<Option<Uuid>, _>("reversal_decided_by").unwrap_or_default(),
                "display_name": row.try_get::<Option<String>, _>("reversal_actor_name").unwrap_or_default(),
            },
            "reason": row.try_get::<Option<String>, _>("reversal_reason").unwrap_or_default(),
            "created_at": row.try_get::<Option<chrono::DateTime<Utc>>, _>("reversal_decided_at").unwrap_or_default(),
        }));
    }

    let receipt = row
        .try_get::<Option<Uuid>, _>("document_id")
        .unwrap_or_default()
        .map(|document_id| json!({
            "document_id": document_id,
            "original_filename": row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
            "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
            "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
            "download_url": match scope {
                ExpenseScope::Service(service_id) => format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/receipt"),
                ExpenseScope::Task(task_id) => format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/receipt"),
            },
        }));

    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        "task_id": row.try_get::<Option<Uuid>, _>("task_id").unwrap_or_default(),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        "order_id": row.try_get::<Option<Uuid>, _>("posted_order_id").unwrap_or_default()
            .or_else(|| row.try_get::<Option<Uuid>, _>("submitted_order_id").unwrap_or_default()),
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "order_leistung_id": row.try_get::<Option<Uuid>, _>("posted_order_leistung_id").unwrap_or_default()
            .or_else(|| row.try_get::<Option<Uuid>, _>("submitted_order_leistung_id").unwrap_or_default()),
        "order_leistung_name": row.try_get::<Option<String>, _>("order_leistung_name").unwrap_or_default(),
        "vendor": row.try_get::<String, _>("vendor_name").unwrap_or_default(),
        "expense_date": row.try_get::<NaiveDate, _>("expense_date").ok(),
        "amount_net": decimal_string(row, "amount_net"),
        "amount_vat": decimal_string(row, "amount_vat"),
        "amount_gross": amount_gross.round_cents().to_string(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "paid_by": paid_by,
        "paid_by_submitter": row.try_get::<bool, _>("paid_by_submitter").unwrap_or(false),
        "from_advance": row.try_get::<bool, _>("from_advance").unwrap_or(false),
        "paid_account_id": row.try_get::<Option<Uuid>, _>("paid_account_id").unwrap_or_default().filter(|_| reads_limit),
        "paid_account_name": row.try_get::<Option<String>, _>("paid_account_name").unwrap_or_default().filter(|_| reads_limit),
        "billing_suggestion": row.try_get::<Option<String>, _>("billing_suggestion").unwrap_or_default(),
        "corrected": row.try_get::<bool, _>("corrected").unwrap_or(false),
        "purchase_limit": row.try_get::<Option<Decimal>, _>("purchase_limit").unwrap_or_default().filter(|_| reads_limit).map(own_expense_money),
        "task_receipts_total": row.try_get::<Option<Decimal>, _>("task_receipts_total").unwrap_or_default().filter(|_| reads_limit).map(own_expense_money),
        "service_delivered": service_delivered,
        "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
        "status": status,
        "submitted_by": {
            "id": row.try_get::<Uuid, _>("submitted_by").unwrap_or_default(),
            "display_name": row.try_get::<String, _>("submitter_name").unwrap_or_default(),
        },
        "submitted_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").ok(),
        "document_missing": receipt.is_none(),
        "receipt": receipt,
        "external_invoice": row.try_get::<Option<Uuid>, _>("external_invoice_id").unwrap_or_default().map(|id| json!({
            "id": id,
            "source_document_id": row.try_get::<Option<Uuid>, _>("external_source_document_id").unwrap_or_default(),
            "status": row.try_get::<Option<String>, _>("external_status").unwrap_or_default(),
            "paid_by": row.try_get::<Option<String>, _>("external_paid_by").unwrap_or_default(),
            "service_delivered": row.try_get::<Option<bool>, _>("external_service_delivered").unwrap_or_default(),
            "provider_payment_transaction_id": row.try_get::<Option<Uuid>, _>("provider_payment_transaction_id").unwrap_or_default(),
            "settlement_status": row.try_get::<Option<String>, _>("settlement_status").unwrap_or_default(),
        })),
        "balance_consequence": {
            "posting_pending": status == "pending_review",
            "patient_receivable_gross": patient_receivable.round_cents().to_string(),
            "company_paid_gross": company_paid.round_cents().to_string(),
            "provider_liability_gross": provider_liability.round_cents().to_string(),
            "intended_patient_receivable_gross": intended_receivable.round_cents().to_string(),
            "patient_receivable_after_delivery": receivable_after_delivery,
            "order_service_billed": order_service_billed,
            "intended_company_paid_gross": intended_company_paid.round_cents().to_string(),
            "intended_provider_liability_gross": intended_liability.round_cents().to_string(),
        },
        "history": history,
    })
}

async fn load_expense_rows_by_ids(
    state: &AppState,
    expense_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, sqlx::postgres::PgRow>, Response> {
    if expense_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{EXPENSE_ITEM_SELECT_SQL} WHERE submission.id = ANY($1::uuid[])"
    )))
    .bind(expense_ids)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, count = expense_ids.len(), "load concierge expense items");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load expense",
            ));
        }
    };
    let mut by_id = std::collections::HashMap::with_capacity(rows.len());
    for row in rows {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        by_id.insert(id, row);
    }
    Ok(by_id)
}

pub(super) async fn load_expense_item_for_scope(
    state: &AppState,
    scope: ExpenseScope,
    expense_id: Uuid,
    reads_limit: bool,
) -> Result<Option<Value>, Response> {
    let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{EXPENSE_ITEM_SELECT_SQL}
         WHERE submission.id = $3
           AND (($1::uuid IS NOT NULL AND submission.concierge_service_id = $1)
             OR ($2::uuid IS NOT NULL AND submission.task_id = $2))"
    )))
    .bind(scope.service_id())
    .bind(scope.task_id())
    .bind(expense_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "load concierge expense item");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load expense",
            ));
        }
    };
    Ok(row.map(|row| expense_item_from_row(&row, scope, expense_id, reads_limit)))
}

pub(super) async fn expense_mutation_response_for_scope(
    state: &AppState,
    auth: &AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    idempotent_replay: bool,
    status: StatusCode,
) -> Response {
    let context = match load_financial_context(state, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_scope(auth, scope, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let reads_limit = access::reads_concierge_work(auth.role);
    match load_expense_item_for_scope(state, scope, expense_id, reads_limit).await {
        Ok(Some(item)) => (
            status,
            Json(json!({
                "item": item,
                "idempotent_replay": idempotent_replay,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Expense not found"),
        Err(response) => response,
    }
}

pub(super) async fn list_expense_review_queue(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ExpenseReviewQueueQuery>,
) -> Response {
    if let Err(response) = require_finance_read(&auth) {
        return response;
    }

    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(100);
    if page < 1 || !(1..=100).contains(&page_size) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "page must be at least 1 and page_size must be between 1 and 100",
        );
    }
    let offset = page.saturating_sub(1).saturating_mul(page_size);

    let (total, rows) = match tokio::try_join!(
        async {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM concierge_expense_submissions submission
                 WHERE NOT EXISTS (
                     SELECT 1 FROM concierge_expense_submissions correction
                     WHERE correction.replaces_submission_id = submission.id
                 )",
            )
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "count Concierge expense review queue");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load expense review queue",
                )
            })
        },
        async {
            sqlx::query(
                r#"SELECT submission.id AS expense_id,
                          submission.concierge_service_id,
                          submission.task_id,
                          submission.patient_id,
                          trim(concat_ws(' ', patient.first_name, patient.last_name)) AS patient_name,
                          patient.patient_id AS patient_pid,
                          COALESCE(task.title, service.title) AS title,
                          COALESCE(task.status, service.status) AS service_status,
                          UPPER(submission.currency) AS service_currency,
                          COALESCE(task.provider_id, service.provider_id) AS provider_id,
                          provider.name AS provider_name
                   FROM concierge_expense_submissions submission
                   JOIN tasks task ON task.id = submission.task_id
                   LEFT JOIN concierge_services service ON service.id = submission.concierge_service_id
                   JOIN patients patient ON patient.id = submission.patient_id
                   LEFT JOIN providers provider
                     ON provider.id = COALESCE(task.provider_id, service.provider_id)
                   LEFT JOIN LATERAL (
                       SELECT event.id, event.action
                       FROM concierge_expense_review_events event
                       WHERE event.expense_id = submission.id
                         AND event.action IN ('posted', 'rejected')
                       ORDER BY event.created_at DESC, event.id DESC
                       LIMIT 1
                   ) initial ON true
                   LEFT JOIN LATERAL (
                       SELECT event.id
                       FROM concierge_expense_review_events event
                       WHERE event.reverses_event_id = initial.id
                         AND event.action = 'reversed'
                       ORDER BY event.created_at DESC, event.id DESC
                       LIMIT 1
                   ) reversal ON true
                   WHERE NOT EXISTS (
                  SELECT 1 FROM concierge_expense_submissions correction
                  WHERE correction.replaces_submission_id = submission.id
              )
                   ORDER BY CASE
                                WHEN reversal.id IS NOT NULL THEN 3
                                WHEN initial.action = 'posted' THEN 1
                                WHEN initial.action = 'rejected' THEN 2
                                ELSE 0
                            END,
                            submission.created_at DESC,
                            submission.id DESC
                   LIMIT $1 OFFSET $2"#,
            )
            .bind(page_size)
            .bind(offset)
            .fetch_all(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, page, page_size, "load Concierge expense review queue page");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load expense review queue",
                )
            })
        },
    ) {
        Ok(loaded) => loaded,
        Err(response) => return response,
    };

    let loaded_count = rows.len() as i64;
    let expense_ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get::<Uuid, _>("expense_id").unwrap_or_default())
        .collect();
    let detail_rows = match load_expense_rows_by_ids(&state, &expense_ids).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reads_limit = access::reads_concierge_work(auth.role);
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let expense_id = row.try_get::<Uuid, _>("expense_id").unwrap_or_default();
        let service_id = row
            .try_get::<Option<Uuid>, _>("concierge_service_id")
            .unwrap_or_default();
        let task_id = row.try_get::<Uuid, _>("task_id").unwrap_or_default();
        let service = json!({
            "id": service_id,
            "task_id": task_id,
            "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
            "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "status": row.try_get::<String, _>("service_status").unwrap_or_default(),
            "currency": row.try_get::<String, _>("service_currency").unwrap_or_else(|_| "EUR".to_string()),
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
            "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        });
        let scope = ExpenseScope::Task(task_id);
        if let Some(detail_row) = detail_rows.get(&expense_id)
            && row_matches_scope(detail_row, scope)
        {
            let mut item = expense_item_from_row(detail_row, scope, expense_id, reads_limit);
            if let Some(object) = item.as_object_mut() {
                object.insert("service".to_string(), service);
            }
            items.push(item);
        }
    }

    Json(json!({
        "items": items,
        "page": page,
        "page_size": page_size,
        "total": total,
        "has_more": offset.saturating_add(loaded_count) < total,
    }))
    .into_response()
}

pub(super) async fn list_expenses(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> Response {
    let context = match load_service_context(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let ids = match sqlx::query_as::<_, (Uuid, Option<Uuid>, Option<Uuid>)>(
        r#"SELECT submission.id, submission.concierge_service_id, submission.task_id
           FROM concierge_expense_submissions submission
           WHERE (submission.concierge_service_id = $1
              OR submission.task_id IN (
                  SELECT task.id FROM tasks task
                  WHERE task.concierge_service_id = $1 AND task.deleted_at IS NULL
              ))
             AND NOT EXISTS (
                  SELECT 1 FROM concierge_expense_submissions correction
                  WHERE correction.replaces_submission_id = submission.id
              )
           ORDER BY submission.created_at DESC, submission.id DESC"#,
    )
    .bind(service_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "list concierge expense ids");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list expenses");
        }
    };
    let scoped_ids: Vec<(Uuid, ExpenseScope)> = ids
        .into_iter()
        .filter_map(|(expense_id, expense_service_id, expense_task_id)| {
            let scope = match (expense_service_id, expense_task_id) {
                (Some(id), _) if id == service_id => ExpenseScope::Service(service_id),
                (_, Some(task_id)) => ExpenseScope::Task(task_id),
                _ => return None,
            };
            Some((expense_id, scope))
        })
        .collect();
    let batch_ids: Vec<Uuid> = scoped_ids
        .iter()
        .map(|(expense_id, _)| *expense_id)
        .collect();
    let detail_rows = match load_expense_rows_by_ids(&state, &batch_ids).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reads_limit = access::reads_concierge_work(auth.role);
    let mut items = Vec::with_capacity(scoped_ids.len());
    for (expense_id, scope) in scoped_ids {
        if let Some(row) = detail_rows.get(&expense_id)
            && row_matches_scope(row, scope)
        {
            items.push(expense_item_from_row(row, scope, expense_id, reads_limit));
        }
    }
    Json(json!({ "items": items })).into_response()
}

pub(super) async fn list_task_expenses(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
) -> Response {
    let context = match load_task_context(&state, task_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_task_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let ids = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT submission.id FROM concierge_expense_submissions submission
           WHERE submission.task_id = $1
             AND NOT EXISTS (
                  SELECT 1 FROM concierge_expense_submissions correction
                  WHERE correction.replaces_submission_id = submission.id
              )
           ORDER BY submission.created_at DESC, submission.id DESC"#,
    )
    .bind(task_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "list task expense ids");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list expenses");
        }
    };
    let detail_rows = match load_expense_rows_by_ids(&state, &ids).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let scope = ExpenseScope::Task(task_id);
    let reads_limit = access::reads_concierge_work(auth.role);
    let mut items = Vec::with_capacity(ids.len());
    for expense_id in ids {
        if let Some(row) = detail_rows.get(&expense_id)
            && row_matches_scope(row, scope)
        {
            items.push(expense_item_from_row(row, scope, expense_id, reads_limit));
        }
    }
    Json(json!({ "items": items })).into_response()
}

pub(super) async fn download_receipt<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> Response {
    download_receipt_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        expense_id,
        deps,
    )
    .await
}

pub(super) async fn download_task_receipt<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> Response {
    download_receipt_for_scope(state, auth, ExpenseScope::Task(task_id), expense_id, deps).await
}

pub(super) async fn download_receipt_for_scope<D: ConciergeExpensesDeps>(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    deps: D,
) -> Response {
    let context = match load_financial_context(&state, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_scope(&auth, scope, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let row = match sqlx::query(
        r#"SELECT document.id, document.storage_key, document.mime_type,
                  document.original_filename, document.auto_name
           FROM concierge_expense_submissions submission
           JOIN documents document ON document.id = submission.receipt_document_id
           WHERE submission.id = $3
             AND (($1::uuid IS NOT NULL AND submission.concierge_service_id = $1)
               OR ($2::uuid IS NOT NULL AND submission.task_id = $2))"#,
    )
    .bind(scope.service_id())
    .bind(scope.task_id())
    .bind(expense_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Receipt not found"),
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "load concierge receipt");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load receipt");
        }
    };
    let document_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
    let storage_key = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default();
    let Some(storage_key) = storage_key else {
        return err(StatusCode::NOT_FOUND, "Receipt file is not stored");
    };
    let mime_type = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let auto_name = row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "receipt".to_string());
    let filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default()
        .unwrap_or_else(|| auto_name.clone());
    let data = match deps
        .read_document_storage_bytes(
            document_id,
            storage_key.as_str(),
            Some(mime_type.as_str()),
            Some(filename.as_str()),
            Some(auto_name.as_str()),
        )
        .await
    {
        Ok(value) => value,
        Err(_) => {
            return deps.coded_err(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "Receipt file not found on disk",
            );
        }
    };
    let disposition = content_disposition::attachment(&filename);
    (
        [
            (header::CONTENT_TYPE, mime_type),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, "private, no-store".to_string()),
        ],
        data,
    )
        .into_response()
}

/// «Мои расходы»: every receipt the concierge himself submitted, with what
/// he still has to get back.
///
/// Rules:
/// - Only the rows he submitted (`submitted_by`), whatever task they are on
///   today, and only what he typed himself plus the review status: no
///   receivable, liability or settlement amounts.
/// - An own-pocket receipt approved since 2026-12-22 is booked against the
///   concierge clearing account and is reimbursed once it is in a payout in
///   force (`concierge_expense_payouts`); the rule below is the older one and
///   still holds for receipts booked straight on a real account.
/// - An own-pocket receipt (`paid_by_submitter`, booked as `paid_by =
///   'agency'`) is reimbursed when it is posted and the provider payments on
///   its supplier invoice still cover the gross amount. Posting such a
///   receipt writes that payment (`post_expense_for_scope`: the
///   `external_invoice_provider_payment_transactions` row of type 'payment'
///   named by the review event); the payment journal can take it back later
///   without reversing the receipt, so the net of payments and reversals is
///   read, the way `reverse_expense_for_scope` reads it.
/// - Totals count own-pocket receipts that are pending or posted: `spent_own`
///   = `reimbursed` + `outstanding`. A rejected or reversed receipt is in
///   none of the three: GMED declined it, nothing is owed on it.
pub(super) async fn list_my_expenses(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if auth.role != Role::Concierge {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let rows = match sqlx::query(
        // The money stays his own record; the task and the patient are named
        // only while the work is still his.
        r#"SELECT submission.id,
                  CASE WHEN task.assigned_to = $1 OR service.assigned_concierge_id = $1
                       THEN submission.task_id END AS task_id,
                  CASE WHEN task.assigned_to = $1 OR service.assigned_concierge_id = $1
                       THEN COALESCE(task.title, service.title, '') ELSE '' END AS task_title,
                  CASE WHEN task.assigned_to = $1 OR service.assigned_concierge_id = $1
                       THEN trim(concat_ws(' ', patient.first_name, patient.last_name))
                       ELSE '' END AS patient_name,
                  CASE WHEN task.assigned_to = $1 OR service.assigned_concierge_id = $1
                       THEN submission.patient_id END AS own_patient_id,
                  CASE WHEN task.assigned_to = $1 OR service.assigned_concierge_id = $1
                       THEN COALESCE(
                           posted_invoice.order_id, submission.order_id,
                           -- the same chain the expense form maps an order by
                           linked_service.order_id, service_appointment.order_id,
                           task.order_id, task_appointment.order_id
                       )
                       END AS order_id,
                  submission.vendor_name, submission.expense_date,
                  submission.amount_gross,
                  UPPER(submission.currency) AS currency,
                  submission.paid_by, submission.paid_by_submitter,
                  submission.from_advance,
                  (SELECT account.name FROM company_financial_accounts account
                   WHERE account.id = submission.paid_account_id) AS paid_account_name,
                  submission.created_at,
                  CASE WHEN reversal.id IS NOT NULL THEN 'reversed'
                       ELSE COALESCE(initial.action, 'pending_review')
                  END AS status,
                  -- Reimbursed: the receipt is in a payout in force. A receipt
                  -- approved before payouts existed was booked straight on a
                  -- real account and stays reimbursed by that payment.
                  COALESCE(
                      submission.paid_by_submitter
                      AND NOT submission.from_advance
                      AND initial.action = 'posted'
                      AND reversal.id IS NULL
                      AND paid.net_paid >= submission.amount_gross
                      AND (payout.id IS NOT NULL OR NOT paid.on_clearing),
                      false
                  ) AS reimbursed,
                  COALESCE(payout.paid_on, paid.last_paid_on) AS last_paid_on,
                  -- Who bears the cost, once Billing has settled it: a word,
                  -- never an amount.
                  CASE
                      WHEN posted_invoice.id IS NULL OR submission.paid_by = 'patient' THEN NULL
                      WHEN posted_invoice.invoice_scope = 'company' THEN 'agency'
                      WHEN receivable.order_service_billed THEN 'patient'
                      WHEN receivable.remaining_receivable_gross > 0 THEN 'open'
                      WHEN receivable.allocated_receivable_gross > 0 THEN 'patient'
                      WHEN receivable.waived_receivable_gross > 0 THEN 'agency'
                  END AS billing_outcome
           FROM concierge_expense_submissions submission
           LEFT JOIN tasks task ON task.id = submission.task_id
           LEFT JOIN concierge_services service ON service.id = submission.concierge_service_id
           LEFT JOIN concierge_services linked_service
             ON linked_service.id = COALESCE(submission.concierge_service_id, task.concierge_service_id)
           LEFT JOIN appointments service_appointment
             ON service_appointment.id = linked_service.appointment_id
           LEFT JOIN appointments task_appointment
             ON task_appointment.id = task.appointment_id
           LEFT JOIN patients patient ON patient.id = submission.patient_id
           LEFT JOIN LATERAL (
               SELECT event.id, event.action, event.external_invoice_id
               FROM concierge_expense_review_events event
               WHERE event.expense_id = submission.id
                 AND event.action IN ('posted', 'rejected')
               ORDER BY event.created_at DESC, event.id DESC
               LIMIT 1
           ) initial ON true
           LEFT JOIN LATERAL (
               SELECT event.id
               FROM concierge_expense_review_events event
               WHERE event.reverses_event_id = initial.id
                 AND event.action = 'reversed'
               ORDER BY event.created_at DESC, event.id DESC
               LIMIT 1
           ) reversal ON true
           LEFT JOIN external_invoices posted_invoice
             ON posted_invoice.id = initial.external_invoice_id
            AND reversal.id IS NULL
           LEFT JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = posted_invoice.id
           LEFT JOIN LATERAL (
               SELECT COALESCE(SUM(
                          CASE WHEN payment.transaction_type = 'payment'
                               THEN payment.amount_gross
                               ELSE -payment.amount_gross
                          END
                      ), 0) AS net_paid,
                      MAX(payment.paid_on) FILTER (
                          WHERE payment.transaction_type = 'payment'
                      ) AS last_paid_on,
                      COALESCE(SUM(
                          CASE WHEN payment.transaction_type = 'payment'
                               THEN payment.amount_gross ELSE -payment.amount_gross END
                      ) FILTER (
                          WHERE is_concierge_clearing_account(payment.financial_account_id)
                      ), 0) > 0 AS on_clearing
               FROM external_invoice_provider_payment_transactions payment
               WHERE payment.external_invoice_id = initial.external_invoice_id
           ) paid ON true
           LEFT JOIN concierge_expense_payouts payout
             ON payout.id = concierge_expense_active_payout(submission.id)
           WHERE submission.submitted_by = $1
             AND NOT EXISTS (
                  SELECT 1 FROM concierge_expense_submissions correction
                  WHERE correction.replaces_submission_id = submission.id
              )
           ORDER BY submission.expense_date DESC, submission.created_at DESC, submission.id DESC"#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, "list own concierge expenses");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list expenses");
        }
    };

    // currency -> (spent_own, reimbursed)
    let mut totals: std::collections::BTreeMap<String, (Decimal, Decimal)> =
        std::collections::BTreeMap::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let amount_gross = row
            .try_get::<Decimal, _>("amount_gross")
            .unwrap_or(Decimal::ZERO);
        let currency = row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string());
        let status = row
            .try_get::<String, _>("status")
            .unwrap_or_else(|_| "pending_review".to_string());
        let paid_by_submitter = row.try_get::<bool, _>("paid_by_submitter").unwrap_or(false);
        let reimbursed = row.try_get::<bool, _>("reimbursed").unwrap_or(false);
        let from_advance = row.try_get::<bool, _>("from_advance").unwrap_or(false);
        // Money of the advance is not his own: it has its own balance below.
        if paid_by_submitter && !from_advance && (status == "pending_review" || status == "posted")
        {
            let entry = totals
                .entry(currency.clone())
                .or_insert((Decimal::ZERO, Decimal::ZERO));
            entry.0 += amount_gross;
            if reimbursed {
                entry.1 += amount_gross;
            }
        }
        let reimbursed_on = if reimbursed {
            row.try_get::<Option<NaiveDate>, _>("last_paid_on")
                .unwrap_or_default()
        } else {
            None
        };
        items.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "task_id": row.try_get::<Option<Uuid>, _>("task_id").unwrap_or_default(),
            "task_title": row.try_get::<String, _>("task_title").unwrap_or_default(),
            "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default().unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "patient_id": row.try_get::<Option<Uuid>, _>("own_patient_id").unwrap_or_default(),
            "vendor": row.try_get::<String, _>("vendor_name").unwrap_or_default(),
            "expense_date": row.try_get::<NaiveDate, _>("expense_date").ok(),
            "amount_gross": own_expense_money(amount_gross),
            "currency": currency,
            "paid_by": row.try_get::<String, _>("paid_by").unwrap_or_else(|_| "unpaid".to_string()),
            "paid_by_submitter": paid_by_submitter,
            "from_advance": from_advance,
            "paid_account_name": row.try_get::<Option<String>, _>("paid_account_name").unwrap_or_default(),
            "status": status,
            "reimbursed": reimbursed,
            "reimbursed_on": reimbursed_on,
            "billing_outcome": row.try_get::<Option<String>, _>("billing_outcome").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").ok(),
        }));
    }
    let totals: Vec<Value> = totals
        .into_iter()
        .map(|(currency, (spent_own, reimbursed))| {
            json!({
                "currency": currency,
                "spent_own": own_expense_money(spent_own),
                "reimbursed": own_expense_money(reimbursed),
                "outstanding": own_expense_money(spent_own - reimbursed),
            })
        })
        .collect();

    let (advances, advance_moves) = match own_advances(&state, auth.user_id).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, "list own concierge advances");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list expenses");
        }
    };
    let cards = match own_cards(&state, auth.user_id).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, "list own company cards");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list expenses");
        }
    };
    Json(json!({
        "cards": cards,
        "items": items,
        "totals": totals,
        "advances": advances,
        "advance_moves": advance_moves,
    }))
    .into_response()
}

/// Always two decimals, a zero total included.
fn own_expense_money(value: Decimal) -> String {
    format!("{:.2}", value.round_cents())
}
