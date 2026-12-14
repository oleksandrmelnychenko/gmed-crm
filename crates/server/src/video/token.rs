use chrono::{DateTime, Utc};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use uuid::Uuid;

pub use gmed_ops_core::video::token::{ADMIN_TOKEN_SECONDS, JOIN_TOKEN_SECONDS, WebhookAuthError};

pub fn join_token(
    api_key: &str,
    secret: &SecretString,
    room: &str,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> String {
    gmed_ops_core::video::token::join_token(api_key, secret.expose_secret(), room, user_id, now)
}

#[allow(dead_code)]
pub(crate) fn admin_token(
    api_key: &str,
    secret: &SecretString,
    video: Value,
    now: DateTime<Utc>,
) -> String {
    gmed_ops_core::video::token::admin_token(api_key, secret.expose_secret(), video, now)
}

pub fn verify_webhook(
    api_key: &str,
    secret: &SecretString,
    authorization: &str,
    body: &[u8],
    now: DateTime<Utc>,
) -> Result<(), WebhookAuthError> {
    gmed_ops_core::video::token::verify_webhook(
        api_key,
        secret.expose_secret(),
        authorization,
        body,
        now,
    )
}
