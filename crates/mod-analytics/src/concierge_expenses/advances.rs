//! Money a concierge gets before he buys anything, and what he hands back.
//!
//! Both are one internal transfer between a real account and the concierge
//! clearing account. An approved receipt paid from the advance is booked on
//! the same clearing account, so what he still holds is given - handed back -
//! approved (`concierge_advance_balances`). Below zero GMED owes him the
//! difference; the next advance settles it.

use super::payouts::{notify_concierge, publish_concierge_notice};
use super::*;

const ENTITY: &str = "concierge_advance";

#[derive(Deserialize)]
pub(super) struct CreateAdvanceRequest {
    request_id: Uuid,
    kind: String,
    concierge_user_id: Uuid,
    account_id: Uuid,
    amount: String,
    effective_on: NaiveDate,
    note: Option<String>,
    #[serde(default)]
    confirm_negative_balance: bool,
}

#[derive(Deserialize)]
pub(super) struct ReverseAdvanceRequest {
    request_id: Uuid,
    effective_on: NaiveDate,
    reason: String,
}

fn failed(error: &sqlx::Error, step: &str) -> Response {
    tracing::error!(error = %error, step, "concierge advance");
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to process the advance",
    )
}

fn money(row: &sqlx::postgres::PgRow, column: &str) -> String {
    format!(
        "{:.2}",
        row.try_get::<Decimal, _>(column)
            .unwrap_or_default()
            .round_cents()
    )
}

fn balance_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
        "issued": money(row, "issued"),
        "returned": money(row, "returned"),
        "spent": money(row, "spent"),
        "pending": money(row, "pending"),
        "balance": money(row, "balance"),
    })
}

/// The advances of one concierge as he sees them himself: what he holds per
/// currency and every handover, without the company account it came from.
pub(super) async fn own_advances(
    state: &AppState,
    user_id: Uuid,
) -> Result<(Vec<Value>, Vec<Value>), sqlx::Error> {
    let balances = sqlx::query(
        "SELECT * FROM concierge_advance_balances WHERE concierge_user_id = $1 ORDER BY currency",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    let moves = sqlx::query(
        r#"SELECT advance.id, advance.kind, advance.amount, advance.currency,
                  advance.effective_on, advance.note,
                  reversal.advance_id IS NOT NULL AS reversed
           FROM concierge_advances advance
           LEFT JOIN concierge_advance_reversals reversal ON reversal.advance_id = advance.id
           WHERE advance.concierge_user_id = $1
           ORDER BY advance.effective_on DESC, advance.created_at DESC
           LIMIT 100"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok((
        balances.iter().map(balance_json).collect(),
        moves
            .iter()
            .map(|row| {
                json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "kind": row.try_get::<String, _>("kind").unwrap_or_default(),
                    "amount": money(row, "amount"),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                    "effective_on": row.try_get::<NaiveDate, _>("effective_on").ok(),
                    "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
                    "reversed": row.try_get::<bool, _>("reversed").unwrap_or(false),
                })
            })
            .collect(),
    ))
}

/// The company cards this concierge carries, by name: what is on them is not
/// his to read.
pub(super) async fn own_cards(state: &AppState, user_id: Uuid) -> Result<Vec<Value>, sqlx::Error> {
    Ok(sqlx::query(
        r#"SELECT id, name, currency FROM company_financial_accounts
           WHERE holder_user_id = $1 AND account_type = 'card' AND is_active
           ORDER BY lower(name), id"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?
    .iter()
    .map(|row| {
        json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
        })
    })
    .collect())
}

pub(super) async fn list_advances(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if let Err(response) = require_finance_read(&auth) {
        return response;
    }
    let balances = match sqlx::query(
        r#"SELECT balance.*, users.name AS concierge_name
           FROM concierge_advance_balances balance
           JOIN users ON users.id = balance.concierge_user_id
           ORDER BY lower(users.name), balance.concierge_user_id, balance.currency"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(&error, "list balances"),
    };
    let concierges = match sqlx::query(
        "SELECT id, name FROM users WHERE role = 'concierge' AND is_active ORDER BY lower(name), id",
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(&error, "list concierges"),
    };
    let moves = match sqlx::query(
        r#"SELECT advance.id, advance.kind, advance.concierge_user_id,
                  concierge.name AS concierge_name, advance.amount, advance.currency,
                  advance.effective_on, advance.note, account.name AS account_name,
                  creator.name AS created_by_name,
                  reversal.effective_on AS reversed_on, reversal.reason AS reversal_reason
           FROM concierge_advances advance
           JOIN users concierge ON concierge.id = advance.concierge_user_id
           JOIN users creator ON creator.id = advance.created_by
           JOIN company_financial_accounts account ON account.id = advance.account_id
           LEFT JOIN concierge_advance_reversals reversal ON reversal.advance_id = advance.id
           ORDER BY advance.effective_on DESC, advance.created_at DESC
           LIMIT 200"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(&error, "list advances"),
    };
    let balances: Vec<Value> = balances
        .iter()
        .map(|row| {
            let mut value = balance_json(row);
            value["concierge_user_id"] = json!(
                row.try_get::<Uuid, _>("concierge_user_id")
                    .unwrap_or_default()
            );
            value["concierge_name"] = json!(
                row.try_get::<String, _>("concierge_name")
                    .unwrap_or_default()
            );
            value
        })
        .collect();
    let concierges: Vec<Value> = concierges
        .iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
            })
        })
        .collect();
    let moves: Vec<Value> = moves
        .iter()
        .map(|row| {
            let reversed_on = row
                .try_get::<Option<NaiveDate>, _>("reversed_on")
                .unwrap_or_default();
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "kind": row.try_get::<String, _>("kind").unwrap_or_default(),
                "concierge_user_id": row.try_get::<Uuid, _>("concierge_user_id").unwrap_or_default(),
                "concierge_name": row.try_get::<String, _>("concierge_name").unwrap_or_default(),
                "amount": money(row, "amount"),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                "effective_on": row.try_get::<NaiveDate, _>("effective_on").ok(),
                "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
                "account_name": row.try_get::<String, _>("account_name").unwrap_or_default(),
                "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
                "reversal": reversed_on.map(|date| json!({
                    "effective_on": date,
                    "reason": row.try_get::<Option<String>, _>("reversal_reason").unwrap_or_default(),
                })),
            })
        })
        .collect();
    Json(json!({
        "balances": balances,
        "concierges": concierges,
        "moves": moves,
        "can_manage": require_finance(&auth).is_ok(),
    }))
    .into_response()
}

/// Money leaves `account_id`: a cash box never goes below zero, a bank
/// account only after the confirmation the other company payments ask for.
async fn check_outgoing(
    transaction: &mut Transaction<'_, Postgres>,
    account_id: Uuid,
    account_type: &str,
    amount: Decimal,
    confirmed: bool,
) -> Result<(), Response> {
    let balance = company_financial_accounts::account_balance(transaction, account_id)
        .await
        .map_err(|error| failed(&error, "load account balance"))?;
    let after = balance - amount;
    if after >= Decimal::ZERO {
        return Ok(());
    }
    if account_type == "cash" {
        return Err(company_financial_accounts::cash_account_insufficient_balance(balance));
    }
    if confirmed {
        return Ok(());
    }
    Err((
        StatusCode::CONFLICT,
        Json(json!({
            "error": "account_negative_balance_confirmation_required",
            "message": "The advance takes the account below zero; confirm to record it",
            "confirm_field": "confirm_negative_balance",
            "available_balance": gmed_shared::money::cents_string(balance),
            "balance_after": gmed_shared::money::cents_string(after),
        })),
    )
        .into_response())
}

async fn commit(transaction: Transaction<'_, Postgres>) -> Result<(), Response> {
    transaction.commit().await.map_err(|error| {
        company_financial_accounts::cash_account_insufficient_balance_response(&error)
            .unwrap_or_else(|| failed(&error, "commit"))
    })
}

pub(super) async fn create_advance(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Result<Json<CreateAdvanceRequest>, JsonRejection>,
) -> Response {
    match create_advance_inner(&state, &auth, body).await {
        Ok(response) | Err(response) => response,
    }
}

async fn create_advance_inner(
    state: &AppState,
    auth: &AuthUser,
    body: Result<Json<CreateAdvanceRequest>, JsonRejection>,
) -> Result<Response, Response> {
    require_finance(auth)?;
    let body = company_financial_accounts::read_body(body)?;
    let issue = match body.kind.as_str() {
        "issue" => true,
        "return" => false,
        _ => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "kind must be issue or return",
            ));
        }
    };
    let amount = parse_money(&body.amount, "amount")?;
    if amount <= Decimal::ZERO {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "amount must be positive",
        ));
    }
    if body.effective_on > app_time::today() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "effective_on cannot be in the future",
        ));
    }
    let note = clean_text(body.note.clone(), 120);

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| failed(&error, "begin"))?;
    // Repeats of one request, and two handovers of one concierge, wait for
    // each other.
    for key in [body.request_id, body.concierge_user_id] {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
            .bind(key)
            .execute(&mut *transaction)
            .await
            .map_err(|error| failed(&error, "lock request"))?;
    }
    let replay = sqlx::query(
        r#"SELECT id, kind, concierge_user_id, account_id, amount, effective_on
           FROM concierge_advances WHERE request_id = $1"#,
    )
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| failed(&error, "check replay"))?;
    if let Some(row) = replay {
        let same = row.try_get::<String, _>("kind").ok().as_ref() == Some(&body.kind)
            && row.try_get::<Uuid, _>("concierge_user_id").ok() == Some(body.concierge_user_id)
            && row.try_get::<Uuid, _>("account_id").ok() == Some(body.account_id)
            && row.try_get::<Decimal, _>("amount").ok() == Some(amount)
            && row.try_get::<NaiveDate, _>("effective_on").ok() == Some(body.effective_on);
        if !same {
            return Err(err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            ));
        }
        return Ok(Json(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "idempotent_replay": true,
        }))
        .into_response());
    }

    // Money goes only to an active concierge; one who left can still hand
    // back what he holds.
    let known = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND role = 'concierge' AND is_active)
                  OR (NOT $2 AND EXISTS(
                      SELECT 1 FROM concierge_advances WHERE concierge_user_id = $1))"#,
    )
    .bind(body.concierge_user_id)
    .bind(issue)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| failed(&error, "load concierge"))?;
    if !known {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The advance needs an active concierge",
        ));
    }
    let account = sqlx::query(
        r#"SELECT currency, is_active, opening_balance_on, account_type, is_concierge_clearing
           FROM company_financial_accounts WHERE id = $1 FOR UPDATE"#,
    )
    .bind(body.account_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| failed(&error, "lock account"))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Financial account not found"))?;
    if account
        .try_get::<bool, _>("is_concierge_clearing")
        .unwrap_or(true)
        || !account.try_get::<bool, _>("is_active").unwrap_or(false)
        || account
            .try_get::<NaiveDate, _>("opening_balance_on")
            .is_ok_and(|opened| body.effective_on < opened)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The advance needs a company account active on that day",
        ));
    }
    let currency = account.try_get::<String, _>("currency").unwrap_or_default();
    if issue {
        check_outgoing(
            &mut transaction,
            body.account_id,
            &account
                .try_get::<String, _>("account_type")
                .unwrap_or_default(),
            amount,
            body.confirm_negative_balance,
        )
        .await?;
    } else {
        let held = sqlx::query_scalar::<_, Decimal>(
            r#"SELECT COALESCE((
                   SELECT balance FROM concierge_advance_balances
                   WHERE concierge_user_id = $1 AND currency = $2), 0)"#,
        )
        .bind(body.concierge_user_id)
        .bind(&currency)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| failed(&error, "load advance balance"))?;
        if amount > held {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": "The concierge holds less than that",
                    "code": "concierge_advance_return_exceeds_balance",
                    "available_balance": gmed_shared::money::cents_string(held),
                })),
            )
                .into_response());
        }
    }
    let clearing_id =
        sqlx::query_scalar::<_, Uuid>("SELECT concierge_expense_clearing_account($1, $2)")
            .bind(&currency)
            .bind(auth.user_id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(|error| failed(&error, "resolve clearing account"))?;
    let (source, target) = if issue {
        (body.account_id, clearing_id)
    } else {
        (clearing_id, body.account_id)
    };
    // The clearing account moves only in a transaction that says so.
    sqlx::query("SELECT set_config('gmed.concierge_payout', 'on', true)")
        .execute(&mut *transaction)
        .await
        .map_err(|error| failed(&error, "mark transaction"))?;
    let transfer_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO company_financial_account_transfers (
               transaction_type, request_id, source_account_id, target_account_id,
               amount, currency, effective_on, reference, created_by
           ) VALUES ('transfer', $1, $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(source)
    .bind(target)
    .bind(amount)
    .bind(&currency)
    .bind(body.effective_on)
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::warn!(error = %error, "insert concierge advance transfer");
        err(StatusCode::UNPROCESSABLE_ENTITY, "The advance was rejected")
    })?;
    let advance_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_advances (
               request_id, kind, concierge_user_id, account_id, clearing_account_id,
               transfer_id, amount, currency, effective_on, note, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(&body.kind)
    .bind(body.concierge_user_id)
    .bind(body.account_id)
    .bind(clearing_id)
    .bind(transfer_id)
    .bind(amount)
    .bind(&currency)
    .bind(body.effective_on)
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| failed(&error, "insert advance"))?;
    let (kind, title) = if issue {
        ("concierge_advance_issued", "Advance handed over")
    } else {
        ("concierge_advance_returned", "Advance handed back")
    };
    let notification_id = notify_concierge(
        &mut transaction,
        ENTITY,
        advance_id,
        body.concierge_user_id,
        auth.user_id,
        kind,
        title,
        json!({
            "amount_gross": gmed_shared::money::cents_string(amount),
            "currency": currency,
        }),
    )
    .await
    .map_err(|error| failed(&error, "notify"))?;
    audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            format!("concierge_advance.{}", body.kind),
            Some(auth.user_id),
            ENTITY,
            Some(advance_id),
            json!({
                "concierge_user_id": body.concierge_user_id,
                "account_id": body.account_id,
                "transfer_id": transfer_id,
                "amount": amount.to_string(),
                "currency": currency,
                "effective_on": body.effective_on,
            }),
        ),
    )
    .await
    .map_err(|error| failed(&error, "audit"))?;
    commit(transaction).await?;
    publish(
        state,
        auth,
        "concierge_expense.advance_created",
        advance_id,
        body.concierge_user_id,
        notification_id,
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": advance_id, "idempotent_replay": false })),
    )
        .into_response())
}

async fn publish(
    state: &AppState,
    auth: &AuthUser,
    event: &str,
    advance_id: Uuid,
    concierge_user_id: Uuid,
    notification_id: Option<Uuid>,
) {
    realtime::publish_company_finance_event(
        state,
        Some(auth.user_id),
        event,
        ENTITY,
        advance_id,
        json!({}),
    )
    .await;
    publish_concierge_notice(
        state,
        ENTITY,
        concierge_user_id,
        notification_id,
        advance_id,
    )
    .await;
}

pub(super) async fn reverse_advance(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(advance_id): Path<Uuid>,
    body: Result<Json<ReverseAdvanceRequest>, JsonRejection>,
) -> Response {
    match reverse_advance_inner(&state, &auth, advance_id, body).await {
        Ok(response) | Err(response) => response,
    }
}

/// What he handed back came out of what he was given: an issue stays while the
/// returns need it, and the return is reversed first. Receipts do not count,
/// a concierge may spend more than he was given.
async fn ensure_returns_stay_covered(
    transaction: &mut Transaction<'_, Postgres>,
    advance_id: Uuid,
    concierge_user_id: Uuid,
    currency: &str,
    amount: Decimal,
) -> Result<(), Response> {
    let (left, returned) = sqlx::query_as::<_, (Decimal, Decimal)>(
        r#"SELECT COALESCE(SUM(advance.amount) FILTER (
                      WHERE advance.kind = 'issue' AND advance.id <> $1), 0),
                  COALESCE(SUM(advance.amount) FILTER (WHERE advance.kind = 'return'), 0)
           FROM concierge_advances advance
           WHERE advance.concierge_user_id = $2 AND advance.currency = $3
             AND NOT EXISTS (
                 SELECT 1 FROM concierge_advance_reversals reversal
                 WHERE reversal.advance_id = advance.id
             )"#,
    )
    .bind(advance_id)
    .bind(concierge_user_id)
    .bind(currency)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| failed(&error, "load returned advances"))?;
    if left >= returned {
        return Ok(());
    }
    Err((
        StatusCode::CONFLICT,
        Json(json!({
            "error": "The concierge already handed this money back; reverse the return first",
            "code": "concierge_advance_already_returned",
            "amount": gmed_shared::money::cents_string(amount),
            "returned": gmed_shared::money::cents_string(returned),
        })),
    )
        .into_response())
}

async fn reverse_advance_inner(
    state: &AppState,
    auth: &AuthUser,
    advance_id: Uuid,
    body: Result<Json<ReverseAdvanceRequest>, JsonRejection>,
) -> Result<Response, Response> {
    require_finance(auth)?;
    let body = company_financial_accounts::read_body(body)?;
    let reason = clean_text(Some(body.reason.clone()), 120)
        .ok_or_else(|| err(StatusCode::UNPROCESSABLE_ENTITY, "A reason is required"))?;
    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| failed(&error, "begin reversal"))?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(advance_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| failed(&error, "lock advance"))?;
    // The same lock a new handover takes, and before the account row like
    // there: a return and the reversal of its issue must not pass each other.
    sqlx::query(
        r#"SELECT pg_advisory_xact_lock(hashtextextended(concierge_user_id::text, 0))
           FROM concierge_advances WHERE id = $1"#,
    )
    .bind(advance_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| failed(&error, "lock concierge"))?;
    let advance = sqlx::query(
        r#"SELECT advance.kind, advance.concierge_user_id, advance.account_id,
                  advance.clearing_account_id, advance.transfer_id, advance.amount,
                  advance.currency, advance.effective_on, account.account_type,
                  reversal.request_id AS reversal_request_id
           FROM concierge_advances advance
           JOIN company_financial_accounts account ON account.id = advance.account_id
           LEFT JOIN concierge_advance_reversals reversal ON reversal.advance_id = advance.id
           WHERE advance.id = $1
           FOR UPDATE OF account"#,
    )
    .bind(advance_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| failed(&error, "load advance"))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Advance not found"))?;
    match advance
        .try_get::<Option<Uuid>, _>("reversal_request_id")
        .unwrap_or_default()
    {
        Some(request_id) if request_id == body.request_id => {
            return Ok(Json(json!({ "id": advance_id, "idempotent_replay": true })).into_response());
        }
        Some(_) => {
            return Err(err(StatusCode::CONFLICT, "Advance was already reversed"));
        }
        None => {}
    }
    let made_on = advance
        .try_get::<NaiveDate, _>("effective_on")
        .unwrap_or(body.effective_on);
    if body.effective_on < made_on || body.effective_on > app_time::today() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "effective_on must be between the handover and today",
        ));
    }
    let account_id = advance.try_get::<Uuid, _>("account_id").unwrap_or_default();
    let clearing_id = advance
        .try_get::<Uuid, _>("clearing_account_id")
        .unwrap_or_default();
    let concierge_user_id = advance
        .try_get::<Uuid, _>("concierge_user_id")
        .unwrap_or_default();
    let amount = advance.try_get::<Decimal, _>("amount").unwrap_or_default();
    let currency = advance.try_get::<String, _>("currency").unwrap_or_default();
    let issue = advance.try_get::<String, _>("kind").unwrap_or_default() == "issue";
    let (source, target) = if issue {
        ensure_returns_stay_covered(
            &mut transaction,
            advance_id,
            concierge_user_id,
            &currency,
            amount,
        )
        .await?;
        (clearing_id, account_id)
    } else {
        // Taking a hand-back back moves money out of the company account again.
        check_outgoing(
            &mut transaction,
            account_id,
            &advance
                .try_get::<String, _>("account_type")
                .unwrap_or_default(),
            amount,
            true,
        )
        .await?;
        (account_id, clearing_id)
    };
    sqlx::query("SELECT set_config('gmed.concierge_payout', 'on', true)")
        .execute(&mut *transaction)
        .await
        .map_err(|error| failed(&error, "mark transaction"))?;
    let transfer_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO company_financial_account_transfers (
               transaction_type, request_id, reverses_transfer_id, source_account_id,
               target_account_id, amount, currency, effective_on, reference, created_by
           ) VALUES ('reversal', $1, $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(
        advance
            .try_get::<Uuid, _>("transfer_id")
            .unwrap_or_default(),
    )
    .bind(source)
    .bind(target)
    .bind(amount)
    .bind(&currency)
    .bind(body.effective_on)
    .bind(&reason)
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::warn!(error = %error, advance_id = %advance_id, "insert concierge advance reversal transfer");
        err(StatusCode::CONFLICT, "The advance cannot be reversed")
    })?;
    sqlx::query(
        r#"INSERT INTO concierge_advance_reversals (
               advance_id, request_id, transfer_id, effective_on, reason, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6)"#,
    )
    .bind(advance_id)
    .bind(body.request_id)
    .bind(transfer_id)
    .bind(body.effective_on)
    .bind(&reason)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| failed(&error, "insert reversal"))?;
    let notification_id = notify_concierge(
        &mut transaction,
        ENTITY,
        advance_id,
        concierge_user_id,
        auth.user_id,
        "concierge_advance_reversed",
        "Advance entry reversed",
        json!({
            "amount_gross": gmed_shared::money::cents_string(amount),
            "currency": currency,
        }),
    )
    .await
    .map_err(|error| failed(&error, "notify"))?;
    audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "concierge_advance.reverse".to_string(),
            Some(auth.user_id),
            ENTITY,
            Some(advance_id),
            json!({
                "transfer_id": transfer_id,
                "amount": amount.to_string(),
                "currency": currency,
                "effective_on": body.effective_on,
            }),
        ),
    )
    .await
    .map_err(|error| failed(&error, "audit"))?;
    commit(transaction).await?;
    publish(
        state,
        auth,
        "concierge_expense.advance_reversed",
        advance_id,
        concierge_user_id,
        notification_id,
    )
    .await;
    Ok(Json(json!({ "id": advance_id, "idempotent_replay": false })).into_response())
}
