//! Mollie payments of invoices: start (portal button or pay link), the
//! webhook, and the status the return page reads.
//!
//! The amount is always the server's amount to pay
//! ([`invoice_amount_to_pay`]), never the client's. Mollie's webhook carries
//! only the payment id; GMED reads the payment back from Mollie with its own
//! key and books a paid one once
//! ([`crate::routes::invoices::online_payment::book_mollie_payment`]).

use axum::{
    Extension, Form, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::mollie_client::{CreatePayment, MollieError};
use super::mollie_connection;
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::routes::invoices::advance_application::invoice_amount_to_pay;
use crate::routes::invoices::online_payment::{
    OnlineReceipt, book_mollie_payment, require_payable_by_patient,
};
use crate::state::AppState;

/// A started payment is reused for this long when the amount is unchanged
/// (a second click opens the same checkout).
const REUSE_MINUTES: i32 = 30;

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
    Router::new().route("/public/mollie/webhook", post(webhook))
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

/// Creates (or reuses) the Mollie payment of the invoice's amount to pay.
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

    if let Some(open) = sqlx::query(
        r#"SELECT id, checkout_url FROM mollie_payments
           WHERE invoice_id = $1 AND amount_gross = $2 AND currency = $3 AND mode = $4
             AND source = $5 AND status = 'open' AND checkout_url IS NOT NULL
             AND created_by IS NOT DISTINCT FROM $6
             AND created_at > now() - make_interval(mins => $7)
           ORDER BY created_at DESC LIMIT 1"#,
    )
    .bind(invoice_id)
    .bind(amount)
    .bind(&currency)
    .bind(connected.mode)
    .bind(source)
    .bind(created_by)
    .bind(REUSE_MINUTES)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| failed(e, "find open payment"))?
    {
        return Ok(StartedPayment {
            payment_id: open.get("id"),
            checkout_url: open.get("checkout_url"),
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
    sqlx::query(
        r#"INSERT INTO mollie_payments
               (id, invoice_id, mollie_id, amount_gross, currency, status, mode,
                checkout_url, source, created_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)"#,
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
    .execute(&state.db)
    .await
    .map_err(|e| failed(e, "store payment"))?;
    state.audit_sender.try_send(crate::audit::domain_event(
        "mollie_payment_started",
        created_by,
        "invoice",
        Some(invoice_id),
        json!({
            "mollie_id": payment.id,
            "amount_gross": super::mollie_client::mollie_amount(amount),
            "currency": currency,
            "source": source,
            "mode": connected.mode,
        }),
    ));
    Ok(StartedPayment {
        payment_id,
        checkout_url,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SyncOutcome {
    /// No payment of GMED has this id.
    Unknown,
    /// The status Mollie reports now (`paid`, `open`, `canceled`, …).
    Status(String),
}

/// Notes why a payment is not on its invoice, auditing each new reason once
/// (`mollie_payment_not_booked`, for billing). Best effort.
pub async fn mark_booking_problem(
    state: &AppState,
    row_id: Uuid,
    invoice_id: Uuid,
    mollie_id: &str,
    problem: &'static str,
) {
    let changed = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE mollie_payments SET booking_problem = $2, updated_at = now()
           WHERE id = $1 AND payment_transaction_id IS NULL
             AND booking_problem IS DISTINCT FROM $2
           RETURNING id"#,
    )
    .bind(row_id)
    .bind(problem)
    .fetch_optional(&state.db)
    .await;
    match changed {
        Ok(Some(_)) => {
            tracing::error!(%invoice_id, mollie_id, problem, "mollie payment not booked");
            state.audit_sender.try_send(crate::audit::domain_event(
                "mollie_payment_not_booked",
                None,
                "invoice",
                Some(invoice_id),
                json!({ "mollie_id": mollie_id, "problem": problem }),
            ));
        }
        Ok(None) => {}
        Err(error) => tracing::error!(%error, %invoice_id, "mark mollie booking problem"),
    }
}

/// Reads the payment back from Mollie, stores its status and books it when
/// paid.
pub async fn sync_mollie_payment(
    state: &AppState,
    mollie_id: &str,
) -> Result<SyncOutcome, Response> {
    if !super::mollie_client::is_payment_id(mollie_id) {
        return Ok(SyncOutcome::Unknown);
    }
    let Some(row) = sqlx::query(
        r#"SELECT id, invoice_id, status, mode, currency, payment_transaction_id, booking_problem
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
    if row
        .get::<Option<Uuid>, _>("payment_transaction_id")
        .is_some()
    {
        return Ok(SyncOutcome::Status("paid".to_string()));
    }
    // Decided before: billing has it in the audit; asking Mollie again
    // changes nothing.
    if row
        .get::<Option<String>, _>("booking_problem")
        .is_some_and(|problem| problem != "unverified")
    {
        return Ok(SyncOutcome::Status(row.get("status")));
    }
    let row_mode: String = row.get("mode");
    // Only the key the payment was made with can read it.
    let connected = match mollie_connection::current(state).await {
        Ok(Some(connected)) if connected.mode == row_mode => connected,
        _ => {
            mark_booking_problem(state, row_id, invoice_id, mollie_id, "unverified").await;
            return Err(not_connected());
        }
    };
    let payment = match connected.client.get_payment(mollie_id).await {
        Ok(payment) => payment,
        Err(MollieError::Rejected { status: 404, .. }) => {
            // Another Mollie profile's key: this one does not know the payment.
            mark_booking_problem(state, row_id, invoice_id, mollie_id, "unverified").await;
            return Err(not_connected());
        }
        Err(error) => return Err(mollie_error(error)),
    };
    sqlx::query("UPDATE mollie_payments SET status = $2, updated_at = now() WHERE id = $1")
        .bind(row_id)
        .bind(&payment.status)
        .execute(&state.db)
        .await
        .map_err(|e| failed(e, "store status"))?;
    if payment.status == "paid" {
        if payment.currency != row.get::<String, _>("currency") {
            mark_booking_problem(state, row_id, invoice_id, mollie_id, "currency_mismatch").await;
            return Ok(SyncOutcome::Status(payment.status));
        }
        // A test checkout moves no money: never a receipt on PROD.
        if payment.mode != "live" && mollie_connection::is_production(state) {
            mark_booking_problem(state, row_id, invoice_id, mollie_id, "test_on_production").await;
            return Ok(SyncOutcome::Status(payment.status));
        }
        book_mollie_payment(
            state,
            &OnlineReceipt {
                mollie_payment_row_id: row_id,
                amount_gross: payment.amount,
                reference: &payment.id,
                paid_at: payment.paid_at.unwrap_or_else(chrono::Utc::now),
            },
        )
        .await?;
    }
    Ok(SyncOutcome::Status(payment.status))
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
    let status = match sync_mollie_payment(&state, &mollie_id).await? {
        SyncOutcome::Status(status) => status,
        SyncOutcome::Unknown => "unknown".to_string(),
    };
    Ok(Json(json!({ "status": status })))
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
    match sync_mollie_payment(&state, body.id.trim()).await {
        Ok(_) => StatusCode::OK.into_response(),
        Err(response) => {
            tracing::warn!(status = %response.status(), "mollie webhook not processed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::reachable_from_mollie;

    #[test]
    fn local_consoles_get_no_webhook() {
        assert!(reachable_from_mollie("https://console-dev.gmed-health.com"));
        assert!(!reachable_from_mollie("https://localhost:4177"));
        assert!(!reachable_from_mollie("https://gmed.localhost"));
        assert!(!reachable_from_mollie("https://console.gmed-health.test"));
        assert!(!reachable_from_mollie("http://127.0.0.1:3330"));
    }
}
