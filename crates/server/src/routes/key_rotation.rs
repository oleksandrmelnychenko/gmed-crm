//! Encryption key rotation across all database stores and on-disk blobs.
//!
//! Operator workflow:
//!   1. Generate a new key, add it to MESSAGE_ENCRYPTION_KEYS, set
//!      MESSAGE_ENCRYPTION_KEY_ACTIVE to the new id, restart.
//!   2. New writes are sealed with the new id automatically (with HKDF domain
//!      separation and AAD binding).
//!   3. Call POST /admin/security/key-rotation/rewrap repeatedly (or wait for
//!      the periodic background sweep) until GET /admin/security/key-rotation/status
//!      reports the old key in `safe_to_retire_keys`.
//!   4. Remove the old key from MESSAGE_ENCRYPTION_KEYS, restart again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use sqlx::{PgPool, Row};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::audit::AuditContext;
use crate::auth::middleware::AuthUser;
use crate::crypto::{BlobState, Domain, KeyRegistry, LEGACY_KEY_ID, blob_key_id};
use crate::routes::messages::{message_attachment_aad, message_body_aad};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;

const DOCUMENTS_UPLOAD_DIR: &str = "uploads/documents";

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/admin/security/key-rotation/status",
            get(key_rotation_status),
        )
        .route(
            "/admin/security/key-rotation/rewrap",
            post(rewrap_messages_handler),
        )
}

#[derive(Deserialize)]
struct RewrapQuery {
    /// How many rows/files to process per store in a single call (default 500, max 5000).
    #[serde(default)]
    batch_size: Option<i64>,
}

async fn key_rotation_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    match collect_key_distribution(&state.db, &state.message_keys).await {
        Ok(payload) => Json(payload).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "key rotation status");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load key rotation status",
            )
        }
    }
}

async fn rewrap_messages_handler(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    audit_ctx: Option<Extension<AuditContext>>,
    Query(q): Query<RewrapQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    let batch = q.batch_size.unwrap_or(500).clamp(1, 5_000);
    let mut report = match rewrap_messages(&state.db, &state.message_keys, batch).await {
        Ok(report) => report,
        Err(RewrapError::Sql(e)) => {
            tracing::error!(error = %e, "rewrap sql");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Database error");
        }
        Err(RewrapError::Decrypt(id)) => {
            tracing::error!(entity_id = %id, "rewrap decrypt failed");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decrypt a row during rewrap",
            );
        }
        Err(RewrapError::Encrypt) => {
            tracing::error!("rewrap encrypt failed");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt during rewrap",
            );
        }
    };

    match rewrap_document_files(
        &state.message_keys,
        Path::new(DOCUMENTS_UPLOAD_DIR),
        batch as usize,
    )
    .await
    {
        Ok(doc_report) => {
            report.documents_sealed_plaintext = doc_report.sealed_plaintext;
            report.documents_rewrapped = doc_report.rewrapped;
            report.documents_failed = doc_report.failed;
        }
        Err(e) => {
            tracing::warn!(error = %e, "document blob rewrap during admin trigger");
        }
    }

    if let Some(Extension(ctx)) = audit_ctx {
        ctx.set_action("key_rotation_rewrap");
        ctx.set_context(serde_json::json!({
            "active_key_id": report.active_key_id,
            "batch_size": report.batch_size,
            "messages_rewrapped": report.messages_rewrapped,
            "attachments_rewrapped": report.attachments_rewrapped,
            "documents_rewrapped": report.documents_rewrapped,
            "documents_sealed_plaintext": report.documents_sealed_plaintext,
            "remaining_old_rows": report.remaining_old_rows,
        }));
    }

    Json(report).into_response()
}

#[derive(Debug)]
pub enum RewrapError {
    Sql(sqlx::Error),
    Decrypt(Uuid),
    Encrypt,
}

impl From<sqlx::Error> for RewrapError {
    fn from(e: sqlx::Error) -> Self {
        RewrapError::Sql(e)
    }
}

#[derive(serde::Serialize)]
pub struct RewrapReport {
    pub active_key_id: String,
    pub batch_size: i64,
    pub messages_rewrapped: u64,
    pub attachments_rewrapped: u64,
    pub documents_sealed_plaintext: u64,
    pub documents_rewrapped: u64,
    pub documents_failed: u64,
    pub remaining_old_rows: i64,
}

async fn write_new_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600);
    }
    let mut file = opts.open(path).await?;
    file.write_all(bytes).await?;
    file.sync_all().await?;
    Ok(())
}

fn new_rotated_storage_key(old_key: &str) -> String {
    let parent = Path::new(old_key).parent();
    let ext = Path::new(old_key)
        .extension()
        .and_then(|v| v.to_str())
        .filter(|v| v.len() <= 16 && v.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(|v| format!(".{v}"))
        .unwrap_or_default();
    let filename = format!("{}_rot{ext}", Uuid::new_v4());
    match parent {
        Some(dir) if !dir.as_os_str().is_empty() => format!("{}/{filename}", dir.to_string_lossy()),
        _ => filename,
    }
}

fn is_safe_relative_storage_key(key: &str) -> bool {
    if key.is_empty() || key.contains('\0') {
        return false;
    }
    let path = Path::new(key);
    !path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

async fn rewrap_mollie_connection(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
) -> Result<u64, RewrapError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query(
        r#"SELECT revision, ciphertext, nonce, key_id
           FROM mollie_provider_connection
           WHERE singleton AND enabled
             AND key_id IS NOT NULL AND key_id <> $1
             AND ciphertext IS NOT NULL AND nonce IS NOT NULL
           FOR UPDATE"#,
    )
    .bind(active)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(0);
    };
    let revision: Uuid = row.try_get("revision").unwrap_or_else(|_| Uuid::nil());
    let old_key_id: String = row.try_get("key_id")?;
    let old_ct: Vec<u8> = row.try_get("ciphertext")?;
    let old_nonce: Vec<u8> = row.try_get("nonce")?;
    let pt = registry
        .decrypt_aad_zeroizing(
            &old_key_id,
            Domain::MollieCredentials,
            b"mollie_provider_connection:singleton",
            &old_ct,
            &old_nonce,
        )
        .map_err(|_| RewrapError::Decrypt(revision))?;
    let (new_ct, new_nonce, _) = registry
        .encrypt_aad(
            Domain::MollieCredentials,
            b"mollie_provider_connection:singleton",
            &pt,
        )
        .map_err(|_| RewrapError::Encrypt)?;
    sqlx::query(
        r#"UPDATE mollie_provider_connection
           SET revision = $1, ciphertext = $2, nonce = $3, key_id = $4, updated_at = now()
           WHERE singleton"#,
    )
    .bind(Uuid::new_v4())
    .bind(new_ct)
    .bind(new_nonce)
    .bind(active)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(1)
}

async fn rewrap_mail_connection(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
) -> Result<u64, RewrapError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query(
        r#"SELECT revision, ciphertext, nonce, key_id
           FROM mail_provider_connection
           WHERE singleton AND enabled
             AND key_id IS NOT NULL AND key_id <> $1
             AND ciphertext IS NOT NULL AND nonce IS NOT NULL
           FOR UPDATE"#,
    )
    .bind(active)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(0);
    };
    let revision: Uuid = row.try_get("revision").unwrap_or_else(|_| Uuid::nil());
    let old_key_id: String = row.try_get("key_id")?;
    let old_ct: Vec<u8> = row.try_get("ciphertext")?;
    let old_nonce: Vec<u8> = row.try_get("nonce")?;
    let pt = registry
        .decrypt_aad_zeroizing(
            &old_key_id,
            Domain::MailCredentials,
            b"mail_provider_connection:singleton",
            &old_ct,
            &old_nonce,
        )
        .map_err(|_| RewrapError::Decrypt(revision))?;
    let (new_ct, new_nonce, _) = registry
        .encrypt_aad(
            Domain::MailCredentials,
            b"mail_provider_connection:singleton",
            &pt,
        )
        .map_err(|_| RewrapError::Encrypt)?;
    sqlx::query(
        r#"UPDATE mail_provider_connection
           SET revision = $1, ciphertext = $2, nonce = $3, key_id = $4, updated_at = now()
           WHERE singleton"#,
    )
    .bind(Uuid::new_v4())
    .bind(new_ct)
    .bind(new_nonce)
    .bind(active)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(1)
}

async fn rewrap_signature_connection(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
) -> Result<u64, RewrapError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query(
        r#"SELECT revision, ciphertext, nonce, key_id
           FROM signature_provider_connection
           WHERE singleton AND enabled
             AND key_id IS NOT NULL AND key_id <> $1
             AND ciphertext IS NOT NULL AND nonce IS NOT NULL
           FOR UPDATE"#,
    )
    .bind(active)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(0);
    };
    let revision: Uuid = row.try_get("revision").unwrap_or_else(|_| Uuid::nil());
    let old_key_id: String = row.try_get("key_id")?;
    let old_ct: Vec<u8> = row.try_get("ciphertext")?;
    let old_nonce: Vec<u8> = row.try_get("nonce")?;
    let pt = registry
        .decrypt_aad_zeroizing(
            &old_key_id,
            Domain::SignatureCredentials,
            b"signature_provider_connection:singleton",
            &old_ct,
            &old_nonce,
        )
        .map_err(|_| RewrapError::Decrypt(revision))?;
    let (new_ct, new_nonce, _) = registry
        .encrypt_aad(
            Domain::SignatureCredentials,
            b"signature_provider_connection:singleton",
            &pt,
        )
        .map_err(|_| RewrapError::Encrypt)?;
    sqlx::query(
        r#"UPDATE signature_provider_connection
           SET revision = $1, ciphertext = $2, nonce = $3, key_id = $4, updated_at = now()
           WHERE singleton"#,
    )
    .bind(Uuid::new_v4())
    .bind(new_ct)
    .bind(new_nonce)
    .bind(active)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(1)
}

async fn rewrap_datev_connections(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
    batch_size: i64,
) -> Result<u64, RewrapError> {
    let mut count = 0u64;

    // 1. Singleton datev_read_connection (both client credentials and OAuth tokens).
    {
        let mut tx = pool.begin().await?;
        let row = sqlx::query(
            r#"SELECT revision, ciphertext, nonce, key_id,
                      token_ciphertext, token_nonce, token_key_id
               FROM datev_read_connection
               WHERE singleton
                 AND (key_id <> $1 OR (token_key_id IS NOT NULL AND token_key_id <> $1))
               FOR UPDATE"#,
        )
        .bind(active)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = row {
            let revision: Uuid = row.try_get("revision").unwrap_or_else(|_| Uuid::nil());
            let old_key_id: String = row.try_get("key_id")?;
            if old_key_id != active {
                let old_ct: Vec<u8> = row.try_get("ciphertext")?;
                let old_nonce: Vec<u8> = row.try_get("nonce")?;
                let pt = registry
                    .decrypt_aad_zeroizing(
                        &old_key_id,
                        Domain::DatevCredentials,
                        b"datev:datev-credentials-v1",
                        &old_ct,
                        &old_nonce,
                    )
                    .map_err(|_| RewrapError::Decrypt(revision))?;
                let (new_ct, new_nonce, _) = registry
                    .encrypt_aad(Domain::DatevCredentials, b"datev:datev-credentials-v1", &pt)
                    .map_err(|_| RewrapError::Encrypt)?;
                sqlx::query(
                    r#"UPDATE datev_read_connection
                       SET ciphertext = $1, nonce = $2, key_id = $3, updated_at = now()
                       WHERE singleton"#,
                )
                .bind(new_ct)
                .bind(new_nonce)
                .bind(active)
                .execute(&mut *tx)
                .await?;
                count += 1;
            }
            let token_key_id: Option<String> = row.try_get("token_key_id").ok().flatten();
            if let Some(old_tok_key) = token_key_id.filter(|k| k != active)
                && let (Some(old_ct), Some(old_nonce)) = (
                    row.try_get::<Option<Vec<u8>>, _>("token_ciphertext")
                        .ok()
                        .flatten(),
                    row.try_get::<Option<Vec<u8>>, _>("token_nonce")
                        .ok()
                        .flatten(),
                )
            {
                let pt = registry
                    .decrypt_aad_zeroizing(
                        &old_tok_key,
                        Domain::DatevCredentials,
                        b"datev:datev-tokens-v1",
                        &old_ct,
                        &old_nonce,
                    )
                    .map_err(|_| RewrapError::Decrypt(revision))?;
                let (new_ct, new_nonce, _) = registry
                    .encrypt_aad(Domain::DatevCredentials, b"datev:datev-tokens-v1", &pt)
                    .map_err(|_| RewrapError::Encrypt)?;
                sqlx::query(
                    r#"UPDATE datev_read_connection
                       SET token_ciphertext = $1, token_nonce = $2, token_key_id = $3, updated_at = now()
                       WHERE singleton"#,
                )
                .bind(new_ct)
                .bind(new_nonce)
                .bind(active)
                .execute(&mut *tx)
                .await?;
                count += 1;
            }
        }
        tx.commit().await?;
    }

    // 2. Unexpired datev_oauth_pending rows.
    {
        let mut tx = pool.begin().await?;
        let rows = sqlx::query(
            r#"SELECT state_hash, actor_id, ciphertext, nonce, key_id
               FROM datev_oauth_pending
               WHERE expires_at > now() AND key_id <> $1
               LIMIT $2
               FOR UPDATE SKIP LOCKED"#,
        )
        .bind(active)
        .bind(batch_size)
        .fetch_all(&mut *tx)
        .await?;
        for row in rows {
            let state_hash: String = row.try_get("state_hash")?;
            let actor_id: Uuid = row.try_get("actor_id").unwrap_or_else(|_| Uuid::nil());
            let old_key_id: String = row.try_get("key_id")?;
            let old_ct: Vec<u8> = row.try_get("ciphertext")?;
            let old_nonce: Vec<u8> = row.try_get("nonce")?;
            let pt = registry
                .decrypt_aad_zeroizing(
                    &old_key_id,
                    Domain::DatevOauthPending,
                    b"datev:datev-pending-v1",
                    &old_ct,
                    &old_nonce,
                )
                .map_err(|_| RewrapError::Decrypt(actor_id))?;
            let (new_ct, new_nonce, _) = registry
                .encrypt_aad(Domain::DatevOauthPending, b"datev:datev-pending-v1", &pt)
                .map_err(|_| RewrapError::Encrypt)?;
            sqlx::query(
                r#"UPDATE datev_oauth_pending
                   SET ciphertext = $1, nonce = $2, key_id = $3
                   WHERE state_hash = $4"#,
            )
            .bind(new_ct)
            .bind(new_nonce)
            .bind(active)
            .bind(state_hash)
            .execute(&mut *tx)
            .await?;
            count += 1;
        }
        tx.commit().await?;
    }

    Ok(count)
}

async fn rewrap_user_totp(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
    batch_size: i64,
) -> Result<u64, RewrapError> {
    let mut tx = pool.begin().await?;
    let rows = sqlx::query(
        r#"SELECT user_id, secret_ciphertext, secret_nonce, secret_key_id
           FROM user_totp
           WHERE secret_key_id <> $1
           ORDER BY updated_at
           LIMIT $2
           FOR UPDATE SKIP LOCKED"#,
    )
    .bind(active)
    .bind(batch_size)
    .fetch_all(&mut *tx)
    .await?;

    let mut count = 0u64;
    for row in rows {
        let user_id: Uuid = row.try_get("user_id")?;
        let old_key_id: String = row.try_get("secret_key_id")?;
        let old_ct: Vec<u8> = row.try_get("secret_ciphertext")?;
        let old_nonce: Vec<u8> = row.try_get("secret_nonce")?;
        let aad = format!("user_totp:{user_id}");
        let pt = registry
            .decrypt_aad_zeroizing(
                &old_key_id,
                Domain::Totp,
                aad.as_bytes(),
                &old_ct,
                &old_nonce,
            )
            .map_err(|_| RewrapError::Decrypt(user_id))?;
        let (new_ct, new_nonce, _) = registry
            .encrypt_aad(Domain::Totp, aad.as_bytes(), &pt)
            .map_err(|_| RewrapError::Encrypt)?;
        sqlx::query(
            r#"UPDATE user_totp
               SET secret_ciphertext = $1, secret_nonce = $2, secret_key_id = $3, updated_at = now()
               WHERE user_id = $4"#,
        )
        .bind(new_ct)
        .bind(new_nonce)
        .bind(active)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
        count += 1;
    }
    tx.commit().await?;
    Ok(count)
}

async fn rewrap_internal_notes(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
    batch_size: i64,
) -> Result<u64, RewrapError> {
    let mut tx = pool.begin().await?;
    let rows = sqlx::query(
        r#"SELECT id, title, body, title_ciphertext, title_nonce,
                  body_ciphertext, body_nonce, encryption_key_id
           FROM internal_notes
           WHERE (encryption_key_id IS NOT NULL AND encryption_key_id <> $1)
              OR (title_ciphertext IS NULL AND title <> '')
           ORDER BY updated_at
           LIMIT $2
           FOR UPDATE SKIP LOCKED"#,
    )
    .bind(active)
    .bind(batch_size)
    .fetch_all(&mut *tx)
    .await?;

    let mut count = 0u64;
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let old_key_id: Option<String> = row.try_get("encryption_key_id").ok().flatten();
        let title_aad = super::internal_notes::note_title_aad(id);
        let body_aad = super::internal_notes::note_body_aad(id);

        let title_plain = match (
            &old_key_id,
            row.try_get::<Option<Vec<u8>>, _>("title_ciphertext")
                .ok()
                .flatten(),
            row.try_get::<Option<Vec<u8>>, _>("title_nonce")
                .ok()
                .flatten(),
        ) {
            (Some(kid), Some(ct), Some(nonce)) => registry
                .decrypt_to_string_aad(
                    kid,
                    Domain::InternalNotes,
                    title_aad.as_bytes(),
                    &ct,
                    &nonce,
                )
                .map_err(|_| RewrapError::Decrypt(id))?,
            _ => row.try_get::<String, _>("title").unwrap_or_default(),
        };

        let body_plain: Option<String> = match (
            &old_key_id,
            row.try_get::<Option<Vec<u8>>, _>("body_ciphertext")
                .ok()
                .flatten(),
            row.try_get::<Option<Vec<u8>>, _>("body_nonce")
                .ok()
                .flatten(),
        ) {
            (Some(kid), Some(ct), Some(nonce)) => Some(
                registry
                    .decrypt_to_string_aad(
                        kid,
                        Domain::InternalNotes,
                        body_aad.as_bytes(),
                        &ct,
                        &nonce,
                    )
                    .map_err(|_| RewrapError::Decrypt(id))?,
            ),
            _ => row.try_get::<Option<String>, _>("body").ok().flatten(),
        };

        let (new_title_ct, new_title_nonce, _) = registry
            .encrypt_str_aad(Domain::InternalNotes, title_aad.as_bytes(), &title_plain)
            .map_err(|_| RewrapError::Encrypt)?;
        let (new_body_ct, new_body_nonce) = match body_plain.as_deref() {
            Some(text) if !text.is_empty() => {
                let (ct, nonce, _) = registry
                    .encrypt_str_aad(Domain::InternalNotes, body_aad.as_bytes(), text)
                    .map_err(|_| RewrapError::Encrypt)?;
                (Some(ct), Some(nonce))
            }
            _ => (None, None),
        };

        sqlx::query(
            r#"UPDATE internal_notes
               SET title = '', body = NULL,
                   title_ciphertext = $1, title_nonce = $2,
                   body_ciphertext = $3, body_nonce = $4,
                   encryption_key_id = $5
               WHERE id = $6"#,
        )
        .bind(new_title_ct)
        .bind(new_title_nonce)
        .bind(new_body_ct.as_deref())
        .bind(new_body_nonce.as_deref())
        .bind(active)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        count += 1;
    }
    tx.commit().await?;
    Ok(count)
}

async fn rewrap_notification_channels(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
    batch_size: i64,
) -> Result<u64, RewrapError> {
    let mut tx = pool.begin().await?;
    let rows = sqlx::query(
        r#"SELECT id, config, config_ciphertext, config_nonce, config_key_id
           FROM notification_channels
           WHERE (config_key_id IS NOT NULL AND config_key_id <> $1)
              OR config_ciphertext IS NULL
           ORDER BY created_at
           LIMIT $2
           FOR UPDATE SKIP LOCKED"#,
    )
    .bind(active)
    .bind(batch_size)
    .fetch_all(&mut *tx)
    .await?;

    let mut count = 0u64;
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let aad = super::notifications::notification_channel_aad(id);
        let config_value: serde_json::Value = match (
            row.try_get::<Option<String>, _>("config_key_id")
                .ok()
                .flatten(),
            row.try_get::<Option<Vec<u8>>, _>("config_ciphertext")
                .ok()
                .flatten(),
            row.try_get::<Option<Vec<u8>>, _>("config_nonce")
                .ok()
                .flatten(),
        ) {
            (Some(kid), Some(ct), Some(nonce)) => {
                let decrypted = registry
                    .decrypt_aad_zeroizing(
                        &kid,
                        Domain::NotificationChannels,
                        aad.as_bytes(),
                        &ct,
                        &nonce,
                    )
                    .map_err(|_| RewrapError::Decrypt(id))?;
                serde_json::from_slice(&decrypted).map_err(|_| RewrapError::Decrypt(id))?
            }
            _ => row
                .try_get("config")
                .unwrap_or_else(|_| serde_json::json!({})),
        };
        let raw_bytes = zeroize::Zeroizing::new(
            serde_json::to_vec(&config_value).map_err(|_| RewrapError::Encrypt)?,
        );
        let masked = crate::routes::notifications::masked_config(&config_value);
        let (new_ct, new_nonce, _) = registry
            .encrypt_aad(Domain::NotificationChannels, aad.as_bytes(), &raw_bytes)
            .map_err(|_| RewrapError::Encrypt)?;
        sqlx::query(
            r#"UPDATE notification_channels
               SET config = $5, config_ciphertext = $1, config_nonce = $2, config_key_id = $3
               WHERE id = $4"#,
        )
        .bind(new_ct)
        .bind(new_nonce)
        .bind(active)
        .bind(id)
        .bind(&masked)
        .execute(&mut *tx)
        .await?;
        count += 1;
    }
    tx.commit().await?;
    Ok(count)
}

/// Rotates inner + outer encryption layers for tables storing files in
/// `uploads/documents/{storage_key}` with `file_nonce` and `encryption_key_id`
/// (`internal_note_attachments` and `concierge_operational_task_attachments`).
#[allow(clippy::too_many_arguments)]
async fn rewrap_double_encrypted_attachments(
    pool: &PgPool,
    registry: &KeyRegistry,
    active: &str,
    batch_size: i64,
    table: &'static str,
    parent_col: &'static str,
    domain: Domain,
    aad_prefix: &'static str,
    extra_filter: &'static str,
) -> Result<u64, RewrapError> {
    let doc_dir = Path::new(DOCUMENTS_UPLOAD_DIR);
    let mut rotated = 0u64;
    let max_scanned = (batch_size.max(1) as u64).saturating_mul(10);
    let mut scanned = 0u64;
    let mut cursor: Option<(chrono::DateTime<chrono::Utc>, Uuid)> = None;

    while (rotated as i64) < batch_size && scanned < max_scanned {
        let select_ids_sql = format!(
            "SELECT id, created_at FROM {table} \
             WHERE encryption_key_id <> $1 {extra_filter} \
               AND ($3::timestamptz IS NULL OR (created_at, id) > ($3, $4)) \
             ORDER BY created_at, id LIMIT $2"
        );
        let candidates = sqlx::query(sqlx::AssertSqlSafe(select_ids_sql))
            .bind(active)
            .bind(batch_size)
            .bind(cursor.map(|(ts, _)| ts))
            .bind(cursor.map(|(_, id)| id))
            .fetch_all(pool)
            .await?;
        if candidates.is_empty() {
            break;
        }
        let fetched_len = candidates.len();

        for candidate in candidates {
            let id: Uuid = candidate.try_get("id")?;
            let created_at: chrono::DateTime<chrono::Utc> = candidate.try_get("created_at")?;
            cursor = Some((created_at, id));
            scanned += 1;
            if (rotated as i64) >= batch_size || scanned > max_scanned {
                break;
            }

            let mut tx = pool.begin().await?;
            let lock_sql = format!(
                "SELECT {parent_col} AS parent_id, storage_key, file_nonce, encryption_key_id \
                 FROM {table} WHERE id = $1 AND encryption_key_id <> $2 {extra_filter} FOR UPDATE SKIP LOCKED"
            );
            let Some(row) = sqlx::query(sqlx::AssertSqlSafe(lock_sql))
                .bind(id)
                .bind(active)
                .fetch_optional(&mut *tx)
                .await?
            else {
                tx.commit().await?;
                continue;
            };

            let parent_id: Uuid = row.try_get("parent_id")?;
            let old_storage_key: String = row.try_get("storage_key")?;
            let old_nonce: Vec<u8> = row.try_get("file_nonce")?;
            let old_key_id: String = row.try_get("encryption_key_id")?;

            if !is_safe_relative_storage_key(&old_storage_key) {
                tracing::warn!(table, attachment_id = %id, "rewrap: unsafe storage_key, skipping");
                tx.commit().await?;
                continue;
            }
            let old_path = doc_dir.join(&old_storage_key);
            let raw_on_disk = match tokio::fs::read(&old_path).await {
                Ok(bytes) => bytes,
                Err(e) => {
                    tracing::warn!(error = %e, table, attachment_id = %id, "rewrap: attachment file missing, skipping");
                    tx.commit().await?;
                    continue;
                }
            };

            // Unwrap outer document blob envelope, then inner DB-keyed layer.
            let inner_ct = registry
                .open_blob(&raw_on_disk)
                .map_err(|_| RewrapError::Decrypt(id))?;
            let aad = format!("{aad_prefix}:{parent_id}:{id}");
            let plaintext = registry
                .decrypt_aad(&old_key_id, domain, aad.as_bytes(), &inner_ct, &old_nonce)
                .map_err(|_| RewrapError::Decrypt(id))?;

            let (new_inner_ct, new_nonce, _) = registry
                .encrypt_aad(domain, aad.as_bytes(), &plaintext)
                .map_err(|_| RewrapError::Encrypt)?;
            let new_outer_blob = registry
                .seal_blob(&new_inner_ct)
                .map_err(|_| RewrapError::Encrypt)?;

            let new_storage_key = new_rotated_storage_key(&old_storage_key);
            let new_path = doc_dir.join(&new_storage_key);
            if let Some(parent_dir) = new_path.parent()
                && let Err(e) = tokio::fs::create_dir_all(parent_dir).await
            {
                return Err(RewrapError::Sql(sqlx::Error::Protocol(format!(
                    "create dir failed during rewrap: {e}"
                ))));
            }
            if let Err(e) = write_new_private_file(&new_path, &new_outer_blob).await {
                let _ = tokio::fs::remove_file(&new_path).await;
                return Err(RewrapError::Sql(sqlx::Error::Protocol(format!(
                    "fs write failed during rewrap: {e}"
                ))));
            }

            let update_sql = format!(
                "UPDATE {table} SET storage_key = $1, file_nonce = $2, encryption_key_id = $3 WHERE id = $4"
            );
            if let Err(e) = sqlx::query(sqlx::AssertSqlSafe(update_sql))
                .bind(&new_storage_key)
                .bind(&new_nonce)
                .bind(active)
                .bind(id)
                .execute(&mut *tx)
                .await
            {
                let _ = tokio::fs::remove_file(&new_path).await;
                return Err(RewrapError::Sql(e));
            }

            if let Err(e) = tx.commit().await {
                let _ = tokio::fs::remove_file(&new_path).await;
                return Err(RewrapError::Sql(e));
            }

            if let Err(e) = tokio::fs::remove_file(&old_path).await
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(error = %e, table, attachment_id = %id, "rewrap: failed to remove old attachment file");
            }
            rotated += 1;
        }

        if fetched_len < batch_size as usize {
            break;
        }
    }

    Ok(rotated)
}

/// Re-encrypts up to `batch_size` rows per store that are sealed with a non-active key.
///
/// Crash-safe: every DB row mutation runs inside a real transaction holding
/// `FOR UPDATE SKIP LOCKED`, and every encrypted attachment on disk is written
/// to a fresh unique key (`0o600` + `sync_all`) BEFORE the DB update commits;
/// the old file is removed only AFTER commit.
pub async fn rewrap_messages(
    pool: &PgPool,
    registry: &KeyRegistry,
    batch_size: i64,
) -> Result<RewrapReport, RewrapError> {
    let active = registry.active_id().to_string();

    let mut messages_rewrapped: u64 = 0;
    let mut attachments_rewrapped: u64 = 0;
    let chat_dir = Path::new(super::messages::CHAT_UPLOAD_DIR);
    let max_scanned = (batch_size.max(1) as u64).saturating_mul(10);
    let mut scanned = 0u64;
    let mut cursor: Option<(chrono::DateTime<chrono::Utc>, Uuid)> = None;

    while (messages_rewrapped as i64) < batch_size && scanned < max_scanned {
        // Candidate IDs for direct_messages: non-active key rows + legacy plaintext message rows.
        let candidates = sqlx::query(
            r#"SELECT id, created_at
               FROM direct_messages
               WHERE redacted_at IS NULL
                 AND deleted_at IS NULL
                 AND (
                     (encryption_key_id IS NOT NULL
                      AND encryption_key_id <> $1
                      AND (message_ciphertext IS NOT NULL OR attachment_nonce IS NOT NULL))
                     OR (message IS NOT NULL AND message_ciphertext IS NULL AND e2e_ciphertext IS NULL)
                 )
                 AND ($3::timestamptz IS NULL OR (created_at, id) > ($3, $4))
               ORDER BY created_at, id
               LIMIT $2"#,
        )
        .bind(&active)
        .bind(batch_size)
        .bind(cursor.map(|(ts, _)| ts))
        .bind(cursor.map(|(_, id)| id))
        .fetch_all(pool)
        .await?;
        if candidates.is_empty() {
            break;
        }
        let fetched_len = candidates.len();

        for candidate in candidates {
            let id: Uuid = candidate.try_get("id")?;
            let created_at: chrono::DateTime<chrono::Utc> = candidate.try_get("created_at")?;
            cursor = Some((created_at, id));
            scanned += 1;
            if (messages_rewrapped as i64) >= batch_size || scanned > max_scanned {
                break;
            }

            let mut tx = pool.begin().await?;
            let Some(row) = sqlx::query(
                r#"SELECT id, from_user, to_user, message,
                          message_ciphertext, message_nonce,
                          attachment_key, attachment_nonce, encryption_key_id
                   FROM direct_messages
                   WHERE id = $1
                     AND redacted_at IS NULL
                     AND deleted_at IS NULL
                     AND (
                         (encryption_key_id IS NOT NULL
                          AND encryption_key_id <> $2
                          AND (message_ciphertext IS NOT NULL OR attachment_nonce IS NOT NULL))
                         OR (message IS NOT NULL AND message_ciphertext IS NULL AND e2e_ciphertext IS NULL)
                     )
                   FOR UPDATE SKIP LOCKED"#,
            )
            .bind(id)
            .bind(&active)
            .fetch_optional(&mut *tx)
            .await?
            else {
                tx.commit().await?;
                continue;
            };

            let from_user: Uuid = row.try_get("from_user").unwrap_or_else(|_| Uuid::nil());
            let to_user: Uuid = row.try_get("to_user").unwrap_or_else(|_| Uuid::nil());
            let old_key_id: String = row
                .try_get::<Option<String>, _>("encryption_key_id")
                .ok()
                .flatten()
                .unwrap_or_else(|| LEGACY_KEY_ID.to_string());

            let body_aad = message_body_aad(from_user, to_user);
            let old_ct: Option<Vec<u8>> = row.try_get("message_ciphertext").ok().flatten();
            let old_nonce: Option<Vec<u8>> = row.try_get("message_nonce").ok().flatten();
            let legacy_plain: Option<String> = row.try_get("message").ok().flatten();

            let new_msg = match (
                old_ct.as_deref(),
                old_nonce.as_deref(),
                legacy_plain.as_deref(),
            ) {
                (Some(ct), Some(nonce), _) if !ct.is_empty() => {
                    let pt = registry
                        .decrypt_aad(
                            &old_key_id,
                            Domain::DirectMessages,
                            body_aad.as_bytes(),
                            ct,
                            nonce,
                        )
                        .map_err(|_| RewrapError::Decrypt(id))?;
                    let (new_ct, new_nonce, _) = registry
                        .encrypt_aad(Domain::DirectMessages, body_aad.as_bytes(), &pt)
                        .map_err(|_| RewrapError::Encrypt)?;
                    Some((new_ct, new_nonce))
                }
                (None, _, Some(plain)) => {
                    let (new_ct, new_nonce, _) = registry
                        .encrypt_str_aad(Domain::DirectMessages, body_aad.as_bytes(), plain)
                        .map_err(|_| RewrapError::Encrypt)?;
                    Some((new_ct, new_nonce))
                }
                _ => None,
            };

            let attachment_key: Option<String> = row.try_get("attachment_key").ok().flatten();
            let attachment_nonce: Option<Vec<u8>> = row.try_get("attachment_nonce").ok().flatten();
            let mut new_attachment: Option<(String, Vec<u8>, PathBuf, PathBuf)> = None;

            if let (Some(file_key), Some(old_n)) = (&attachment_key, &attachment_nonce) {
                if !is_safe_relative_storage_key(file_key) {
                    tracing::warn!(message_id = %id, "rewrap: unsafe chat attachment_key, skipping");
                    tx.commit().await?;
                    continue;
                }
                let old_path = chat_dir.join(file_key);
                match tokio::fs::read(&old_path).await {
                    Ok(old_bytes) => {
                        let att_aad = message_attachment_aad(from_user, to_user);
                        let pt = registry
                            .decrypt_aad(
                                &old_key_id,
                                Domain::ChatAttachments,
                                att_aad.as_bytes(),
                                &old_bytes,
                                old_n,
                            )
                            .map_err(|_| RewrapError::Decrypt(id))?;
                        let (new_bytes, new_n, _) = registry
                            .encrypt_aad(Domain::ChatAttachments, att_aad.as_bytes(), &pt)
                            .map_err(|_| RewrapError::Encrypt)?;
                        let new_key = new_rotated_storage_key(file_key);
                        let new_path = chat_dir.join(&new_key);
                        if let Err(e) = write_new_private_file(&new_path, &new_bytes).await {
                            let _ = tokio::fs::remove_file(&new_path).await;
                            tracing::error!(error = %e, message_id = %id, "rewrap write chat attachment");
                            return Err(RewrapError::Sql(sqlx::Error::Protocol(format!(
                                "fs write failed during rewrap: {e}"
                            ))));
                        }
                        new_attachment = Some((new_key, new_n, new_path, old_path));
                    }
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            message_id = %id,
                            "rewrap: chat attachment file missing, skipping"
                        );
                        tx.commit().await?;
                        continue;
                    }
                }
            }

            let (new_msg_ct, new_msg_nonce) = match new_msg {
                Some((ct, nonce)) => (Some(ct), Some(nonce)),
                None => (None, None),
            };
            let (new_att_key, new_att_nonce) = match &new_attachment {
                Some((k, n, _, _)) => (Some(k.as_str()), Some(n.as_slice())),
                None => (None, None),
            };

            let update_result = sqlx::query(
                r#"UPDATE direct_messages
                   SET message = NULL,
                       message_ciphertext = COALESCE($1, message_ciphertext),
                       message_nonce = COALESCE($2, message_nonce),
                       attachment_key = COALESCE($3, attachment_key),
                       attachment_nonce = COALESCE($4, attachment_nonce),
                       encryption_key_id = $5
                   WHERE id = $6"#,
            )
            .bind(new_msg_ct.as_deref())
            .bind(new_msg_nonce.as_deref())
            .bind(new_att_key)
            .bind(new_att_nonce)
            .bind(&active)
            .bind(id)
            .execute(&mut *tx)
            .await;

            if let Err(e) = update_result {
                if let Some((_, _, new_path, _)) = new_attachment {
                    let _ = tokio::fs::remove_file(&new_path).await;
                }
                return Err(RewrapError::Sql(e));
            }

            if let Err(e) = tx.commit().await {
                if let Some((_, _, new_path, _)) = new_attachment {
                    let _ = tokio::fs::remove_file(&new_path).await;
                }
                return Err(RewrapError::Sql(e));
            }

            if let Some((_, _, _, old_path)) = new_attachment {
                attachments_rewrapped += 1;
                if let Err(e) = tokio::fs::remove_file(&old_path).await
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    tracing::warn!(error = %e, message_id = %id, "rewrap: failed to remove old chat attachment");
                }
            }
            messages_rewrapped += 1;
        }

        if fetched_len < batch_size as usize {
            break;
        }
    }

    // Rotate all remaining encrypted database stores.
    messages_rewrapped += rewrap_mollie_connection(pool, registry, &active).await?;
    messages_rewrapped += rewrap_mail_connection(pool, registry, &active).await?;
    messages_rewrapped += rewrap_signature_connection(pool, registry, &active).await?;
    messages_rewrapped += rewrap_datev_connections(pool, registry, &active, batch_size).await?;
    messages_rewrapped += rewrap_user_totp(pool, registry, &active, batch_size).await?;

    let note_att = rewrap_double_encrypted_attachments(
        pool,
        registry,
        &active,
        batch_size,
        "internal_note_attachments",
        "note_id",
        Domain::InternalNoteAttachments,
        "internal_note_attachments",
        "",
    )
    .await?;
    attachments_rewrapped += note_att;
    messages_rewrapped += note_att;

    let task_att = rewrap_double_encrypted_attachments(
        pool,
        registry,
        &active,
        batch_size,
        "concierge_operational_task_attachments",
        "task_id",
        Domain::ConciergeTaskAttachments,
        "concierge_task_attachments",
        "AND deleted_at IS NULL",
    )
    .await?;
    attachments_rewrapped += task_att;
    messages_rewrapped += task_att;

    messages_rewrapped += rewrap_internal_notes(pool, registry, &active, batch_size).await?;
    messages_rewrapped += rewrap_notification_channels(pool, registry, &active, batch_size).await?;

    let remaining_old_rows: i64 = sqlx::query_scalar(
        r#"SELECT (
            (SELECT COUNT(*) FROM direct_messages
              WHERE redacted_at IS NULL
                AND ((encryption_key_id IS NOT NULL AND encryption_key_id <> $1
                      AND (message_ciphertext IS NOT NULL OR attachment_nonce IS NOT NULL))
                     OR (message IS NOT NULL AND message_ciphertext IS NULL AND e2e_ciphertext IS NULL)))
          + (SELECT COUNT(*) FROM mollie_provider_connection
              WHERE singleton AND enabled AND key_id IS NOT NULL AND key_id <> $1)
          + (SELECT COUNT(*) FROM mail_provider_connection
              WHERE singleton AND enabled AND key_id IS NOT NULL AND key_id <> $1)
          + (SELECT COUNT(*) FROM signature_provider_connection
              WHERE singleton AND enabled AND key_id IS NOT NULL AND key_id <> $1)
          + (SELECT COUNT(*) FROM datev_read_connection
              WHERE singleton AND key_id <> $1)
          + (SELECT COUNT(*) FROM datev_read_connection
              WHERE singleton AND token_key_id IS NOT NULL AND token_key_id <> $1)
          + (SELECT COUNT(*) FROM datev_oauth_pending
              WHERE expires_at > now() AND key_id <> $1)
          + (SELECT COUNT(*) FROM user_totp
              WHERE secret_key_id <> $1)
          + (SELECT COUNT(*) FROM internal_note_attachments
              WHERE encryption_key_id <> $1)
          + (SELECT COUNT(*) FROM concierge_operational_task_attachments
              WHERE deleted_at IS NULL AND encryption_key_id <> $1)
          + (SELECT COUNT(*) FROM internal_notes
              WHERE (encryption_key_id IS NOT NULL AND encryption_key_id <> $1)
                 OR (title_ciphertext IS NULL AND title <> ''))
          + (SELECT COUNT(*) FROM notification_channels
              WHERE (config_key_id IS NOT NULL AND config_key_id <> $1)
                 OR config_ciphertext IS NULL)
        )::BIGINT"#,
    )
    .bind(&active)
    .fetch_one(pool)
    .await?;

    Ok(RewrapReport {
        active_key_id: active,
        batch_size,
        messages_rewrapped,
        attachments_rewrapped,
        documents_sealed_plaintext: 0,
        documents_rewrapped: 0,
        documents_failed: 0,
        remaining_old_rows,
    })
}

/// Scans `dir` recursively (skipping symlinks) and counts document blob states.
async fn collect_document_blob_distribution(
    registry: &KeyRegistry,
    root: &Path,
) -> (serde_json::Value, HashMap<String, u64>) {
    let mut by_key: HashMap<String, u64> = HashMap::new();
    let mut plaintext = 0u64;
    let mut legacy_v1 = 0u64;
    let mut malformed = 0u64;
    let mut total = 0u64;

    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".rewrap.tmp") {
                continue;
            }
            let Ok(meta) = tokio::fs::symlink_metadata(&path).await else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            total += 1;
            let mut head = [0u8; 272];
            let head_len = match tokio::fs::File::open(&path).await {
                Ok(mut file) => read_header_bytes(&mut file, &mut head).await.unwrap_or(0),
                Err(_) => continue,
            };
            let slice = &head[..head_len];
            match registry.blob_state(slice) {
                BlobState::Plaintext => plaintext += 1,
                BlobState::LegacyV1 { .. } => {
                    legacy_v1 += 1;
                    if let Some(id) = blob_key_id(slice) {
                        *by_key.entry(id.to_string()).or_default() += 1;
                    }
                }
                BlobState::Sealed { .. } => {
                    if let Some(id) = blob_key_id(slice) {
                        *by_key.entry(id.to_string()).or_default() += 1;
                    }
                }
                BlobState::Malformed => malformed += 1,
            }
        }
    }

    let summary = serde_json::json!({
        "total": total,
        "plaintext": plaintext,
        "legacy_v1": legacy_v1,
        "malformed": malformed,
        "by_key_id": by_key,
    });
    (summary, by_key)
}

/// Returns per-key-id counts across all encrypted database stores and document
/// blobs, plus `safe_to_retire_keys` naming non-active keys with zero remaining
/// references anywhere.
pub async fn collect_key_distribution(
    pool: &PgPool,
    registry: &KeyRegistry,
) -> Result<serde_json::Value, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT store, key_id, COUNT(*)::BIGINT AS row_count
           FROM (
               SELECT 'direct_messages' AS store, encryption_key_id AS key_id
               FROM direct_messages
               WHERE encryption_key_id IS NOT NULL
                 AND redacted_at IS NULL
                 AND deleted_at IS NULL
                 AND (message_ciphertext IS NOT NULL OR attachment_nonce IS NOT NULL)
               UNION ALL
               SELECT 'direct_messages_legacy_plaintext' AS store, 'plaintext' AS key_id
               FROM direct_messages
               WHERE message IS NOT NULL AND message_ciphertext IS NULL
                 AND e2e_ciphertext IS NULL AND redacted_at IS NULL
               UNION ALL
               SELECT 'mollie_provider_connection' AS store, key_id
               FROM mollie_provider_connection
               WHERE singleton AND enabled AND key_id IS NOT NULL
               UNION ALL
               SELECT 'mail_provider_connection' AS store, key_id
               FROM mail_provider_connection
               WHERE singleton AND enabled AND key_id IS NOT NULL
               UNION ALL
               SELECT 'signature_provider_connection' AS store, key_id
               FROM signature_provider_connection
               WHERE singleton AND enabled AND key_id IS NOT NULL
               UNION ALL
               SELECT 'datev_read_connection_credentials' AS store, key_id
               FROM datev_read_connection
               WHERE singleton
               UNION ALL
               SELECT 'datev_read_connection_tokens' AS store, token_key_id AS key_id
               FROM datev_read_connection
               WHERE singleton AND token_key_id IS NOT NULL
               UNION ALL
               SELECT 'datev_oauth_pending' AS store, key_id
               FROM datev_oauth_pending
               WHERE expires_at > now()
               UNION ALL
               SELECT 'user_totp' AS store, secret_key_id AS key_id
               FROM user_totp
               UNION ALL
               SELECT 'internal_note_attachments' AS store, encryption_key_id AS key_id
               FROM internal_note_attachments
               UNION ALL
               SELECT 'concierge_operational_task_attachments' AS store, encryption_key_id AS key_id
               FROM concierge_operational_task_attachments
               WHERE deleted_at IS NULL
               UNION ALL
               SELECT 'internal_notes' AS store, COALESCE(encryption_key_id, 'plaintext') AS key_id
               FROM internal_notes
               WHERE encryption_key_id IS NOT NULL OR title <> ''
               UNION ALL
               SELECT 'notification_channels' AS store, COALESCE(config_key_id, 'plaintext') AS key_id
               FROM notification_channels
           ) combined
           GROUP BY store, key_id
           ORDER BY store, key_id"#,
    )
    .fetch_all(pool)
    .await?;

    let mut aggregate: HashMap<String, i64> = HashMap::new();
    let mut by_store: HashMap<String, serde_json::Map<String, serde_json::Value>> = HashMap::new();

    for r in rows {
        let store: String = r.try_get("store").unwrap_or_default();
        let key_id: String = r
            .try_get::<Option<String>, _>("key_id")
            .ok()
            .flatten()
            .unwrap_or_else(|| "unknown".to_string());
        let count: i64 = r.try_get::<i64, _>("row_count").unwrap_or(0);
        *aggregate.entry(key_id.clone()).or_default() += count;
        by_store
            .entry(store)
            .or_default()
            .insert(key_id, serde_json::Value::from(count));
    }

    let mut buckets = serde_json::Map::new();
    let mut agg_keys: Vec<String> = aggregate.keys().cloned().collect();
    agg_keys.sort();
    for key_id in agg_keys {
        buckets.insert(key_id.clone(), serde_json::Value::from(aggregate[&key_id]));
    }

    let (document_files, doc_by_key) =
        collect_document_blob_distribution(registry, Path::new(DOCUMENTS_UPLOAD_DIR)).await;

    let active = registry.active_id();
    let safe_to_retire_keys: Vec<String> = registry
        .known_ids()
        .into_iter()
        .filter(|id| {
            id != active
                && aggregate.get(id).copied().unwrap_or(0) == 0
                && doc_by_key.get(id).copied().unwrap_or(0) == 0
        })
        .collect();

    Ok(serde_json::json!({
        "active_key_id": active,
        "known_key_ids": registry.known_ids(),
        "row_counts": buckets,
        "by_store": by_store,
        "document_files": document_files,
        "safe_to_retire_keys": safe_to_retire_keys,
    }))
}

fn err(code: StatusCode, message: &str) -> axum::response::Response {
    (code, Json(serde_json::json!({ "error": message }))).into_response()
}

#[derive(Debug, Default)]
pub struct DocumentRewrapReport {
    pub sealed_plaintext: u64,
    pub rewrapped: u64,
    pub failed: u64,
    pub scanned: u64,
}

async fn read_header_bytes(file: &mut tokio::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut read = 0usize;
    while read < buf.len() {
        let n = file.read(&mut buf[read..]).await?;
        if n == 0 {
            break;
        }
        read += n;
    }
    Ok(read)
}

/// Recursively walks `dir` (never following symlinks) and seals up to `limit`
/// files that are still plaintext, use legacy `GMEDENC1`, or sit on a retired
/// key. Each file is written atomically through a unique `0o600` temporary
/// sibling, `fsync`'d, and renamed into place.
pub async fn rewrap_document_files(
    registry: &KeyRegistry,
    dir: &Path,
    limit: usize,
) -> Result<DocumentRewrapReport, std::io::Error> {
    let mut report = DocumentRewrapReport::default();
    let mut stack = vec![dir.to_path_buf()];
    let mut touched = 0usize;

    while let Some(current_dir) = stack.pop() {
        if touched >= limit {
            break;
        }
        let mut entries = match tokio::fs::read_dir(&current_dir).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        while let Some(entry) = entries.next_entry().await? {
            if touched >= limit {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".rewrap.tmp") {
                continue;
            }
            let meta = tokio::fs::symlink_metadata(&path).await?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            report.scanned += 1;

            let mut head = [0u8; 272];
            let head_len = {
                let mut file = tokio::fs::File::open(&path).await?;
                read_header_bytes(&mut file, &mut head).await?
            };
            let state = registry.blob_state(&head[..head_len]);
            match state {
                BlobState::Sealed { active_key: true } => continue,
                BlobState::Malformed => {
                    report.failed += 1;
                    tracing::warn!(file = %name, "document blob has malformed sealed header");
                    continue;
                }
                BlobState::Plaintext
                | BlobState::LegacyV1 { .. }
                | BlobState::Sealed { active_key: false } => {}
            }

            touched += 1;
            let tmp = path.with_file_name(format!(".{name}.{}.rewrap.tmp", Uuid::new_v4()));
            let result: Result<(), String> = async {
                let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
                let plaintext = registry
                    .open_blob_with_policy(&bytes, false)
                    .map_err(|e| e.to_string())?;
                let sealed = registry.seal_blob(&plaintext).map_err(|e| e.to_string())?;
                write_new_private_file(&tmp, &sealed)
                    .await
                    .map_err(|e| e.to_string())?;
                tokio::fs::rename(&tmp, &path)
                    .await
                    .map_err(|e| e.to_string())
            }
            .await;

            match result {
                Ok(()) => {
                    if state == BlobState::Plaintext {
                        report.sealed_plaintext += 1;
                    } else {
                        report.rewrapped += 1;
                    }
                }
                Err(error) => {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    report.failed += 1;
                    tracing::warn!(error = %error, file = %name, "document blob rewrap");
                }
            }
        }
    }
    Ok(report)
}
