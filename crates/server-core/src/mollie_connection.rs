use std::sync::{Arc, Mutex};

use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use crate::mollie_client::{MollieClient, key_mode};
use crate::state::AppState;

pub type Cache = Mutex<Option<(Uuid, &'static str, Arc<MollieClient>)>>;

pub const SERVICE: &str = "mollie-payments-api-v2";
pub const PRODUCTION_CONSOLE_URL: &str = "https://console.gmed-health.com";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredCredentials {
    service: String,
    api_key: SecretString,
}

pub struct Connected {
    pub mode: &'static str,
    pub client: Arc<MollieClient>,
}

pub async fn current(state: &AppState) -> Result<Option<Connected>, &'static str> {
    let row = sqlx::query(
        "SELECT revision, enabled, mode, ciphertext, nonce, key_id
         FROM mollie_provider_connection WHERE singleton",
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|_| "mollie_connection_database_error")?;
    let Some(row) = row.filter(|row| row.get::<bool, _>("enabled")) else {
        return Ok(None);
    };
    let revision: Uuid = row.get("revision");
    {
        let cached = state
            .mollie_connection_cache
            .lock()
            .map_err(|_| "mollie_connection_unavailable")?;
        if let Some((cached_revision, mode, client)) = cached.as_ref()
            && *cached_revision == revision
        {
            return Ok(Some(Connected {
                mode,
                client: client.clone(),
            }));
        }
    }
    let plaintext = state
        .message_keys
        .decrypt_to_string_aad(
            &row.get::<String, _>("key_id"),
            gmed_shared::crypto::Domain::MollieCredentials,
            b"mollie_provider_connection:singleton",
            &row.get::<Vec<u8>, _>("ciphertext"),
            &row.get::<Vec<u8>, _>("nonce"),
        )
        .map_err(|_| "mollie_connection_decryption_failed")?;
    let credentials: StoredCredentials =
        serde_json::from_str(&plaintext).map_err(|_| "mollie_connection_invalid")?;
    if credentials.service != SERVICE {
        return Err("mollie_connection_invalid");
    }
    let mode = key_mode(credentials.api_key.expose_secret()).ok_or("mollie_connection_invalid")?;
    let client = Arc::new(
        MollieClient::new(&state.mollie_api_url, credentials.api_key)
            .map_err(|_| "mollie_connection_unavailable")?,
    );
    if let Ok(mut cached) = state.mollie_connection_cache.lock() {
        *cached = Some((revision, mode, client.clone()));
    }
    Ok(Some(Connected { mode, client }))
}

pub async fn is_enabled_on(conn: &mut sqlx::PgConnection) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT enabled FROM mollie_provider_connection WHERE singleton",
    )
    .fetch_optional(conn)
    .await?
    .unwrap_or(false))
}

pub fn is_production(state: &AppState) -> bool {
    crate::config::is_production_env_from_process()
        || state
            .mail_config
            .console_url
            .as_deref()
            .map(|url| url.trim_end_matches('/'))
            .is_some_and(|url| url.eq_ignore_ascii_case(PRODUCTION_CONSOLE_URL))
}
