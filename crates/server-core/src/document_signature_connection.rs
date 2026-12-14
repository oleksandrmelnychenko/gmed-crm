use std::sync::{Arc, Mutex};

use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use crate::signature_provider::Provider;
use crate::state::AppState;

pub type Cache = Mutex<Option<(Uuid, Arc<Provider>)>>;
pub const CONFIG_LOCK: i64 = 5_481_913_420;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredCredentials {
    service: String,
    username: String,
    api_key: SecretString,
    mode: String,
}

pub async fn current_provider(state: &AppState) -> Result<Option<Arc<Provider>>, &'static str> {
    let row = sqlx::query("SELECT * FROM signature_provider_connection WHERE singleton=true")
        .fetch_optional(&state.db)
        .await
        .map_err(|_| "signature_connection_database_error")?;
    let Some(row) = row else {
        return Ok(state.document_signatures.clone());
    };
    if !row.get::<bool, _>("enabled") {
        return Ok(None);
    }
    let revision: Uuid = row.get("revision");
    let mut cached = state
        .document_signature_cache
        .lock()
        .map_err(|_| "signature_connection_unavailable")?;
    if let Some((cached_revision, provider)) = cached.as_ref()
        && *cached_revision == revision
    {
        return Ok(Some(provider.clone()));
    }
    let plaintext = state
        .message_keys
        .decrypt_to_string_aad(
            &row.get::<String, _>("key_id"),
            gmed_shared::crypto::Domain::SignatureCredentials,
            b"signature_provider_connection:singleton",
            &row.get::<Vec<u8>, _>("ciphertext"),
            &row.get::<Vec<u8>, _>("nonce"),
        )
        .map_err(|_| "signature_connection_decryption_failed")?;
    let credentials: StoredCredentials =
        serde_json::from_str(&plaintext).map_err(|_| "signature_connection_invalid")?;
    if credentials.service != "document-signatures-DE-v1" {
        return Err("signature_connection_invalid");
    }
    let provider = Arc::new(Provider::new(
        credentials.username,
        credentials.api_key.expose_secret().to_string(),
        &credentials.mode,
    )?);
    if provider.account != row.get::<String, _>("provider_account") {
        return Err("signature_connection_invalid");
    }
    *cached = Some((revision, provider.clone()));
    Ok(Some(provider))
}
