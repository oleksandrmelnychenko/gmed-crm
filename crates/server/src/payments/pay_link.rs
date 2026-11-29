//! The pay link behind the QR code on an issued invoice (owner 2026-11-28).
//!
//! `/pay/<token>` opens without a sign-in and shows only the invoice number,
//! the amount to pay and the currency: no name, no services. Its button
//! starts a fresh Mollie payment of the amount to pay at that moment. The
//! token is 32 random bytes; only its SHA-256 is stored.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::Response,
    routing::get,
};
use rand::RngExt;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

use super::mollie_connection;
use super::mollie_payments::{
    ReturnTo, SyncOutcome, SyncTrigger, start_invoice_payment, sync_mollie_payment_with,
};
use crate::mail::coded;
use crate::routes::invoices::advance_application::{
    invoice_amount_to_pay, invoice_amount_to_pay_on,
};
use crate::state::AppState;

const TOKEN_BYTES: usize = 32;

pub fn public_router() -> Router<AppState> {
    Router::new()
        .route("/public/pay/{token}", get(open).post(pay))
        .layer(DefaultBodyLimit::max(8 * 1024))
}

fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn is_token(value: &str) -> bool {
    value.len() == TOKEN_BYTES * 2 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The URL to print on the invoice PDF being stored, or `None` when no QR
/// belongs on it: Mollie off, nothing to pay (including after unapplied paid
/// advances of the same order and recipient), or a link issued before (its
/// token cannot be read back). Runs inside the release transaction.
pub async fn pay_link_for_pdf(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    console_url: Option<&str>,
) -> Result<Option<String>, sqlx::Error> {
    let Some(console_url) = console_url.map(|url| url.trim_end_matches('/')) else {
        return Ok(None);
    };
    if !mollie_connection::is_enabled_on(conn).await? {
        return Ok(None);
    }
    let open = invoice_amount_to_pay_on(&mut *conn, invoice_id)
        .await?
        .map(crate::money::round_cents);
    if open.is_none_or(|open| open <= Decimal::ZERO) {
        return Ok(None);
    }
    let mut bytes = [0u8; TOKEN_BYTES];
    rand::rng().fill(&mut bytes);
    let token = hex::encode(bytes);
    let inserted = sqlx::query(
        r#"INSERT INTO invoice_pay_links (invoice_id, token_hash) VALUES ($1, $2)
           ON CONFLICT (invoice_id) DO NOTHING"#,
    )
    .bind(invoice_id)
    .bind(hash_token(&token))
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok((inserted == 1).then(|| format!("{console_url}/pay/{token}")))
}

fn not_found() -> Response {
    coded(
        StatusCode::NOT_FOUND,
        "pay_link_not_found",
        "Link not found",
    )
}

/// What the page may show of the invoice behind `token`.
/// `returned`: the payer is back from Mollie (`?done=1`).
async fn load(state: &AppState, token: &str, returned: bool) -> Result<(Uuid, Value), Response> {
    if !is_token(token) {
        return Err(not_found());
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, "pay link");
        coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
    };
    let row = sqlx::query(
        r#"SELECT invoice.id, invoice.invoice_number, invoice.currency, invoice.status,
                  invoice.total_gross, invoice.credited_amount
           FROM invoice_pay_links link
           JOIN invoices invoice ON invoice.id = link.invoice_id
           WHERE link.token_hash = $1
             AND link.revoked_at IS NULL
             AND (link.expires_at IS NULL OR link.expires_at > now())"#,
    )
    .bind(hash_token(token))
    .fetch_optional(&state.db)
    .await
    .map_err(failed)?
    .ok_or_else(not_found)?;
    let invoice_id: Uuid = row.get("id");
    let connected = mollie_connection::current(state).await.ok().flatten();

    // Sync all unsettled payments for this invoice across all channels
    // (portal or pay link, up to 14 days for SEPA transfers) when Mollie is
    // connected, including `unverified` rows and any unbooked `paid` row.
    // Debounce unauthenticated GET polls (when not returning from Mollie) so
    // repeated page reloads cannot exhaust outbound Mollie API rate limits.
    let mut in_progress = false;
    let mut sync_failed = false;
    let mut booking_problem: Option<String> = None;
    if let Some(ref conn) = connected {
        let pending_rows = sqlx::query(
            r#"SELECT mollie_id, source, status, booking_problem,
                      (last_synced_at IS NULL OR last_synced_at < now() - interval '10 seconds') AS due_for_sync
               FROM mollie_payments
               WHERE invoice_id = $1
                 AND mode = $2
                 AND payment_transaction_id IS NULL
                 AND (
                     (status IN ('open', 'pending', 'authorized')
                      AND created_at > now() - interval '14 days')
                     OR status = 'paid'
                 )
               ORDER BY created_at DESC"#,
        )
        .bind(invoice_id)
        .bind(conn.mode)
        .fetch_all(&state.db)
        .await
        .map_err(failed)?;
        for pending in pending_rows {
            let mollie_id: String = pending.get("mollie_id");
            let source: String = pending.get("source");
            let cached_status: String = pending.get("status");
            let cached_problem: Option<String> = pending.get("booking_problem");
            let due_for_sync: bool = pending.get("due_for_sync");
            if !returned && !due_for_sync {
                if let Some(problem) = cached_problem {
                    if booking_problem.is_none() {
                        booking_problem = Some(problem);
                    }
                    if matches!(cached_status.as_str(), "pending" | "authorized") {
                        in_progress = true;
                    }
                } else if matches!(cached_status.as_str(), "pending" | "authorized") {
                    in_progress = true;
                }
                continue;
            }
            match sync_mollie_payment_with(state, &mollie_id, SyncTrigger::StatusPoll).await {
                Ok(SyncOutcome::Status {
                    status,
                    booking_problem: Some(problem),
                }) => {
                    if booking_problem.is_none() {
                        booking_problem = Some(problem);
                    }
                    if matches!(status.as_str(), "pending" | "authorized") {
                        in_progress = true;
                    }
                }
                Ok(SyncOutcome::Status {
                    status,
                    booking_problem: None,
                }) => {
                    // Pending/authorized blocks a second checkout from any channel;
                    // an abandoned `open` checkout keeps the button unless the payer
                    // just returned from this pay link's checkout.
                    if matches!(status.as_str(), "pending" | "authorized")
                        || (returned && source == "pay_link" && status == "open")
                    {
                        in_progress = true;
                    }
                }
                Ok(SyncOutcome::Unknown) => {}
                Err(_) => {
                    // Mollie could not be reached to confirm whether the active
                    // checkout succeeded: do not invite a duplicate payment.
                    sync_failed = true;
                }
            }
        }
    } else {
        booking_problem = sqlx::query_scalar::<_, String>(
            r#"SELECT booking_problem
               FROM mollie_payments
               WHERE invoice_id = $1
                 AND payment_transaction_id IS NULL
                 AND booking_problem IS NOT NULL
                 AND (status = 'paid' OR booking_problem = 'authorized_capture_required')
               ORDER BY created_at DESC
               LIMIT 1"#,
        )
        .bind(invoice_id)
        .fetch_optional(&state.db)
        .await
        .map_err(failed)?;
    }

    let to_pay = invoice_amount_to_pay(&state.db, invoice_id)
        .await
        .map_err(failed)?
        .map(|amount| crate::money::round_cents(amount).max(Decimal::ZERO));
    let closed = row.get::<String, _>("status") == "cancelled"
        || row.get::<Decimal, _>("credited_amount") >= row.get::<Decimal, _>("total_gross");
    let link_state = if booking_problem.is_some() {
        "booking_problem"
    } else {
        match to_pay {
            _ if closed => "closed",
            None => "closed",
            Some(amount) if amount.is_zero() => "paid",
            Some(_) if in_progress => "processing",
            Some(_) if connected.is_none() || sync_failed => "unavailable",
            Some(_) => "payable",
        }
    };
    let mut payload = json!({
        "invoice_number": row.get::<Option<String>, _>("invoice_number"),
        "amount_to_pay": to_pay.map(super::mollie_client::mollie_amount),
        "currency": row.get::<String, _>("currency"),
        "state": link_state,
    });
    if let Some(problem) = booking_problem {
        payload["booking_problem"] = json!(problem);
    }
    Ok((invoice_id, payload))
}

/// `GET /public/pay/{token}`: number, amount to pay, currency, state.
#[derive(serde::Deserialize)]
struct OpenQuery {
    #[serde(default)]
    done: Option<String>,
}

async fn open(
    State(state): State<AppState>,
    Path(token): Path<String>,
    axum::extract::Query(query): axum::extract::Query<OpenQuery>,
) -> Result<Json<Value>, Response> {
    let returned = query.done.as_deref() == Some("1");
    Ok(Json(load(&state, &token, returned).await?.1))
}

/// `POST /public/pay/{token}`: a Mollie checkout for the amount to pay now.
async fn pay(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<Value>, Response> {
    let (invoice_id, info) = load(&state, &token, false).await?;
    if info.get("state").and_then(Value::as_str) != Some("payable") {
        return Err(coded(
            StatusCode::CONFLICT,
            "invoice_not_payable",
            "This invoice cannot be paid online",
        ));
    }
    let started = start_invoice_payment(
        &state,
        invoice_id,
        "pay_link",
        None,
        ReturnTo::PayLink(&token),
    )
    .await?;
    Ok(Json(json!({ "checkout_url": started.checkout_url })))
}

#[cfg(test)]
mod tests {
    use super::is_token;

    #[test]
    fn tokens_are_64_hex_characters() {
        assert!(is_token(&"ab".repeat(32)));
        assert!(!is_token(&"ab".repeat(31)));
        assert!(!is_token(&"zz".repeat(32)));
    }
}
