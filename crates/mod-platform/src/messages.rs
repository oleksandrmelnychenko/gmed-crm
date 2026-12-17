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

use gmed_doc_engine::app_time;
use gmed_doc_engine::content_disposition;
use gmed_doc_engine::file_scan::{FileScanOutcome, scan_upload_bytes};
use gmed_doc_engine::file_sniff::{self, validate_upload_magic_bytes};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_mod_finance_ops::patient_portal_closure::{self, PortalGate};
use gmed_ops_core::access::{self, has_active_patient_assignment};
use gmed_ops_core::rate_limit;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::{
    AuthUser, authenticate_websocket, release_workspace_allows_path, revalidate_auth_user,
    websocket_policy_allows,
};
use gmed_server_core::realtime;
use gmed_server_core::state::AppState;
use gmed_server_core::websocket::{
    MAX_WS_FRAME_BYTES, MAX_WS_MESSAGE_BYTES, PONG_TIMEOUT, is_allowed_ws_origin,
    send_before_expiry,
};
use gmed_shared::crypto;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum E2eAesDecryptError {
    InvalidKey,
    InvalidNonce,
    DecryptFailed,
}

pub trait MessagesDeps: Clone + Send + Sync + 'static {
    type PatientViewRuleScope: Send + Sync;

    fn coded_err(&self, status: StatusCode, code: &str, message: &str) -> axum::response::Response;

    fn decrypt_aes256_gcm(
        &self,
        key: &[u8],
        nonce: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, E2eAesDecryptError>;

    fn set_chat_attachment_storage_bytes(&self, bytes: f64);

    fn record_chat_message_accepted(&self, kind: &'static str, e2e: &'static str);

    fn increment_chat_lifecycle_purged(&self, count: u64);

    fn set_chat_purge_lag_seconds(&self, seconds: f64);

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn ensure_patient_processing_not_restricted(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<
        Output = Result<Self::PatientViewRuleScope, axum::response::Response>,
    > + Send;

    fn patient_view_rule_decision(
        &self,
        scope: &Self::PatientViewRuleScope,
        patient_id: Uuid,
    ) -> Option<bool>;

    fn is_lead_only_login(
        &self,
        db: &gmed_db::DbPool,
        user_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, sqlx::Error>> + Send;

    fn require_subscription_or_pause(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn gate_for_request(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<PortalGate, axum::response::Response>> + Send;
}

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

pub use attachments::{check_chat_attachment_quota, scan_chat_attachment};
use attachments::{download_file, upload_file};
use conversations::*;
use e2e_conversion::*;
use e2e_keys::*;
pub use maintenance::MAX_FILE_SIZE as CHAT_ATTACHMENT_MAX_BYTES;
use maintenance::*;
use peer_access::*;
use read_status::*;
use ws_realtime::*;

#[allow(unused_imports)]
pub use maintenance::{
    CHAT_UPLOAD_DIR, message_attachment_aad, message_body_aad,
    migrate_legacy_chat_attachments_batch, purge_expired_messages_batch_with_deps,
    reconcile_orphan_chat_attachments_batch_with_deps,
};
#[allow(unused_imports)]
pub use peer_access::{
    ensure_message_peer_write_access_with_deps, load_active_peer,
    load_callable_portal_rows_with_deps, shared_patients_of_portal_with_deps, staff_roles_may_chat,
};

pub fn public_router_with_deps<D: MessagesDeps>(deps: D) -> Router<AppState> {
    Router::new().route(
        "/messages/ws",
        get(move |ws, state, headers, peer| messages_ws(ws, state, headers, peer, deps.clone())),
    )
}

pub fn router_with_deps<D: MessagesDeps>(deps: D) -> Router<AppState> {
    let d_upload = deps.clone();
    let d_conv_att = deps.clone();
    let d_peer_key = deps.clone();
    let d_conv_msg = deps.clone();
    let d_peers = deps.clone();
    let d_convs = deps.clone();
    let d_read_all = deps.clone();
    let d_get_conv = deps.clone();
    let d_send = deps.clone();
    let d_del = deps.clone();
    let d_read = deps.clone();
    let d_unread = deps.clone();
    let d_dl = deps;

    let upload_routes = Router::new()
        .route(
            "/messages/{user_id}/upload",
            post(move |state, auth, path, headers, multipart| {
                upload_file(state, auth, path, headers, multipart, d_upload.clone())
            }),
        )
        .route(
            "/messages/{message_id}/convert-attachment-from-e2e",
            post(move |state, auth, path, multipart| {
                convert_attachment_from_e2e(state, auth, path, multipart, d_conv_att.clone())
            }),
        )
        .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024));

    Router::new()
        .merge(upload_routes)
        .route(
            "/messages/e2e-key",
            get(get_my_e2e_key).post(upsert_my_e2e_key),
        )
        .route(
            "/messages/e2e-key/{user_id}",
            get(move |state, auth, path, query| {
                get_peer_e2e_key(state, auth, path, query, d_peer_key.clone())
            }),
        )
        .route(
            "/messages/{message_id}/convert-from-e2e",
            post(move |state, auth, path, body| {
                convert_message_from_e2e(state, auth, path, body, d_conv_msg.clone())
            }),
        )
        .route(
            "/messages/allowed-peers",
            get(move |state, auth, query| list_allowed_peers(state, auth, query, d_peers.clone())),
        )
        .route(
            "/messages/conversations",
            get(move |state, auth| list_conversations(state, auth, d_convs.clone())),
        )
        .route(
            "/messages/read-all",
            post(move |state, auth| mark_all_conversations_read(state, auth, d_read_all.clone())),
        )
        .route(
            "/messages/{user_id}",
            get(move |state, auth, path, query| {
                get_conversation(state, auth, path, query, d_get_conv.clone())
            })
            .post(move |state, auth, path, headers, body| {
                send_message(state, auth, path, headers, body, d_send.clone())
            }),
        )
        .route(
            "/messages/{user_id}/{message_id}",
            axum::routing::delete(move |state, auth, path| {
                delete_message(state, auth, path, d_del.clone())
            }),
        )
        .route(
            "/messages/{user_id}/read",
            post(move |state, auth, path| {
                mark_conversation_read(state, auth, path, d_read.clone())
            }),
        )
        .route(
            "/messages/unread-total",
            get(move |state, auth| unread_total(state, auth, d_unread.clone())),
        )
        .route(
            "/messages/file/{file_key}",
            get(move |auth, path, state| download_file(auth, path, state, d_dl.clone())),
        )
}
