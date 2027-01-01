use super::*;

pub(super) const AUTO_DUNNING_CHECK_INTERVAL_SECS: u64 = 60 * 60;

pub(super) const DEFAULT_AUTO_DUNNING_SECOND_DELAY_DAYS: i64 = 14;

pub(super) const DEFAULT_AUTO_DUNNING_COLLECTIONS_DELAY_DAYS: i64 = 28;

/// Days after the due date before the first automatic reminder
/// (`auto_dunning_grace_days`).
pub(super) const DEFAULT_AUTO_DUNNING_GRACE_DAYS: i64 = 7;

pub(super) fn validate_dunning_level_transition(
    existing_levels: &[String],
    level: &str,
) -> Result<(), &'static str> {
    match level {
        "first" => {
            if existing_levels.iter().any(|existing| existing == "first") {
                return Err("First reminder already exists for this invoice");
            }
        }
        "second" => {
            if !existing_levels.iter().any(|existing| existing == "first") {
                return Err("Second reminder requires a first reminder");
            }
            if existing_levels.iter().any(|existing| existing == "second") {
                return Err("Second reminder already exists for this invoice");
            }
        }
        "collections" => {
            if !existing_levels.iter().any(|existing| existing == "second") {
                return Err("Collections escalation requires a second reminder");
            }
            if existing_levels
                .iter()
                .any(|existing| existing == "collections")
            {
                return Err("Collections escalation already exists for this invoice");
            }
        }
        _ => {}
    }

    Ok(())
}

/// The order of an invoice's dunning letters: by escalation level. An invoice
/// has each level at most once (unique index `idx_invoice_dunning_unique_level`)
/// and the levels are sent in this order, so this is the sending order without
/// relying on the clock: `sent_at` / `created_at` are the `now()` of separate
/// transactions and came out of order when the database clock stepped back
/// (flaky `invoices_api` dunning test, 2026-10-12).
pub(super) fn dunning_level_order(alias: &str) -> String {
    format!(
        "CASE {alias}.level WHEN 'first' THEN 1 WHEN 'second' THEN 2 WHEN 'collections' THEN 3 ELSE 4 END, {alias}.sent_at, {alias}.id"
    )
}

pub(super) async fn load_existing_dunning_levels(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
        "SELECT level FROM invoice_dunning_events dunning WHERE invoice_id = $1 ORDER BY {}",
        dunning_level_order("dunning")
    )))
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await
}

/// The level whose letter must have expired before `level` is sent.
pub(super) fn previous_dunning_level(level: &str) -> Option<&'static str> {
    match level {
        "second" => Some("first"),
        "collections" => Some("second"),
        _ => None,
    }
}

/// A letter's deadline has passed once the day after it has begun (Berlin
/// calendar), as for the automatic run.
pub(super) fn dunning_deadline_passed(deadline: NaiveDate, today: NaiveDate) -> bool {
    deadline < today
}

/// The previous level of `level` and the payment deadline its letter set,
/// when that letter was sent. Events recorded before letters existed count
/// from the day they were sent.
pub(super) async fn previous_dunning_deadline(
    state: &AppState,
    invoice_id: Uuid,
    level: &str,
) -> Result<Option<(&'static str, NaiveDate)>, sqlx::Error> {
    let Some(previous) = previous_dunning_level(level) else {
        return Ok(None);
    };
    let Some(row) = sqlx::query(
        r#"SELECT payment_due_date, sent_at
           FROM invoice_dunning_events
           WHERE invoice_id = $1 AND level = $2"#,
    )
    .bind(invoice_id)
    .bind(previous)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(None);
    };
    let deadline = match row.try_get::<Option<NaiveDate>, _>("payment_due_date")? {
        Some(date) => date,
        None => {
            let mut conn = state.db.acquire().await?;
            dunning_letters::dunning_payment_due_date(
                invoice_document_date(row.try_get::<DateTime<Utc>, _>("sent_at")?),
                dunning_letters::load_dunning_payment_term_days(&mut conn).await?,
            )
        }
    };
    Ok(Some((previous, deadline)))
}

/// Automatic reminders are sent by the system, not by a person: the event
/// keeps no author (`automatic`), the audit row no actor, and the UI shows
/// "System" with a translated note (QA D2-12). Before 2026-10-12 the oldest
/// active Billing user was named instead.
pub(super) const AUTO_DUNNING_TRIGGER: &str = "invoice_scheduler";

/// Released, unpaid invoices with a due date. Invoices with an active
/// dunning block (Mahnsperre) are left out entirely: neither reminders nor the
/// overdue escalation apply to them.
pub(super) async fn load_auto_dunning_candidates(
    state: &AppState,
) -> Result<Vec<AutoDunningCandidate>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT i.id, i.status, i.due_date, i.total_gross, i.credited_amount, i.paid_amount,
                  i.prepayment_applied_amount,
                  COALESCE(debt.status, 'not_required') AS debt_status,
                  max(ide.sent_at) FILTER (WHERE ide.level = 'first') AS first_sent_at,
                  max(ide.sent_at) FILTER (WHERE ide.level = 'second') AS second_sent_at,
                  max(ide.sent_at) FILTER (WHERE ide.level = 'collections') AS collections_sent_at,
                  max(ide.payment_due_date) FILTER (WHERE ide.level = 'first') AS first_payment_due_date,
                  max(ide.payment_due_date) FILTER (WHERE ide.level = 'second') AS second_payment_due_date
           FROM invoices i
           LEFT JOIN invoice_dunning_events ide ON ide.invoice_id = i.id
           LEFT JOIN order_debt_management debt ON debt.order_id = i.order_id
           WHERE i.due_date IS NOT NULL
             AND i.status NOT IN ('draft', 'paid', 'cancelled')
             AND NOT EXISTS (
                 SELECT 1 FROM invoice_dunning_blocks block
                 WHERE block.invoice_id = i.id AND block.cleared_at IS NULL
             )
           GROUP BY i.id, i.status, i.due_date, i.total_gross,
                    i.credited_amount, i.paid_amount, i.prepayment_applied_amount, debt.status"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| AutoDunningCandidate {
            invoice_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            due_date: row
                .try_get::<NaiveDate, _>("due_date")
                .unwrap_or_else(|_| gmed_doc_engine::app_time::today()),
            total_gross: row
                .try_get::<Decimal, _>("total_gross")
                .unwrap_or(Decimal::ZERO),
            credited_amount: row
                .try_get::<Decimal, _>("credited_amount")
                .unwrap_or(Decimal::ZERO),
            paid_amount: row
                .try_get::<Decimal, _>("paid_amount")
                .unwrap_or(Decimal::ZERO),
            prepayment_applied_amount: row
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO),
            first_sent_at: row
                .try_get::<Option<DateTime<Utc>>, _>("first_sent_at")
                .unwrap_or_default(),
            second_sent_at: row
                .try_get::<Option<DateTime<Utc>>, _>("second_sent_at")
                .unwrap_or_default(),
            collections_sent_at: row
                .try_get::<Option<DateTime<Utc>>, _>("collections_sent_at")
                .unwrap_or_default(),
            first_payment_due_date: row
                .try_get::<Option<NaiveDate>, _>("first_payment_due_date")
                .unwrap_or_default(),
            second_payment_due_date: row
                .try_get::<Option<NaiveDate>, _>("second_payment_due_date")
                .unwrap_or_default(),
            debt_status: row
                .try_get::<String, _>("debt_status")
                .unwrap_or_else(|_| "not_required".to_string()),
        })
        .collect())
}

/// Audit row of an automatic step, without a human actor, in the step's
/// transaction.
pub(super) async fn write_system_invoice_audit_tx(
    conn: &mut sqlx::PgConnection,
    action: &str,
    invoice_id: Uuid,
    context: Value,
) -> Result<(), sqlx::Error> {
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            action.to_string(),
            None,
            "invoice",
            Some(invoice_id),
            context,
        ),
    )
    .await
}

/// Order debt states in which billing handles the debt by hand: a payment
/// plan runs or the case was escalated, so no automatic reminder is sent.
pub(super) fn debt_state_stops_auto_dunning(debt_status: &str) -> bool {
    matches!(debt_status, "payment_plan" | "escalated")
}

/// The next automatic reminder level, if one is due today (Berlin calendar):
/// the first one once the grace period after the due date has passed, each
/// later one after its delay and once the previous letter's own payment
/// deadline has passed.
pub(super) fn next_auto_dunning_level(
    candidate: &AutoDunningCandidate,
    today: NaiveDate,
    rules: AutoDunningRules,
) -> Option<&'static str> {
    if candidate.collections_sent_at.is_some() {
        return None;
    }
    let letter_deadline = |sent_at: DateTime<Utc>, stored: Option<NaiveDate>| {
        stored.unwrap_or_else(|| {
            dunning_letters::dunning_payment_due_date(
                gmed_doc_engine::app_time::date_of(sent_at),
                rules.letter_term_days,
            )
        })
    };
    let Some(first_sent_at) = candidate.first_sent_at else {
        return (candidate.due_date + chrono::Duration::days(rules.grace_days.max(0)) < today)
            .then_some("first");
    };

    let Some(second_sent_at) = candidate.second_sent_at else {
        return (gmed_doc_engine::app_time::date_of(first_sent_at)
            <= today - chrono::Duration::days(rules.second_delay_days)
            && letter_deadline(first_sent_at, candidate.first_payment_due_date) < today)
            .then_some("second");
    };

    (gmed_doc_engine::app_time::date_of(second_sent_at)
        <= today - chrono::Duration::days(rules.collections_delay_days)
        && letter_deadline(second_sent_at, candidate.second_payment_due_date) < today)
        .then_some("collections")
}

/// `auto_dunning_grace_days` (0 to 90), else the default.
pub(super) async fn load_auto_dunning_grace_days(state: &AppState) -> Result<i64, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT value #>> '{}' FROM system_settings WHERE key = 'auto_dunning_grace_days'",
    )
    .fetch_optional(&state.db)
    .await?
    .and_then(|value| value.trim().parse::<i64>().ok())
    .filter(|value| (0..=90).contains(value))
    .unwrap_or(DEFAULT_AUTO_DUNNING_GRACE_DAYS))
}

pub(super) async fn load_auto_dunning_delay_days(
    state: &AppState,
) -> Result<(i64, i64), sqlx::Error> {
    let second_delay_days = sqlx::query_scalar::<_, String>(
        r#"SELECT value::text
           FROM system_settings
           WHERE key = 'auto_dunning_second_delay_days'"#,
    )
    .fetch_optional(&state.db)
    .await?
    .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
    .filter(|value| *value > 0)
    .unwrap_or(DEFAULT_AUTO_DUNNING_SECOND_DELAY_DAYS);

    let collections_delay_days = sqlx::query_scalar::<_, String>(
        r#"SELECT value::text
           FROM system_settings
           WHERE key = 'auto_dunning_collections_delay_days'"#,
    )
    .fetch_optional(&state.db)
    .await?
    .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
    .filter(|value| *value > 0)
    .unwrap_or(DEFAULT_AUTO_DUNNING_COLLECTIONS_DELAY_DAYS);

    Ok((second_delay_days, collections_delay_days))
}

pub async fn run_auto_dunning_scheduler_once_with_deps<D: InvoicesDeps>(
    state: &AppState,
    deps: &D,
) -> Result<AutoDunningRunSummary, sqlx::Error> {
    let today = gmed_doc_engine::app_time::today();
    let (second_delay_days, collections_delay_days) = load_auto_dunning_delay_days(state).await?;
    let rules = AutoDunningRules {
        grace_days: load_auto_dunning_grace_days(state).await?,
        second_delay_days,
        collections_delay_days,
        letter_term_days: {
            let mut conn = state.db.acquire().await?;
            dunning_letters::load_dunning_payment_term_days(&mut conn).await?
        },
    };
    let mut summary = AutoDunningRunSummary::default();

    for candidate in load_auto_dunning_candidates(state).await? {
        let open_balance = (candidate.total_gross
            - candidate.credited_amount
            - candidate.paid_amount
            - candidate.prepayment_applied_amount)
            .max(Decimal::ZERO);
        if open_balance <= Decimal::ZERO || candidate.due_date >= today {
            continue;
        }
        // A reminder demands what the statement and the portal show as to
        // pay: the invoice's own open amount, less a paid advance of its
        // order not credited yet (QA 2026-10-31). A credit balance on
        // another invoice is only named in the letter; Billing applies it
        // explicitly (owner decision 2026-11-12).
        let balance_due =
            advance_application::invoice_amount_to_pay(&state.db, candidate.invoice_id)
                .await?
                .unwrap_or(open_balance);
        if balance_due <= Decimal::ZERO {
            continue;
        }

        if candidate.status != "overdue" {
            // The status change and its audit row are one transaction; lock
            // the invoice first and re-verify live status, dunning block, and
            // amount to pay so a concurrent payment/credit/block cannot race.
            let mut transaction = state.db.begin().await?;
            let locked_status = sqlx::query_scalar::<_, String>(
                "SELECT status::text FROM invoices WHERE id = $1 FOR UPDATE",
            )
            .bind(candidate.invoice_id)
            .fetch_optional(&mut *transaction)
            .await?;
            let mut marked = false;
            let mut live_overdue_balance = balance_due;
            if let Some(status) = locked_status
                && !matches!(status.as_str(), "draft" | "paid" | "cancelled" | "overdue")
                && !dunning_blocks::is_blocked(&mut transaction, candidate.invoice_id).await?
            {
                let live_due = advance_application::invoice_amount_to_pay_on(
                    &mut *transaction,
                    candidate.invoice_id,
                )
                .await?
                .unwrap_or(Decimal::ZERO);
                if live_due > Decimal::ZERO {
                    live_overdue_balance = live_due;
                    let result = sqlx::query(
                        "UPDATE invoices
                         SET status = 'overdue'
                         WHERE id = $1
                           AND status NOT IN ('draft', 'paid', 'cancelled', 'overdue')",
                    )
                    .bind(candidate.invoice_id)
                    .execute(&mut *transaction)
                    .await?;
                    marked = result.rows_affected() > 0;
                    if marked {
                        write_system_invoice_audit_tx(
                            &mut transaction,
                            "auto_mark_invoice_overdue",
                            candidate.invoice_id,
                            serde_json::json!({
                                "trigger": AUTO_DUNNING_TRIGGER,
                                "due_date": candidate.due_date.to_string(),
                                "balance_due": decimal_to_string(live_overdue_balance),
                            }),
                        )
                        .await?;
                    }
                }
            }
            transaction.commit().await?;

            if marked {
                summary.overdue_marked += 1;
                gmed_server_core::realtime::publish_invoice_event(
                    state,
                    None,
                    "invoice.overdue_marked",
                    candidate.invoice_id,
                    serde_json::json!({
                        "trigger": AUTO_DUNNING_TRIGGER,
                        "status": "overdue",
                        "due_date": candidate.due_date.to_string(),
                        "balance_due": decimal_to_string(live_overdue_balance),
                    }),
                )
                .await;
            }
        }

        // A payment plan or an escalated case is handled by billing itself.
        if debt_state_stops_auto_dunning(&candidate.debt_status) {
            continue;
        }
        let Some(level) = next_auto_dunning_level(&candidate, today, rules) else {
            continue;
        };

        let existing_levels = load_existing_dunning_levels(state, candidate.invoice_id).await?;
        if validate_dunning_level_transition(&existing_levels, level).is_err() {
            continue;
        }

        // The event, its letter and its audit row are written together: a
        // dunning step without the letter it sends is not recorded. Lock the
        // invoice first and re-verify live status, block, and amount to pay
        // inside the transaction.
        let mut transaction = state.db.begin().await?;
        let Some(locked_status) = sqlx::query_scalar::<_, String>(
            "SELECT status::text FROM invoices WHERE id = $1 FOR UPDATE",
        )
        .bind(candidate.invoice_id)
        .fetch_optional(&mut *transaction)
        .await?
        else {
            continue;
        };
        if matches!(locked_status.as_str(), "draft" | "paid" | "cancelled")
            || dunning_blocks::is_blocked(&mut transaction, candidate.invoice_id).await?
        {
            continue;
        }
        let live_balance_due =
            advance_application::invoice_amount_to_pay_on(&mut *transaction, candidate.invoice_id)
                .await?
                .unwrap_or(Decimal::ZERO);
        if live_balance_due <= Decimal::ZERO {
            continue;
        }
        let payment_due_date = dunning_letters::dunning_payment_due_date(
            invoice_document_date(Utc::now()),
            dunning_letters::load_dunning_payment_term_days(&mut transaction).await?,
        );
        let inserted = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO invoice_dunning_events (
                    invoice_id, level, note, due_date_snapshot, balance_due, created_by,
                    payment_due_date, automatic
               ) VALUES ($1, $2, NULL, $3, $4, NULL, $5, true)
               ON CONFLICT (invoice_id, level) DO NOTHING
               RETURNING id"#,
        )
        .bind(candidate.invoice_id)
        .bind(level)
        .bind(Some(candidate.due_date))
        .bind(live_balance_due)
        .bind(payment_due_date)
        .fetch_optional(&mut *transaction)
        .await?;
        let mut letter_blob = None;
        if let Some(dunning_event_id) = inserted {
            match dunning_letters::store_dunning_letter(
                &mut transaction,
                candidate.invoice_id,
                dunning_event_id,
                None,
                deps,
            )
            .await
            {
                Ok(letter) => letter_blob = letter.and_then(|letter| letter.blob),
                Err(_) => {
                    tracing::error!(invoice_id = %candidate.invoice_id, dunning_level = level, "auto dunning letter could not be stored; retried on the next run");
                    continue;
                }
            }
            let audited = write_system_invoice_audit_tx(
                &mut transaction,
                "auto_create_invoice_dunning_event",
                candidate.invoice_id,
                serde_json::json!({
                    "trigger": AUTO_DUNNING_TRIGGER,
                    "level": level,
                    "balance_due": decimal_to_string(live_balance_due),
                    "due_date_snapshot": candidate.due_date.to_string(),
                    "payment_due_date": payment_due_date.to_string(),
                    "dunning_event_id": inserted,
                    "grace_days": rules.grace_days,
                }),
            )
            .await;
            if let Err(error) = audited {
                if let Some(blob) = letter_blob {
                    blob.discard(deps).await;
                }
                return Err(error);
            }
        }
        if let Err(error) = transaction.commit().await {
            if let Some(blob) = letter_blob {
                blob.discard(deps).await;
            }
            return Err(error);
        }

        if inserted.is_some() {
            summary.dunning_events_created += 1;
            gmed_server_core::realtime::publish_invoice_event(
                state,
                None,
                "invoice.dunning_created",
                candidate.invoice_id,
                serde_json::json!({
                    "trigger": AUTO_DUNNING_TRIGGER,
                    "level": level,
                    "balance_due": decimal_to_string(live_balance_due),
                    "due_date_snapshot": candidate.due_date.to_string(),
                }),
            )
            .await;
        }
    }

    Ok(summary)
}

pub fn spawn_auto_dunning_scheduler_with_deps<D: InvoicesDeps>(state: AppState, deps: D) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            AUTO_DUNNING_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            match run_auto_dunning_scheduler_once_with_deps(&state, &deps).await {
                Ok(summary) => {
                    if summary.overdue_marked > 0 || summary.dunning_events_created > 0 {
                        tracing::info!(
                            overdue_marked = summary.overdue_marked,
                            dunning_events_created = summary.dunning_events_created,
                            "Auto dunning scheduler applied invoice updates"
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(error = %error, "Auto dunning scheduler failed");
                }
            }
        }
    });
}

pub(super) async fn load_invoice_dunning_context(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Option<InvoiceDunningContext>, axum::response::Response> {
    let row = sqlx::query(
        "SELECT id, patient_id, status, due_date, total_gross, credited_amount, paid_amount,
                prepayment_applied_amount
         FROM invoices
         WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice dunning context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load invoice dunning context",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(InvoiceDunningContext {
        invoice_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
        patient_id: row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        status: row.try_get::<String, _>("status").unwrap_or_default(),
        due_date: row
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default(),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        paid_amount: row
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
    }))
}

/// Dunning events of an invoice with their letters. Events recorded before
/// letters existed show the deadline their letter will carry.
pub(super) async fn load_dunning_event_rows(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let term_days = dunning_letters::load_dunning_payment_term_days(&mut conn).await?;
    let order = dunning_level_order("ide");
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ide.id, ide.level, ide.note, ide.due_date_snapshot, ide.balance_due,
                  ide.sent_at, ide.created_at, ide.payment_due_date, ide.automatic,
                  u.name AS created_by_name, u.role AS created_by_role,
                  letter.file_name AS letter_file_name,
                  letter.generated_at AS letter_generated_at
           FROM invoice_dunning_events ide
           LEFT JOIN users u ON u.id = ide.created_by
           LEFT JOIN invoice_documents letter ON letter.dunning_event_id = ide.id
           WHERE ide.invoice_id = $1
           ORDER BY {order}"#
    )))
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let sent_at = row
                .try_get::<DateTime<Utc>, _>("sent_at")
                .unwrap_or_else(|_| Utc::now());
            let payment_due_date = row
                .try_get::<Option<NaiveDate>, _>("payment_due_date")
                .unwrap_or_default()
                .unwrap_or_else(|| {
                    dunning_letters::dunning_payment_due_date(
                        invoice_document_date(sent_at),
                        term_days,
                    )
                });
            let letter = row
                .try_get::<Option<String>, _>("letter_file_name")
                .unwrap_or_default()
                .map(|file_name| {
                    json!({
                        "file_name": file_name,
                        "generated_at": row
                            .try_get::<Option<DateTime<Utc>>, _>("letter_generated_at")
                            .unwrap_or_default()
                            .map(|value| value.to_rfc3339()),
                    })
                });
            // A step of the automatic run is the system's: no author, and
            // its note is worded by the UI (older rows kept an English text
            // and the oldest Billing user, QA D2-12).
            let automatic = row.try_get::<bool, _>("automatic").unwrap_or(false);
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "invoice_id": invoice_id,
                "level": row.try_get::<String, _>("level").unwrap_or_default(),
                "automatic": automatic,
                "note": if automatic {
                    None
                } else {
                    row.try_get::<Option<String>, _>("note").unwrap_or_default()
                },
                "due_date_snapshot": row.try_get::<Option<NaiveDate>, _>("due_date_snapshot").unwrap_or_default().map(|value| value.to_string()),
                "payment_due_date": payment_due_date.to_string(),
                "balance_due": decimal_to_string(row.try_get::<Decimal, _>("balance_due").unwrap_or(Decimal::ZERO)),
                "sent_at": sent_at.to_rfc3339(),
                "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "created_by_name": if automatic {
                    None
                } else {
                    row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default()
                },
                "created_by_role": if automatic {
                    None
                } else {
                    row.try_get::<Option<String>, _>("created_by_role").unwrap_or_default()
                },
                "letter": letter,
            })
        })
        .collect())
}

pub(super) async fn list_dunning_events<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let Some(ctx) = (match load_invoice_dunning_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, ctx.patient_id, &deps).await
    {
        return resp;
    }

    match load_dunning_event_rows(&state, ctx.invoice_id).await {
        Ok(items) => Json(items).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice dunning");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list invoice dunning events",
            )
        }
    }
}

pub(super) async fn create_dunning_event<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateDunningEventRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if !is_valid_dunning_level(&body.level) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid dunning level");
    }

    let Some(ctx) = (match load_invoice_dunning_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, ctx.patient_id, &deps).await
    {
        return resp;
    }

    let open_balance =
        (ctx.total_gross - ctx.credited_amount - ctx.paid_amount - ctx.prepayment_applied_amount)
            .max(Decimal::ZERO);
    // As the automatic run: money GMED already holds is not demanded.
    let balance_due = match advance_application::invoice_amount_to_pay(&state.db, invoice_id).await
    {
        Ok(value) => value.unwrap_or(open_balance),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load invoice amount to pay for dunning");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice dunning event",
            );
        }
    };
    if balance_due <= Decimal::ZERO || matches!(ctx.status.as_str(), "paid" | "cancelled") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice is not eligible for dunning",
        );
    }
    if ctx.status == "draft" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice must be sent before dunning starts",
        );
    }

    let today = gmed_doc_engine::app_time::today();
    let Some(due_date) = ctx.due_date else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice due date is required for dunning",
        );
    };
    if due_date >= today {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice is not overdue yet",
        );
    }

    let existing_levels = match load_existing_dunning_levels(&state, invoice_id).await {
        Ok(levels) => levels,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load existing dunning levels");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate dunning sequence",
            );
        }
    };

    if let Err(message) = validate_dunning_level_transition(&existing_levels, &body.level) {
        let status = if message.contains("already exists") {
            StatusCode::CONFLICT
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        return err(status, message);
    }

    // The next letter only after the deadline of the previous one has passed
    // (as the automatic run, QA D2-06): "trotz unserer Zahlungserinnerung"
    // is true only then. The CEO may send it earlier with a reason.
    let deadline_override = match previous_dunning_deadline(&state, invoice_id, &body.level).await {
        Ok(Some((previous_level, deadline))) if !dunning_deadline_passed(deadline, today) => {
            let reason = body
                .deadline_override_reason
                .as_deref()
                .map(str::trim)
                .filter(|reason| !reason.is_empty());
            match reason {
                Some(reason) if auth.role == Role::Ceo => {
                    if !(3..=1000).contains(&reason.chars().count()) {
                        return err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "The reason for sending the next dunning level early needs 3 to 1000 characters",
                        );
                    }
                    Some(json!({
                        "reason": reason,
                        "previous_level": previous_level,
                        "previous_payment_due_date": deadline.to_string(),
                    }))
                }
                _ => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        "dunning_previous_deadline_running",
                        "The payment deadline of the previous dunning letter has not passed yet",
                        json!({
                            "previous_level": previous_level,
                            "payment_due_date": deadline.to_string(),
                            "next_level_from": (deadline + chrono::Duration::days(1)).to_string(),
                            "override_allowed": auth.role == Role::Ceo,
                        }),
                    );
                }
            }
        }
        Ok(_) => None,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load previous dunning deadline");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate dunning sequence",
            );
        }
    };

    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "create invoice dunning");
        match &error {
            sqlx::Error::Database(db_error) if db_error.code().as_deref() == Some("23505") => err(
                StatusCode::CONFLICT,
                "This dunning level already exists for this invoice",
            ),
            _ => err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice dunning event",
            ),
        }
    };
    // The event, the overdue status, the letter it sends and the audit row
    // are one step. Re-lock the invoice row and re-check live balance inside
    // the transaction so a concurrent payment/storno/credit note cannot race
    // with dunning creation.
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => return failed(error),
    };
    let locked = match sqlx::query(
        r#"SELECT status, due_date, total_gross, credited_amount,
                  paid_amount, prepayment_applied_amount
           FROM invoices
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => return failed(error),
    };
    let locked_status = locked.try_get::<String, _>("status").unwrap_or_default();
    if matches!(locked_status.as_str(), "draft" | "paid" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Invoice is no longer eligible for dunning",
        );
    }
    let Some(locked_due_date) = locked
        .try_get::<Option<NaiveDate>, _>("due_date")
        .unwrap_or_default()
        .filter(|value| *value < today)
    else {
        return err(
            StatusCode::CONFLICT,
            "Invoice is no longer overdue for dunning",
        );
    };
    let locked_open_balance = (locked
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO)
        - locked
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO)
        - locked
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO)
        - locked
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO))
    .max(Decimal::ZERO);
    let live_balance_due =
        match advance_application::invoice_amount_to_pay_on(&mut *transaction, invoice_id).await {
            Ok(value) => value.unwrap_or(locked_open_balance),
            Err(error) => return failed(error),
        };
    if live_balance_due <= Decimal::ZERO {
        return err(
            StatusCode::CONFLICT,
            "Invoice has no remaining unpaid balance for dunning",
        );
    }
    match dunning_blocks::is_blocked(&mut transaction, invoice_id).await {
        Ok(false) => {}
        Ok(true) => {
            return err(
                StatusCode::CONFLICT,
                "Dunning is blocked for this invoice; clear the dunning block first",
            );
        }
        Err(error) => return failed(error),
    }
    let payment_term_days =
        match dunning_letters::load_dunning_payment_term_days(&mut transaction).await {
            Ok(days) => days,
            Err(error) => return failed(error),
        };
    let payment_due_date = dunning_letters::dunning_payment_due_date(
        invoice_document_date(Utc::now()),
        payment_term_days,
    );
    let dunning_event_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_dunning_events (
                invoice_id, level, note, due_date_snapshot, balance_due, created_by,
                payment_due_date
           ) VALUES ($1, $2, $3, $4, $5, $6, $7)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(body.level.clone())
    .bind(body.note.clone())
    .bind(Some(locked_due_date))
    .bind(live_balance_due)
    .bind(auth.user_id)
    .bind(payment_due_date)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(error) => return failed(error),
    };
    if let Err(error) = sqlx::query(
        "UPDATE invoices
         SET status = CASE
             WHEN status IN ('paid', 'cancelled', 'overdue') THEN status
             ELSE 'overdue'
         END
         WHERE id = $1",
    )
    .bind(invoice_id)
    .execute(&mut *transaction)
    .await
    {
        return failed(error);
    }
    let letter = match dunning_letters::store_dunning_letter(
        &mut transaction,
        invoice_id,
        dunning_event_id,
        Some(auth.user_id),
        &deps,
    )
    .await
    {
        Ok(Some(letter)) => letter,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => return resp,
    };
    let letter_sha256 = stored_documents::sha256_hex(&letter.bytes);
    let audited = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "create_invoice_dunning_event",
        invoice_id,
        serde_json::json!({
            "level": body.level,
            "dunning_event_id": dunning_event_id,
            "balance_due": decimal_to_string(live_balance_due),
            "due_date_snapshot": locked_due_date.to_string(),
            "payment_due_date": payment_due_date.to_string(),
            "letter_file_name": letter.file_name,
            "letter_sha256": letter_sha256,
            "deadline_override": deadline_override,
        }),
    )
    .await;
    let committed = match audited {
        Ok(()) => transaction.commit().await,
        Err(error) => Err(error),
    };
    if let Err(error) = committed {
        if let Some(blob) = letter.blob {
            blob.discard(&deps).await;
        }
        return failed(error);
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.dunning_created",
        invoice_id,
        serde_json::json!({
            "dunning_event_id": dunning_event_id,
            "level": body.level,
            "status": "overdue",
            "balance_due": decimal_to_string(live_balance_due),
            "due_date_snapshot": locked_due_date.to_string(),
            "payment_due_date": payment_due_date.to_string(),
        }),
    )
    .await;

    match load_dunning_event_rows(&state, invoice_id).await {
        Ok(items) => items
            .into_iter()
            .find(|item| item["id"] == json!(dunning_event_id))
            .map(|item| Json(item).into_response())
            .unwrap_or_else(|| err(StatusCode::NOT_FOUND, "Dunning event not found")),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load created dunning event");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice dunning event",
            )
        }
    }
}

pub(super) fn dunning_letter_response(
    bytes: Vec<u8>,
    file_name: &str,
    source: &'static str,
) -> axum::response::Response {
    invoice_pdf_response(
        bytes,
        gmed_doc_engine::content_disposition::inline(file_name),
        source,
    )
}

pub(super) async fn download_dunning_letter<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, dunning_event_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let Some(ctx) = (match load_invoice_dunning_context(&state, invoice_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, ctx.patient_id, &deps).await
    {
        return resp;
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "acquire dunning letter connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the dunning letter",
            );
        }
    };
    let (bytes, file_name, source) = match dunning_letters::dunning_letter_pdf(
        &mut conn,
        invoice_id,
        dunning_event_id,
        auth.user_id,
        &deps,
    )
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Dunning event not found"),
        Err(resp) => return resp,
    };
    write_invoice_audit(
        &state,
        auth.user_id,
        "download_dunning_letter",
        invoice_id,
        json!({
            "dunning_event_id": dunning_event_id,
            "document": source,
            "source": "staff_workspace",
        }),
    )
    .await;
    dunning_letter_response(bytes, &file_name, source)
}

/// The patient's own invoice whose PDF the patient may see, if so.
pub(super) async fn portal_invoice_with_documents<D: InvoicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    invoice_id: Uuid,
    deps: &D,
) -> Result<(Uuid, String), axum::response::Response> {
    auth.require_any_role(&[Role::Patient])?;
    let patient_id = deps.resolve_self_patient_id(state, auth).await?;
    let row = sqlx::query(
        r#"SELECT i.patient_id, i.released_at IS NOT NULL AS released, i.portal_visible,
                  i.hide_amounts_from_patient, i.pdf_visible_to_patient, p.languages
           FROM invoices i
           JOIN patients p ON p.id = i.patient_id
           WHERE i.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "load portal dunning access");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Invoice not found"))?;
    if row.try_get::<Uuid, _>("patient_id").ok() != Some(patient_id)
        || !row.try_get::<bool, _>("released").unwrap_or(false)
        || !row.try_get::<bool, _>("portal_visible").unwrap_or(false)
    {
        return Err(err(StatusCode::NOT_FOUND, "Invoice not found"));
    }
    if row
        .try_get::<bool, _>("hide_amounts_from_patient")
        .unwrap_or(true)
        || !row
            .try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(false)
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Invoice documents are hidden from patient",
        ));
    }
    let language = resolve_invoice_pdf_language(
        &row.try_get::<Vec<String>, _>("languages")
            .unwrap_or_default(),
    );
    Ok((patient_id, language))
}

pub(super) async fn list_my_dunning_letters<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    let (_, language) = match portal_invoice_with_documents(&state, &auth, invoice_id, &deps).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let invoice_number = sqlx::query_scalar::<_, Option<String>>(
        "SELECT invoice_number FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_default()
    .unwrap_or_default();
    match load_dunning_event_rows(&state, invoice_id).await {
        Ok(rows) => {
            let items = rows
                .into_iter()
                .map(|row| {
                    let level = row["level"].as_str().unwrap_or_default().to_string();
                    let file_name = row["letter"]["file_name"]
                        .as_str()
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| {
                            dunning_letters::dunning_letter_filename(&level, &invoice_number)
                        });
                    json!({
                        "id": row["id"],
                        "level": level,
                        "title": dunning_letters::dunning_letter_title(&language, &level),
                        "sent_at": row["sent_at"],
                        "payment_due_date": row["payment_due_date"],
                        "balance_due": row["balance_due"],
                        "file_name": file_name,
                    })
                })
                .collect::<Vec<_>>();
            Json(json!({ "items": items })).into_response()
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "list portal dunning letters");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list dunning letters",
            )
        }
    }
}

pub(super) async fn download_my_dunning_letter<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, dunning_event_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = portal_invoice_with_documents(&state, &auth, invoice_id, &deps).await {
        return resp;
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "acquire portal dunning letter connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the dunning letter",
            );
        }
    };
    let (bytes, file_name, source) = match dunning_letters::dunning_letter_pdf(
        &mut conn,
        invoice_id,
        dunning_event_id,
        auth.user_id,
        &deps,
    )
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Dunning event not found"),
        Err(resp) => return resp,
    };
    write_invoice_audit(
        &state,
        auth.user_id,
        "download_dunning_letter",
        invoice_id,
        json!({
            "dunning_event_id": dunning_event_id,
            "document": source,
            "source": "patient_portal",
        }),
    )
    .await;
    dunning_letter_response(bytes, &file_name, source)
}
