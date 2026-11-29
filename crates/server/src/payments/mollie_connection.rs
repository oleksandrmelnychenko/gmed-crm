//! The Mollie connection entered on the API connections page (owner
//! 2026-11-28; every external key on `/admin/api-connections`, decision
//! 2026-10-05). The key is stored encrypted with the server key registry,
//! like the e-mail and Skribble connections, and never returned. Saving
//! checks the key against Mollie first. "Disconnect" stores a disabled row:
//! the pay buttons and the QR code disappear, and links already printed say
//! that online payment is not available.

use std::sync::{Arc, Mutex};

use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::Response,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use gmed_domain::access::capabilities::Capability;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::mollie_client::{MollieClient, MollieError, key_mode};
use crate::mail::coded;
use crate::{audit, auth::middleware::AuthUser, state::AppState};

/// (revision, mode, client) of the saved connection.
pub type Cache = Mutex<Option<(Uuid, &'static str, Arc<MollieClient>)>>;

/// Tag inside the encrypted credentials.
const SERVICE: &str = "mollie-payments-api-v2";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/payments/mollie/connection", get(status).post(save))
        .route("/payments/mollie/connection/test", post(check))
        .route("/payments/mollie/connection/disconnect", post(disconnect))
        .layer(DefaultBodyLimit::max(16 * 1024))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredCredentials {
    service: String,
    api_key: SecretString,
}

/// The saved, enabled connection.
pub struct Connected {
    pub mode: &'static str,
    pub client: Arc<MollieClient>,
}

/// The client of the saved connection; `None` when none is saved or it was
/// disconnected.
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
            crate::crypto::Domain::MollieCredentials,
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

/// Whether a saved connection is switched on (no decryption; for the PDF).
pub async fn is_enabled_on(conn: &mut sqlx::PgConnection) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT enabled FROM mollie_provider_connection WHERE singleton",
    )
    .fetch_optional(conn)
    .await?
    .unwrap_or(false))
}

/// The production console: a Mollie test key is refused there and a test
/// payment never becomes a receipt (review 2026-11-28). Conversely, non-PROD
/// environments (DEV, local) take `test_` keys only.
pub const PRODUCTION_CONSOLE_URL: &str = "https://console.gmed-health.com";

pub fn is_production(state: &AppState) -> bool {
    crate::config::is_production_env_from_process()
        || state
            .mail_config
            .console_url
            .as_deref()
            .map(|url| url.trim_end_matches('/'))
            .is_some_and(|url| url.eq_ignore_ascii_case(PRODUCTION_CONSOLE_URL))
}

fn require_admin(auth: &AuthUser) -> Result<(), Response> {
    // The same roles as the API connections page (CEO, IT admin).
    auth.require_capability(Capability::AdminSignatures)
}

fn db_error(error: sqlx::Error) -> Response {
    tracing::error!(%error, "mollie connection");
    coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
}

fn unavailable(code: &'static str) -> Response {
    coded(
        StatusCode::SERVICE_UNAVAILABLE,
        code,
        "Mollie connection unavailable",
    )
}

async fn info(state: &AppState) -> Result<Value, Response> {
    let row = sqlx::query(
        "SELECT enabled, mode, updated_at FROM mollie_provider_connection WHERE singleton",
    )
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    let connected = row
        .as_ref()
        .is_some_and(|row| row.get::<bool, _>("enabled"));
    Ok(json!({
        "provider": "mollie",
        "connected": connected,
        "mode": row.as_ref().filter(|_| connected).and_then(|row| row.get::<Option<String>, _>("mode")),
        "updated_at": row.as_ref().map(|row| row.get::<DateTime<Utc>, _>("updated_at").to_rfc3339()),
        // Mollie calls the webhook and returns the payer here.
        "console_url": state.mail_config.console_url,
    }))
}

/// `GET /payments/mollie/connection`: what is set up, without the key.
async fn status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, Response> {
    require_admin(&auth)?;
    Ok(Json(info(&state).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBody {
    api_key: SecretString,
}

fn key_error(error: MollieError) -> Response {
    match error {
        MollieError::Unauthorized => coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "mollie_key_invalid",
            "Mollie did not accept this API key",
        ),
        MollieError::Rejected { .. } | MollieError::Unavailable => {
            unavailable("mollie_unreachable")
        }
    }
}

/// `POST /payments/mollie/connection`: checks the key with Mollie, then
/// stores it.
async fn save(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: crate::routes::invoices::JsonBody<SaveBody>,
) -> Result<Json<Value>, Response> {
    require_admin(&auth)?;
    let body = crate::routes::invoices::read_json_body(body)?;
    let key = body.api_key.expose_secret().trim().to_string();
    let Some(mode) = key_mode(&key) else {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "mollie_key_format",
            "A Mollie API key starts with test_ or live_",
        ));
    };
    if mode == "test" && is_production(&state) {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "mollie_test_key_on_production",
            "The production system takes a live_ key only",
        ));
    }
    if mode == "live" && !is_production(&state) {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "mollie_live_key_on_non_production",
            "Only the production system may use a live_ key",
        ));
    }
    let client = MollieClient::new(&state.mollie_api_url, SecretString::from(key.clone()))
        .map_err(key_error)?;
    client.list_methods().await.map_err(key_error)?;

    let plaintext = json!({ "service": SERVICE, "api_key": key }).to_string();
    let (ciphertext, nonce, key_id) = state
        .message_keys
        .encrypt_str_aad(
            crate::crypto::Domain::MollieCredentials,
            b"mollie_provider_connection:singleton",
            &plaintext,
        )
        .map_err(|_| {
            coded(
                StatusCode::INTERNAL_SERVER_ERROR,
                "mollie_encryption_failed",
                "Failed",
            )
        })?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    sqlx::query(
        r#"INSERT INTO mollie_provider_connection
               (singleton, revision, enabled, mode, ciphertext, nonce, key_id, updated_by)
           VALUES (true, $1, true, $2, $3, $4, $5, $6)
           ON CONFLICT (singleton) DO UPDATE
           SET revision = EXCLUDED.revision, enabled = true, mode = EXCLUDED.mode,
               ciphertext = EXCLUDED.ciphertext, nonce = EXCLUDED.nonce,
               key_id = EXCLUDED.key_id, updated_by = EXCLUDED.updated_by,
               updated_at = now()"#,
    )
    .bind(Uuid::new_v4())
    .bind(mode)
    .bind(ciphertext)
    .bind(nonce)
    .bind(key_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "mollie_connection_saved",
            Some(auth.user_id),
            "mollie_connection",
            None,
            json!({ "mode": mode }),
        ),
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    if let Ok(mut cached) = state.mollie_connection_cache.lock() {
        *cached = None;
    }
    Ok(Json(info(&state).await?))
}

/// `POST /payments/mollie/connection/test`: the saved key still works; the
/// payment methods enabled in Mollie.
async fn check(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, Response> {
    require_admin(&auth)?;
    let connected = current(&state).await.map_err(unavailable)?.ok_or_else(|| {
        coded(
            StatusCode::CONFLICT,
            "mollie_not_connected",
            "Mollie is not connected",
        )
    })?;
    let methods = connected.client.list_methods().await.map_err(key_error)?;
    state.audit_sender.try_send(audit::domain_event(
        "mollie_connection_checked",
        Some(auth.user_id),
        "mollie_connection",
        None,
        json!({ "mode": connected.mode, "methods": methods.len() }),
    ));
    let mut body = info(&state).await?;
    body["methods"] = json!(methods);
    Ok(Json(body))
}

/// `POST /payments/mollie/connection/disconnect`: drops the key.
async fn disconnect(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, Response> {
    require_admin(&auth)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    sqlx::query(
        r#"INSERT INTO mollie_provider_connection (singleton, revision, enabled, updated_by)
           VALUES (true, $1, false, $2)
           ON CONFLICT (singleton) DO UPDATE
           SET revision = EXCLUDED.revision, enabled = false, mode = NULL,
               ciphertext = NULL, nonce = NULL, key_id = NULL,
               updated_by = EXCLUDED.updated_by, updated_at = now()"#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "mollie_connection_disconnected",
            Some(auth.user_id),
            "mollie_connection",
            None,
            json!({}),
        ),
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    if let Ok(mut cached) = state.mollie_connection_cache.lock() {
        *cached = None;
    }
    Ok(Json(info(&state).await?))
}
