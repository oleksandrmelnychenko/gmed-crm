use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use axum::{
    Json, Router,
    body::Body,
    extract::{
        ConnectInfo, DefaultBodyLimit, Extension, Multipart, Path, Query, State, WebSocketUpgrade,
        ws::{Message as WsMessage, WebSocket},
    },
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::access::has_active_patient_assignment;
use crate::audit;
use crate::auth::middleware::{
    AuthUser, authenticate_websocket, release_workspace_allows_path, revalidate_auth_user,
    websocket_policy_allows,
};
use crate::file_scan::{FileScanOutcome, scan_upload_bytes};
use crate::file_sniff::validate_upload_magic_bytes;
use crate::routes::me::resolve_self_patient_id;
use crate::state::AppState;
use crate::websocket::{
    MAX_WS_FRAME_BYTES, MAX_WS_MESSAGE_BYTES, PONG_TIMEOUT, is_allowed_ws_origin,
    send_before_expiry,
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

const MAX_FILE_SIZE: usize = 20 * 1024 * 1024; // 20 MB
const E2E_NONCE_SIZE: usize = 12;
const MAX_ATTACHMENT_FILENAME_BYTES: usize = 255;
const MAX_ATTACHMENT_MIME_BYTES: usize = 255;
const MAX_CHAT_ATTACHMENT_BYTES_PER_USER: i64 = 500 * 1024 * 1024;
const MAX_CHAT_ATTACHMENT_BYTES_GLOBAL: i64 = 20 * 1024 * 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 10_000;
const MIN_MESSAGE_EXPIRY_SECONDS: i64 = 60;
const MAX_MESSAGE_EXPIRY_SECONDS: i64 = 30 * 24 * 60 * 60;
const UPLOAD_DIR: &str = "uploads/chat";

/// Public alias exposed so other modules (e.g. key rotation) can locate
/// stored chat attachments without duplicating the constant.
pub const CHAT_UPLOAD_DIR: &str = UPLOAD_DIR;

pub fn public_router() -> Router<AppState> {
    Router::new().route("/messages/ws", get(messages_ws))
}

pub fn router() -> Router<AppState> {
    let upload_routes = Router::new()
        .route("/messages/{user_id}/upload", post(upload_file))
        .route(
            "/messages/{message_id}/convert-attachment-from-e2e",
            post(convert_attachment_from_e2e),
        )
        .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024));

    // End-to-end encryption was given up by the owner's decision of
    // 2026-10-07: new messages are encrypted at rest with the server's message
    // keys. The key routes stay so browsers can still decrypt old end-to-end
    // history and hand it back through the conversion routes.
    Router::new()
        .merge(upload_routes)
        .route(
            "/messages/e2e-key",
            get(get_my_e2e_key).post(upsert_my_e2e_key),
        )
        .route("/messages/e2e-key/{user_id}", get(get_peer_e2e_key))
        .route(
            "/messages/{message_id}/convert-from-e2e",
            post(convert_message_from_e2e),
        )
        .route("/messages/allowed-peers", get(list_allowed_peers))
        .route("/messages/conversations", get(list_conversations))
        .route("/messages/read-all", post(mark_all_conversations_read))
        .route(
            "/messages/{user_id}",
            get(get_conversation).post(send_message),
        )
        .route(
            "/messages/{user_id}/{message_id}",
            axum::routing::delete(delete_message),
        )
        .route("/messages/{user_id}/read", post(mark_conversation_read))
        .route("/messages/unread-total", get(unread_total))
        .route("/messages/file/{file_key}", get(download_file))
}

async fn messages_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
) -> axum::response::Response {
    if !is_allowed_ws_origin(&headers, &state.cors_origin) {
        return err(StatusCode::FORBIDDEN, "WebSocket origin not allowed");
    }
    let client_ip =
        crate::rate_limit::effective_client_ip(&headers, peer.map(|Extension(c)| c.0.ip()));
    let client_ip_str = client_ip.map(|ip| ip.to_canonical().to_string());
    if crate::routes::auth::blocked_by_ip_whitelist(&state, client_ip_str.as_deref()).await {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "ip_blocked",
                "message": "Access denied from this IP address"
            })),
        )
            .into_response();
    }
    ws.max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_FRAME_BYTES)
        .on_upgrade(move |socket| handle_messages_ws(socket, state, client_ip, client_ip_str))
        .into_response()
}

async fn is_lead_only_ws_user(state: &AppState, auth: &AuthUser) -> bool {
    if auth.role != Role::Patient {
        return false;
    }
    super::lead_portal_intake::is_lead_only_login(&state.db, auth.user_id)
        .await
        .unwrap_or(true)
}

async fn handle_messages_ws(
    mut socket: WebSocket,
    state: AppState,
    client_ip: Option<std::net::IpAddr>,
    client_ip_str: Option<String>,
) {
    let Some(mut connection_permit) = state
        .websocket_connections
        .try_acquire_handshake_for_ip(client_ip)
    else {
        tracing::warn!("chat websocket handshake quota exceeded");
        return;
    };
    let mut auth = match authenticate_websocket(&mut socket, &state).await {
        Ok(auth) => auth,
        Err(_) => return,
    };
    if !release_workspace_allows_path(auth.role, "/messages/ws")
        || !websocket_policy_allows(&state, auth.role, client_ip_str.as_deref()).await
        || ensure_chat_workspace_role(&auth).is_err()
        || is_lead_only_ws_user(&state, &auth).await
        // The chat stays open while a subscription is paused.
        || super::portal_subscription::require_subscription_or_pause(&state, &auth)
            .await
            .is_err()
    {
        return;
    }
    if !connection_permit.try_bind_user(auth.user_id) {
        tracing::warn!(user_id = %auth.user_id, "chat websocket connection quota exceeded");
        return;
    }
    let _connection_permit = connection_permit;
    let mut receiver = state.message_events.subscribe();
    let mut authorization_check = tokio::time::interval(std::time::Duration::from_secs(15));
    authorization_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let expires_in = (auth.access_token_expires_at - chrono::Utc::now())
        .to_std()
        .unwrap_or_default();
    let expiry_check = tokio::time::sleep(expires_in);
    tokio::pin!(expiry_check);
    let mut last_pong = tokio::time::Instant::now();
    let user_id_string = auth.user_id.to_string();

    let connected = json!({ "type": "messages.connected", "user_id": auth.user_id });
    if !send_before_expiry(
        &mut socket,
        WsMessage::Text(connected.to_string().into()),
        auth.access_token_expires_at,
    )
    .await
    {
        return;
    }

    loop {
        let received = tokio::select! {
            _ = &mut expiry_check => break,
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(WsMessage::Pong(_))) => last_pong = tokio::time::Instant::now(),
                    Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
                    _ => {},
                }
                continue;
            }
            _ = authorization_check.tick() => {
                match revalidate_auth_user(&state, &auth).await {
                    Ok(current)
                        if release_workspace_allows_path(current.role, "/messages/ws")
                            && websocket_policy_allows(&state, current.role, client_ip_str.as_deref()).await
                            && ensure_chat_workspace_role(&current).is_ok() => {
                        auth = current;
                        if is_lead_only_ws_user(&state, &auth).await
                            || super::portal_subscription::require_subscription_or_pause(&state, &auth).await.is_err()
                        {
                            break;
                        }
                        if last_pong.elapsed() >= PONG_TIMEOUT
                            || !send_before_expiry(
                                &mut socket,
                                WsMessage::Ping(Default::default()),
                                auth.access_token_expires_at,
                            ).await
                        {
                            break;
                        }
                        continue;
                    }
                    _ => break,
                }
            }
            received = receiver.recv() => received,
        };
        let event = match received {
            Ok(event) => event,
            Err(_) => break,
        };
        let Some(target_user_id) = event.get("user_id").and_then(Value::as_str) else {
            continue;
        };
        if target_user_id != user_id_string {
            continue;
        }

        auth = match revalidate_auth_user(&state, &auth).await {
            Ok(current)
                if release_workspace_allows_path(current.role, "/messages/ws")
                    && websocket_policy_allows(&state, current.role, client_ip_str.as_deref())
                        .await
                    && ensure_chat_workspace_role(&current).is_ok() =>
            {
                current
            }
            _ => break,
        };

        if is_lead_only_ws_user(&state, &auth).await
            || super::portal_subscription::require_subscription_or_pause(&state, &auth)
                .await
                .is_err()
        {
            break;
        }
        // A cabinet staff closed hears only of the kept conversations, and a
        // multi-patient guardian hears only of the selected child's events.
        if auth.role == Role::Patient {
            let peer = event
                .get("peer_id")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<Uuid>().ok());
            let event_patient_id = event
                .get("patient_id")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<Uuid>().ok());
            if let (Some(selected), Some(event_pid)) = (auth.selected_patient_id, event_patient_id)
                && selected != event_pid
            {
                continue;
            }
            let gate = if let Some(event_pid) = event_patient_id {
                super::patient_portal_closure::gate_for(&state, event_pid).await
            } else {
                super::patient_portal_closure::gate_for_request(&state, &auth).await
            };
            match gate {
                Ok(gate) if !gate.is_closed() => {}
                Ok(gate) if peer.is_some_and(|peer| gate.allows_id("chat", peer)) => {}
                Ok(_) => continue,
                Err(_) if auth.selected_patient_id.is_none() => continue,
                Err(_) => break,
            }
        }
        if !send_before_expiry(
            &mut socket,
            WsMessage::Text(event.to_string().into()),
            auth.access_token_expires_at,
        )
        .await
        {
            break;
        }
    }
}

fn publish_message_event(
    state: &AppState,
    user_id: Uuid,
    peer_id: Uuid,
    event_type: &str,
    message_id: Option<Uuid>,
    patient_id: Option<Uuid>,
) {
    let _ = state.message_events.send(json!({
        "type": event_type,
        "user_id": user_id,
        "peer_id": peer_id,
        "message_id": message_id,
        "patient_id": patient_id,
    }));
}

#[derive(Deserialize)]
struct AllowedPeersQuery {
    search: Option<String>,
    /// One person by id: the chat resolves the name and role of a deep-link
    /// peer (`/chat?peer=`) before any conversation exists. Only a person the
    /// caller may chat with comes back; anybody else gives an empty list.
    id: Option<String>,
}

#[derive(Deserialize)]
struct MessageKeyQuery {
    fingerprint: Option<String>,
}

#[derive(Deserialize)]
struct UpsertMessageKeyRequest {
    #[allow(dead_code)]
    algorithm: String,
    #[allow(dead_code)]
    public_key: String,
}

async fn create_message_notification(
    state: &AppState,
    source_message_id: Uuid,
    from_user: Uuid,
    to_user: Uuid,
    is_attachment: bool,
    patient_id: Option<Uuid>,
) {
    let known_sender = sqlx::query_scalar::<_, Option<String>>(
        "SELECT COALESCE(NULLIF(name, ''), email) FROM users WHERE id = $1",
    )
    .bind(from_user)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .flatten();
    let sender_name = known_sender.as_deref().unwrap_or("Care team");

    let kind = if is_attachment {
        "direct_message_attachment"
    } else {
        "direct_message"
    };
    let title = if is_attachment {
        format!("New file from {sender_name}")
    } else {
        format!("New message from {sender_name}")
    };
    // Notification infrastructure is intentionally content-free. Message text,
    // captions, and filenames follow the message lifecycle and must not be
    // copied into a second plaintext store.
    let body = "Open chat";

    match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id, source_message_id, patient_id, params
           )
           VALUES ($1, $2, $3, $4, 'message_peer', $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(to_user)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(from_user)
    .bind(source_message_id)
    .bind(patient_id)
    // Only the sender's name: the UI words the notice in its language.
    .bind(json!({ "sender_name": known_sender }))
    .fetch_one(&state.db)
    .await
    {
        Ok(notification_id) => {
            crate::realtime::publish_notification_event(
                state,
                to_user,
                "notification.created",
                Some(notification_id),
                json!({ "entity_type": "message_peer", "entity_id": from_user }),
            )
            .await;
        }
        Err(e) => {
            tracing::warn!(error = %e, user_id = %to_user, "create message notification");
        }
    }
}

async fn delete_message_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    message_id: Uuid,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let rows = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE source_message_id = $1
             AND entity_type = 'message_peer'
             AND kind IN ('direct_message', 'direct_message_attachment')
           RETURNING id, user_id"#,
    )
    .bind(message_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let id = row.try_get::<Uuid, _>("id").ok()?;
            let user_id = row.try_get::<Uuid, _>("user_id").ok()?;
            Some((id, user_id))
        })
        .collect())
}

async fn write_message_peer_audit(
    state: &AppState,
    actor_user_id: Uuid,
    action: &str,
    peer_id: Uuid,
    context: Value,
) {
    state.audit_sender.try_send(audit::domain_event(
        action.to_string(),
        Some(actor_user_id),
        "message_peer",
        Some(peer_id),
        context,
    ));
}

/// Deletes a bounded batch of expired chat payloads and their derivative
/// notifications/files. `user_id = None` is used by the scheduled global
/// sweeper; foreground reads pass a user id for low-latency cleanup.
pub async fn purge_expired_messages_batch(state: &AppState, user_id: Option<Uuid>) -> u64 {
    let rows = match sqlx::query(
        r#"SELECT id, from_user, to_user, patient_id, attachment_key
             FROM direct_messages
            WHERE ($1::uuid IS NULL OR from_user = $1 OR to_user = $1)
              AND deleted_at IS NULL
              AND expires_at IS NOT NULL
              AND expires_at <= now()
            ORDER BY expires_at
            LIMIT 100"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(error = %error, user_id = ?user_id, "load expired direct messages");
            return 0;
        }
    };

    let mut purged = 0_u64;
    for row in rows {
        let message_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        let from_user = row
            .try_get::<Uuid, _>("from_user")
            .unwrap_or_else(|_| Uuid::nil());
        let to_user = row
            .try_get::<Uuid, _>("to_user")
            .unwrap_or_else(|_| Uuid::nil());
        let patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
        let attachment_key = row
            .try_get::<Option<String>, _>("attachment_key")
            .ok()
            .flatten();

        let mut tx = match state.db.begin().await {
            Ok(tx) => tx,
            Err(error) => {
                tracing::warn!(error = %error, message_id = %message_id, "begin expired direct message purge");
                continue;
            }
        };
        let updated = sqlx::query(
            r#"UPDATE direct_messages
                  SET deleted_at = now(),
                      is_read = true,
                      read_at = COALESCE(read_at, now()),
                      message = NULL,
                      message_ciphertext = NULL,
                      message_nonce = NULL,
                      encryption_key_id = NULL,
                      e2e_algorithm = NULL,
                      e2e_ciphertext = NULL,
                      e2e_nonce = NULL,
                      e2e_salt = NULL,
                      sender_key_fingerprint = NULL,
                      recipient_key_fingerprint = NULL,
                      attachment_filename = NULL,
                      attachment_mime = NULL,
                      attachment_size = NULL,
                      attachment_key = NULL,
                      attachment_nonce = NULL,
                      attachment_e2e_algorithm = NULL,
                      attachment_e2e_nonce = NULL,
                      attachment_e2e_salt = NULL
                WHERE id = $1
                  AND deleted_at IS NULL"#,
        )
        .bind(message_id)
        .execute(&mut *tx)
        .await;

        match updated {
            Ok(result) if result.rows_affected() > 0 => {
                let deleted_notifications = match delete_message_notifications(&mut tx, message_id)
                    .await
                {
                    Ok(rows) => rows,
                    Err(error) => {
                        tracing::warn!(error = %error, message_id = %message_id, "delete expired chat message notifications");
                        continue;
                    }
                };
                if let Err(error) = tx.commit().await {
                    tracing::warn!(error = %error, message_id = %message_id, "commit expired direct message purge");
                    continue;
                }
                purged += result.rows_affected();
                if let Some(file_key) =
                    attachment_key.filter(|value| sanitize_filename(value) == *value)
                {
                    let path = std::path::Path::new(UPLOAD_DIR).join(file_key);
                    if let Err(error) = tokio::fs::remove_file(path).await
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!(error = %error, message_id = %message_id, "remove expired chat attachment");
                    }
                }
                for (notification_id, recipient_user_id) in deleted_notifications {
                    crate::realtime::publish_notification_event(
                        state,
                        recipient_user_id,
                        "notification.deleted",
                        Some(notification_id),
                        json!({
                            "entity_type": "message_peer",
                            "entity_id": from_user,
                            "message_id": message_id,
                        }),
                    )
                    .await;
                }
                publish_message_event(
                    state,
                    from_user,
                    to_user,
                    "message_deleted",
                    Some(message_id),
                    patient_id,
                );
                publish_message_event(
                    state,
                    to_user,
                    from_user,
                    "message_deleted",
                    Some(message_id),
                    patient_id,
                );
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %error, message_id = %message_id, "purge expired direct message");
            }
        }
    }
    if purged > 0 {
        metrics::counter!(crate::business_metrics::CHAT_LIFECYCLE_PURGED_TOTAL).increment(purged);
    }
    if user_id.is_none() {
        match sqlx::query_scalar::<_, f64>(
            r#"SELECT COALESCE(
                   EXTRACT(EPOCH FROM (now() - min(expires_at))),
                   0
               )::double precision
               FROM direct_messages
               WHERE expires_at <= now()
                 AND deleted_at IS NULL"#,
        )
        .fetch_one(&state.db)
        .await
        {
            Ok(lag_seconds) => {
                metrics::gauge!(crate::business_metrics::CHAT_PURGE_LAG_SECONDS)
                    .set(lag_seconds.max(0.0));
            }
            Err(error) => tracing::warn!(error = %error, "measure chat expiry purge lag"),
        }
    }
    purged
}

pub fn message_body_aad(from_user: Uuid, to_user: Uuid) -> String {
    format!("direct_messages:{from_user}:{to_user}:body")
}

pub(crate) fn message_attachment_aad(from_user: Uuid, to_user: Uuid) -> String {
    format!("direct_messages:{from_user}:{to_user}:attachment")
}

async fn write_private_file_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;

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

/// Encrypts a bounded batch of pre-nonce attachment files in place by writing
/// a new object, atomically switching the database reference (and re-sealing
/// any caption encrypted under an older key so the single `encryption_key_id`
/// column stays consistent), and only then removing the legacy object.
pub async fn migrate_legacy_chat_attachments_batch(state: &AppState) -> (u64, u64) {
    let mut migrated = 0_u64;
    let mut errors = 0_u64;
    let upload_dir = std::path::Path::new(UPLOAD_DIR);
    if let Err(error) = tokio::fs::create_dir_all(upload_dir).await {
        tracing::warn!(error = %error, "create legacy chat migration directory");
        return (0, 1);
    }
    let active_key_id = state.message_keys.active_id().to_string();
    const TARGET_MIGRATED: u64 = 25;
    const MAX_SCANNED: u64 = 250;
    let mut scanned = 0_u64;
    let mut cursor: Option<(chrono::DateTime<chrono::Utc>, Uuid)> = None;

    while migrated < TARGET_MIGRATED && scanned < MAX_SCANNED {
        let candidates = match sqlx::query(
            r#"SELECT id, created_at
               FROM direct_messages
               WHERE attachment_key IS NOT NULL
                 AND attachment_nonce IS NULL
                 AND attachment_e2e_algorithm IS NULL
                 AND deleted_at IS NULL
                 AND ($1::timestamptz IS NULL OR (created_at, id) > ($1, $2))
               ORDER BY created_at, id
               LIMIT 25"#,
        )
        .bind(cursor.map(|(ts, _)| ts))
        .bind(cursor.map(|(_, id)| id))
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(error = %error, "load legacy chat attachments for migration");
                return (migrated, errors + 1);
            }
        };
        if candidates.is_empty() {
            break;
        }
        let fetched_len = candidates.len();

        for candidate in candidates {
            let Ok(message_id) = candidate.try_get::<Uuid, _>("id") else {
                continue;
            };
            let Ok(created_at) =
                candidate.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            else {
                continue;
            };
            cursor = Some((created_at, message_id));
            scanned += 1;
            if migrated >= TARGET_MIGRATED || scanned > MAX_SCANNED {
                break;
            }
            let mut tx = match state.db.begin().await {
                Ok(tx) => tx,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "begin legacy chat migration tx");
                    continue;
                }
            };
            let row = match sqlx::query(
                r#"SELECT from_user, to_user, attachment_key,
                          message_ciphertext, message_nonce, encryption_key_id
                   FROM direct_messages
                   WHERE id = $1
                     AND attachment_key IS NOT NULL
                     AND attachment_nonce IS NULL
                     AND attachment_e2e_algorithm IS NULL
                     AND deleted_at IS NULL
                   FOR UPDATE SKIP LOCKED"#,
            )
            .bind(message_id)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(Some(row)) => row,
                Ok(None) => continue,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "lock legacy chat attachment row");
                    continue;
                }
            };
            let from_user = row
                .try_get::<Uuid, _>("from_user")
                .unwrap_or_else(|_| Uuid::nil());
            let to_user = row
                .try_get::<Uuid, _>("to_user")
                .unwrap_or_else(|_| Uuid::nil());
            let Some(old_key) = row
                .try_get::<Option<String>, _>("attachment_key")
                .ok()
                .flatten()
                .filter(|value| sanitize_filename(value) == *value)
            else {
                errors += 1;
                continue;
            };
            let old_path = upload_dir.join(&old_key);
            let plaintext = match tokio::fs::read(&old_path).await {
                Ok(value) => value,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "read legacy chat attachment");
                    continue;
                }
            };

            // Re-seal any caption encrypted under an older key (or legacy unscoped
            // format) so the single `encryption_key_id` column stays consistent.
            let mut resealed_caption: Option<(Vec<u8>, Vec<u8>)> = None;
            if let (Some(caption_ct), Some(caption_nonce)) = (
                row.try_get::<Option<Vec<u8>>, _>("message_ciphertext")
                    .ok()
                    .flatten(),
                row.try_get::<Option<Vec<u8>>, _>("message_nonce")
                    .ok()
                    .flatten(),
            ) {
                let old_key_id = row
                    .try_get::<Option<String>, _>("encryption_key_id")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string());
                if old_key_id != active_key_id || !crate::crypto::is_v2_ciphertext(&caption_ct) {
                    let body_aad = message_body_aad(from_user, to_user);
                    match state
                        .message_keys
                        .decrypt_aad(
                            &old_key_id,
                            crate::crypto::Domain::DirectMessages,
                            body_aad.as_bytes(),
                            &caption_ct,
                            &caption_nonce,
                        )
                        .and_then(|pt| {
                            state.message_keys.encrypt_aad(
                                crate::crypto::Domain::DirectMessages,
                                body_aad.as_bytes(),
                                &pt,
                            )
                        }) {
                        Ok((new_ct, new_nonce, _)) => resealed_caption = Some((new_ct, new_nonce)),
                        Err(error) => {
                            errors += 1;
                            tracing::warn!(error = %error, message_id = %message_id, "reseal caption during legacy attachment migration");
                            continue;
                        }
                    }
                }
            }

            let att_aad = message_attachment_aad(from_user, to_user);
            let (ciphertext, nonce, key_id) = match state.message_keys.encrypt_aad(
                crate::crypto::Domain::ChatAttachments,
                att_aad.as_bytes(),
                &plaintext,
            ) {
                Ok(value) => value,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "encrypt legacy chat attachment");
                    continue;
                }
            };
            let extension = std::path::Path::new(&old_key)
                .extension()
                .and_then(|value| value.to_str())
                .filter(|value| value.len() <= 16)
                .map(|value| format!(".{value}"))
                .unwrap_or_default();
            let new_key = format!("{}_migrated{extension}", Uuid::new_v4());
            let new_path = upload_dir.join(&new_key);
            if let Err(error) = write_private_file_atomic(&new_path, &ciphertext).await {
                errors += 1;
                tracing::warn!(error = %error, message_id = %message_id, "write migrated chat attachment");
                let _ = tokio::fs::remove_file(&new_path).await;
                continue;
            }

            let (new_caption_ct, new_caption_nonce) = match resealed_caption {
                Some((ct, n)) => (Some(ct), Some(n)),
                None => (None, None),
            };
            let updated = sqlx::query(
                r#"UPDATE direct_messages
                   SET attachment_key = $2,
                       attachment_nonce = $3,
                       encryption_key_id = $4,
                       message_ciphertext = COALESCE($6, message_ciphertext),
                       message_nonce = COALESCE($7, message_nonce)
                   WHERE id = $1
                     AND attachment_key = $5
                     AND attachment_nonce IS NULL
                     AND attachment_e2e_algorithm IS NULL"#,
            )
            .bind(message_id)
            .bind(&new_key)
            .bind(&nonce)
            .bind(&key_id)
            .bind(&old_key)
            .bind(new_caption_ct.as_deref())
            .bind(new_caption_nonce.as_deref())
            .execute(&mut *tx)
            .await;
            match updated {
                Ok(result) if result.rows_affected() == 1 => {
                    if let Err(error) = tx.commit().await {
                        errors += 1;
                        tracing::warn!(error = %error, message_id = %message_id, "commit migrated chat attachment");
                        let _ = tokio::fs::remove_file(&new_path).await;
                        continue;
                    }
                    migrated += 1;
                    if let Err(error) = tokio::fs::remove_file(&old_path).await
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!(error = %error, message_id = %message_id, "remove migrated legacy chat attachment");
                    }
                }
                Ok(_) => {
                    let _ = tokio::fs::remove_file(&new_path).await;
                }
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "persist migrated chat attachment");
                    let _ = tokio::fs::remove_file(&new_path).await;
                }
            }
        }

        if fetched_len < 25 {
            break;
        }
    }
    (migrated, errors)
}

/// Removes a bounded batch of old files that are no longer referenced by any
/// chat row. A one-hour grace period prevents racing an upload whose file has
/// been written but whose database transaction has not committed yet.
pub async fn reconcile_orphan_chat_attachments_batch(state: &AppState) -> (u64, u64) {
    const MAX_FILES_PER_SWEEP: usize = 100;
    const ORPHAN_GRACE_SECONDS: u64 = 60 * 60;

    let upload_dir = std::path::Path::new(UPLOAD_DIR);
    let mut entries = match tokio::fs::read_dir(upload_dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (0, 0),
        Err(error) => {
            tracing::warn!(error = %error, "open chat attachment directory for reconciliation");
            return (0, 1);
        }
    };
    let mut scanned = 0_usize;
    let mut deleted = 0_u64;
    let mut errors = 0_u64;

    while scanned < MAX_FILES_PER_SWEEP {
        let entry = match entries.next_entry().await {
            Ok(Some(entry)) => entry,
            Ok(None) => break,
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, "read chat attachment directory entry");
                break;
            }
        };
        let metadata = match entry.metadata().await {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => continue,
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, path = %entry.path().display(), "read chat attachment metadata");
                continue;
            }
        };
        scanned += 1;
        let is_old_enough = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age.as_secs() >= ORPHAN_GRACE_SECONDS);
        if !is_old_enough {
            continue;
        }
        let Some(file_key) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if sanitize_filename(&file_key) != file_key {
            continue;
        }
        let referenced = match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM direct_messages WHERE attachment_key = $1)",
        )
        .bind(&file_key)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, file_key = %file_key, "check orphan chat attachment reference");
                continue;
            }
        };
        if referenced {
            continue;
        }
        match tokio::fs::remove_file(entry.path()).await {
            Ok(()) => deleted += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, file_key = %file_key, "remove orphan chat attachment");
            }
        }
    }

    match sqlx::query_scalar::<_, i64>(
        r#"SELECT COALESCE(sum(attachment_size), 0)::bigint
           FROM direct_messages
           WHERE attachment_key IS NOT NULL"#,
    )
    .fetch_one(&state.db)
    .await
    {
        Ok(used_bytes) => {
            metrics::gauge!(crate::business_metrics::CHAT_ATTACHMENT_STORAGE_BYTES)
                .set(used_bytes as f64);
            if used_bytes >= MAX_CHAT_ATTACHMENT_BYTES_GLOBAL * 4 / 5 {
                tracing::warn!(
                    used_bytes,
                    capacity_bytes = MAX_CHAT_ATTACHMENT_BYTES_GLOBAL,
                    "chat attachment storage is above 80 percent capacity"
                );
            }
        }
        Err(error) => {
            errors += 1;
            tracing::warn!(error = %error, "measure reconciled chat attachment storage");
        }
    }

    (deleted, errors)
}

async fn list_allowed_peers(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AllowedPeersQuery>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let peer_id = match query.id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => match Uuid::parse_str(raw) {
            Ok(id) => Some(id),
            Err(_) => return Json(Vec::<serde_json::Value>::new()).into_response(),
        },
        _ => None,
    };
    let search_pattern = if peer_id.is_some() {
        "%%".to_string()
    } else {
        format!("%{}%", query.search.unwrap_or_default().trim())
    };
    let mut rows = match load_allowed_peer_rows(&state, &auth, &search_pattern).await {
        Ok(rows) => rows,
        Err(resp) => return resp,
    };
    if let Some(peer_id) = peer_id {
        rows.retain(|row| row.try_get::<Uuid, _>("id").ok() == Some(peer_id));
    }

    let mut peers = rows_to_peer_json(rows);
    if auth.role != Role::Patient {
        for peer in &mut peers {
            if peer.get("role").and_then(Value::as_str) == Some("patient")
                && let Some(pid) = peer
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|raw| Uuid::parse_str(raw).ok())
            {
                let shared = match load_shared_active_patients_for_staff_and_portal(
                    &state, &auth, pid,
                )
                .await
                {
                    Ok(items) => items,
                    Err(resp) => return resp,
                };
                if let Some(obj) = peer.as_object_mut() {
                    obj.insert("shared_patients".to_string(), shared_patients_json(&shared));
                }
            }
        }
    }

    Json(peers).into_response()
}

#[allow(clippy::result_large_err)]
fn decode_base64_message_field(
    value: &str,
    field: &str,
) -> Result<Vec<u8>, axum::response::Response> {
    BASE64
        .decode(value.trim())
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, field))
}

#[allow(clippy::result_large_err)]
fn decode_fixed_base64_message_field(
    value: &str,
    field: &str,
    expected_size: usize,
) -> Result<Vec<u8>, axum::response::Response> {
    let value = value.trim();
    let max_encoded_size = expected_size.div_ceil(3) * 4;
    if value.len() > max_encoded_size {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, field));
    }
    let bytes = decode_base64_message_field(value, field)?;
    if bytes.len() != expected_size {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, field));
    }
    Ok(bytes)
}

#[cfg(test)]
fn is_valid_message_key_fingerprint(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

async fn load_message_key_row(
    state: &AppState,
    user_id: Uuid,
    fingerprint: Option<&str>,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    let row =
        if let Some(fingerprint) = fingerprint.map(str::trim).filter(|value| !value.is_empty()) {
            sqlx::query(
                r#"SELECT id, user_id, fingerprint, algorithm, public_key, is_active, created_at
               FROM user_message_keys
               WHERE user_id = $1
                 AND fingerprint = $2
                 AND revoked_at IS NULL
               LIMIT 1"#,
            )
            .bind(user_id)
            .bind(fingerprint)
            .fetch_optional(&state.db)
            .await
        } else {
            sqlx::query(
                r#"SELECT id, user_id, fingerprint, algorithm, public_key, is_active, created_at
               FROM user_message_keys
               WHERE user_id = $1
                 AND is_active = true
                 AND revoked_at IS NULL
               ORDER BY created_at DESC
               LIMIT 1"#,
            )
            .bind(user_id)
            .fetch_optional(&state.db)
            .await
        };

    row.map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, fingerprint = ?fingerprint, "load message key");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load message key",
        )
    })
}

fn build_message_key_json(row: &sqlx::postgres::PgRow) -> Value {
    let public_key = row.try_get::<Vec<u8>, _>("public_key").unwrap_or_default();
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "user_id": row.try_get::<Uuid, _>("user_id").unwrap_or_else(|_| Uuid::nil()),
        "fingerprint": row.try_get::<String, _>("fingerprint").unwrap_or_default(),
        "algorithm": row.try_get::<String, _>("algorithm").unwrap_or_default(),
        "public_key": BASE64.encode(public_key),
        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

async fn get_my_e2e_key(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    match load_message_key_row(&state, auth.user_id, None).await {
        Ok(Some(row)) => Json(build_message_key_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Message key not found"),
        Err(resp) => resp,
    }
}

async fn get_peer_e2e_key(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    Query(query): Query<MessageKeyQuery>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    if user_id != auth.user_id
        && let Err(resp) = ensure_message_peer_access(&state, &auth, user_id).await
    {
        return resp;
    }

    match load_message_key_row(&state, user_id, query.fingerprint.as_deref()).await {
        Ok(Some(row)) => Json(build_message_key_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Message key not found"),
        Err(resp) => resp,
    }
}

const E2E_MESSAGE_KEY_SIZE: usize = 32;

async fn write_new_private_chat_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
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

fn is_safe_chat_file_key(file_key: &str) -> bool {
    if file_key.is_empty() || file_key.contains('\0') {
        return false;
    }
    let path = std::path::Path::new(file_key);
    let mut comps = path.components();
    matches!(comps.next(), Some(std::path::Component::Normal(_))) && comps.next().is_none()
}

fn verify_e2e_decryption_proof(
    e2e_key_b64: Option<&str>,
    stored_ciphertext: &[u8],
    stored_nonce: &[u8],
    expected_plaintext: &[u8],
) -> Result<(), axum::response::Response> {
    let Some(encoded_key) = e2e_key_b64.map(str::trim).filter(|v| !v.is_empty()) else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A valid e2e_key proof is required to convert end-to-end messages",
        ));
    };
    let key_bytes =
        decode_fixed_base64_message_field(encoded_key, "Invalid e2e_key", E2E_MESSAGE_KEY_SIZE)?;
    if stored_nonce.len() != E2E_NONCE_SIZE {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Stored end-to-end nonce is invalid",
        ));
    }
    let cipher = Aes256Gcm::new_from_slice(&key_bytes)
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid e2e_key"))?;
    let nonce = Nonce::try_from(stored_nonce).map_err(|_| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Stored end-to-end nonce is invalid",
        )
    })?;
    let decrypted = cipher.decrypt(&nonce, stored_ciphertext).map_err(|_| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Decryption proof does not match stored ciphertext",
        )
    })?;
    if !bool::from(decrypted.as_slice().ct_eq(expected_plaintext)) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Decryption proof does not match submitted plaintext",
        ));
    }
    Ok(())
}

async fn upsert_my_e2e_key(
    Extension(auth): Extension<AuthUser>,
    Json(_body): Json<UpsertMessageKeyRequest>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    // End-to-end encryption was retired by the owner's decision of 2026-10-07.
    // New device keys are no longer accepted; historical keys stay readable for
    // cryptographically verified rescue of legacy messages.
    err(
        StatusCode::GONE,
        "End-to-end chat encryption has been retired",
    )
}

async fn list_conversations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let patient_scope = if auth.role == Role::Patient {
        match resolve_self_patient_id(&state, &auth).await {
            Ok(pid) => Some(pid),
            Err(resp) => return resp,
        }
    } else {
        None
    };
    purge_expired_messages_batch(&state, Some(auth.user_id)).await;
    match sqlx::query(
        r#"WITH latest AS (
            SELECT DISTINCT ON (peer)
                CASE WHEN from_user = $1 THEN to_user ELSE from_user END AS peer,
                message, message_ciphertext, message_nonce, encryption_key_id,
                e2e_algorithm, e2e_ciphertext, e2e_nonce, e2e_salt,
                sender_key_fingerprint, recipient_key_fingerprint,
                created_at, is_read, read_at,
                CASE WHEN from_user = $1 THEN true ELSE false END AS is_mine,
                attachment_filename
            FROM direct_messages
            WHERE (from_user = $1 OR to_user = $1)
              AND ($2::uuid IS NULL OR patient_id = $2)
              -- A closed cabinet lists only the kept conversations.
              AND ($2::uuid IS NULL OR portal_item_visible($2, 'chat', (CASE WHEN from_user = $1 THEN to_user ELSE from_user END)::text))
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
           ORDER BY peer, created_at DESC
        )
        SELECT l.peer AS peer, u.name AS name, u.email AS email, u.role AS role, u.is_active AS is_active,
               l.message AS legacy_message,
               l.message_ciphertext AS message_ciphertext,
               l.message_nonce AS message_nonce,
               l.encryption_key_id AS encryption_key_id,
               l.e2e_algorithm AS e2e_algorithm,
               l.e2e_ciphertext AS e2e_ciphertext,
               l.e2e_nonce AS e2e_nonce,
               l.e2e_salt AS e2e_salt,
               l.sender_key_fingerprint AS sender_key_fingerprint,
               l.recipient_key_fingerprint AS recipient_key_fingerprint,
               l.created_at AS last_at,
               l.is_read AS is_read, l.read_at AS last_read_at, l.is_mine AS is_mine,
               l.attachment_filename AS attachment_filename,
               (SELECT count(*)
                  FROM direct_messages
                 WHERE from_user = l.peer
                   AND to_user = $1
                   AND ($2::uuid IS NULL OR patient_id = $2)
                   AND NOT is_read
                   AND deleted_at IS NULL
                   AND redacted_at IS NULL
                   AND (expires_at IS NULL OR expires_at > now())) AS unread
        FROM latest l
        JOIN users u ON u.id = l.peer
        ORDER BY l.created_at DESC"#,
    )
    .bind(auth.user_id)
    .bind(patient_scope)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data = Vec::with_capacity(rows.len());
            for r in rows {
                if !r.try_get::<bool, _>("is_active").unwrap_or(false) {
                    continue;
                }
                let peer_id = r.try_get::<Uuid, _>("peer").unwrap_or_else(|_| Uuid::nil());
                let role_name = r.try_get::<String, _>("role").unwrap_or_default();
                let Some(peer_role) = parse_role_name(&role_name) else {
                    continue;
                };

                // For staff reading a portal conversation, scope both the preview
                // and unread count to currently shared active patients so revoked,
                // denied, or came-of-age children never leak through another sibling.
                let (shared_patients_for_portal, scoped_row) =
                    if auth.role != Role::Patient && peer_role == Role::Patient {
                        if !can_have_patient_chat(auth.role) {
                            continue;
                        }
                        let shared = match load_shared_active_patients_for_staff_and_portal(
                            &state, &auth, peer_id,
                        )
                        .await
                        {
                            Ok(items) => items,
                            Err(resp) => return resp,
                        };
                        if shared.is_empty() {
                            continue;
                        }
                        let allowed_ids: Vec<Uuid> =
                            shared.iter().map(|patient| patient.id).collect();
                        let scoped = match sqlx::query(
                            r#"SELECT message AS legacy_message,
                                      message_ciphertext,
                                      message_nonce,
                                      encryption_key_id,
                                      e2e_algorithm,
                                      e2e_ciphertext,
                                      e2e_nonce,
                                      e2e_salt,
                                      sender_key_fingerprint,
                                      recipient_key_fingerprint,
                                      created_at AS last_at,
                                      is_read,
                                      read_at AS last_read_at,
                                      CASE WHEN from_user = $1 THEN true ELSE false END AS is_mine,
                                      attachment_filename,
                                      (SELECT count(*)
                                         FROM direct_messages
                                        WHERE from_user = $2
                                          AND to_user = $1
                                          AND patient_id = ANY($3)
                                          AND NOT is_read
                                          AND deleted_at IS NULL
                                          AND redacted_at IS NULL
                                          AND (expires_at IS NULL OR expires_at > now())) AS unread
                                 FROM direct_messages
                                WHERE ((from_user = $1 AND to_user = $2)
                                       OR (from_user = $2 AND to_user = $1))
                                  AND patient_id = ANY($3)
                                  AND deleted_at IS NULL
                                  AND redacted_at IS NULL
                                  AND (expires_at IS NULL OR expires_at > now())
                                ORDER BY created_at DESC, id DESC
                                LIMIT 1"#,
                        )
                        .bind(auth.user_id)
                        .bind(peer_id)
                        .bind(&allowed_ids)
                        .fetch_optional(&state.db)
                        .await
                        {
                            Ok(Some(row)) => row,
                            Ok(None) => continue,
                            Err(e) => {
                                tracing::error!(error = %e, peer_id = %peer_id, "load scoped portal conversation preview");
                                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                            }
                        };
                        (Some(shared), Some(scoped))
                    } else {
                        let allowed =
                            match can_message_known_peer(&state, &auth, peer_id, peer_role).await {
                                Ok(value) => value,
                                Err(resp) => return resp,
                            };
                        if !allowed {
                            continue;
                        }
                        (None, None)
                    };

                let preview = scoped_row.as_ref().unwrap_or(&r);

                let is_e2e = preview
                    .try_get::<Option<Vec<u8>>, _>("e2e_ciphertext")
                    .ok()
                    .flatten()
                    .is_some();
                let ciphertext = preview
                    .try_get::<Option<Vec<u8>>, _>("message_ciphertext")
                    .ok()
                    .flatten();
                let nonce = preview
                    .try_get::<Option<Vec<u8>>, _>("message_nonce")
                    .ok()
                    .flatten();
                let key_id = preview
                    .try_get::<Option<String>, _>("encryption_key_id")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string());
                let is_mine = preview.try_get::<bool, _>("is_mine").unwrap_or(false);
                let (from_user, to_user) = if is_mine {
                    (auth.user_id, peer_id)
                } else {
                    (peer_id, auth.user_id)
                };
                let body_aad = message_body_aad(from_user, to_user);
                let last_message = if is_e2e {
                    "[Encrypted message]".to_string()
                } else {
                    match (ciphertext, nonce) {
                        (Some(ct), Some(n)) => state
                            .message_keys
                            .decrypt_to_string_aad(
                                &key_id,
                                crate::crypto::Domain::DirectMessages,
                                body_aad.as_bytes(),
                                &ct,
                                &n,
                            )
                            .unwrap_or_default(),
                        _ => preview
                            .try_get::<Option<String>, _>("legacy_message")
                            .unwrap_or_default()
                            .unwrap_or_default(),
                    }
                };
                // A file-only message previews as its file name; brackets
                // were cut off by the list's truncation (QA 2026-11-12 B-10).
                let last_msg = if last_message.is_empty() {
                    preview
                        .try_get::<Option<String>, _>("attachment_filename")
                        .unwrap_or_default()
                        .unwrap_or_default()
                } else {
                    last_message
                };
                let mut item = serde_json::json!({
                    "user_id": peer_id,
                    "name": r.try_get::<String, _>("name").unwrap_or_default(),
                    // A patient gets the name and role of the team, no staff address.
                    "email": if auth.role == Role::Patient {
                        String::new()
                    } else {
                        r.try_get::<String, _>("email").unwrap_or_default()
                    },
                    "role": role_name,
                    "last_message": last_msg,
                    "is_e2e": is_e2e,
                    "last_at": preview.try_get::<chrono::DateTime<chrono::Utc>, _>("last_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "is_read": preview.try_get::<bool, _>("is_read").unwrap_or(false),
                    "last_read_at": preview.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_read_at").ok().flatten().map(|value| value.to_rfc3339()),
                    "is_mine": is_mine,
                    "unread": preview.try_get::<i64, _>("unread").unwrap_or(0),
                });
                if let Some(shared) = shared_patients_for_portal
                    && let Some(obj) = item.as_object_mut()
                {
                    obj.insert(
                        "shared_patients".to_string(),
                        shared_patients_json(&shared),
                    );
                }
                data.push(item);
            }
            data.sort_by(|a, b| {
                let b_at = b.get("last_at").and_then(|v| v.as_str()).unwrap_or("");
                let a_at = a.get("last_at").and_then(|v| v.as_str()).unwrap_or("");
                b_at.cmp(a_at)
            });
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list conversations");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

#[derive(Deserialize)]
struct PaginationQuery {
    limit: Option<i64>,
    before_created_at: Option<chrono::DateTime<chrono::Utc>>,
    before_id: Option<Uuid>,
}

async fn get_conversation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    Query(q): Query<PaginationQuery>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    if q.before_created_at.is_some() != q.before_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Both before_created_at and before_id are required",
        );
    }
    let allowed_patient_ids =
        match ensure_message_peer_access_with_patient_scope(&state, &auth, user_id).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };
    purge_expired_messages_batch(&state, Some(auth.user_id)).await;

    match sqlx::query(
        r#"SELECT id, from_user, to_user, patient_id, message, message_ciphertext, message_nonce, encryption_key_id,
                  e2e_algorithm, e2e_ciphertext, e2e_nonce, e2e_salt,
                  sender_key_fingerprint, recipient_key_fingerprint,
                  is_read, read_at, created_at, expires_at, client_message_id,
                  attachment_filename, attachment_mime, attachment_size, attachment_key,
                  attachment_e2e_algorithm, attachment_e2e_nonce, attachment_e2e_salt,
                  converted_from_e2e_at, converted_by,
                  attachment_converted_from_e2e_at, attachment_converted_by
           FROM direct_messages
           WHERE ((from_user = $1 AND to_user = $2) OR (from_user = $2 AND to_user = $1))
             AND ($6::uuid[] IS NULL OR patient_id = ANY($6))
             AND deleted_at IS NULL
             AND redacted_at IS NULL
             AND (expires_at IS NULL OR expires_at > now())
             AND (
                 $3::timestamptz IS NULL
                 OR (created_at, id) < ($3, $4)
             )
           ORDER BY created_at DESC, id DESC LIMIT $5"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(q.before_created_at)
    .bind(q.before_id)
    .bind(limit)
    .bind(allowed_patient_ids.as_deref())
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let attachment_count = rows
                .iter()
                .filter(|row| {
                    row.try_get::<Option<String>, _>("attachment_key")
                        .unwrap_or_default()
                        .is_some()
                })
                .count();
            let data: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    let e2e_ciphertext =
                        r.try_get::<Option<Vec<u8>>, _>("e2e_ciphertext").ok().flatten();
                    let e2e_nonce = r.try_get::<Option<Vec<u8>>, _>("e2e_nonce").ok().flatten();
                    let e2e_salt = r.try_get::<Option<Vec<u8>>, _>("e2e_salt").ok().flatten();
                    let attachment_e2e_nonce = r
                        .try_get::<Option<Vec<u8>>, _>("attachment_e2e_nonce")
                        .ok()
                        .flatten();
                    let attachment_e2e_salt = r
                        .try_get::<Option<Vec<u8>>, _>("attachment_e2e_salt")
                        .ok()
                        .flatten();
                    let ciphertext = r.try_get::<Option<Vec<u8>>, _>("message_ciphertext").ok().flatten();
                    let nonce = r.try_get::<Option<Vec<u8>>, _>("message_nonce").ok().flatten();
                    let key_id = r.try_get::<Option<String>, _>("encryption_key_id").ok().flatten()
                        .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string());
                    let legacy_plain = r.try_get::<Option<String>, _>("message").unwrap_or_default();
                    let msg_from = r.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil());
                    let msg_to = r.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil());
                    let body_aad = message_body_aad(msg_from, msg_to);
                    let is_e2e = e2e_ciphertext.is_some();
                    let message_text = if is_e2e {
                        None::<String>
                    } else {
                        Some(match (ciphertext, nonce) {
                            (Some(ct), Some(n)) => state
                                .message_keys
                                .decrypt_to_string_aad(
                                    &key_id,
                                    crate::crypto::Domain::DirectMessages,
                                    body_aad.as_bytes(),
                                    &ct,
                                    &n,
                                )
                                .unwrap_or_else(|_| "[decryption failed]".to_string()),
                            _ => legacy_plain.unwrap_or_default(),
                        })
                    };
                    serde_json::json!({
                        "id": r.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "from_user": r.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil()),
                        "to_user": r.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": r.try_get::<Option<Uuid>, _>("patient_id").ok().flatten(),
                        "message": message_text,
                        "is_e2e": is_e2e,
                        "e2e_algorithm": r.try_get::<Option<String>, _>("e2e_algorithm").unwrap_or_default(),
                        "e2e_ciphertext": e2e_ciphertext.map(|value| BASE64.encode(value)),
                        "e2e_nonce": e2e_nonce.map(|value| BASE64.encode(value)),
                        "e2e_salt": e2e_salt.map(|value| BASE64.encode(value)),
                        "sender_key_fingerprint": r.try_get::<Option<String>, _>("sender_key_fingerprint").unwrap_or_default(),
                        "recipient_key_fingerprint": r.try_get::<Option<String>, _>("recipient_key_fingerprint").unwrap_or_default(),
                        "is_read": r.try_get::<bool, _>("is_read").unwrap_or(false),
                        "read_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("read_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "expires_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "client_message_id": r.try_get::<Option<Uuid>, _>("client_message_id").ok().flatten(),
                        "attachment_filename": r.try_get::<Option<String>, _>("attachment_filename").unwrap_or_default(),
                        "attachment_mime": r.try_get::<Option<String>, _>("attachment_mime").unwrap_or_default(),
                        "attachment_size": r.try_get::<Option<i64>, _>("attachment_size").unwrap_or_default(),
                        "attachment_key": r.try_get::<Option<String>, _>("attachment_key").unwrap_or_default(),
                        "attachment_is_e2e": r.try_get::<Option<String>, _>("attachment_e2e_algorithm").unwrap_or_default().is_some(),
                        "attachment_e2e_algorithm": r.try_get::<Option<String>, _>("attachment_e2e_algorithm").unwrap_or_default(),
                        "attachment_e2e_nonce": attachment_e2e_nonce.map(|value| BASE64.encode(value)),
                        "attachment_e2e_salt": attachment_e2e_salt.map(|value| BASE64.encode(value)),
                        "converted_from_e2e_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("converted_from_e2e_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "converted_by": r.try_get::<Option<Uuid>, _>("converted_by").ok().flatten(),
                        "attachment_converted_from_e2e_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("attachment_converted_from_e2e_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "attachment_converted_by": r.try_get::<Option<Uuid>, _>("attachment_converted_by").ok().flatten(),
                    })
                })
                .collect();
            write_message_peer_audit(
                &state,
                auth.user_id,
                "view_message_conversation",
                user_id,
                json!({
                    "limit": limit,
                    "before_created_at": q.before_created_at,
                    "before_id": q.before_id,
                    "returned_count": data.len(),
                    "attachment_count": attachment_count,
                    "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
                }),
            )
            .await;
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "get conversation");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

#[derive(Deserialize)]
struct SendReq {
    message: Option<String>,
    #[serde(default)]
    patient_id: Option<Uuid>,
    client_message_id: Option<Uuid>,
    expires_in_seconds: Option<i64>,
    e2e_algorithm: Option<String>,
    e2e_ciphertext: Option<String>,
    e2e_nonce: Option<String>,
    e2e_salt: Option<String>,
    sender_key_fingerprint: Option<String>,
    recipient_key_fingerprint: Option<String>,
}

#[allow(clippy::result_large_err)]
fn message_expires_at(
    expires_in_seconds: Option<i64>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, axum::response::Response> {
    let Some(seconds) = expires_in_seconds else {
        return Ok(None);
    };
    if !(MIN_MESSAGE_EXPIRY_SECONDS..=MAX_MESSAGE_EXPIRY_SECONDS).contains(&seconds) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid message expiration timer",
        ));
    }
    Ok(Some(
        chrono::Utc::now() + chrono::Duration::seconds(seconds),
    ))
}

fn has_any_e2e_fields(body: &SendReq) -> bool {
    body.e2e_algorithm
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
        || body
            .e2e_ciphertext
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .e2e_nonce
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .e2e_salt
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .sender_key_fingerprint
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .recipient_key_fingerprint
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
}

async fn send_message(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<SendReq>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    if has_any_e2e_fields(&body) {
        return err(
            StatusCode::GONE,
            "End-to-end chat encryption has been retired",
        );
    }
    let explicit_patient_id = match body.patient_id {
        Some(id) => Some(id),
        None => match parse_header_patient_id(&headers) {
            Ok(id) => id,
            Err(resp) => return resp,
        },
    };
    let chat_patient_id =
        match ensure_message_peer_write_access(&state, &auth, user_id, explicit_patient_id).await {
            Ok(pid) => pid,
            Err(resp) => return resp,
        };

    let trimmed_message = body
        .message
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let expires_at = match message_expires_at(body.expires_in_seconds) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let client_message_id = body.client_message_id;

    if trimmed_message.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Message is empty");
    }
    if trimmed_message.chars().count() > MAX_MESSAGE_CHARS {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "Message is too long");
    }

    let body_aad = message_body_aad(auth.user_id, user_id);
    let (ciphertext, nonce, key_id) = match state.message_keys.encrypt_str_aad(
        crate::crypto::Domain::DirectMessages,
        body_aad.as_bytes(),
        &trimmed_message,
    ) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "encrypt outgoing message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt message",
            );
        }
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin send message");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let row = match sqlx::query(
        "INSERT INTO direct_messages (
             from_user, to_user, patient_id, message_ciphertext, message_nonce, encryption_key_id,
             client_message_id, expires_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (from_user, to_user, client_message_id)
             WHERE client_message_id IS NOT NULL
         DO UPDATE SET client_message_id = EXCLUDED.client_message_id
         RETURNING id, created_at, (xmax = 0) AS inserted",
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(chat_patient_id)
    .bind(&ciphertext)
    .bind(&nonce)
    .bind(&key_id)
    .bind(client_message_id)
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "send message");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let id: Uuid = row.try_get("id").unwrap_or_else(|_| Uuid::nil());
    let created_at: chrono::DateTime<chrono::Utc> = row
        .try_get("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let inserted = row.try_get::<bool, _>("inserted").unwrap_or(true);
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "send_message",
            Some(auth.user_id),
            "message_peer",
            Some(user_id),
            json!({
                "message_id": id,
                "patient_id": chat_patient_id,
                "message_length": trimmed_message.chars().count(),
                "is_e2e": false,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, message_id = %id, "audit send message");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, message_id = %id, "commit send message");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if inserted {
        metrics::counter!(
            crate::business_metrics::CHAT_MESSAGES_ACCEPTED_TOTAL,
            "kind" => "text",
            "e2e" => "false"
        )
        .increment(1);
        create_message_notification(&state, id, auth.user_id, user_id, false, chat_patient_id)
            .await;
        publish_message_event(
            &state,
            auth.user_id,
            user_id,
            "message_created",
            Some(id),
            chat_patient_id,
        );
        publish_message_event(
            &state,
            user_id,
            auth.user_id,
            "message_created",
            Some(id),
            chat_patient_id,
        );
    }
    Json(serde_json::json!({
        "ok": true,
        "id": id,
        "patient_id": chat_patient_id,
        "created_at": created_at.to_rfc3339(),
        "expires_at": expires_at.map(|value| value.to_rfc3339()),
        "client_message_id": client_message_id,
        "duplicate": !inserted,
        "is_e2e": false,
    }))
    .into_response()
}

async fn delete_message(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((user_id, message_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let allowed_patient_ids =
        match ensure_message_peer_access_with_patient_scope(&state, &auth, user_id).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "begin direct message deletion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete message",
            );
        }
    };
    let row = match sqlx::query(
        r#"WITH target AS (
               SELECT id, attachment_key, patient_id
                 FROM direct_messages
                WHERE id = $3
                  AND from_user = $1
                  AND to_user = $2
                  AND deleted_at IS NULL
                  AND ($4::uuid[] IS NULL OR patient_id = ANY($4))
                FOR UPDATE
           ), updated AS (
               UPDATE direct_messages AS dm
                  SET deleted_at = now(),
                      deleted_by = $1,
                      is_read = true,
                      read_at = COALESCE(read_at, now()),
                      message = NULL,
                      message_ciphertext = NULL,
                      message_nonce = NULL,
                      encryption_key_id = NULL,
                      e2e_algorithm = NULL,
                      e2e_ciphertext = NULL,
                      e2e_nonce = NULL,
                      e2e_salt = NULL,
                      sender_key_fingerprint = NULL,
                      recipient_key_fingerprint = NULL,
                      attachment_filename = NULL,
                      attachment_mime = NULL,
                      attachment_size = NULL,
                      attachment_key = NULL,
                      attachment_nonce = NULL,
                      attachment_e2e_algorithm = NULL,
                      attachment_e2e_nonce = NULL,
                      attachment_e2e_salt = NULL
                 FROM target
                WHERE dm.id = target.id
               RETURNING dm.id
           )
           SELECT updated.id, target.attachment_key, target.patient_id
             FROM updated
             JOIN target ON true"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(message_id)
    .bind(allowed_patient_ids.as_deref())
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "Message not found or cannot be deleted",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "delete direct message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete message",
            );
        }
    };

    let deleted_notifications = match delete_message_notifications(&mut tx, message_id).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "delete direct message notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete message",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "delete_message",
            Some(auth.user_id),
            "message_peer",
            Some(user_id),
            json!({ "message_id": message_id }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %message_id, "audit direct message deletion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete message",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, message_id = %message_id, "commit direct message deletion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete message",
        );
    }

    if let Some(file_key) = row
        .try_get::<Option<String>, _>("attachment_key")
        .ok()
        .flatten()
        .filter(|value| is_safe_chat_file_key(value))
    {
        let path = std::path::Path::new(UPLOAD_DIR).join(file_key);
        if let Err(error) = tokio::fs::remove_file(path).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error = %error, message_id = %message_id, "remove deleted chat attachment");
        }
    }

    for (notification_id, recipient_user_id) in deleted_notifications {
        crate::realtime::publish_notification_event(
            &state,
            recipient_user_id,
            "notification.deleted",
            Some(notification_id),
            json!({
                "entity_type": "message_peer",
                "entity_id": auth.user_id,
                "message_id": message_id,
            }),
        )
        .await;
    }
    let deleted_patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
    publish_message_event(
        &state,
        auth.user_id,
        user_id,
        "message_deleted",
        Some(message_id),
        deleted_patient_id,
    );
    publish_message_event(
        &state,
        user_id,
        auth.user_id,
        "message_deleted",
        Some(message_id),
        deleted_patient_id,
    );

    Json(json!({ "ok": true, "id": message_id })).into_response()
}

#[derive(Deserialize)]
struct ConvertFromE2eReq {
    text: Option<String>,
    caption: Option<String>,
    /// Base64-encoded 32-byte per-message AES-256-GCM key (`K_msg`) derived from
    /// ECDH + this message's unique `e2e_salt`. Verified against the stored
    /// `e2e_ciphertext` + `e2e_nonce` tag so neither participant can forge text.
    e2e_key: Option<String>,
}

/// Resolves the peer of a message the caller sent or received and applies the
/// same peer access rule as reading the conversation. Messages of other
/// conversations and deleted, redacted or expired rows are reported as not
/// found, so the conversion routes do not reveal whether a message id exists.
async fn load_convertible_message_peer(
    state: &AppState,
    auth: &AuthUser,
    message_id: Uuid,
) -> Result<(Uuid, Uuid, Uuid), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT from_user, to_user, patient_id
             FROM direct_messages
            WHERE id = $1
              AND (from_user = $2 OR to_user = $2)
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())"#,
    )
    .bind(message_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, message_id = %message_id, "load message for e2e conversion");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert message",
        )
    })?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Message not found"));
    };
    let from_user = row
        .try_get::<Uuid, _>("from_user")
        .unwrap_or_else(|_| Uuid::nil());
    let to_user = row
        .try_get::<Uuid, _>("to_user")
        .unwrap_or_else(|_| Uuid::nil());
    let msg_patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
    let peer_id = if from_user == auth.user_id {
        to_user
    } else {
        from_user
    };
    let allowed_patient_ids =
        ensure_message_peer_access_with_patient_scope(state, auth, peer_id).await?;
    if !message_in_patient_scope(allowed_patient_ids.as_deref(), msg_patient_id) {
        return Err(err(StatusCode::NOT_FOUND, "Message not found"));
    }
    Ok((peer_id, from_user, to_user))
}

/// Rescues an old end-to-end message whose text a participant's browser can
/// still decrypt: the caller proves authenticity by presenting the per-message
/// 32-byte AES-256-GCM key (`e2e_key`), which the server verifies against the
/// stored `e2e_ciphertext` + `e2e_nonce` before re-sealing with server keys.
async fn convert_message_from_e2e(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(message_id): Path<Uuid>,
    Json(body): Json<ConvertFromE2eReq>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let text = match (body.text.as_deref(), body.caption.as_deref()) {
        (Some(text), Some(caption)) if text != caption => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Send the decrypted text either as text or as caption",
            );
        }
        (Some(value), _) | (None, Some(value)) => value,
        (None, None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Message is empty"),
    };
    if text.trim().is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Message is empty");
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "Message is too long");
    }
    let (peer_id, from_user, to_user) =
        match load_convertible_message_peer(&state, &auth, message_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "begin e2e message conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert message",
            );
        }
    };
    let locked = match sqlx::query(
        r#"SELECT e2e_ciphertext, e2e_nonce
             FROM direct_messages
            WHERE id = $1
              AND (from_user = $2 OR to_user = $2)
              AND e2e_ciphertext IS NOT NULL
              AND attachment_nonce IS NULL
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
            FOR UPDATE"#,
    )
    .bind(message_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(StatusCode::CONFLICT, "Message is not end-to-end encrypted");
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "lock e2e message for conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert message",
            );
        }
    };
    let stored_e2e_ct = locked
        .try_get::<Option<Vec<u8>>, _>("e2e_ciphertext")
        .ok()
        .flatten()
        .unwrap_or_default();
    let stored_e2e_nonce = locked
        .try_get::<Option<Vec<u8>>, _>("e2e_nonce")
        .ok()
        .flatten()
        .unwrap_or_default();
    if let Err(resp) = verify_e2e_decryption_proof(
        body.e2e_key.as_deref(),
        &stored_e2e_ct,
        &stored_e2e_nonce,
        text.as_bytes(),
    ) {
        return resp;
    }

    let body_aad = message_body_aad(from_user, to_user);
    let (ciphertext, nonce, key_id) = match state.message_keys.encrypt_str_aad(
        crate::crypto::Domain::DirectMessages,
        body_aad.as_bytes(),
        text,
    ) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "encrypt converted e2e message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt message",
            );
        }
    };

    // An end-to-end attachment of the same row keeps its key fingerprints so
    // it stays decryptable until it is converted as well. A caption is always
    // converted before its attachment, so the row never mixes a server-sealed
    // attachment with the key id of a newer caption.
    let row = match sqlx::query(
        r#"UPDATE direct_messages
              SET message_ciphertext = $2,
                  message_nonce = $3,
                  encryption_key_id = $4,
                  e2e_algorithm = NULL,
                  e2e_ciphertext = NULL,
                  e2e_nonce = NULL,
                  e2e_salt = NULL,
                  sender_key_fingerprint = CASE
                      WHEN attachment_e2e_algorithm IS NULL THEN NULL
                      ELSE sender_key_fingerprint
                  END,
                  recipient_key_fingerprint = CASE
                      WHEN attachment_e2e_algorithm IS NULL THEN NULL
                      ELSE recipient_key_fingerprint
                  END,
                  converted_from_e2e_at = now(),
                  converted_by = $5
            WHERE id = $1
              AND (from_user = $5 OR to_user = $5)
              AND e2e_ciphertext IS NOT NULL
              AND attachment_nonce IS NULL
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
          RETURNING from_user,
                    converted_from_e2e_at,
                    attachment_key IS NOT NULL AS has_attachment,
                    attachment_e2e_algorithm IS NOT NULL AS attachment_is_e2e"#,
    )
    .bind(message_id)
    .bind(&ciphertext)
    .bind(&nonce)
    .bind(&key_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(StatusCode::CONFLICT, "Message is not end-to-end encrypted");
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "convert e2e message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert message",
            );
        }
    };
    let from_user = row
        .try_get::<Uuid, _>("from_user")
        .unwrap_or_else(|_| Uuid::nil());
    let converted_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("converted_from_e2e_at")
        .ok()
        .flatten();
    let has_attachment = row.try_get::<bool, _>("has_attachment").unwrap_or(false);
    let attachment_is_e2e = row.try_get::<bool, _>("attachment_is_e2e").unwrap_or(false);

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "chat_message_converted_from_e2e",
            Some(auth.user_id),
            "message_peer",
            Some(peer_id),
            json!({
                "message_id": message_id,
                "converted_by_sender": from_user == auth.user_id,
                "message_length": text.chars().count(),
                "has_attachment": has_attachment,
                "attachment_still_e2e": attachment_is_e2e,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %message_id, "audit e2e message conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert message",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, message_id = %message_id, "commit e2e message conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert message",
        );
    }

    publish_message_event(
        &state,
        auth.user_id,
        peer_id,
        "message_updated",
        Some(message_id),
        None,
    );
    publish_message_event(
        &state,
        peer_id,
        auth.user_id,
        "message_updated",
        Some(message_id),
        None,
    );

    Json(json!({
        "ok": true,
        "id": message_id,
        "converted_from_e2e_at": converted_at.map(|value| value.to_rfc3339()),
        "converted_by": auth.user_id,
        "attachment_is_e2e": attachment_is_e2e,
    }))
    .into_response()
}

/// Rescues an old end-to-end attachment: a participant's browser that can
/// still decrypt it uploads the decrypted bytes together with the per-message
/// AES-256-GCM key (`e2e_key`). The server authenticates the stored ciphertext
/// on disk against `e2e_key` + `attachment_e2e_nonce` and verifies exact byte
/// equality before re-sealing with server keys.
async fn convert_attachment_from_e2e(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(message_id): Path<Uuid>,
    mut multipart: Multipart,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }

    let mut file_data: Option<Vec<u8>> = None;
    let mut e2e_key: Option<String> = None;
    while let Some(field) = match multipart.next_field().await {
        Ok(field) => field,
        Err(error) => return err(error.status(), "Failed to read multipart upload"),
    } {
        match field.name() {
            Some("file") => match field.bytes().await {
                Ok(bytes) => {
                    if bytes.len() > MAX_FILE_SIZE {
                        return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large (max 20MB)");
                    }
                    file_data = Some(bytes.to_vec());
                }
                Err(error) => {
                    tracing::error!(error = %error, message_id = %message_id, "read converted attachment");
                    return err(error.status(), "Failed to read file");
                }
            },
            Some("e2e_key") => {
                e2e_key = field.text().await.ok().map(|v| v.trim().to_string());
            }
            _ => {}
        }
    }
    let data = match file_data {
        Some(value) if !value.is_empty() => value,
        _ => return err(StatusCode::BAD_REQUEST, "No file uploaded"),
    };

    let (peer_id, from_user, to_user) =
        match load_convertible_message_peer(&state, &auth, message_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let current = match sqlx::query(
        r#"SELECT attachment_key, attachment_filename, attachment_mime, attachment_size,
                  attachment_e2e_algorithm, attachment_e2e_nonce, e2e_ciphertext,
                  message_ciphertext, message_nonce, encryption_key_id
             FROM direct_messages
            WHERE id = $1"#,
    )
    .bind(message_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Message not found"),
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "load attachment for e2e conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert attachment",
            );
        }
    };
    let attachment_is_e2e = current
        .try_get::<Option<String>, _>("attachment_e2e_algorithm")
        .ok()
        .flatten()
        .is_some();
    let Some(old_key) = current
        .try_get::<Option<String>, _>("attachment_key")
        .ok()
        .flatten()
        .filter(|value| is_safe_chat_file_key(value))
    else {
        return err(
            StatusCode::CONFLICT,
            "Attachment is not end-to-end encrypted",
        );
    };
    if !attachment_is_e2e {
        return err(
            StatusCode::CONFLICT,
            "Attachment is not end-to-end encrypted",
        );
    }
    if current
        .try_get::<Option<Vec<u8>>, _>("e2e_ciphertext")
        .ok()
        .flatten()
        .is_some()
    {
        return err(
            StatusCode::CONFLICT,
            "Convert the end-to-end encrypted caption first",
        );
    }
    let file_name = current
        .try_get::<Option<String>, _>("attachment_filename")
        .ok()
        .flatten()
        .unwrap_or_else(|| "file".to_string());
    let stored_mime = current
        .try_get::<Option<String>, _>("attachment_mime")
        .ok()
        .flatten()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let recorded_size = current
        .try_get::<Option<i64>, _>("attachment_size")
        .ok()
        .flatten()
        .unwrap_or_default();
    if i64::try_from(data.len()).ok() != Some(recorded_size) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment size does not match the original",
        );
    }

    // Cryptographically authenticate the stored E2E attachment ciphertext on
    // disk with the caller-provided per-message AES-GCM key before accepting
    // the plaintext bytes.
    let stored_att_nonce = current
        .try_get::<Option<Vec<u8>>, _>("attachment_e2e_nonce")
        .ok()
        .flatten()
        .unwrap_or_default();
    let dir = std::path::Path::new(UPLOAD_DIR);
    let stored_att_ciphertext = match tokio::fs::read(dir.join(&old_key)).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "read stored e2e attachment ciphertext");
            return err(
                StatusCode::NOT_FOUND,
                "Stored attachment ciphertext not found",
            );
        }
    };
    if let Err(resp) = verify_e2e_decryption_proof(
        e2e_key.as_deref(),
        &stored_att_ciphertext,
        &stored_att_nonce,
        &data,
    ) {
        return resp;
    }

    let mut mime_type = stored_mime;
    match validate_upload_magic_bytes(Some(&file_name), Some(mime_type.as_str()), &data) {
        Ok(Some(validated_mime)) => mime_type = validated_mime,
        Ok(None) => {}
        Err(message) => return crate::file_sniff::upload_refusal(message),
    }
    match scan_upload_bytes(Some(&file_name), &data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(message_id = %message_id, "virus scanner unavailable; converted chat attachment scan skipped");
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }

    // The row keeps a single key id for caption and attachment. A caption
    // sealed with an older key is re-sealed with the active one together with
    // the attachment.
    let active_key_id = state.message_keys.active_id().to_string();
    let mut resealed_caption: Option<(Vec<u8>, Vec<u8>)> = None;
    if let (Some(caption_ciphertext), Some(caption_nonce)) = (
        current
            .try_get::<Option<Vec<u8>>, _>("message_ciphertext")
            .ok()
            .flatten(),
        current
            .try_get::<Option<Vec<u8>>, _>("message_nonce")
            .ok()
            .flatten(),
    ) {
        let caption_key_id = current
            .try_get::<Option<String>, _>("encryption_key_id")
            .ok()
            .flatten()
            .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string());
        let body_aad = message_body_aad(from_user, to_user);
        if caption_key_id != active_key_id || !crate::crypto::is_v2_ciphertext(&caption_ciphertext)
        {
            let resealed = state
                .message_keys
                .decrypt_aad(
                    &caption_key_id,
                    crate::crypto::Domain::DirectMessages,
                    body_aad.as_bytes(),
                    &caption_ciphertext,
                    &caption_nonce,
                )
                .and_then(|plaintext| {
                    state.message_keys.encrypt_aad(
                        crate::crypto::Domain::DirectMessages,
                        body_aad.as_bytes(),
                        &plaintext,
                    )
                });
            match resealed {
                Ok((ciphertext, nonce, _)) => resealed_caption = Some((ciphertext, nonce)),
                Err(error) => {
                    tracing::error!(error = %error, message_id = %message_id, key_id = %caption_key_id, "reseal caption for attachment conversion");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to convert attachment",
                    );
                }
            }
        }
    }

    let att_aad = message_attachment_aad(from_user, to_user);
    let (file_ciphertext, file_nonce, encryption_key_id) = match state.message_keys.encrypt_aad(
        crate::crypto::Domain::ChatAttachments,
        att_aad.as_bytes(),
        &data,
    ) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "encrypt converted attachment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt attachment",
            );
        }
    };
    if let Err(error) = tokio::fs::create_dir_all(dir).await {
        tracing::error!(error = %error, "create upload dir for converted attachment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }
    let new_key = format!("{}_{}", Uuid::new_v4(), sanitize_filename(&file_name));
    let new_path = dir.join(&new_key);
    if let Err(error) = write_new_private_chat_file(&new_path, &file_ciphertext).await {
        tracing::error!(error = %error, message_id = %message_id, "write converted attachment");
        let _ = tokio::fs::remove_file(&new_path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "begin attachment conversion");
            let _ = tokio::fs::remove_file(&new_path).await;
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert attachment",
            );
        }
    };
    let (caption_ciphertext, caption_nonce) = match resealed_caption {
        Some((ciphertext, nonce)) => (Some(ciphertext), Some(nonce)),
        None => (None, None),
    };
    let updated = sqlx::query(
        r#"UPDATE direct_messages
              SET attachment_key = $2,
                  attachment_nonce = $3,
                  attachment_mime = $4,
                  encryption_key_id = $5,
                  message_ciphertext = COALESCE($6, message_ciphertext),
                  message_nonce = COALESCE($7, message_nonce),
                  attachment_e2e_algorithm = NULL,
                  attachment_e2e_nonce = NULL,
                  attachment_e2e_salt = NULL,
                  sender_key_fingerprint = NULL,
                  recipient_key_fingerprint = NULL,
                  attachment_converted_from_e2e_at = now(),
                  attachment_converted_by = $8
            WHERE id = $1
              AND (from_user = $8 OR to_user = $8)
              AND attachment_key = $9
              AND attachment_e2e_algorithm IS NOT NULL
              AND e2e_ciphertext IS NULL
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
          RETURNING from_user, attachment_converted_from_e2e_at"#,
    )
    .bind(message_id)
    .bind(&new_key)
    .bind(&file_nonce)
    .bind(mime_type.as_str())
    .bind(&encryption_key_id)
    .bind(caption_ciphertext.as_deref())
    .bind(caption_nonce.as_deref())
    .bind(auth.user_id)
    .bind(&old_key)
    .fetch_optional(&mut *tx)
    .await;
    let row = match updated {
        Ok(Some(row)) => row,
        Ok(None) => {
            let _ = tokio::fs::remove_file(&new_path).await;
            return err(
                StatusCode::CONFLICT,
                "Attachment is not end-to-end encrypted",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "convert e2e attachment");
            let _ = tokio::fs::remove_file(&new_path).await;
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert attachment",
            );
        }
    };
    let from_user = row
        .try_get::<Uuid, _>("from_user")
        .unwrap_or_else(|_| Uuid::nil());
    let converted_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("attachment_converted_from_e2e_at")
        .ok()
        .flatten();
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "chat_attachment_converted_from_e2e",
            Some(auth.user_id),
            "message_peer",
            Some(peer_id),
            json!({
                "message_id": message_id,
                "converted_by_sender": from_user == auth.user_id,
                "attachment_mime": mime_type.as_str(),
                "attachment_size": recorded_size,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %message_id, "audit attachment conversion");
        let _ = tokio::fs::remove_file(&new_path).await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert attachment",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, message_id = %message_id, "commit attachment conversion");
        let _ = tokio::fs::remove_file(&new_path).await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert attachment",
        );
    }

    if let Err(error) = tokio::fs::remove_file(dir.join(&old_key)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        // The orphan sweep removes the unreferenced ciphertext later.
        tracing::warn!(error = %error, message_id = %message_id, "remove converted e2e attachment ciphertext");
    }
    publish_message_event(
        &state,
        auth.user_id,
        peer_id,
        "message_updated",
        Some(message_id),
        None,
    );
    publish_message_event(
        &state,
        peer_id,
        auth.user_id,
        "message_updated",
        Some(message_id),
        None,
    );

    Json(json!({
        "ok": true,
        "id": message_id,
        "attachment_key": new_key,
        "attachment_mime": mime_type,
        "attachment_converted_from_e2e_at": converted_at.map(|value| value.to_rfc3339()),
        "attachment_converted_by": auth.user_id,
    }))
    .into_response()
}

/// Upload a file attachment (multipart/form-data).
/// Fields: `file` (required), `message` (optional text), `patient_id` (optional UUID).
async fn upload_file(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }

    let mut file_data: Option<Vec<u8>> = None;
    let mut file_name = String::new();
    let mut mime_type = String::from("application/octet-stream");
    let mut message_text: Option<String> = None;
    let mut has_any_e2e_upload_field = false;
    let mut client_message_id: Option<Uuid> = None;
    let mut expires_in_seconds: Option<i64> = None;
    let mut requested_patient_id: Option<Uuid> = None;

    while let Some(field) = match multipart.next_field().await {
        Ok(field) => field,
        Err(error) => return err(error.status(), "Failed to read multipart upload"),
    } {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().unwrap_or("unnamed").to_string();
                if let Some(ct) = field.content_type() {
                    mime_type = ct.to_string();
                }
                match field.bytes().await {
                    Ok(bytes) => {
                        if bytes.len() > MAX_FILE_SIZE {
                            return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large (max 20MB)");
                        }
                        file_data = Some(bytes.to_vec());
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "read file field");
                        return err(e.status(), "Failed to read file");
                    }
                }
            }
            "message" => {
                if let Ok(text) = field.text().await {
                    let trimmed = text.trim().to_string();
                    if !trimmed.is_empty() {
                        message_text = Some(trimmed);
                    }
                }
            }
            "patient_id" => {
                if let Ok(text) = field.text().await {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        match Uuid::parse_str(trimmed) {
                            Ok(id) => requested_patient_id = Some(id),
                            Err(_) => {
                                return err(StatusCode::BAD_REQUEST, "Invalid patient selection");
                            }
                        }
                    }
                }
            }
            "e2e_algorithm"
            | "e2e_ciphertext"
            | "e2e_nonce"
            | "e2e_salt"
            | "attachment_e2e_algorithm"
            | "attachment_e2e_nonce"
            | "attachment_e2e_salt"
            | "sender_key_fingerprint"
            | "recipient_key_fingerprint" => {
                if field
                    .text()
                    .await
                    .ok()
                    .is_some_and(|v| !v.trim().is_empty())
                {
                    has_any_e2e_upload_field = true;
                }
            }
            "client_message_id" => {
                client_message_id = field
                    .text()
                    .await
                    .ok()
                    .and_then(|value| Uuid::parse_str(value.trim()).ok());
            }
            "expires_in_seconds" => {
                expires_in_seconds = field
                    .text()
                    .await
                    .ok()
                    .and_then(|value| value.trim().parse::<i64>().ok());
            }
            _ => {}
        }
    }

    if has_any_e2e_upload_field {
        return err(
            StatusCode::GONE,
            "End-to-end chat encryption has been retired",
        );
    }

    let explicit_patient_id = match requested_patient_id {
        Some(id) => Some(id),
        None => match parse_header_patient_id(&headers) {
            Ok(id) => id,
            Err(resp) => return resp,
        },
    };
    let chat_patient_id =
        match ensure_message_peer_write_access(&state, &auth, user_id, explicit_patient_id).await {
            Ok(pid) => pid,
            Err(resp) => return resp,
        };

    let data = match file_data {
        Some(d) if !d.is_empty() => d,
        _ => return err(StatusCode::BAD_REQUEST, "No file uploaded"),
    };
    if file_name.len() > MAX_ATTACHMENT_FILENAME_BYTES {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment filename is too long",
        );
    }
    if mime_type.len() > MAX_ATTACHMENT_MIME_BYTES {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment MIME type is too long",
        );
    }
    if e2e_attachment_mime_type(&file_name).is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment file type is not allowed",
        );
    }
    if message_text
        .as_deref()
        .is_some_and(|value| value.chars().count() > MAX_MESSAGE_CHARS)
    {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "Message is too long");
    }
    let expires_at = match message_expires_at(expires_in_seconds) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if let Some(client_id) = client_message_id {
        match sqlx::query(
            r#"SELECT id, patient_id, created_at, expires_at,
                      attachment_key, attachment_filename, attachment_mime, attachment_size,
                      attachment_e2e_algorithm
                 FROM direct_messages
                WHERE from_user = $1
                  AND to_user = $2
                  AND client_message_id = $3
                LIMIT 1"#,
        )
        .bind(auth.user_id)
        .bind(user_id)
        .bind(client_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => {
                return Json(json!({
                    "ok": true,
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten(),
                    "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").ok().flatten().map(|value| value.to_rfc3339()),
                    "client_message_id": client_id,
                    "duplicate": true,
                    "attachment_key": row.try_get::<Option<String>, _>("attachment_key").ok().flatten(),
                    "attachment_filename": row.try_get::<Option<String>, _>("attachment_filename").ok().flatten(),
                    "attachment_mime": row.try_get::<Option<String>, _>("attachment_mime").ok().flatten(),
                    "attachment_size": row.try_get::<Option<i64>, _>("attachment_size").ok().flatten(),
                    "attachment_is_e2e": row.try_get::<Option<String>, _>("attachment_e2e_algorithm").ok().flatten().is_some(),
                }))
                .into_response();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, "check duplicate attachment message");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    match validate_upload_magic_bytes(Some(&file_name), Some(mime_type.as_str()), &data) {
        Ok(Some(validated_mime)) => mime_type = validated_mime,
        Ok(None) => {}
        Err(message) => return crate::file_sniff::upload_refusal(message),
    }
    match scan_upload_bytes(Some(&file_name), &data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(user_id = %auth.user_id, "virus scanner unavailable; chat attachment scan skipped");
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }

    let att_aad = message_attachment_aad(auth.user_id, user_id);
    let (stored_file_bytes, file_nonce, encryption_key_id) = match state.message_keys.encrypt_aad(
        crate::crypto::Domain::ChatAttachments,
        att_aad.as_bytes(),
        &data,
    ) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "encrypt attachment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt attachment",
            );
        }
    };

    let mut msg_ciphertext: Option<Vec<u8>> = None;
    let mut msg_nonce: Option<Vec<u8>> = None;
    if let Some(text) = message_text.as_deref().filter(|text| !text.is_empty()) {
        let body_aad = message_body_aad(auth.user_id, user_id);
        let (caption_ciphertext, caption_nonce, _) = match state.message_keys.encrypt_str_aad(
            crate::crypto::Domain::DirectMessages,
            body_aad.as_bytes(),
            text,
        ) {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "encrypt message caption");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to encrypt caption",
                );
            }
        };
        msg_ciphertext = Some(caption_ciphertext);
        msg_nonce = Some(caption_nonce);
    }

    let file_size = data.len() as i64;
    if file_size > MAX_FILE_SIZE as i64 {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large (max 20MB)");
    }
    let file_key = format!("{}_{}", Uuid::new_v4(), sanitize_filename(&file_name));

    // Serialize quota decisions globally and per uploader so concurrent
    // multipart requests cannot all observe the same remaining capacity.
    let mut storage_tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin chat attachment storage transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
        }
    };
    if let Err(error) = sqlx::query("SELECT pg_advisory_xact_lock(824_202_608_31)")
        .execute(&mut *storage_tx)
        .await
    {
        tracing::error!(error = %error, "lock global chat attachment quota");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }
    if let Err(error) = sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 2))")
        .bind(auth.user_id)
        .execute(&mut *storage_tx)
        .await
    {
        tracing::error!(error = %error, user_id = %auth.user_id, "lock user chat attachment quota");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }
    let user_used = sqlx::query_scalar::<_, i64>(
        r#"SELECT COALESCE(sum(attachment_size), 0)::bigint
           FROM direct_messages
           WHERE from_user = $1
             AND attachment_key IS NOT NULL"#,
    )
    .bind(auth.user_id)
    .fetch_one(&mut *storage_tx)
    .await;
    let global_used = sqlx::query_scalar::<_, i64>(
        r#"SELECT COALESCE(sum(attachment_size), 0)::bigint
           FROM direct_messages
           WHERE attachment_key IS NOT NULL"#,
    )
    .fetch_one(&mut *storage_tx)
    .await;
    let (user_used, global_used) = match (user_used, global_used) {
        (Ok(user_used), Ok(global_used)) => (user_used, global_used),
        (user_result, global_result) => {
            tracing::error!(user_error = ?user_result.err(), global_error = ?global_result.err(), "measure chat attachment quota");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
        }
    };
    metrics::gauge!(crate::business_metrics::CHAT_ATTACHMENT_STORAGE_BYTES).set(global_used as f64);
    if user_used.saturating_add(file_size) > MAX_CHAT_ATTACHMENT_BYTES_PER_USER {
        return err(
            StatusCode::INSUFFICIENT_STORAGE,
            "Chat attachment quota exceeded",
        );
    }
    if global_used.saturating_add(file_size) > MAX_CHAT_ATTACHMENT_BYTES_GLOBAL {
        return err(
            StatusCode::INSUFFICIENT_STORAGE,
            "Chat storage capacity exceeded",
        );
    }
    let projected_global_used = global_used.saturating_add(file_size);
    if projected_global_used >= MAX_CHAT_ATTACHMENT_BYTES_GLOBAL * 4 / 5 {
        tracing::warn!(
            used_bytes = projected_global_used,
            capacity_bytes = MAX_CHAT_ATTACHMENT_BYTES_GLOBAL,
            "chat attachment storage is above 80 percent capacity"
        );
    }

    // Ensure upload directory exists
    let dir = std::path::Path::new(UPLOAD_DIR);
    if let Err(e) = tokio::fs::create_dir_all(dir).await {
        tracing::error!(error = %e, "create upload dir");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }

    // Write encrypted file directly with 0o600 permissions (no write+chmod TOCTOU)
    let path = dir.join(&file_key);
    if let Err(e) = write_new_private_chat_file(&path, &stored_file_bytes).await {
        tracing::error!(error = %e, "write chat attachment file");
        let _ = tokio::fs::remove_file(&path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }

    let inserted_row = sqlx::query(
        r#"INSERT INTO direct_messages (
               from_user, to_user, patient_id,
               message_ciphertext, message_nonce,
               attachment_filename, attachment_mime, attachment_size, attachment_key,
               attachment_nonce, encryption_key_id, client_message_id, expires_at
           )
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           RETURNING id, created_at"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(chat_patient_id)
    .bind(msg_ciphertext.as_deref())
    .bind(msg_nonce.as_deref())
    .bind(file_name.as_str())
    .bind(mime_type.as_str())
    .bind(file_size)
    .bind(&file_key)
    .bind(file_nonce.as_slice())
    .bind(encryption_key_id.as_str())
    .bind(client_message_id)
    .bind(expires_at)
    .fetch_one(&mut *storage_tx)
    .await;
    let row = match inserted_row {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "insert message with attachment");
            let _ = tokio::fs::remove_file(&path).await;
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let id: Uuid = row.try_get("id").unwrap_or_else(|_| Uuid::nil());
    let created_at: chrono::DateTime<chrono::Utc> = row
        .try_get("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    if let Err(error) = audit::write_in_transaction(
        &mut storage_tx,
        &audit::domain_event(
            "upload_message_attachment",
            Some(auth.user_id),
            "message_peer",
            Some(user_id),
            json!({
                "message_id": id,
                "patient_id": chat_patient_id,
                "attachment_mime": mime_type.as_str(),
                "attachment_size": file_size,
                "has_message_text": message_text.is_some(),
                "is_e2e_attachment": false,
                "has_e2e_caption": false,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %id, "audit message attachment upload");
        let _ = tokio::fs::remove_file(&path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = storage_tx.commit().await {
        tracing::error!(error = %error, "commit message with attachment");
        let _ = tokio::fs::remove_file(&path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    metrics::gauge!(crate::business_metrics::CHAT_ATTACHMENT_STORAGE_BYTES)
        .set(projected_global_used as f64);
    metrics::counter!(
        crate::business_metrics::CHAT_MESSAGES_ACCEPTED_TOTAL,
        "kind" => "attachment",
        "e2e" => "false"
    )
    .increment(1);

    create_message_notification(&state, id, auth.user_id, user_id, true, chat_patient_id).await;
    publish_message_event(
        &state,
        auth.user_id,
        user_id,
        "message_created",
        Some(id),
        chat_patient_id,
    );
    publish_message_event(
        &state,
        user_id,
        auth.user_id,
        "message_created",
        Some(id),
        chat_patient_id,
    );
    Json(serde_json::json!({
        "ok": true, "id": id, "patient_id": chat_patient_id, "created_at": created_at.to_rfc3339(),
        "expires_at": expires_at.map(|value| value.to_rfc3339()),
        "client_message_id": client_message_id,
        "duplicate": false,
        "attachment_key": file_key, "attachment_filename": file_name,
        "attachment_mime": mime_type, "attachment_size": file_size,
        "attachment_is_e2e": false,
    }))
    .into_response()
}

/// Download a chat file attachment.
async fn download_file(
    Extension(auth): Extension<AuthUser>,
    Path(file_key): Path<String>,
    State(state): State<AppState>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    if !is_safe_chat_file_key(&file_key) {
        return err(StatusCode::NOT_FOUND, "File not found");
    }
    // Verify the user is a participant of this conversation; patient-scope
    // enforcement runs right below for both portal accounts and staff talking
    // to multi-patient guardians.
    let row = sqlx::query(
        r#"SELECT id, from_user, to_user, patient_id, attachment_filename, attachment_mime, attachment_size,
                  attachment_nonce, attachment_e2e_algorithm, encryption_key_id
           FROM direct_messages
           WHERE attachment_key = $1
             AND (from_user = $2 OR to_user = $2)
             AND deleted_at IS NULL
             AND redacted_at IS NULL
             AND (expires_at IS NULL OR expires_at > now())
           LIMIT 1"#,
    )
    .bind(&file_key)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await;

    let (
        message_id,
        from_user,
        to_user,
        peer_id,
        msg_patient_id,
        filename,
        mime,
        attachment_size,
        attachment_nonce,
        attachment_e2e_algorithm,
        key_id,
    ) = match row {
        Ok(Some(r)) => {
            let from_user = r
                .try_get::<Uuid, _>("from_user")
                .unwrap_or_else(|_| Uuid::nil());
            let to_user = r
                .try_get::<Uuid, _>("to_user")
                .unwrap_or_else(|_| Uuid::nil());
            let peer_id = if from_user == auth.user_id {
                to_user
            } else {
                from_user
            };
            (
                r.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                from_user,
                to_user,
                peer_id,
                r.try_get::<Option<Uuid>, _>("patient_id").ok().flatten(),
                r.try_get::<Option<String>, _>("attachment_filename")
                    .unwrap_or_default()
                    .unwrap_or_else(|| "file".to_string()),
                r.try_get::<Option<String>, _>("attachment_mime")
                    .unwrap_or_default()
                    .unwrap_or_else(|| "application/octet-stream".to_string()),
                r.try_get::<Option<i64>, _>("attachment_size")
                    .unwrap_or_default()
                    .unwrap_or_default(),
                r.try_get::<Option<Vec<u8>>, _>("attachment_nonce")
                    .ok()
                    .flatten(),
                r.try_get::<Option<String>, _>("attachment_e2e_algorithm")
                    .ok()
                    .flatten(),
                r.try_get::<Option<String>, _>("encryption_key_id")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string()),
            )
        }
        _ => return err(StatusCode::NOT_FOUND, "File not found"),
    };

    let allowed_patient_ids =
        match ensure_message_peer_access_with_patient_scope(&state, &auth, peer_id).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };
    if !message_in_patient_scope(allowed_patient_ids.as_deref(), msg_patient_id) {
        return err(StatusCode::NOT_FOUND, "File not found");
    }

    let path = std::path::Path::new(UPLOAD_DIR).join(&file_key);
    let raw_bytes = match tokio::fs::read(&path).await {
        Ok(d) => d,
        Err(_) => {
            return super::contracts::coded_err(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "File not found on disk",
            );
        }
    };

    // Attachment E2E payloads stay opaque to the backend and are returned as
    // stored. Server-encrypted attachments are decrypted with the at-rest
    // key registry before download.
    let decrypted = if attachment_e2e_algorithm.is_some() {
        raw_bytes
    } else {
        let att_aad = message_attachment_aad(from_user, to_user);
        match attachment_nonce.as_deref() {
            Some(nonce) => match state.message_keys.decrypt_aad(
                &key_id,
                crate::crypto::Domain::ChatAttachments,
                att_aad.as_bytes(),
                &raw_bytes,
                nonce,
            ) {
                Ok(bytes) => bytes,
                Err(e) => {
                    tracing::error!(error = %e, message_id = %message_id, key_id = %key_id, "decrypt attachment");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to decrypt attachment",
                    );
                }
            },
            None => {
                tracing::warn!(message_id = %message_id, "blocked legacy plaintext chat attachment download");
                return err(
                    StatusCode::GONE,
                    "Attachment is being migrated to secure storage",
                );
            }
        }
    };

    let body = Body::from(decrypted);
    let disposition = crate::content_disposition::attachment(&filename);
    write_message_peer_audit(
        &state,
        auth.user_id,
        "download_message_attachment",
        peer_id,
        json!({
            "message_id": message_id,
            "attachment_mime": mime.as_str(),
            "attachment_size": attachment_size,
            "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
        }),
    )
    .await;

    match axum::response::Response::builder()
        .header("content-type", &mime)
        .header("content-disposition", &disposition)
        .header("cache-control", "private, no-store")
        .header("x-content-type-options", "nosniff")
        .body(body)
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(
                error = %error,
                message_id = %message_id,
                "build message attachment download response"
            );
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build attachment download",
            )
        }
    }
}

async fn mark_conversation_read(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let allowed_patient_ids =
        match ensure_message_peer_access_with_patient_scope(&state, &auth, user_id).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %user_id, "begin mark conversation read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let (marked_read_count, last_read_at) = match sqlx::query(
        "UPDATE direct_messages
         SET is_read = true,
             read_at = COALESCE(read_at, now())
         WHERE from_user = $2
           AND to_user = $1
           AND ($3::uuid[] IS NULL OR patient_id = ANY($3))
           AND NOT is_read
           AND deleted_at IS NULL
           AND redacted_at IS NULL
           AND (expires_at IS NULL OR expires_at > now())
         RETURNING read_at",
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(allowed_patient_ids.as_deref())
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => {
            let last_read_at = rows
                .iter()
                .filter_map(|row| {
                    row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("read_at")
                        .ok()
                        .flatten()
                })
                .max()
                .map(|value| value.to_rfc3339());
            (rows.len() as u64, last_read_at)
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, peer_id = %user_id, "mark conversation read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let notifications_marked_read = match sqlx::query(
        r#"UPDATE user_notifications n
           SET is_read = true
           WHERE n.user_id = $1
             AND n.entity_type = 'message_peer'
             AND n.entity_id = $2
             AND n.kind IN ('direct_message', 'direct_message_attachment')
             AND NOT n.is_read
             AND (
                 $3::uuid[] IS NULL
                 OR COALESCE(
                     n.patient_id,
                     (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                 ) IS NULL
                 OR COALESCE(
                     n.patient_id,
                     (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                 ) = ANY($3)
             )"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(allowed_patient_ids.as_deref())
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %user_id, "mark message notifications read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %user_id, "commit mark conversation read");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if marked_read_count > 0 || notifications_marked_read > 0 {
        crate::realtime::publish_notification_event(
            &state,
            auth.user_id,
            "notification.read",
            None,
            json!({
                "entity_type": "message_peer",
                "entity_id": user_id,
                "marked_read_count": notifications_marked_read,
            }),
        )
        .await;
    }
    let event_patient_id = allowed_patient_ids
        .as_ref()
        .and_then(|ids| (ids.len() == 1).then_some(ids[0]));
    publish_message_event(
        &state,
        auth.user_id,
        user_id,
        "conversation_read",
        None,
        event_patient_id,
    );
    publish_message_event(
        &state,
        user_id,
        auth.user_id,
        "conversation_read",
        None,
        event_patient_id,
    );
    write_message_peer_audit(
        &state,
        auth.user_id,
        "read_message_conversation",
        user_id,
        json!({
            "marked_read_count": marked_read_count,
            "last_read_at": last_read_at,
            "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true, "marked_read_count": marked_read_count, "last_read_at": last_read_at})).into_response()
}

async fn mark_all_conversations_read(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }

    let (marked_read_count, notifications_marked_read) = if auth.role == Role::Patient {
        let patient_scope = match resolve_self_patient_id(&state, &auth).await {
            Ok(pid) => pid,
            Err(resp) => return resp,
        };
        let mut tx = match state.db.begin().await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "begin mark all conversations read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let marked_read_count = match sqlx::query(
            r#"UPDATE direct_messages
               SET is_read = true,
                   read_at = COALESCE(read_at, now())
               WHERE to_user = $1
                 AND patient_id = $2
                 AND portal_item_visible($2, 'chat', from_user::text)
                 AND NOT is_read
                 AND deleted_at IS NULL
                 AND redacted_at IS NULL
                 AND (expires_at IS NULL OR expires_at > now())"#,
        )
        .bind(auth.user_id)
        .bind(patient_scope)
        .execute(&mut *tx)
        .await
        {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "mark all direct messages read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let notifications_marked_read = match sqlx::query(
            r#"UPDATE user_notifications n
               SET is_read = true
               WHERE n.user_id = $1
                 AND n.entity_type = 'message_peer'
                 AND portal_item_visible($2, 'chat', n.entity_id::text)
                 AND n.kind IN ('direct_message', 'direct_message_attachment')
                 AND NOT n.is_read
                 AND (
                     COALESCE(
                         n.patient_id,
                         (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                     ) IS NULL
                     OR COALESCE(
                         n.patient_id,
                         (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                     ) = $2
                 )"#,
        )
        .bind(auth.user_id)
        .bind(patient_scope)
        .execute(&mut *tx)
        .await
        {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "mark all message notifications read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, user_id = %auth.user_id, "commit mark all conversations read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        (marked_read_count, notifications_marked_read)
    } else {
        // Scope staff read-all to currently accessible peers and their shared
        // active patients (matching `unread_total`), so revoked assignments,
        // explicit DENY rules, expired 14-day interpreter links, 18+ guardian
        // cutoffs, and redacted messages are never mutated.
        let candidate_peers = match sqlx::query(
            r#"SELECT DISTINCT peer.id AS peer_id, peer.role AS peer_role
               FROM (
                   SELECT from_user AS peer_id
                   FROM direct_messages
                   WHERE to_user = $1
                     AND NOT is_read
                     AND deleted_at IS NULL
                     AND redacted_at IS NULL
                     AND (expires_at IS NULL OR expires_at > now())
                   UNION
                   SELECT entity_id AS peer_id
                   FROM user_notifications
                   WHERE user_id = $1
                     AND entity_type = 'message_peer'
                     AND kind IN ('direct_message', 'direct_message_attachment')
                     AND NOT is_read
               ) unread_peers
               JOIN users peer
                 ON peer.id = unread_peers.peer_id
                AND peer.is_active = true"#,
        )
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "load unread peers for mark all read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

        let mut scoped_peers: Vec<(Uuid, Option<Vec<Uuid>>)> = Vec::new();
        for row in candidate_peers {
            let Ok(peer_id) = row.try_get::<Uuid, _>("peer_id") else {
                continue;
            };
            let peer_role_name = row.try_get::<String, _>("peer_role").unwrap_or_default();
            let Some(peer_role) = parse_role_name(&peer_role_name) else {
                continue;
            };
            if peer_role == Role::Patient {
                if !can_have_patient_chat(auth.role) {
                    continue;
                }
                let shared =
                    match load_shared_active_patients_for_staff_and_portal(&state, &auth, peer_id)
                        .await
                    {
                        Ok(items) => items,
                        Err(resp) => return resp,
                    };
                if shared.is_empty() {
                    continue;
                }
                scoped_peers.push((peer_id, Some(shared.into_iter().map(|p| p.id).collect())));
            } else if staff_roles_may_chat(auth.role, peer_role) {
                scoped_peers.push((peer_id, None));
            }
        }

        let mut tx = match state.db.begin().await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "begin mark all conversations read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let mut marked_read_count = 0_u64;
        let mut notifications_marked_read = 0_u64;
        for (peer_id, allowed_patient_ids) in &scoped_peers {
            match sqlx::query(
                r#"UPDATE direct_messages
                   SET is_read = true,
                       read_at = COALESCE(read_at, now())
                   WHERE from_user = $2
                     AND to_user = $1
                     AND ($3::uuid[] IS NULL OR patient_id = ANY($3))
                     AND NOT is_read
                     AND deleted_at IS NULL
                     AND redacted_at IS NULL
                     AND (expires_at IS NULL OR expires_at > now())"#,
            )
            .bind(auth.user_id)
            .bind(peer_id)
            .bind(allowed_patient_ids.as_deref())
            .execute(&mut *tx)
            .await
            {
                Ok(result) => marked_read_count += result.rows_affected(),
                Err(error) => {
                    tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %peer_id, "mark direct messages read");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
            match sqlx::query(
                r#"UPDATE user_notifications n
                   SET is_read = true
                   WHERE n.user_id = $1
                     AND n.entity_type = 'message_peer'
                     AND n.entity_id = $2
                     AND n.kind IN ('direct_message', 'direct_message_attachment')
                     AND NOT n.is_read
                     AND (
                         $3::uuid[] IS NULL
                         OR COALESCE(
                             n.patient_id,
                             (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                         ) IS NULL
                         OR COALESCE(
                             n.patient_id,
                             (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                         ) = ANY($3)
                     )"#,
            )
            .bind(auth.user_id)
            .bind(peer_id)
            .bind(allowed_patient_ids.as_deref())
            .execute(&mut *tx)
            .await
            {
                Ok(result) => notifications_marked_read += result.rows_affected(),
                Err(error) => {
                    tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %peer_id, "mark message notifications read");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, user_id = %auth.user_id, "commit mark all conversations read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        (marked_read_count, notifications_marked_read)
    };

    crate::realtime::publish_notification_event(
        &state,
        auth.user_id,
        "notification.read",
        None,
        json!({
            "entity_type": "message_peer",
            "all_conversations": true,
            "marked_read_count": notifications_marked_read,
        }),
    )
    .await;
    write_message_peer_audit(
        &state,
        auth.user_id,
        "read_all_message_conversations",
        auth.user_id,
        json!({
            "marked_read_count": marked_read_count,
            "notifications_marked_read": notifications_marked_read,
        }),
    )
    .await;

    Json(json!({
        "ok": true,
        "marked_read_count": marked_read_count,
        "notifications_marked_read": notifications_marked_read,
    }))
    .into_response()
}

async fn unread_total(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let patient_scope = if auth.role == Role::Patient {
        match resolve_self_patient_id(&state, &auth).await {
            Ok(pid) => Some(pid),
            Err(resp) => return resp,
        }
    } else {
        None
    };
    purge_expired_messages_batch(&state, Some(auth.user_id)).await;
    let grouped = match sqlx::query(
        r#"SELECT dm.from_user, sender.role AS sender_role, dm.patient_id, count(*)::bigint AS cnt
             FROM direct_messages dm
             JOIN users sender
               ON sender.id = dm.from_user
              AND sender.is_active = true
            WHERE dm.to_user = $1
              AND ($2::uuid IS NULL OR dm.patient_id = $2)
              AND NOT dm.is_read
              AND dm.deleted_at IS NULL
              AND dm.redacted_at IS NULL
              AND (dm.expires_at IS NULL OR dm.expires_at > now())
            GROUP BY dm.from_user, sender.role, dm.patient_id"#,
    )
    .bind(auth.user_id)
    .bind(patient_scope)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, user_id = %auth.user_id, "count unread messages");
            return Json(serde_json::json!({"count": 0})).into_response();
        }
    };

    // Only count unread messages belonging to conversations the caller can
    // currently open, so revoked assignments, expired 14-day interpreter links,
    // explicit DENY rules, or 18+ guardian cutoffs never leave phantom badges.
    let mut peer_scopes: std::collections::HashMap<Uuid, Option<Option<Vec<Uuid>>>> =
        std::collections::HashMap::new();
    let mut count: i64 = 0;

    for row in grouped {
        let Ok(from_user) = row.try_get::<Uuid, _>("from_user") else {
            continue;
        };
        let sender_role_name = row.try_get::<String, _>("sender_role").unwrap_or_default();
        let Some(sender_role) = parse_role_name(&sender_role_name) else {
            continue;
        };
        let msg_patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
        let group_count = row.try_get::<i64, _>("cnt").unwrap_or(0);
        if group_count <= 0 {
            continue;
        }

        let scope = if let Some(cached) = peer_scopes.get(&from_user) {
            cached.clone()
        } else {
            let computed = if auth.role == Role::Patient {
                match can_message_known_peer(&state, &auth, from_user, sender_role).await {
                    Ok(true) => Some(patient_scope.map(|pid| vec![pid])),
                    _ => None,
                }
            } else if sender_role == Role::Patient {
                if !can_have_patient_chat(auth.role) {
                    None
                } else {
                    match load_shared_active_patients_for_staff_and_portal(&state, &auth, from_user)
                        .await
                    {
                        Ok(shared) if !shared.is_empty() => {
                            Some(Some(shared.into_iter().map(|p| p.id).collect()))
                        }
                        _ => None,
                    }
                }
            } else if staff_roles_may_chat(auth.role, sender_role) {
                Some(None)
            } else {
                None
            };
            peer_scopes.insert(from_user, computed.clone());
            computed
        };

        let Some(allowed_patients) = scope else {
            continue;
        };
        if !message_in_patient_scope(allowed_patients.as_deref(), msg_patient_id) {
            continue;
        }
        count += group_count;
    }

    Json(serde_json::json!({"count": count})).into_response()
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({"error": status.canonical_reason().unwrap_or("error"), "message": message})),
    )
        .into_response()
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn e2e_attachment_mime_type(name: &str) -> Option<&'static str> {
    let extension = std::path::Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("pdf") => Some("application/pdf"),
        Some("png") => Some("image/png"),
        Some("jpg" | "jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("webp") => Some("image/webp"),
        Some("heic") => Some("image/heic"),
        Some("heif") => Some("image/heif"),
        Some("txt") => Some("text/plain"),
        Some("csv") => Some("text/csv"),
        Some("doc") => Some("application/msword"),
        Some("docx") => {
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        }
        Some("xls") => Some("application/vnd.ms-excel"),
        Some("xlsx") => Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        Some("dcm") => Some("application/dicom"),
        _ => None,
    }
}

fn parse_role_name(value: &str) -> Option<Role> {
    match value {
        "ceo" => Some(Role::Ceo),
        "ceo_assistant" => Some(Role::CeoAssistant),
        "patient_manager" => Some(Role::PatientManager),
        "teamlead_interpreter" => Some(Role::TeamleadInterpreter),
        "interpreter" => Some(Role::Interpreter),
        "concierge" => Some(Role::Concierge),
        "billing" => Some(Role::Billing),
        "sales" => Some(Role::Sales),
        "it_admin" => Some(Role::ItAdmin),
        "patient" => Some(Role::Patient),
        _ => None,
    }
}

fn can_have_patient_chat(role: Role) -> bool {
    matches!(
        role,
        Role::Ceo
            | Role::PatientManager
            | Role::TeamleadInterpreter
            | Role::Interpreter
            | Role::Concierge
    )
}

fn can_access_chat_workspace(role: Role) -> bool {
    role == Role::Patient || role.can(Capability::ChatUse)
}

fn can_message_internal_staff(role: Role) -> bool {
    role.can(Capability::ChatUse)
}

/// Whether two staff roles may exchange messages. The technical admin talks
/// with the Patient Manager, Billing and the CEO only (RBAC matrix, column
/// «Комунікація», QA E-03 2026-10-11); every other chat role talks with
/// every other one.
pub(crate) fn staff_roles_may_chat(a: Role, b: Role) -> bool {
    const IT_ADMIN_PEERS: [Role; 3] = [Role::Ceo, Role::PatientManager, Role::Billing];
    if !can_message_internal_staff(a) || !can_message_internal_staff(b) {
        return false;
    }
    match (a, b) {
        (Role::ItAdmin, other) | (other, Role::ItAdmin) => IT_ADMIN_PEERS.contains(&other),
        _ => true,
    }
}

#[allow(clippy::result_large_err)]
fn ensure_chat_workspace_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if can_access_chat_workspace(auth.role) {
        return Ok(());
    }
    Err(err(
        StatusCode::FORBIDDEN,
        "Your role cannot access the chat workspace",
    ))
}

pub(crate) async fn load_active_peer(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<(String, Role)>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT role
           FROM users
           WHERE id = $1
             AND is_active = true"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, peer_id = %user_id, "load message peer");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate chat peer",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };
    let role_name = row.try_get::<String, _>("role").unwrap_or_default();
    let Some(role) = parse_role_name(&role_name) else {
        return Ok(None);
    };

    Ok(Some((role_name, role)))
}

async fn has_explicit_patient_deny(
    db: &sqlx::PgPool,
    staff_user_id: Uuid,
    staff_role: Role,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    crate::access::staff_user_denied_patient_view(db, staff_user_id, staff_role, patient_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, staff_user_id = %staff_user_id, patient_id = %patient_id, "check patient chat deny rule");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate chat permissions",
            )
        })
}

/// Whether a message belongs to a patient-scoped conversation
/// ([`ensure_message_peer_access_with_patient_scope`]): with a scope, only a
/// message tagged with one of its patients. An untagged message the
/// backfill could not attribute to one patient stays hidden there, so a
/// parent with access to one child never sees another child's history,
/// preview or file (security review F-017/F-020). Staff among themselves
/// (no scope) see their messages as before.
fn message_in_patient_scope(scope: Option<&[Uuid]>, message_patient: Option<Uuid>) -> bool {
    match scope {
        None => true,
        Some(allowed) => message_patient.is_some_and(|pid| allowed.contains(&pid)),
    }
}

#[allow(clippy::result_large_err)]
fn parse_header_patient_id(headers: &HeaderMap) -> Result<Option<Uuid>, axum::response::Response> {
    let Some(value) = headers.get("x-patient-id") else {
        return Ok(None);
    };
    let raw = value
        .to_str()
        .map(str::trim)
        .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid patient selection"))?;
    if raw.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(raw)
        .map(Some)
        .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid patient selection"))
}

struct SharedChatPatient {
    id: Uuid,
    name: String,
    patient_id: Option<String>,
}

fn shared_patients_json(patients: &[SharedChatPatient]) -> Value {
    Value::Array(
        patients
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "patient_id": p.patient_id,
                })
            })
            .collect(),
    )
}

async fn load_shared_active_patients_for_staff_and_portal(
    state: &AppState,
    staff_auth: &AuthUser,
    patient_user_id: Uuid,
) -> Result<Vec<SharedChatPatient>, axum::response::Response> {
    let today = crate::app_time::today();
    let rows = sqlx::query(
        r#"SELECT DISTINCT
                  p.id,
                  BTRIM(concat_ws(' ', p.first_name, p.last_name)) AS name,
                  p.patient_id AS patient_code
           FROM patient_assignments guardian
           JOIN patient_assignments staff
             ON staff.patient_id = guardian.patient_id
           JOIN patients p
             ON p.id = guardian.patient_id
           WHERE guardian.user_id = $1
             AND guardian.revoked_at IS NULL
             AND staff.user_id = $2
             AND staff.revoked_at IS NULL
             AND p.is_active = true
             AND p.lifecycle_status = 'active'
             AND NOT (
                 guardian.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND (p.birth_date + INTERVAL '18 years')::date <= $3
             )
           ORDER BY p.id"#,
    )
    .bind(patient_user_id)
    .bind(staff_auth.user_id)
    .bind(today)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, "check guardian chat assignment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate chat permissions",
        )
    })?;

    let mut accessible = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        if id.is_nil() {
            continue;
        }
        if super::patients::has_patient_access(state, staff_auth, id).await? {
            accessible.push(SharedChatPatient {
                id,
                name: row.try_get::<String, _>("name").unwrap_or_default(),
                patient_id: row
                    .try_get::<Option<String>, _>("patient_code")
                    .ok()
                    .flatten(),
            });
        }
    }
    Ok(accessible)
}

async fn resolve_shared_active_patient_for_staff_and_portal(
    state: &AppState,
    staff_auth: &AuthUser,
    patient_user_id: Uuid,
    explicit_patient_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let shared =
        load_shared_active_patients_for_staff_and_portal(state, staff_auth, patient_user_id)
            .await?;
    if shared.is_empty() {
        return Ok(None);
    }

    if let Some(requested) = explicit_patient_id.or(staff_auth.selected_patient_id) {
        if shared.iter().any(|patient| patient.id == requested) {
            return Ok(Some(requested));
        }
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot exchange messages for this patient",
        ));
    }

    if shared.len() == 1 {
        return Ok(Some(shared[0].id));
    }

    Err((
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": "patient_context_required",
            "message": "Select which patient this message belongs to"
        })),
    )
        .into_response())
}

async fn can_message_known_peer(
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
    peer_role: Role,
) -> Result<bool, axum::response::Response> {
    if peer_id == auth.user_id {
        return Ok(false);
    }

    if auth.role == Role::Patient && peer_role == Role::Patient {
        return Ok(false);
    }

    if auth.role == Role::Patient {
        if !can_have_patient_chat(peer_role) {
            return Ok(false);
        }
        let patient_id = resolve_self_patient_id(state, auth).await?;
        let assigned = has_active_patient_assignment(&state.db, patient_id, peer_id)
            .await
            .map_err(|error| {
                tracing::error!(%error, "check patient chat assignment");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate chat permissions",
                )
            })?;
        if !assigned {
            return Ok(false);
        }
        if peer_role != Role::Ceo
            && has_explicit_patient_deny(&state.db, peer_id, peer_role, patient_id).await?
        {
            return Ok(false);
        }
        // A cabinet staff closed keeps only the conversations they left
        // visible (owner decision 2026-11-30): no history, sending, files or
        // unread counts with anybody else.
        let gate = super::patient_portal_closure::gate_for(state, patient_id).await?;
        return Ok(gate.allows_id("chat", peer_id));
    }
    if peer_role == Role::Patient {
        if !can_have_patient_chat(auth.role) {
            return Ok(false);
        }
        return Ok(
            !load_shared_active_patients_for_staff_and_portal(state, auth, peer_id)
                .await?
                .is_empty(),
        );
    }

    Ok(staff_roles_may_chat(auth.role, peer_role))
}

async fn ensure_message_peer_access(
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
) -> Result<(), axum::response::Response> {
    let _ = ensure_message_peer_access_with_patient_scope(state, auth, peer_id).await?;
    Ok(())
}

/// Validates peer access and returns the allowed `patient_id` filter for
/// reading or marking messages with `peer_id`.
/// - `Role::Patient`: restricted to the portal user's active patient record.
/// - Staff talking to `Role::Patient`: restricted to patients currently shared
///   with that portal account (active assignment, active patient, no explicit
///   deny, and minor-age rule for `lead_guardian`).
/// - Staff talking to staff: `None` (unscoped).
async fn ensure_message_peer_access_with_patient_scope(
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
) -> Result<Option<Vec<Uuid>>, axum::response::Response> {
    let Some((_, peer_role)) = load_active_peer(state, peer_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Chat peer not found"));
    };

    if auth.role == Role::Patient {
        if !can_message_known_peer(state, auth, peer_id, peer_role).await? {
            return Err(err(
                StatusCode::FORBIDDEN,
                "You cannot exchange messages with this user",
            ));
        }
        let self_patient_id = resolve_self_patient_id(state, auth).await?;
        return Ok(Some(vec![self_patient_id]));
    }

    if peer_role == Role::Patient {
        if !can_have_patient_chat(auth.role) {
            return Err(err(
                StatusCode::FORBIDDEN,
                "You cannot exchange messages with this user",
            ));
        }
        let shared = load_shared_active_patients_for_staff_and_portal(state, auth, peer_id).await?;
        if shared.is_empty() {
            return Err(err(
                StatusCode::FORBIDDEN,
                "You cannot exchange messages with this user",
            ));
        }
        return Ok(Some(shared.into_iter().map(|patient| patient.id).collect()));
    }

    if !staff_roles_may_chat(auth.role, peer_role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot exchange messages with this user",
        ));
    }

    Ok(None)
}

/// Validates peer access for sending a new message or attachment, resolves the
/// associated `patient_id` (when either side is a portal user), and enforces
/// GDPR Art. 18 processing restrictions on that patient record.
pub(crate) async fn ensure_message_peer_write_access(
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
    explicit_patient_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let Some((_, peer_role)) = load_active_peer(state, peer_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Chat peer not found"));
    };
    if !can_message_known_peer(state, auth, peer_id, peer_role).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot exchange messages with this user",
        ));
    }
    let patient_id = if auth.role == Role::Patient {
        Some(resolve_self_patient_id(state, auth).await?)
    } else if peer_role == Role::Patient {
        resolve_shared_active_patient_for_staff_and_portal(
            state,
            auth,
            peer_id,
            explicit_patient_id,
        )
        .await?
    } else {
        None
    };
    if let Some(pid) = patient_id {
        super::patients::ensure_patient_processing_not_restricted(state, pid).await?;
    }
    Ok(patient_id)
}

async fn load_allowed_peer_rows(
    state: &AppState,
    auth: &AuthUser,
    search_pattern: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    if auth.role == Role::Patient {
        // The patient sees the name and role of the team: a staff e-mail
        // address is neither sent nor searched (global QA 2026-11-10).
        let patient_id = resolve_self_patient_id(state, auth).await?;
        let candidates = sqlx::query(
            r#"SELECT DISTINCT
                    u.id, u.name, ''::text AS email, u.role,
                    CASE WHEN u.role = 'ceo' THEN 0 ELSE 1 END AS role_sort
               FROM users u
               JOIN patient_assignments pa
                 ON pa.user_id = u.id
                AND pa.patient_id = $1
                AND pa.revoked_at IS NULL
               WHERE u.is_active = true
                 AND u.id <> $2
                 AND u.role <> 'patient'
                 AND u.role IN (
                    'ceo',
                    'patient_manager',
                    'teamlead_interpreter',
                    'interpreter',
                    'concierge'
                 )
                 AND ($3::text = '%%' OR u.name ILIKE $3)
                 -- A closed cabinet offers only the kept conversations.
                 AND portal_item_visible($1, 'chat', u.id::text)
               ORDER BY role_sort, u.name"#,
        )
        .bind(patient_id)
        .bind(auth.user_id)
        .bind(search_pattern)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %auth.user_id, "load patient chat peers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load allowed chat peers",
            )
        })?;
        let mut allowed = Vec::with_capacity(candidates.len());
        for row in candidates {
            let Ok(staff_id) = row.try_get::<Uuid, _>("id") else {
                continue;
            };
            let role_name = row.try_get::<String, _>("role").unwrap_or_default();
            let Some(staff_role) = parse_role_name(&role_name) else {
                continue;
            };
            if staff_role != Role::Ceo
                && has_explicit_patient_deny(&state.db, staff_id, staff_role, patient_id).await?
            {
                continue;
            }
            allowed.push(row);
        }
        return Ok(allowed);
    }

    // Internal peers are the staff roles holding chat.use (capability registry),
    // so the list follows the matrix instead of a hard-coded role set.
    let chat_roles: Vec<String> = gmed_domain::access::capabilities::STAFF_ROLES
        .iter()
        .copied()
        .filter(|role| staff_roles_may_chat(auth.role, *role))
        .filter_map(crate::access::role_db_name)
        .map(str::to_string)
        .collect();
    let mut rows = sqlx::query(
        r#"SELECT id, name, email, role
           FROM users
           WHERE is_active = true
             AND id <> $1
             AND role = ANY($3)
             AND ($2::text = '%%' OR name ILIKE $2 OR email ILIKE $2)
            ORDER BY role, name"#,
    )
    .bind(auth.user_id)
    .bind(search_pattern)
    .bind(&chat_roles)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %auth.user_id, "load internal chat peers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load allowed chat peers",
        )
    })?;
    rows.extend(load_callable_portal_rows(state, auth, search_pattern).await?);
    Ok(rows)
}

/// The portal logins a staff member may chat with (and so call): the
/// patients' logins of every active patient both are assigned to, minus
/// a guardian whose child came of age and a patient the staff member's view
/// rules deny; none for a role without patient chat. Rows carry
/// `patient_id, id, name, email, role`; `search_pattern` is an ILIKE
/// pattern on name or e-mail (`%%` for all). Shared by the chat's peer list
/// and the video call picker (`GET /video-calls/callable`).
pub(crate) async fn load_callable_portal_rows(
    state: &AppState,
    auth: &AuthUser,
    search_pattern: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    let mut rows = Vec::new();
    if can_have_patient_chat(auth.role) {
        let today = crate::app_time::today();
        let view_scope = super::patients::load_patient_view_rule_scope(state, auth).await?;
        let patient_rows = sqlx::query(
            r#"SELECT p.id AS patient_id, u.id, u.name, u.email, u.role
               FROM patient_assignments pa_staff
               JOIN patient_assignments pa_patient
                 ON pa_patient.patient_id = pa_staff.patient_id
                AND pa_patient.revoked_at IS NULL
               JOIN patients p
                 ON p.id = pa_patient.patient_id
               JOIN users u
                 ON u.id = pa_patient.user_id
               WHERE pa_staff.user_id = $1
                 AND pa_staff.revoked_at IS NULL
                 AND p.is_active = true
                 AND p.lifecycle_status = 'active'
                 AND NOT (
                     pa_patient.source = 'lead_guardian'
                     AND p.birth_date IS NOT NULL
                     AND (p.birth_date + INTERVAL '18 years')::date <= $3
                 )
                 AND u.is_active = true
                 AND u.role = 'patient'
                 AND u.id <> $1
                 AND ($2::text = '%%' OR u.name ILIKE $2 OR u.email ILIKE $2)
               ORDER BY u.name, p.id"#,
        )
        .bind(auth.user_id)
        .bind(search_pattern)
        .bind(today)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %auth.user_id, "load patient chat peers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load allowed chat peers",
            )
        })?;

        let mut seen_portal_users = std::collections::HashSet::new();
        for row in patient_rows {
            let Ok(pid) = row.try_get::<Uuid, _>("patient_id") else {
                continue;
            };
            if auth.role != Role::Ceo && view_scope.decision(pid) == Some(false) {
                continue;
            }
            let Ok(uid) = row.try_get::<Uuid, _>("id") else {
                continue;
            };
            if seen_portal_users.insert(uid) {
                rows.push(row);
            }
        }
    }
    Ok(rows)
}

/// `shared_patients` of the chat's peer list for the portal login
/// `portal_user_id`: the active patients `staff_auth` shares with it and may
/// open (`[{ id, name, patient_id }]`).
pub(crate) async fn shared_patients_of_portal(
    state: &AppState,
    staff_auth: &AuthUser,
    portal_user_id: Uuid,
) -> Result<Vec<Value>, axum::response::Response> {
    let shared =
        load_shared_active_patients_for_staff_and_portal(state, staff_auth, portal_user_id).await?;
    Ok(match shared_patients_json(&shared) {
        Value::Array(items) => items,
        _ => Vec::new(),
    })
}

fn rows_to_peer_json(rows: Vec<sqlx::postgres::PgRow>) -> Vec<serde_json::Value> {
    let mut seen = std::collections::HashSet::new();
    let mut peers = Vec::new();

    for row in rows {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        if id.is_nil() || !seen.insert(id) {
            continue;
        }
        peers.push(serde_json::json!({
            "id": id,
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "email": row.try_get::<String, _>("email").unwrap_or_default(),
            "role": row.try_get::<String, _>("role").unwrap_or_default(),
            "is_active": true,
        }));
    }

    peers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_base64_fields_require_the_exact_decoded_size() {
        let exact_nonce = BASE64.encode([0_u8; E2E_NONCE_SIZE]);
        let short_nonce = BASE64.encode([0_u8; E2E_NONCE_SIZE - 1]);
        let oversized_nonce = BASE64.encode([0_u8; E2E_NONCE_SIZE + 1]);

        assert!(
            decode_fixed_base64_message_field(&exact_nonce, "Invalid e2e_nonce", E2E_NONCE_SIZE,)
                .is_ok()
        );
        assert!(
            decode_fixed_base64_message_field(&short_nonce, "Invalid e2e_nonce", E2E_NONCE_SIZE,)
                .is_err()
        );
        assert!(
            decode_fixed_base64_message_field(
                &oversized_nonce,
                "Invalid e2e_nonce",
                E2E_NONCE_SIZE,
            )
            .is_err()
        );
    }

    #[test]
    fn message_key_fingerprints_are_canonical_sha256_hex() {
        assert!(is_valid_message_key_fingerprint(&"a".repeat(64)));
        assert!(is_valid_message_key_fingerprint(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
        assert!(!is_valid_message_key_fingerprint(&"A".repeat(64)));
        assert!(!is_valid_message_key_fingerprint(&"a".repeat(63)));
        assert!(!is_valid_message_key_fingerprint(&"g".repeat(64)));
    }

    #[test]
    fn it_admin_chats_with_patient_manager_billing_and_ceo_only() {
        for peer in [Role::Ceo, Role::PatientManager, Role::Billing] {
            assert!(staff_roles_may_chat(Role::ItAdmin, peer), "{peer:?}");
            assert!(staff_roles_may_chat(peer, Role::ItAdmin), "{peer:?}");
        }
        for peer in [
            Role::CeoAssistant,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Concierge,
            Role::Sales,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(!staff_roles_may_chat(Role::ItAdmin, peer), "{peer:?}");
            assert!(!staff_roles_may_chat(peer, Role::ItAdmin), "{peer:?}");
        }
        assert!(staff_roles_may_chat(Role::Sales, Role::Interpreter));
        assert!(!can_have_patient_chat(Role::ItAdmin));
    }

    #[test]
    fn encrypted_attachment_mime_is_derived_from_allowlisted_extension() {
        assert_eq!(
            e2e_attachment_mime_type("patient-note.PDF"),
            Some("application/pdf")
        );
        assert_eq!(e2e_attachment_mime_type("scan.jpeg"), Some("image/jpeg"));
        assert_eq!(e2e_attachment_mime_type("payload.html"), None);
        assert_eq!(e2e_attachment_mime_type("no-extension"), None);
    }
}
