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

mod attachments;
mod conversations;
mod e2e_conversion;
mod e2e_keys;
mod maintenance;
mod peer_access;
mod read_status;
#[cfg(test)]
mod tests;
mod ws_realtime;

use attachments::*;
use conversations::*;
use e2e_conversion::*;
use e2e_keys::*;
use maintenance::*;
use peer_access::*;
use read_status::*;
use ws_realtime::*;

#[allow(unused_imports)]
pub(crate) use maintenance::message_attachment_aad;
pub use maintenance::{
    CHAT_UPLOAD_DIR, message_body_aad, migrate_legacy_chat_attachments_batch,
    purge_expired_messages_batch, reconcile_orphan_chat_attachments_batch,
};
#[allow(unused_imports)]
pub(crate) use peer_access::staff_roles_may_chat;
pub(crate) use peer_access::{
    ensure_message_peer_write_access, load_active_peer, load_callable_portal_rows,
    shared_patients_of_portal,
};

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
