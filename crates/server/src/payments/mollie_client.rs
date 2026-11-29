//! The few Mollie Payments API calls GMED uses (create, read, list methods).
//! <https://docs.mollie.com/reference/payments-api>
//!
//! Amounts travel as strings with two decimals (`"123.45"`). The key goes in
//! the `Authorization: Bearer` header; it is never logged.

use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};

/// Production API base; `GMED_MOLLIE_API_URL` overrides it (tests only).
pub const MOLLIE_DEFAULT_API_URL: &str = "https://api.mollie.com/v2";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_MOLLIE_RESPONSE_BYTES: usize = 1024 * 1024;

#[derive(Debug)]
pub enum MollieError {
    /// The key was refused (401/403).
    Unauthorized,
    /// Mollie answered with an error status; the code for the UI.
    Rejected { status: u16, detail: String },
    /// Mollie could not be reached or answered with something unreadable.
    Unavailable,
}

pub struct CreatePayment {
    pub amount: Decimal,
    pub currency: String,
    pub description: String,
    pub redirect_url: String,
    /// `None` where Mollie cannot reach the server (a local stack).
    pub webhook_url: Option<String>,
    pub metadata: Value,
}

#[derive(Debug, Clone)]
pub struct MolliePayment {
    pub id: String,
    pub status: String,
    pub mode: String,
    pub amount: Decimal,
    pub currency: String,
    pub checkout_url: Option<String>,
    pub paid_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub amount_refunded: Decimal,
    pub amount_charged_back: Decimal,
    pub capture_mode: Option<String>,
    pub metadata: Value,
}

pub struct MollieClient {
    client: reqwest::Client,
    api_url: String,
    key: SecretString,
}

/// `"123.45"` for Mollie.
pub fn mollie_amount(value: Decimal) -> String {
    format!("{:.2}", crate::money::round_cents(value))
}

/// A Mollie payment id (`tr_…`): what the webhook may carry.
pub fn is_payment_id(value: &str) -> bool {
    value.len() > 3
        && value.len() <= 64
        && value.starts_with("tr_")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `test` or `live`, from the key prefix.
pub fn key_mode(key: &str) -> Option<&'static str> {
    let valid_rest = |rest: &str| {
        rest.len() >= 20
            && rest.len() <= 128
            && rest.bytes().all(|byte| byte.is_ascii_alphanumeric())
    };
    if let Some(rest) = key.strip_prefix("test_")
        && valid_rest(rest)
    {
        return Some("test");
    }
    if let Some(rest) = key.strip_prefix("live_")
        && valid_rest(rest)
    {
        return Some("live");
    }
    None
}

impl MollieClient {
    pub fn new(api_url: &str, key: SecretString) -> Result<Self, MollieError> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| MollieError::Unavailable)?;
        Ok(Self {
            client,
            api_url: api_url.trim_end_matches('/').to_string(),
            key,
        })
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Value, MollieError> {
        let response = request
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", self.key.expose_secret()),
            )
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(error = %error, "mollie request failed");
                MollieError::Unavailable
            })?;
        let status = response.status();
        if response
            .content_length()
            .is_some_and(|length| length > MAX_MOLLIE_RESPONSE_BYTES as u64)
        {
            return Err(MollieError::Unavailable);
        }
        let mut response = response;
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| MollieError::Unavailable)?
        {
            if body.len().saturating_add(chunk.len()) > MAX_MOLLIE_RESPONSE_BYTES {
                return Err(MollieError::Unavailable);
            }
            body.extend_from_slice(&chunk);
        }
        let value: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(MollieError::Unauthorized);
        }
        if !status.is_success() {
            let detail = value
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect::<String>();
            tracing::warn!(status = status.as_u16(), %detail, "mollie rejected the request");
            return Err(MollieError::Rejected {
                status: status.as_u16(),
                detail,
            });
        }
        Ok(value)
    }

    pub async fn create_payment(
        &self,
        request: &CreatePayment,
    ) -> Result<MolliePayment, MollieError> {
        let mut body = json!({
            "amount": { "currency": request.currency, "value": mollie_amount(request.amount) },
            "description": request.description,
            "redirectUrl": request.redirect_url,
            "metadata": request.metadata,
        });
        if let Some(webhook_url) = &request.webhook_url {
            body["webhookUrl"] = json!(webhook_url);
        }
        let value = self
            .send(
                self.client
                    .post(format!("{}/payments", self.api_url))
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body.to_string()),
            )
            .await?;
        parse_payment(&value).ok_or(MollieError::Unavailable)
    }

    pub async fn get_payment(&self, id: &str) -> Result<MolliePayment, MollieError> {
        if !is_payment_id(id) {
            return Err(MollieError::Rejected {
                status: 404,
                detail: String::new(),
            });
        }
        let value = self
            .send(self.client.get(format!("{}/payments/{id}", self.api_url)))
            .await?;
        parse_payment(&value).ok_or(MollieError::Unavailable)
    }

    /// Captures the full authorized amount of a manual-capture payment
    /// (`POST /v2/payments/{id}/captures`).
    pub async fn capture_payment(&self, id: &str) -> Result<(), MollieError> {
        if !is_payment_id(id) {
            return Err(MollieError::Rejected {
                status: 404,
                detail: String::new(),
            });
        }
        self.send(
            self.client
                .post(format!("{}/payments/{id}/captures", self.api_url))
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header("Idempotency-Key", format!("capture-{id}"))
                .body("{}"),
        )
        .await?;
        Ok(())
    }

    /// The payment methods enabled on the profile (also proves the key).
    pub async fn list_methods(&self) -> Result<Vec<String>, MollieError> {
        let value = self
            .send(self.client.get(format!("{}/methods", self.api_url)))
            .await?;
        Ok(value
            .pointer("/_embedded/methods")
            .and_then(Value::as_array)
            .map(|methods| {
                methods
                    .iter()
                    .filter_map(|method| {
                        method
                            .get("description")
                            .or_else(|| method.get("id"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
}

fn parse_optional_amount(value: &Value, pointer: &str) -> Decimal {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .and_then(|raw| Decimal::from_str(raw).ok())
        .map(|amount| crate::money::round_cents(amount).max(Decimal::ZERO))
        .unwrap_or(Decimal::ZERO)
}

fn parse_optional_timestamp(value: &Value, key: &str) -> Option<DateTime<Utc>> {
    value
        .get(key)
        .and_then(Value::as_str)
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|value| value.with_timezone(&Utc))
}

fn parse_payment(value: &Value) -> Option<MolliePayment> {
    let id = value.get("id")?.as_str()?.to_string();
    let amount = value.pointer("/amount/value")?.as_str()?;
    Some(MolliePayment {
        id,
        status: value.get("status")?.as_str()?.to_string(),
        mode: value
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("test")
            .to_string(),
        amount: Decimal::from_str(amount).ok()?,
        currency: value.pointer("/amount/currency")?.as_str()?.to_string(),
        checkout_url: value
            .pointer("/_links/checkout/href")
            .and_then(Value::as_str)
            .map(str::to_string),
        paid_at: parse_optional_timestamp(value, "paidAt"),
        expires_at: parse_optional_timestamp(value, "expiresAt"),
        amount_refunded: parse_optional_amount(value, "/amountRefunded/value"),
        amount_charged_back: parse_optional_amount(value, "/amountChargedBack/value"),
        capture_mode: value
            .get("captureMode")
            .and_then(Value::as_str)
            .map(str::to_string),
        metadata: value.get("metadata").cloned().unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_have_two_decimals() {
        assert_eq!(mollie_amount(Decimal::new(12345, 2)), "123.45");
        assert_eq!(mollie_amount(Decimal::new(100, 0)), "100.00");
        // Commercial rounding: half a cent rounds up.
        assert_eq!(mollie_amount(Decimal::new(10005, 3)), "10.01");
    }

    #[test]
    fn key_mode_reads_the_prefix() {
        assert_eq!(
            key_mode("test_dHar4XY7LxsDOtmnkVtjNVWXLSlXsM"),
            Some("test")
        );
        assert_eq!(
            key_mode("live_dHar4XY7LxsDOtmnkVtjNVWXLSlXsM"),
            Some("live")
        );
        assert_eq!(key_mode("test_short"), None);
        assert_eq!(key_mode("eu_live_dHar4XY7LxsDOtmnkVtjNVWXLSlXsM"), None);
        assert_eq!(key_mode("test_dHar4XY7LxsDOtmnkVtjNVW-XLSlXsM"), None);
    }

    #[test]
    fn webhook_ids_are_payment_ids_only() {
        assert!(is_payment_id("tr_WDqYK6vllg"));
        assert!(!is_payment_id("tr_"));
        assert!(!is_payment_id("tr_../../x"));
        assert!(!is_payment_id("ord_abc"));
    }

    #[test]
    fn parses_a_payment() {
        let payment = parse_payment(&json!({
            "id": "tr_abc", "status": "paid", "mode": "test",
            "amount": { "value": "10.50", "currency": "EUR" },
            "amountRefunded": { "value": "2.00", "currency": "EUR" },
            "amountChargedBack": { "value": "10.50", "currency": "EUR" },
            "captureMode": "manual",
            "paidAt": "2026-11-28T22:30:00+00:00",
            "expiresAt": "2026-11-28T22:45:00+00:00",
            "metadata": { "invoice_id": "x" },
            "_links": { "checkout": { "href": "https://www.mollie.com/checkout/x" } }
        }))
        .unwrap();
        assert_eq!(payment.amount, Decimal::new(1050, 2));
        assert_eq!(payment.amount_refunded, Decimal::new(200, 2));
        assert_eq!(payment.amount_charged_back, Decimal::new(1050, 2));
        assert_eq!(payment.capture_mode.as_deref(), Some("manual"));
        assert_eq!(
            payment.checkout_url.as_deref(),
            Some("https://www.mollie.com/checkout/x")
        );
        assert!(payment.paid_at.is_some());
        assert!(payment.expires_at.is_some());
    }
}
