use std::sync::{Arc, Mutex};

use secrecy::SecretString;
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use super::Mailer;
use crate::config::MailConfig;
use crate::state::AppState;

pub type Cache = Mutex<Option<(Uuid, Arc<Mailer>)>>;

pub const SERVICE: &str = "mail-resend-api-v1";
pub const MAX_KEY_LENGTH: usize = 512;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredCredentials {
    pub service: String,
    pub api_key: SecretString,
}

pub enum Source {
    Database,
    Disconnected {
        sender: Option<String>,
        reply_to: Option<String>,
    },
    Environment,
}

pub async fn current_mailer(state: &AppState) -> Result<Arc<Mailer>, &'static str> {
    Ok(resolve(state).await?.0)
}

pub async fn resolve(state: &AppState) -> Result<(Arc<Mailer>, Source), &'static str> {
    let row = sqlx::query(
        "SELECT revision, enabled, sender, reply_to, ciphertext, nonce, key_id
         FROM mail_provider_connection WHERE singleton",
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|_| "mail_connection_database_error")?;
    let Some(row) = row else {
        return Ok((state.mailer.clone(), Source::Environment));
    };
    if !row.get::<bool, _>("enabled") {
        let sender: Option<String> = row.get("sender");
        let reason = if sender.is_some() {
            "mail_api_key_missing"
        } else {
            "mail_disconnected"
        };
        return Ok((
            Arc::new(Mailer::off(reason)),
            Source::Disconnected {
                sender,
                reply_to: row.get("reply_to"),
            },
        ));
    }
    let revision: Uuid = row.get("revision");
    let mut cached = state
        .mail_connection_cache
        .lock()
        .map_err(|_| "mail_connection_unavailable")?;
    if let Some((cached_revision, mailer)) = cached.as_ref()
        && *cached_revision == revision
    {
        return Ok((mailer.clone(), Source::Database));
    }
    let plaintext = state
        .message_keys
        .decrypt_to_string_aad(
            &row.get::<String, _>("key_id"),
            gmed_shared::crypto::Domain::MailCredentials,
            b"mail_provider_connection:singleton",
            &row.get::<Vec<u8>, _>("ciphertext"),
            &row.get::<Vec<u8>, _>("nonce"),
        )
        .map_err(|_| "mail_connection_decryption_failed")?;
    let credentials: StoredCredentials =
        serde_json::from_str(&plaintext).map_err(|_| "mail_connection_invalid")?;
    if credentials.service != SERVICE {
        return Err("mail_connection_invalid");
    }
    let mailer = Arc::new(Mailer::new(MailConfig {
        api_key: Some(credentials.api_key),
        api_url: state.mail_config.api_url.clone(),
        from: row.get("sender"),
        reply_to: row.get("reply_to"),
        console_url: state.mail_config.console_url.clone(),
    }));
    *cached = Some((revision, mailer.clone()));
    Ok((mailer, Source::Database))
}

pub fn valid_key(key: &str) -> bool {
    (key.starts_with("eu_live_") || key.starts_with("eu_test_"))
        && key.len() <= MAX_KEY_LENGTH
        && key.len() > 9
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_eusend_shaped_keys_are_accepted() {
        assert!(valid_key("eu_live_AbC123xyz"));
        assert!(valid_key("eu_test_abc-123.def"));
        for invalid in [
            "",
            "eu_live_",
            "eu_other_abc123",
            "live_abc123456",
            "eu_live abc",
            "eu_live_ä123456",
            "tx_live_AbC123xyz",
        ] {
            assert!(!valid_key(invalid), "{invalid}");
        }
        assert!(!valid_key(&format!("eu_live_{}", "a".repeat(600))));
    }

    #[test]
    fn the_key_hint_shows_only_the_last_four_characters() {
        assert_eq!(super::super::key_hint("eu_live_secretABCD"), "…ABCD");
        assert_eq!(super::super::key_hint("abc"), "…abc");
    }
}
