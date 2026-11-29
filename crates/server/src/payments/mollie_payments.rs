//! Mollie payments of invoices: start (portal button or pay link), the
//! webhook, the status the return page reads, and periodic reconciliation.
//!
//! The amount is always the server's amount to pay
//! ([`invoice_amount_to_pay`]), never the client's. Mollie's webhook carries
//! only the payment id; GMED reads the payment back from Mollie with its own
//! key and books a paid one once
//! ([`crate::routes::invoices::online_payment::book_mollie_payment`]).

use axum::{
    Extension, Form, Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Duration, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::mollie_client::{CreatePayment, MollieError, mollie_amount};
use super::mollie_connection;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::routes::invoices::advance_application::{
    invoice_amount_to_pay, invoice_amount_to_pay_on,
};
use crate::routes::invoices::online_payment::{
    BookingResult, OnlineReceipt, book_mollie_payment, require_payable_by_patient,
};
use crate::state::AppState;

/// Fallback window to reuse a verified-open checkout when Mollie omits `expiresAt`.
const REUSE_FALLBACK_MINUTES: i64 = 15;
/// Do not hand out a checkout URL that expires within this safety margin.
const REUSE_EXPIRY_MARGIN_SECS: i64 = 120;
/// Look back this far when checking for unsettled payments (covers SEPA bank transfers).
const ACTIVE_PAYMENT_LOOKBACK_DAYS: i32 = 14;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/me/invoices/{invoice_id}/mollie-payment",
            post(start_from_portal),
        )
        .route(
            "/me/invoices/{invoice_id}/mollie-payment/{payment_id}",
            get(portal_payment_status),
        )
}

pub fn public_router() -> Router<AppState> {
    Router::new()
        .route("/public/mollie/webhook", post(webhook))
        .layer(DefaultBodyLimit::max(8 * 1024))
}

/// Where Mollie sends the payer back.
pub enum ReturnTo<'a> {
    /// The invoice in «Мои счета».
    Portal,
    /// The pay link page of this token.
    PayLink(&'a str),
}

pub struct StartedPayment {
    pub payment_id: Uuid,
    pub checkout_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTrigger {
    /// Mollie webhook callback (`POST /public/mollie/webhook`).
    Webhook,
    /// Interactive return/status poll (portal or pay link).
    StatusPoll,
    /// Periodic background reconciler for missed webhooks.
    Reconciler,
}

fn failed(error: sqlx::Error, step: &str) -> Response {
    tracing::error!(%error, step, "mollie payment");
    coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
}

fn mollie_error(error: MollieError) -> Response {
    match error {
        MollieError::Unauthorized => coded(
            StatusCode::SERVICE_UNAVAILABLE,
            "mollie_key_invalid",
            "Mollie refused the saved API key",
        ),
        MollieError::Rejected { .. } | MollieError::Unavailable => coded(
            StatusCode::BAD_GATEWAY,
            "mollie_unavailable",
            "Online payment is not available right now",
        ),
    }
}

fn not_connected() -> Response {
    coded(
        StatusCode::SERVICE_UNAVAILABLE,
        "mollie_not_connected",
        "Online payment is not available",
    )
}

/// Mollie cannot call a local stack; there the return page reads the status.
fn reachable_from_mollie(console_url: &str) -> bool {
    let host = console_url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split(['/', ':'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    !(host.is_empty()
        || host == "localhost"
        || host == "127.0.0.1"
        || host.ends_with(".localhost")
        || host.ends_with(".test")
        || host.ends_with(".local"))
}

fn checkout_still_usable(created_at: DateTime<Utc>, expires_at: Option<DateTime<Utc>>) -> bool {
    let now = Utc::now();
    match expires_at {
        Some(expires) => expires > now + Duration::seconds(REUSE_EXPIRY_MARGIN_SECS),
        None => created_at > now - Duration::minutes(REUSE_FALLBACK_MINUTES),
    }
}

/// Creates (or reuses after verifying with Mollie) the Mollie payment of the
/// invoice's amount to pay.
pub async fn start_invoice_payment(
    state: &AppState,
    invoice_id: Uuid,
    source: &'static str,
    created_by: Option<Uuid>,
    return_to: ReturnTo<'_>,
) -> Result<StartedPayment, Response> {
    let connected = mollie_connection::current(state)
        .await
        .map_err(|_| not_connected())?
        .ok_or_else(not_connected)?;
    let Some(console_url) = state
        .mail_config
        .console_url
        .as_deref()
        .map(|url| url.trim_end_matches('/').to_string())
    else {
        return Err(not_connected());
    };

    struct ReusableCheckout {
        id: Uuid,
        checkout_url: String,
        amount_gross: Decimal,
        currency: String,
        created_at: DateTime<Utc>,
        expires_at: Option<DateTime<Utc>>,
    }

    // Sync all unsettled payments for this invoice across all channels
    // first so we never reuse a canceled/expired checkout or start a duplicate
    // payment while one is already pending/authorized/unbooked paid at Mollie.
    let mut reusable: Option<ReusableCheckout> = None;
    let active_rows = sqlx::query(
        r#"SELECT id, mollie_id, amount_gross, currency, mode, source,
                  created_by, checkout_url, created_at, expires_at
           FROM mollie_payments
           WHERE invoice_id = $1
             AND mode = $2
             AND payment_transaction_id IS NULL
             AND (
                 (status IN ('open', 'pending', 'authorized')
                  AND created_at > now() - make_interval(days => $3))
                 OR status = 'paid'
             )
           ORDER BY created_at DESC"#,
    )
    .bind(invoice_id)
    .bind(connected.mode)
    .bind(ACTIVE_PAYMENT_LOOKBACK_DAYS)
    .fetch_all(&state.db)
    .await
    .map_err(|e| failed(e, "find active payment"))?;
    for active in active_rows {
        let active_mollie_id: String = active.get("mollie_id");
        match sync_mollie_payment_with(state, &active_mollie_id, SyncTrigger::StatusPoll).await? {
            SyncOutcome::Status {
                status,
                booking_problem,
            } if matches!(status.as_str(), "pending" | "authorized")
                || (status == "paid" && booking_problem.is_some()) =>
            {
                return Err(coded(
                    StatusCode::CONFLICT,
                    "mollie_payment_in_progress",
                    "A payment for this invoice is already being processed",
                ));
            }
            SyncOutcome::Status { status, .. } if status == "open" && reusable.is_none() => {
                let same_channel = active.get::<String, _>("source") == source
                    && active.get::<Option<Uuid>, _>("created_by") == created_by;
                if same_channel
                    && let Some(checkout_url) = active.get::<Option<String>, _>("checkout_url")
                {
                    let latest_expires: Option<DateTime<Utc>> =
                        sqlx::query_scalar("SELECT expires_at FROM mollie_payments WHERE id = $1")
                            .bind(active.get::<Uuid, _>("id"))
                            .fetch_optional(&state.db)
                            .await
                            .map_err(|e| failed(e, "reload expiry"))?
                            .flatten();
                    reusable = Some(ReusableCheckout {
                        id: active.get("id"),
                        checkout_url,
                        amount_gross: active.get("amount_gross"),
                        currency: active.get("currency"),
                        created_at: active.get("created_at"),
                        expires_at: latest_expires.or_else(|| active.get("expires_at")),
                    });
                }
            }
            _ => {}
        }
    }

    let amount = invoice_amount_to_pay(&state.db, invoice_id)
        .await
        .map_err(|e| failed(e, "amount to pay"))?
        .map(crate::money::round_cents)
        .filter(|amount| *amount > Decimal::ZERO)
        .ok_or_else(|| {
            coded(
                StatusCode::CONFLICT,
                "invoice_not_payable",
                "Nothing is left to pay on this invoice",
            )
        })?;
    let invoice =
        sqlx::query("SELECT invoice_number, currency, status FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| failed(e, "load invoice"))?;
    let invoice_number = invoice
        .get::<Option<String>, _>("invoice_number")
        .unwrap_or_default();
    let currency: String = invoice.get("currency");

    if let Some(open) = reusable
        && open.amount_gross == amount
        && open.currency == currency
        && checkout_still_usable(open.created_at, open.expires_at)
    {
        return Ok(StartedPayment {
            payment_id: open.id,
            checkout_url: open.checkout_url,
        });
    }

    let payment_id = Uuid::new_v4();
    let redirect_url = match return_to {
        ReturnTo::Portal => {
            format!("{console_url}/invoices?invoice={invoice_id}&mollie={payment_id}")
        }
        ReturnTo::PayLink(token) => format!("{console_url}/pay/{token}?done=1"),
    };
    let webhook_url = reachable_from_mollie(&console_url)
        .then(|| format!("{console_url}/api/v1/public/mollie/webhook"));
    let payment = connected
        .client
        .create_payment(&CreatePayment {
            amount,
            currency: currency.clone(),
            description: format!("GMED Rechnung {invoice_number}"),
            redirect_url,
            webhook_url,
            metadata: json!({ "invoice_id": invoice_id, "gmed_payment_id": payment_id }),
        })
        .await
        .map_err(mollie_error)?;
    let Some(checkout_url) = payment.checkout_url.clone() else {
        return Err(mollie_error(MollieError::Unavailable));
    };

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|e| failed(e, "begin store payment"))?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mollie-start:' || $1::text, 0))")
        .bind(invoice_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| failed(e, "lock invoice mollie start"))?;
    let blocking_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM mollie_payments
               WHERE invoice_id = $1
                 AND mode = $2
                 AND payment_transaction_id IS NULL
                 AND (
                     (status IN ('pending', 'authorized')
                      AND created_at > now() - make_interval(days => $3))
                     OR status = 'paid'
                 )
           )"#,
    )
    .bind(invoice_id)
    .bind(connected.mode)
    .bind(ACTIVE_PAYMENT_LOOKBACK_DAYS)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| failed(e, "recheck active payment"))?;
    if blocking_exists {
        return Err(coded(
            StatusCode::CONFLICT,
            "mollie_payment_in_progress",
            "A payment for this invoice is already being processed",
        ));
    }
    let current_amount = invoice_amount_to_pay_on(&mut *tx, invoice_id)
        .await
        .map_err(|e| failed(e, "recheck amount to pay"))?
        .map(crate::money::round_cents)
        .filter(|value| *value > Decimal::ZERO);
    if current_amount.is_none() {
        return Err(coded(
            StatusCode::CONFLICT,
            "invoice_not_payable",
            "Nothing is left to pay on this invoice",
        ));
    }
    if let Some(existing_open) = sqlx::query(
        r#"SELECT id, checkout_url, amount_gross, currency, created_at, expires_at
           FROM mollie_payments
           WHERE invoice_id = $1
             AND mode = $2
             AND source = $3
             AND created_by IS NOT DISTINCT FROM $4
             AND payment_transaction_id IS NULL
             AND booking_problem IS NULL
             AND status = 'open'
             AND checkout_url IS NOT NULL
             AND created_at > now() - make_interval(days => $5)
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(invoice_id)
    .bind(connected.mode)
    .bind(source)
    .bind(created_by)
    .bind(ACTIVE_PAYMENT_LOOKBACK_DAYS)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| failed(e, "recheck open checkout"))?
    {
        let existing_amount: Decimal = existing_open.get("amount_gross");
        let existing_currency: String = existing_open.get("currency");
        let existing_created_at: DateTime<Utc> = existing_open.get("created_at");
        let existing_expires_at: Option<DateTime<Utc>> = existing_open.get("expires_at");
        if existing_amount == amount
            && existing_currency == currency
            && checkout_still_usable(existing_created_at, existing_expires_at)
            && let Some(existing_url) = existing_open.get::<Option<String>, _>("checkout_url")
        {
            return Ok(StartedPayment {
                payment_id: existing_open.get("id"),
                checkout_url: existing_url,
            });
        }
    }

    sqlx::query(
        r#"INSERT INTO mollie_payments
               (id, invoice_id, mollie_id, amount_gross, currency, status, mode,
                checkout_url, source, created_by, expires_at, last_synced_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, now())"#,
    )
    .bind(payment_id)
    .bind(invoice_id)
    .bind(&payment.id)
    .bind(amount)
    .bind(&currency)
    .bind(&payment.status)
    .bind(connected.mode)
    .bind(&checkout_url)
    .bind(source)
    .bind(created_by)
    .bind(payment.expires_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| failed(e, "store payment"))?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "mollie_payment_started",
            created_by,
            "invoice",
            Some(invoice_id),
            json!({
                "mollie_id": payment.id,
                "amount_gross": mollie_amount(amount),
                "currency": currency,
                "source": source,
                "mode": connected.mode,
            }),
        ),
    )
    .await
    .map_err(|e| failed(e, "audit start payment"))?;
    tx.commit()
        .await
        .map_err(|e| failed(e, "commit store payment"))?;
    Ok(StartedPayment {
        payment_id,
        checkout_url,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SyncOutcome {
    /// No payment of GMED has this id.
    Unknown,
    /// The status Mollie reports now (`paid`, `open`, `canceled`, …), plus any
    /// booking problem preventing automatic settlement on the invoice.
    Status {
        status: String,
        booking_problem: Option<String>,
    },
}

/// Inserts a billing/CEO notification for a Mollie payment that needs manual
/// review (unbooked payment, chargeback, external refund, manual capture)
/// inside the caller's transaction and returns `(notification_id, user_id)`
/// pairs for post-commit realtime delivery.
async fn insert_staff_mollie_notifications_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    invoice_id: Uuid,
    mollie_id: &str,
    problem: &str,
    amount_gross: Decimal,
    currency: &str,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let invoice_number = sqlx::query_scalar::<_, Option<String>>(
        "SELECT invoice_number FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut **tx)
    .await?
    .flatten()
    .unwrap_or_default();
    let amount_str = mollie_amount(amount_gross);
    let title = format!("Mollie payment requires attention ({invoice_number})");
    let body = format!("{problem}: {mollie_id} ({amount_str} {currency})");
    let params = json!({
        "invoice_number": invoice_number,
        "mollie_id": mollie_id,
        "problem": problem,
        "amount_gross": amount_str,
        "currency": currency,
    });
    let rows = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           SELECT u.id, 'mollie_payment_attention', $1, $2, 'invoice', $3, $4
           FROM users u
           WHERE u.is_active = true AND u.role IN ('ceo', 'billing')
           RETURNING id, user_id"#,
    )
    .bind(title)
    .bind(body)
    .bind(invoice_id)
    .bind(params)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| Some((row.try_get("id").ok()?, row.try_get("user_id").ok()?)))
        .collect())
}

async fn publish_staff_mollie_alerts(
    state: &AppState,
    invoice_id: Uuid,
    deliveries: Vec<(Uuid, Uuid)>,
) {
    for (notification_id, user_id) in deliveries {
        crate::realtime::publish_notification_event(
            state,
            user_id,
            "notification.created",
            Some(notification_id),
            json!({ "entity_type": "invoice" }),
        )
        .await;
    }
    crate::realtime::publish_invoice_event(
        state,
        None,
        "invoice.status_changed",
        invoice_id,
        json!({ "mollie_attention": true }),
    )
    .await;
}

/// Notes why a payment is not on its invoice, auditing and notifying billing/CEO
/// once per distinct reason inside one transaction. Best effort.
pub async fn mark_booking_problem(
    state: &AppState,
    row_id: Uuid,
    invoice_id: Uuid,
    mollie_id: &str,
    problem: &'static str,
    status_override: Option<&str>,
) {
    let result: Result<Vec<(Uuid, Uuid)>, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let Some(existing) = sqlx::query(
            r#"SELECT booking_problem, amount_gross, currency
               FROM mollie_payments
               WHERE id = $1 AND payment_transaction_id IS NULL
               FOR UPDATE"#,
        )
        .bind(row_id)
        .fetch_optional(&mut *tx)
        .await?
        else {
            tx.commit().await?;
            return Ok(Vec::new());
        };
        let previous_problem: Option<String> = existing.get("booking_problem");
        let transitioned = previous_problem.as_deref() != Some(problem);
        sqlx::query(
            r#"UPDATE mollie_payments
               SET booking_problem = $2,
                   status = CASE
                       WHEN status = 'paid' THEN status
                       ELSE COALESCE($3, status)
                   END,
                   last_synced_at = now(),
                   updated_at = now()
               WHERE id = $1 AND payment_transaction_id IS NULL"#,
        )
        .bind(row_id)
        .bind(problem)
        .bind(status_override)
        .execute(&mut *tx)
        .await?;
        if !transitioned {
            tx.commit().await?;
            return Ok(Vec::new());
        }
        let amount_gross: Decimal = existing.get("amount_gross");
        let currency: String = existing.get("currency");
        tracing::error!(%invoice_id, mollie_id, problem, "mollie payment not booked");
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "mollie_payment_not_booked",
                None,
                "invoice",
                Some(invoice_id),
                json!({
                    "mollie_id": mollie_id,
                    "problem": problem,
                    "amount_gross": mollie_amount(amount_gross),
                    "currency": currency,
                }),
            ),
        )
        .await?;
        let deliveries = insert_staff_mollie_notifications_tx(
            &mut tx,
            invoice_id,
            mollie_id,
            problem,
            amount_gross,
            &currency,
        )
        .await?;
        tx.commit().await?;
        Ok(deliveries)
    }
    .await;
    match result {
        Ok(deliveries) if !deliveries.is_empty() => {
            publish_staff_mollie_alerts(state, invoice_id, deliveries).await;
        }
        Ok(_) => {}
        Err(error) => tracing::error!(%error, %invoice_id, "mark mollie booking problem"),
    }
}

/// Persists post-booking Mollie refund/chargeback deltas under a row lock and
/// notifies billing/CEO when money was clawed back or refunded in Mollie.
async fn sync_post_booking_changes(
    state: &AppState,
    row_id: Uuid,
    invoice_id: Uuid,
    mollie_id: &str,
    currency: &str,
    new_refunded: Decimal,
    new_charged_back: Decimal,
) -> Result<(), Response> {
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|e| failed(e, "begin post-booking sync"))?;
    let Some(locked) = sqlx::query(
        r#"SELECT amount_refunded, amount_charged_back
           FROM mollie_payments WHERE id = $1 FOR UPDATE"#,
    )
    .bind(row_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| failed(e, "lock post-booking payment"))?
    else {
        return Ok(());
    };
    let prev_refunded: Decimal = locked.get("amount_refunded");
    let prev_charged_back: Decimal = locked.get("amount_charged_back");

    sqlx::query(
        r#"UPDATE mollie_payments
           SET amount_refunded = $2, amount_charged_back = $3,
               last_synced_at = now(), updated_at = now()
           WHERE id = $1"#,
    )
    .bind(row_id)
    .bind(new_refunded)
    .bind(new_charged_back)
    .execute(&mut *tx)
    .await
    .map_err(|e| failed(e, "store post-booking deltas"))?;

    let mut deliveries = Vec::new();
    if new_charged_back > prev_charged_back {
        let delta = new_charged_back - prev_charged_back;
        tracing::error!(
            %invoice_id,
            mollie_id,
            charged_back = %mollie_amount(new_charged_back),
            delta = %mollie_amount(delta),
            "mollie chargeback received"
        );
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "mollie_payment_chargeback",
                None,
                "invoice",
                Some(invoice_id),
                json!({
                    "mollie_id": mollie_id,
                    "amount_charged_back": mollie_amount(new_charged_back),
                    "delta_gross": mollie_amount(delta),
                    "currency": currency,
                }),
            ),
        )
        .await
        .map_err(|e| failed(e, "audit chargeback"))?;
        deliveries.extend(
            insert_staff_mollie_notifications_tx(
                &mut tx,
                invoice_id,
                mollie_id,
                "chargeback_received",
                new_charged_back,
                currency,
            )
            .await
            .map_err(|e| failed(e, "notify chargeback"))?,
        );
    } else if new_charged_back < prev_charged_back {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "mollie_payment_chargeback_reversed",
                None,
                "invoice",
                Some(invoice_id),
                json!({
                    "mollie_id": mollie_id,
                    "amount_charged_back": mollie_amount(new_charged_back),
                    "previous_charged_back": mollie_amount(prev_charged_back),
                    "currency": currency,
                }),
            ),
        )
        .await
        .map_err(|e| failed(e, "audit chargeback reversal"))?;
    }

    if new_refunded > prev_refunded {
        let delta = new_refunded - prev_refunded;
        tracing::warn!(
            %invoice_id,
            mollie_id,
            refunded = %mollie_amount(new_refunded),
            delta = %mollie_amount(delta),
            "mollie external refund detected"
        );
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "mollie_payment_refunded_externally",
                None,
                "invoice",
                Some(invoice_id),
                json!({
                    "mollie_id": mollie_id,
                    "amount_refunded": mollie_amount(new_refunded),
                    "delta_gross": mollie_amount(delta),
                    "currency": currency,
                }),
            ),
        )
        .await
        .map_err(|e| failed(e, "audit external refund"))?;
        deliveries.extend(
            insert_staff_mollie_notifications_tx(
                &mut tx,
                invoice_id,
                mollie_id,
                "refunded_in_mollie",
                new_refunded,
                currency,
            )
            .await
            .map_err(|e| failed(e, "notify external refund"))?,
        );
    }

    tx.commit()
        .await
        .map_err(|e| failed(e, "commit post-booking sync"))?;
    if !deliveries.is_empty() {
        publish_staff_mollie_alerts(state, invoice_id, deliveries).await;
    }
    Ok(())
}

/// Alerts staff when a freshly booked payment already carries an external
/// refund or chargeback (e.g. synced after a delayed webhook).
async fn alert_initial_post_booking_anomalies(
    state: &AppState,
    invoice_id: Uuid,
    mollie_id: &str,
    currency: &str,
    refunded: Decimal,
    charged_back: Decimal,
) {
    if refunded <= Decimal::ZERO && charged_back <= Decimal::ZERO {
        return;
    }
    let result: Result<Vec<(Uuid, Uuid)>, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let mut deliveries = Vec::new();
        if charged_back > Decimal::ZERO {
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "mollie_payment_chargeback",
                    None,
                    "invoice",
                    Some(invoice_id),
                    json!({
                        "mollie_id": mollie_id,
                        "amount_charged_back": mollie_amount(charged_back),
                        "currency": currency,
                    }),
                ),
            )
            .await?;
            deliveries.extend(
                insert_staff_mollie_notifications_tx(
                    &mut tx,
                    invoice_id,
                    mollie_id,
                    "chargeback_received",
                    charged_back,
                    currency,
                )
                .await?,
            );
        }
        if refunded > Decimal::ZERO {
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "mollie_payment_refunded_externally",
                    None,
                    "invoice",
                    Some(invoice_id),
                    json!({
                        "mollie_id": mollie_id,
                        "amount_refunded": mollie_amount(refunded),
                        "currency": currency,
                    }),
                ),
            )
            .await?;
            deliveries.extend(
                insert_staff_mollie_notifications_tx(
                    &mut tx,
                    invoice_id,
                    mollie_id,
                    "refunded_in_mollie",
                    refunded,
                    currency,
                )
                .await?,
            );
        }
        tx.commit().await?;
        Ok(deliveries)
    }
    .await;
    if let Ok(deliveries) = result
        && !deliveries.is_empty()
    {
        publish_staff_mollie_alerts(state, invoice_id, deliveries).await;
    }
}

/// Reads the payment back from Mollie, stores its status and books it when
/// paid (defaulting to [`SyncTrigger::StatusPoll`]).
pub async fn sync_mollie_payment(
    state: &AppState,
    mollie_id: &str,
) -> Result<SyncOutcome, Response> {
    sync_mollie_payment_with(state, mollie_id, SyncTrigger::StatusPoll).await
}

/// Reads the payment back from Mollie, handling booking, manual-capture
/// `authorized` payments, and post-booking chargeback/refund webhooks.
pub async fn sync_mollie_payment_with(
    state: &AppState,
    mollie_id: &str,
    trigger: SyncTrigger,
) -> Result<SyncOutcome, Response> {
    if !super::mollie_client::is_payment_id(mollie_id) {
        return Ok(SyncOutcome::Unknown);
    }
    let Some(row) = sqlx::query(
        r#"SELECT id, invoice_id, amount_gross, status, mode, currency, payment_transaction_id, booking_problem
           FROM mollie_payments WHERE mollie_id = $1"#,
    )
    .bind(mollie_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| failed(e, "find payment"))?
    else {
        return Ok(SyncOutcome::Unknown);
    };
    let row_id: Uuid = row.get("id");
    let invoice_id: Uuid = row.get("invoice_id");
    let row_amount_gross: Decimal = row.get("amount_gross");
    let row_mode: String = row.get("mode");
    let row_currency: String = row.get("currency");

    if row
        .get::<Option<Uuid>, _>("payment_transaction_id")
        .is_some()
    {
        // On a webhook for an already-booked payment, re-read Mollie so
        // chargebacks and dashboard refunds are audited and flagged to billing.
        if trigger == SyncTrigger::Webhook {
            match mollie_connection::current(state).await {
                Ok(Some(connected)) if connected.mode == row_mode => {
                    match connected.client.get_payment(mollie_id).await {
                        Ok(payment) => {
                            sync_post_booking_changes(
                                state,
                                row_id,
                                invoice_id,
                                mollie_id,
                                &row_currency,
                                payment.amount_refunded,
                                payment.amount_charged_back,
                            )
                            .await?;
                        }
                        Err(MollieError::Unavailable)
                        | Err(MollieError::Rejected {
                            status: 500..=599, ..
                        }) => {
                            return Err(mollie_error(MollieError::Unavailable));
                        }
                        Err(error) => {
                            tracing::warn!(
                                ?error,
                                %invoice_id,
                                mollie_id,
                                "could not inspect post-booking mollie webhook"
                            );
                        }
                    }
                }
                _ => {
                    tracing::warn!(
                        %invoice_id,
                        mollie_id,
                        "mollie disconnected or mode changed during post-booking webhook"
                    );
                }
            }
        }
        return Ok(SyncOutcome::Status {
            status: "paid".to_string(),
            booking_problem: None,
        });
    }

    // Permanent booking problem decided earlier: billing already has it in the
    // audit and notifications; asking Mollie again changes nothing.
    let existing_problem: Option<String> = row.get("booking_problem");
    if let Some(problem) = existing_problem.as_deref()
        && !matches!(problem, "unverified" | "authorized_capture_required")
    {
        return Ok(SyncOutcome::Status {
            status: row.get("status"),
            booking_problem: existing_problem,
        });
    }

    // Only the key the payment was made with can read it.
    let connected = match mollie_connection::current(state).await {
        Ok(Some(connected)) if connected.mode == row_mode => connected,
        _ => {
            if trigger != SyncTrigger::StatusPoll {
                mark_booking_problem(state, row_id, invoice_id, mollie_id, "unverified", None)
                    .await;
            }
            return Err(not_connected());
        }
    };
    let mut payment = match connected.client.get_payment(mollie_id).await {
        Ok(payment) => payment,
        Err(MollieError::Rejected { status: 404, .. }) => {
            // Another Mollie profile's key: this one does not know the payment.
            if trigger != SyncTrigger::StatusPoll {
                mark_booking_problem(state, row_id, invoice_id, mollie_id, "unverified", None)
                    .await;
            }
            return Err(not_connected());
        }
        Err(error) => return Err(mollie_error(error)),
    };

    // Methods using manual capture (e.g. Klarna or manual-capture cards) stop
    // at `authorized` until captured. Claim capture_requested_at atomically so
    // an accepted auto-capture fires at most once per authorized payment; if
    // Mollie still leaves it `authorized`, flag billing so it never silently
    // expires.
    let should_attempt_capture = payment.status == "authorized"
        && payment.capture_mode.as_deref() != Some("automatic")
        && !(trigger == SyncTrigger::StatusPoll
            && existing_problem.as_deref() == Some("authorized_capture_required"));
    if should_attempt_capture {
        let claimed_capture = sqlx::query_scalar::<_, Uuid>(
            r#"UPDATE mollie_payments
               SET capture_requested_at = now(), updated_at = now()
               WHERE id = $1
                 AND payment_transaction_id IS NULL
                 AND capture_requested_at IS NULL
               RETURNING id"#,
        )
        .bind(row_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| failed(e, "claim mollie auto-capture"))?;
        if claimed_capture.is_some() {
            match connected.client.capture_payment(mollie_id).await {
                Ok(()) => {
                    if let Ok(refreshed) = connected.client.get_payment(mollie_id).await {
                        payment = refreshed;
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        ?error,
                        %invoice_id,
                        mollie_id,
                        "mollie auto-capture of authorized payment was not accepted"
                    );
                    let _ = sqlx::query(
                        r#"UPDATE mollie_payments
                           SET capture_requested_at = NULL, updated_at = now()
                           WHERE id = $1 AND payment_transaction_id IS NULL"#,
                    )
                    .bind(row_id)
                    .execute(&state.db)
                    .await;
                }
            }
        }
    }

    if payment.status == "authorized" {
        let updated = sqlx::query(
            r#"UPDATE mollie_payments
               SET status = 'authorized', expires_at = COALESCE($2, expires_at),
                   last_synced_at = now(), updated_at = now()
               WHERE id = $1
                 AND payment_transaction_id IS NULL
                 AND status <> 'paid'"#,
        )
        .bind(row_id)
        .bind(payment.expires_at)
        .execute(&state.db)
        .await
        .map_err(|e| failed(e, "store authorized status"))?;
        if updated.rows_affected() == 0
            && let Some(current) =
                sqlx::query("SELECT status, booking_problem FROM mollie_payments WHERE id = $1")
                    .bind(row_id)
                    .fetch_optional(&state.db)
                    .await
                    .map_err(|e| failed(e, "reload authorized payment"))?
        {
            return Ok(SyncOutcome::Status {
                status: current.get("status"),
                booking_problem: current.get("booking_problem"),
            });
        }
        mark_booking_problem(
            state,
            row_id,
            invoice_id,
            mollie_id,
            "authorized_capture_required",
            Some("authorized"),
        )
        .await;
        return Ok(SyncOutcome::Status {
            status: "authorized".to_string(),
            booking_problem: Some("authorized_capture_required".to_string()),
        });
    }

    if payment.status == "paid" {
        if payment.id != mollie_id {
            mark_booking_problem(
                state,
                row_id,
                invoice_id,
                mollie_id,
                "unverified",
                Some("paid"),
            )
            .await;
            return Ok(SyncOutcome::Status {
                status: payment.status,
                booking_problem: Some("unverified".to_string()),
            });
        }
        if let Some(meta_invoice_id) = payment.metadata.get("invoice_id").and_then(Value::as_str)
            && meta_invoice_id != invoice_id.to_string()
        {
            mark_booking_problem(
                state,
                row_id,
                invoice_id,
                mollie_id,
                "unverified",
                Some("paid"),
            )
            .await;
            return Ok(SyncOutcome::Status {
                status: payment.status,
                booking_problem: Some("unverified".to_string()),
            });
        }
        if payment.currency != row_currency {
            mark_booking_problem(
                state,
                row_id,
                invoice_id,
                mollie_id,
                "currency_mismatch",
                Some("paid"),
            )
            .await;
            return Ok(SyncOutcome::Status {
                status: payment.status,
                booking_problem: Some("currency_mismatch".to_string()),
            });
        }
        if crate::money::round_cents(payment.amount) != crate::money::round_cents(row_amount_gross)
        {
            mark_booking_problem(
                state,
                row_id,
                invoice_id,
                mollie_id,
                "amount_mismatch",
                Some("paid"),
            )
            .await;
            return Ok(SyncOutcome::Status {
                status: payment.status,
                booking_problem: Some("amount_mismatch".to_string()),
            });
        }
        // A test checkout moves no money: never a receipt on PROD.
        if payment.mode != "live" && mollie_connection::is_production(state) {
            mark_booking_problem(
                state,
                row_id,
                invoice_id,
                mollie_id,
                "test_on_production",
                Some("paid"),
            )
            .await;
            return Ok(SyncOutcome::Status {
                status: payment.status,
                booking_problem: Some("test_on_production".to_string()),
            });
        }
        // Book and transition `status = 'paid'` atomically inside one DB
        // transaction so a transient DB error never leaves a `paid` row with
        // `payment_transaction_id IS NULL`.
        match book_mollie_payment(
            state,
            &OnlineReceipt {
                mollie_payment_row_id: row_id,
                amount_gross: payment.amount,
                reference: &payment.id,
                paid_at: payment.paid_at.unwrap_or_else(Utc::now),
                amount_refunded: payment.amount_refunded,
                amount_charged_back: payment.amount_charged_back,
            },
        )
        .await?
        {
            BookingResult::Booked(_) => {
                alert_initial_post_booking_anomalies(
                    state,
                    invoice_id,
                    mollie_id,
                    &row_currency,
                    payment.amount_refunded,
                    payment.amount_charged_back,
                )
                .await;
                return Ok(SyncOutcome::Status {
                    status: payment.status,
                    booking_problem: None,
                });
            }
            BookingResult::AlreadyBooked => {
                return Ok(SyncOutcome::Status {
                    status: payment.status,
                    booking_problem: None,
                });
            }
            BookingResult::InvoiceClosed => {
                return Ok(SyncOutcome::Status {
                    status: payment.status,
                    booking_problem: Some("invoice_closed".to_string()),
                });
            }
        }
    }

    // Non-paid statuses (`open`, `pending`, `canceled`, `expired`, `failed`):
    // clear any transient `unverified` marker now that Mollie answered cleanly.
    let updated = sqlx::query(
        r#"UPDATE mollie_payments
           SET status = $2,
               expires_at = COALESCE($3, expires_at),
               booking_problem = CASE WHEN booking_problem = 'unverified' THEN NULL ELSE booking_problem END,
               last_synced_at = now(),
               updated_at = now()
           WHERE id = $1
             AND payment_transaction_id IS NULL
             AND status <> 'paid'"#,
    )
    .bind(row_id)
    .bind(&payment.status)
    .bind(payment.expires_at)
    .execute(&state.db)
    .await
    .map_err(|e| failed(e, "store status"))?;
    if updated.rows_affected() == 0
        && let Some(current) =
            sqlx::query("SELECT status, booking_problem FROM mollie_payments WHERE id = $1")
                .bind(row_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| failed(e, "reload payment status"))?
    {
        return Ok(SyncOutcome::Status {
            status: current.get("status"),
            booking_problem: current.get("booking_problem"),
        });
    }
    Ok(SyncOutcome::Status {
        status: payment.status,
        booking_problem: None,
    })
}

/// Reconciles unsettled Mollie payments whose webhooks may have been missed or
/// delayed (e.g. server downtime > 26h or slow SEPA bank transfers).
pub async fn reconcile_pending_payments(state: &AppState, min_age_seconds: i32) -> usize {
    let Ok(Some(connected)) = mollie_connection::current(state).await else {
        return 0;
    };
    let ids = match sqlx::query_scalar::<_, String>(
        r#"SELECT mollie_id
           FROM mollie_payments
           WHERE payment_transaction_id IS NULL
             AND mode = $1
             AND status IN ('open', 'pending', 'authorized', 'paid')
             AND (booking_problem IS NULL OR booking_problem IN ('unverified', 'authorized_capture_required'))
             AND (
                 booking_problem IS DISTINCT FROM 'unverified'
                 OR last_synced_at IS NULL
                 OR last_synced_at < now() - interval '1 hour'
             )
             AND created_at > now() - interval '30 days'
             AND COALESCE(last_synced_at, created_at) <= now() - make_interval(secs => $2)
           ORDER BY COALESCE(last_synced_at, created_at) ASC
           LIMIT 25"#,
    )
    .bind(connected.mode)
    .bind(min_age_seconds)
    .fetch_all(&state.db)
    .await
    {
        Ok(ids) => ids,
        Err(error) => {
            tracing::warn!(%error, "load mollie payments to reconcile");
            return 0;
        }
    };
    let mut synced = 0usize;
    for mollie_id in ids {
        match sync_mollie_payment_with(state, &mollie_id, SyncTrigger::Reconciler).await {
            Ok(_) => synced += 1,
            Err(response) => {
                tracing::warn!(
                    mollie_id,
                    status = %response.status(),
                    "mollie reconcile sync failed"
                );
            }
        }
    }
    synced
}

/// Spawns the periodic Mollie reconciler (every 5 minutes, first pass 60s after boot).
pub fn spawn_reconciler(state: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            ticker.tick().await;
            let count = reconcile_pending_payments(&state, 120).await;
            if count > 0 {
                tracing::info!(count, "Reconciled unsettled Mollie payments");
            }
        }
    });
}

/// `POST /me/invoices/{invoice_id}/mollie-payment`: the patient's pay button.
async fn start_from_portal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
) -> Result<Json<Value>, Response> {
    require_payable_by_patient(&state, &auth, invoice_id).await?;
    let started = start_invoice_payment(
        &state,
        invoice_id,
        "portal",
        Some(auth.user_id),
        ReturnTo::Portal,
    )
    .await?;
    Ok(Json(json!({
        "payment_id": started.payment_id,
        "checkout_url": started.checkout_url,
    })))
}

/// `GET /me/invoices/{invoice_id}/mollie-payment/{payment_id}`: the status
/// after the return from Mollie (books a paid payment the webhook could not
/// deliver, e.g. on a local stack).
async fn portal_payment_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, payment_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, Response> {
    auth.require_any_role(&[gmed_domain::role::Role::Patient])?;
    let mollie_id = sqlx::query_scalar::<_, String>(
        "SELECT mollie_id FROM mollie_payments WHERE id = $1 AND invoice_id = $2 AND created_by = $3",
    )
    .bind(payment_id)
    .bind(invoice_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| failed(e, "find portal payment"))?
    .ok_or_else(|| coded(StatusCode::NOT_FOUND, "not_found", "Payment not found"))?;
    let (status, booking_problem) =
        match sync_mollie_payment_with(&state, &mollie_id, SyncTrigger::StatusPoll).await? {
            SyncOutcome::Status {
                status,
                booking_problem,
            } => (status, booking_problem),
            SyncOutcome::Unknown => ("unknown".to_string(), None),
        };
    Ok(Json(json!({
        "status": status,
        "booking_problem": booking_problem,
    })))
}

#[derive(Deserialize)]
struct WebhookBody {
    #[serde(default)]
    id: String,
}

/// `POST /public/mollie/webhook`: Mollie says a payment changed. 200 for an
/// unknown id (Mollie's rule, and no answer tells a guesser anything); an
/// error makes Mollie retry later.
async fn webhook(State(state): State<AppState>, Form(body): Form<WebhookBody>) -> Response {
    match sync_mollie_payment_with(&state, body.id.trim(), SyncTrigger::Webhook).await {
        Ok(_) => StatusCode::OK.into_response(),
        Err(response) => {
            tracing::warn!(status = %response.status(), "mollie webhook not processed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{checkout_still_usable, reachable_from_mollie};
    use chrono::{Duration, Utc};

    #[test]
    fn local_consoles_get_no_webhook() {
        assert!(reachable_from_mollie("https://console-dev.gmed-health.com"));
        assert!(!reachable_from_mollie("https://localhost:4177"));
        assert!(!reachable_from_mollie("https://gmed.localhost"));
        assert!(!reachable_from_mollie("https://console.gmed-health.test"));
        assert!(!reachable_from_mollie("http://127.0.0.1:3330"));
    }

    #[test]
    fn expiring_checkout_urls_are_not_reused() {
        let now = Utc::now();
        assert!(checkout_still_usable(
            now,
            Some(now + Duration::minutes(10))
        ));
        assert!(!checkout_still_usable(
            now,
            Some(now + Duration::seconds(30))
        ));
        assert!(!checkout_still_usable(
            now,
            Some(now - Duration::minutes(1))
        ));
        assert!(checkout_still_usable(now - Duration::minutes(5), None));
        assert!(!checkout_still_usable(now - Duration::minutes(20), None));
    }
}
