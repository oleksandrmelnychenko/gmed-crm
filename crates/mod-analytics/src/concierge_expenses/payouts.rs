//! Reimbursement of receipts a concierge paid out of his own pocket.
//!
//! The approval books such a receipt against the concierge clearing account
//! (what GMED owes its concierges). A payout is one internal transfer from a
//! real account to that clearing account for several receipts of one
//! concierge, kept with the list of receipts it covers. It is undone by a
//! mirrored transfer; nothing is edited or deleted.

use super::*;

const NEGATIVE_BALANCE_CONFIRMATION_REQUIRED: &str =
    "account_negative_balance_confirmation_required";

/// Posted, not reversed, booked on the clearing account and in no payout in
/// force: the receipts GMED still owes a concierge.
const OPEN_RECEIPTS_SQL: &str = r#"
    SELECT submission.id, submission.submitted_by, submission.vendor_name,
           submission.expense_date, submission.amount_gross, submission.currency,
           submitter.name AS concierge_name,
           trim(concat_ws(' ', patient.first_name, patient.last_name)) AS patient_name,
           order_row.order_number
    FROM concierge_expense_submissions submission
    JOIN users submitter ON submitter.id = submission.submitted_by
    JOIN concierge_expense_review_events posted
      ON posted.expense_id = submission.id AND posted.action = 'posted'
    JOIN external_invoices external ON external.id = posted.external_invoice_id
    LEFT JOIN patients patient ON patient.id = submission.patient_id
    LEFT JOIN orders order_row ON order_row.id = external.order_id
    WHERE submission.paid_by_submitter
      AND NOT submission.from_advance
      AND NOT EXISTS (
          SELECT 1 FROM concierge_expense_review_events reversal
          WHERE reversal.reverses_event_id = posted.id AND reversal.action = 'reversed'
      )
      AND concierge_expense_active_payout(submission.id) IS NULL
      AND (
          SELECT COALESCE(SUM(CASE WHEN payment.transaction_type = 'payment'
                                   THEN payment.amount_gross ELSE -payment.amount_gross END), 0)
          FROM external_invoice_provider_payment_transactions payment
          WHERE payment.external_invoice_id = external.id
            AND is_concierge_clearing_account(payment.financial_account_id)
      ) >= submission.amount_gross
"#;

#[derive(Deserialize)]
pub(super) struct CreatePayoutRequest {
    request_id: Uuid,
    concierge_user_id: Uuid,
    expense_ids: Vec<Uuid>,
    source_account_id: Uuid,
    paid_on: NaiveDate,
    reference: Option<String>,
    note: Option<String>,
    #[serde(default)]
    confirm_negative_balance: bool,
}

#[derive(Deserialize)]
pub(super) struct ReversePayoutRequest {
    request_id: Uuid,
    effective_on: NaiveDate,
    reason: String,
}

/// Tells the concierge about his money: a payout or an advance, or either
/// taken back.
#[allow(clippy::too_many_arguments)]
pub(super) async fn notify_concierge(
    transaction: &mut Transaction<'_, Postgres>,
    entity_type: &str,
    payout_id: Uuid,
    concierge_user_id: Uuid,
    actor_user_id: Uuid,
    kind: &str,
    title: &str,
    body: Value,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id
           )
           SELECT target_user.id, $3, $4, $5, $7, $1
           FROM users target_user
           WHERE target_user.id = $2
             AND target_user.id <> $6
             AND target_user.is_active = true
           RETURNING id"#,
    )
    .bind(payout_id)
    .bind(concierge_user_id)
    .bind(kind)
    .bind(title)
    .bind(body.to_string())
    .bind(actor_user_id)
    .bind(entity_type)
    .fetch_optional(&mut **transaction)
    .await
}

pub(super) async fn publish_concierge_notice(
    state: &AppState,
    entity_type: &str,
    concierge_user_id: Uuid,
    notification_id: Option<Uuid>,
    payout_id: Uuid,
) {
    if let Some(notification_id) = notification_id {
        realtime::publish_notification_event(
            state,
            concierge_user_id,
            "notification.created",
            Some(notification_id),
            json!({ "entity_type": entity_type, "entity_id": payout_id }),
        )
        .await;
    }
}

fn failed(message: &str) -> Response {
    err(StatusCode::INTERNAL_SERVER_ERROR, message)
}

fn receipt_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "expense_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "vendor_name": row.try_get::<String, _>("vendor_name").unwrap_or_default(),
        "expense_date": row.try_get::<NaiveDate, _>("expense_date").ok(),
        "amount_gross": gmed_shared::money::cents_string(
            row.try_get::<Decimal, _>("amount_gross").unwrap_or_default(),
        ),
        "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
    })
}

/// What is still owed, grouped by concierge and currency, and the payouts made.
pub(super) async fn list_expense_payouts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if let Err(response) = require_finance_read(&auth) {
        return response;
    }
    let open_rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{OPEN_RECEIPTS_SQL} ORDER BY lower(submitter.name), submission.submitted_by, \
         submission.currency, submission.expense_date, submission.id"
    )))
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "load open concierge receipts");
            return failed("Failed to load payouts");
        }
    };
    struct OpenGroup {
        user_id: Uuid,
        name: String,
        currency: String,
        total: Decimal,
        items: Vec<Value>,
    }
    let mut groups: Vec<OpenGroup> = Vec::new();
    for row in &open_rows {
        let user_id = row.try_get::<Uuid, _>("submitted_by").unwrap_or_default();
        let currency = row.try_get::<String, _>("currency").unwrap_or_default();
        let same = groups
            .last()
            .is_some_and(|group| group.user_id == user_id && group.currency == currency);
        if !same {
            groups.push(OpenGroup {
                user_id,
                name: row
                    .try_get::<String, _>("concierge_name")
                    .unwrap_or_default(),
                currency,
                total: Decimal::ZERO,
                items: Vec::new(),
            });
        }
        if let Some(group) = groups.last_mut() {
            group.total += row
                .try_get::<Decimal, _>("amount_gross")
                .unwrap_or_default();
            group.items.push(receipt_json(row));
        }
    }
    let open: Vec<Value> = groups
        .into_iter()
        .map(|group| {
            json!({
                "concierge_user_id": group.user_id,
                "concierge_name": group.name,
                "currency": group.currency,
                "total": gmed_shared::money::cents_string(group.total),
                "items": group.items,
            })
        })
        .collect();

    let payout_rows = match sqlx::query(
        r#"SELECT payout.id, payout.concierge_user_id, concierge.name AS concierge_name,
                  payout.amount, payout.currency, payout.paid_on, payout.reference,
                  payout.note, payout.source_account_id, account.name AS source_account_name,
                  payout.created_at, creator.name AS created_by_name,
                  reversal.effective_on AS reversed_on, reversal.reason AS reversal_reason,
                  reverser.name AS reversed_by_name
           FROM concierge_expense_payouts payout
           JOIN users concierge ON concierge.id = payout.concierge_user_id
           JOIN users creator ON creator.id = payout.created_by
           JOIN company_financial_accounts account ON account.id = payout.source_account_id
           LEFT JOIN concierge_expense_payout_reversals reversal ON reversal.payout_id = payout.id
           LEFT JOIN users reverser ON reverser.id = reversal.created_by
           ORDER BY payout.paid_on DESC, payout.created_at DESC
           LIMIT 200"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "load concierge payouts");
            return failed("Failed to load payouts");
        }
    };
    let payout_ids: Vec<Uuid> = payout_rows
        .iter()
        .map(|row| row.try_get::<Uuid, _>("id").unwrap_or_default())
        .collect();
    let item_rows = match sqlx::query(
        r#"SELECT item.payout_id, submission.id, submission.vendor_name,
                  submission.expense_date, item.amount_gross,
                  trim(concat_ws(' ', patient.first_name, patient.last_name)) AS patient_name,
                  order_row.order_number
           FROM concierge_expense_payout_items item
           JOIN concierge_expense_submissions submission ON submission.id = item.expense_id
           LEFT JOIN patients patient ON patient.id = submission.patient_id
           LEFT JOIN orders order_row ON order_row.id = submission.order_id
           WHERE item.payout_id = ANY($1)
           ORDER BY submission.expense_date, submission.id"#,
    )
    .bind(&payout_ids)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "load concierge payout items");
            return failed("Failed to load payouts");
        }
    };
    let mut items_by_payout: std::collections::HashMap<Uuid, Vec<Value>> =
        std::collections::HashMap::new();
    for row in &item_rows {
        items_by_payout
            .entry(row.try_get::<Uuid, _>("payout_id").unwrap_or_default())
            .or_default()
            .push(receipt_json(row));
    }
    let payouts: Vec<Value> = payout_rows
        .iter()
        .map(|row| {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let reversed_on = row
                .try_get::<Option<NaiveDate>, _>("reversed_on")
                .unwrap_or_default();
            json!({
                "id": id,
                "concierge_user_id": row.try_get::<Uuid, _>("concierge_user_id").unwrap_or_default(),
                "concierge_name": row.try_get::<String, _>("concierge_name").unwrap_or_default(),
                "amount": gmed_shared::money::cents_string(
                    row.try_get::<Decimal, _>("amount").unwrap_or_default(),
                ),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                "paid_on": row.try_get::<NaiveDate, _>("paid_on").ok(),
                "reference": row.try_get::<Option<String>, _>("reference").unwrap_or_default(),
                "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
                "source_account_id": row.try_get::<Uuid, _>("source_account_id").unwrap_or_default(),
                "source_account_name": row.try_get::<String, _>("source_account_name").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").ok(),
                "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
                "reversal": reversed_on.map(|date| json!({
                    "effective_on": date,
                    "reason": row.try_get::<Option<String>, _>("reversal_reason").unwrap_or_default(),
                    "created_by_name": row.try_get::<Option<String>, _>("reversed_by_name").unwrap_or_default(),
                })),
                "items": items_by_payout.remove(&id).unwrap_or_default(),
            })
        })
        .collect();
    Json(json!({
        "open": open,
        "payouts": payouts,
        "can_pay": require_finance(&auth).is_ok(),
    }))
    .into_response()
}

pub(super) async fn create_expense_payout(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Result<Json<CreatePayoutRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let mut expense_ids = body.expense_ids.clone();
    expense_ids.sort();
    expense_ids.dedup();
    if expense_ids.is_empty() || expense_ids.len() > 200 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose between 1 and 200 receipts",
        );
    }
    if body.paid_on > app_time::today() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "paid_on cannot be in the future",
        );
    }
    let reference = clean_text(body.reference.clone(), 120);
    let note = clean_text(body.note.clone(), 2000);

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge payout");
            return failed("Failed to record payout");
        }
    };
    // Repeats of one request wait for each other, so the later one reads the
    // payout the first recorded instead of finding its receipts taken.
    if let Err(error) = sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(body.request_id)
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, "lock concierge payout request");
        return failed("Failed to record payout");
    }
    match sqlx::query(
        r#"SELECT payout.id, payout.concierge_user_id, payout.source_account_id, payout.paid_on,
                  ARRAY(
                      SELECT item.expense_id FROM concierge_expense_payout_items item
                      WHERE item.payout_id = payout.id ORDER BY item.expense_id
                  ) AS expense_ids
           FROM concierge_expense_payouts payout WHERE payout.request_id = $1"#,
    )
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => {
            let same = row.try_get::<Uuid, _>("concierge_user_id").ok()
                == Some(body.concierge_user_id)
                && row.try_get::<Uuid, _>("source_account_id").ok() == Some(body.source_account_id)
                && row.try_get::<NaiveDate, _>("paid_on").ok() == Some(body.paid_on)
                && row.try_get::<Vec<Uuid>, _>("expense_ids").ok().as_ref() == Some(&expense_ids);
            if !same {
                return err(
                    StatusCode::CONFLICT,
                    "request_id was already used with different payout data",
                );
            }
            return Json(json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "idempotent_replay": true,
            }))
            .into_response();
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(error = %error, "check concierge payout replay");
            return failed("Failed to record payout");
        }
    }

    // Receipts first, accounts second: the same order the approval takes them.
    if let Err(error) = sqlx::query(
        "SELECT id FROM concierge_expense_submissions WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&expense_ids)
    .fetch_all(&mut *transaction)
    .await
    {
        tracing::error!(error = %error, "lock concierge payout receipts");
        return failed("Failed to record payout");
    }
    let receipts = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{OPEN_RECEIPTS_SQL} AND submission.id = ANY($1) ORDER BY submission.id"
    )))
    .bind(&expense_ids)
    .fetch_all(&mut *transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "load concierge payout receipts");
            return failed("Failed to record payout");
        }
    };
    if receipts.len() != expense_ids.len() {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "Some receipts are not open for a payout any more",
                "code": "concierge_payout_receipts_changed",
            })),
        )
            .into_response();
    }
    let mut amount = Decimal::ZERO;
    let mut currency: Option<String> = None;
    let mut latest_expense_on: Option<NaiveDate> = None;
    for row in &receipts {
        if row.try_get::<Uuid, _>("submitted_by").ok() != Some(body.concierge_user_id) {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "All receipts of a payout belong to one concierge",
            );
        }
        let row_currency = row.try_get::<String, _>("currency").unwrap_or_default();
        if currency
            .as_ref()
            .is_some_and(|value| value != &row_currency)
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "All receipts of a payout use one currency",
            );
        }
        currency = Some(row_currency);
        amount += row
            .try_get::<Decimal, _>("amount_gross")
            .unwrap_or_default();
        let expense_on = row.try_get::<NaiveDate, _>("expense_date").ok();
        if expense_on > latest_expense_on {
            latest_expense_on = expense_on;
        }
    }
    let currency = currency.unwrap_or_default();
    if latest_expense_on.is_some_and(|value| body.paid_on < value) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "paid_on cannot precede a receipt of the payout",
        );
    }

    let clearing_account_id =
        match sqlx::query_scalar::<_, Uuid>("SELECT concierge_expense_clearing_account($1, $2)")
            .bind(&currency)
            .bind(auth.user_id)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, "resolve concierge clearing account");
                return failed("Failed to record payout");
            }
        };
    let mut lock_ids = vec![body.source_account_id, clearing_account_id];
    lock_ids.sort();
    let accounts = match sqlx::query(
        r#"SELECT id, currency, is_active, opening_balance_on, account_type,
                  is_concierge_clearing
           FROM company_financial_accounts
           WHERE id = ANY($1)
           ORDER BY id
           FOR UPDATE"#,
    )
    .bind(&lock_ids)
    .fetch_all(&mut *transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "lock concierge payout accounts");
            return failed("Failed to record payout");
        }
    };
    let Some(source) = accounts
        .iter()
        .find(|row| row.try_get::<Uuid, _>("id").ok() == Some(body.source_account_id))
    else {
        return err(StatusCode::NOT_FOUND, "Financial account not found");
    };
    if source
        .try_get::<bool, _>("is_concierge_clearing")
        .unwrap_or(true)
        || !source.try_get::<bool, _>("is_active").unwrap_or(false)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The payout needs an active company account",
        );
    }
    if source.try_get::<String, _>("currency").unwrap_or_default() != currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The account currency differs from the receipts",
        );
    }
    if source
        .try_get::<NaiveDate, _>("opening_balance_on")
        .is_ok_and(|value| body.paid_on < value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "paid_on cannot precede the account opening date",
        );
    }
    let balance =
        match company_financial_accounts::account_balance(&mut transaction, body.source_account_id)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, "load concierge payout source balance");
                return failed("Failed to record payout");
            }
        };
    if balance - amount < Decimal::ZERO {
        if source
            .try_get::<String, _>("account_type")
            .unwrap_or_default()
            == "cash"
        {
            return company_financial_accounts::cash_account_insufficient_balance(balance);
        }
        if !body.confirm_negative_balance {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": NEGATIVE_BALANCE_CONFIRMATION_REQUIRED,
                    "message": "The payout takes the account below zero; confirm to record it",
                    "confirm_field": "confirm_negative_balance",
                    "available_balance": gmed_shared::money::cents_string(balance),
                    "balance_after": gmed_shared::money::cents_string(balance - amount),
                })),
            )
                .into_response();
        }
    }

    if let Err(error) = sqlx::query("SELECT set_config('gmed.concierge_payout', 'on', true)")
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, "mark concierge payout transaction");
        return failed("Failed to record payout");
    }
    let transfer_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO company_financial_account_transfers (
               transaction_type, request_id, source_account_id, target_account_id,
               amount, currency, effective_on, reference, note, created_by
           ) VALUES ('transfer', $1, $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(body.source_account_id)
    .bind(clearing_account_id)
    .bind(amount)
    .bind(&currency)
    .bind(body.paid_on)
    .bind(reference.as_deref())
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(error = %error, "insert concierge payout transfer");
            return err(StatusCode::UNPROCESSABLE_ENTITY, "The payout was rejected");
        }
    };
    let payout_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_expense_payouts (
               request_id, concierge_user_id, source_account_id, clearing_account_id,
               transfer_id, amount, currency, paid_on, reference, note, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(body.concierge_user_id)
    .bind(body.source_account_id)
    .bind(clearing_account_id)
    .bind(transfer_id)
    .bind(amount)
    .bind(&currency)
    .bind(body.paid_on)
    .bind(reference.as_deref())
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "insert concierge payout");
            return failed("Failed to record payout");
        }
    };
    for row in &receipts {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_expense_payout_items (payout_id, expense_id, amount_gross)
               VALUES ($1, $2, $3)"#,
        )
        .bind(payout_id)
        .bind(row.try_get::<Uuid, _>("id").unwrap_or_default())
        .bind(
            row.try_get::<Decimal, _>("amount_gross")
                .unwrap_or_default(),
        )
        .execute(&mut *transaction)
        .await
        {
            tracing::warn!(error = %error, payout_id = %payout_id, "insert concierge payout item");
            return err(
                StatusCode::CONFLICT,
                "Some receipts are not open for a payout any more",
            );
        }
    }
    let notification_id = match notify_concierge(
        &mut transaction,
        "concierge_expense_payout",
        payout_id,
        body.concierge_user_id,
        auth.user_id,
        "concierge_payout_created",
        "Concierge reimbursement paid",
        json!({
            "amount_gross": gmed_shared::money::cents_string(amount),
            "currency": currency,
            "receipts": receipts.len(),
        }),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, payout_id = %payout_id, "notify concierge of payout");
            return failed("Failed to record payout");
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "concierge_expense.payout.create".to_string(),
            Some(auth.user_id),
            "concierge_expense_payout",
            Some(payout_id),
            json!({
                "concierge_user_id": body.concierge_user_id,
                "source_account_id": body.source_account_id,
                "transfer_id": transfer_id,
                "amount": amount.to_string(),
                "currency": currency,
                "paid_on": body.paid_on,
                "expense_ids": expense_ids,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, payout_id = %payout_id, "audit concierge payout");
        return failed("Failed to record payout");
    }
    if let Err(error) = transaction.commit().await {
        if let Some(response) =
            company_financial_accounts::cash_account_insufficient_balance_response(&error)
        {
            return response;
        }
        tracing::error!(error = %error, payout_id = %payout_id, "commit concierge payout");
        return failed("Failed to record payout");
    }
    realtime::publish_company_finance_event(
        &state,
        Some(auth.user_id),
        "concierge_expense.payout_created",
        "concierge_expense_payout",
        payout_id,
        json!({}),
    )
    .await;
    publish_concierge_notice(
        &state,
        "concierge_expense_payout",
        body.concierge_user_id,
        notification_id,
        payout_id,
    )
    .await;
    (
        StatusCode::CREATED,
        Json(json!({ "id": payout_id, "idempotent_replay": false })),
    )
        .into_response()
}

pub(super) async fn reverse_expense_payout(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(payout_id): Path<Uuid>,
    body: Result<Json<ReversePayoutRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let Some(reason) = clean_text(Some(body.reason.clone()), 120) else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "A reason is required");
    };
    if body.effective_on > app_time::today() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "effective_on cannot be in the future",
        );
    }
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge payout reversal");
            return failed("Failed to reverse payout");
        }
    };
    let payout = match sqlx::query(
        r#"SELECT transfer_id, source_account_id, clearing_account_id, amount, currency, paid_on,
                  concierge_user_id
           FROM concierge_expense_payouts WHERE id = $1 FOR SHARE"#,
    )
    .bind(payout_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Payout not found"),
        Err(error) => {
            tracing::error!(error = %error, payout_id = %payout_id, "lock concierge payout");
            return failed("Failed to reverse payout");
        }
    };
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT request_id FROM concierge_expense_payout_reversals WHERE payout_id = $1",
    )
    .bind(payout_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(request_id)) if request_id == body.request_id => {
            return Json(json!({ "id": payout_id, "idempotent_replay": true })).into_response();
        }
        Ok(Some(_)) => return err(StatusCode::CONFLICT, "Payout was already reversed"),
        Ok(None) => {}
        Err(error) => {
            tracing::error!(error = %error, payout_id = %payout_id, "check concierge payout reversal");
            return failed("Failed to reverse payout");
        }
    }
    let paid_on = payout
        .try_get::<NaiveDate, _>("paid_on")
        .unwrap_or(body.effective_on);
    if body.effective_on < paid_on {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "effective_on cannot precede the payout",
        );
    }
    let source_account_id = payout
        .try_get::<Uuid, _>("source_account_id")
        .unwrap_or_default();
    let clearing_account_id = payout
        .try_get::<Uuid, _>("clearing_account_id")
        .unwrap_or_default();
    let amount = payout.try_get::<Decimal, _>("amount").unwrap_or_default();
    let currency = payout.try_get::<String, _>("currency").unwrap_or_default();
    let original_transfer_id = payout.try_get::<Uuid, _>("transfer_id").unwrap_or_default();

    if let Err(error) = sqlx::query("SELECT set_config('gmed.concierge_payout', 'on', true)")
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, "mark concierge payout reversal transaction");
        return failed("Failed to reverse payout");
    }
    let transfer_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO company_financial_account_transfers (
               transaction_type, request_id, reverses_transfer_id, source_account_id,
               target_account_id, amount, currency, effective_on, reference, created_by
           ) VALUES ('reversal', $1, $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(original_transfer_id)
    .bind(clearing_account_id)
    .bind(source_account_id)
    .bind(amount)
    .bind(&currency)
    .bind(body.effective_on)
    .bind(&reason)
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(error = %error, payout_id = %payout_id, "insert concierge payout reversal transfer");
            return err(StatusCode::CONFLICT, "The payout cannot be reversed");
        }
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_expense_payout_reversals (
               payout_id, request_id, transfer_id, effective_on, reason, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6)"#,
    )
    .bind(payout_id)
    .bind(body.request_id)
    .bind(transfer_id)
    .bind(body.effective_on)
    .bind(&reason)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, payout_id = %payout_id, "insert concierge payout reversal");
        return err(StatusCode::CONFLICT, "Payout was already reversed");
    }
    let concierge_user_id = payout
        .try_get::<Uuid, _>("concierge_user_id")
        .unwrap_or_default();
    let notification_id = match notify_concierge(
        &mut transaction,
        "concierge_expense_payout",
        payout_id,
        concierge_user_id,
        auth.user_id,
        "concierge_payout_reversed",
        "Concierge reimbursement reversed",
        json!({
            "amount_gross": gmed_shared::money::cents_string(amount),
            "currency": currency,
        }),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, payout_id = %payout_id, "notify concierge of payout reversal");
            return failed("Failed to reverse payout");
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "concierge_expense.payout.reverse".to_string(),
            Some(auth.user_id),
            "concierge_expense_payout",
            Some(payout_id),
            json!({
                "transfer_id": transfer_id,
                "amount": amount.to_string(),
                "currency": currency,
                "effective_on": body.effective_on,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, payout_id = %payout_id, "audit concierge payout reversal");
        return failed("Failed to reverse payout");
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, payout_id = %payout_id, "commit concierge payout reversal");
        return failed("Failed to reverse payout");
    }
    realtime::publish_company_finance_event(
        &state,
        Some(auth.user_id),
        "concierge_expense.payout_reversed",
        "concierge_expense_payout",
        payout_id,
        json!({}),
    )
    .await;
    publish_concierge_notice(
        &state,
        "concierge_expense_payout",
        concierge_user_id,
        notification_id,
        payout_id,
    )
    .await;
    Json(json!({ "id": payout_id, "idempotent_replay": false })).into_response()
}
