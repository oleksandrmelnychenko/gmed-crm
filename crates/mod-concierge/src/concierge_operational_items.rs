use std::collections::HashSet;
use std::io::Cursor;

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use gmed_doc_engine::{
    content_disposition, email_address,
    file_scan::{FileScanOutcome, scan_upload_bytes as scan_upload_bytes_with_env},
    file_sniff::{self, validate_upload_magic_bytes},
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::{audit, auth::middleware::AuthUser, config, realtime, state::AppState};
use gmed_shared::crypto;

async fn scan_upload_bytes(
    original_filename: Option<&str>,
    bytes: &[u8],
) -> Result<FileScanOutcome, String> {
    scan_upload_bytes_with_env(
        original_filename,
        bytes,
        config::is_production_env_from_process(),
    )
    .await
}

mod acl;
mod attachments;
mod comments_checklist;
mod crud;
mod lifecycle;
mod listing;
mod models;
mod notifications;
mod service_sync;
#[cfg(test)]
mod tests;
mod work_log;

use acl::*;
use attachments::*;
use comments_checklist::*;
use crud::*;
use lifecycle::*;
use listing::*;
use models::*;
use notifications::*;
use service_sync::*;
use work_log::*;

#[allow(unused_imports)]
pub use acl::{
    TaskScope, can_manage_operational_role, can_mutate_operational_item,
    is_allowed_status_transition,
};
#[allow(unused_imports)]
pub use lifecycle::update_item_status_with_deps;
#[allow(unused_imports)]
pub use models::UpdateItemStatusRequest;
pub use notifications::{
    run_concierge_task_reminder_scheduler_once, spawn_concierge_task_reminder_scheduler,
};

pub trait ConciergeOperationalItemsDeps: Clone + Send + Sync + 'static {
    type PatientViewRules: crate::PatientViewRuleLookup;

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Self::PatientViewRules, axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn cancel_slot_of_cancelled_service_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        service_id: Uuid,
        cancelled_by: Uuid,
    ) -> impl std::future::Future<
        Output = Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response>,
    > + Send;

    fn publish_cancelled_service_slot(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        slot: Option<(Uuid, Option<Uuid>)>,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send;

    fn store_document_blob(
        &self,
        data: &[u8],
        original_filename: &str,
    ) -> impl std::future::Future<Output = Result<(i64, String, String), axum::response::Response>> + Send;

    fn remove_document_blob(
        &self,
        storage_key: &str,
    ) -> impl std::future::Future<Output = ()> + Send;
}

pub fn router_with_deps<D: ConciergeOperationalItemsDeps>(deps: D) -> Router<AppState> {
    let d_upload = deps.clone();
    let d_download = deps.clone();
    let d_del_att = deps.clone();
    let d_all_att = deps.clone();
    let d_list = deps.clone();
    let d_create = deps.clone();
    let d_update = deps.clone();
    let d_status = deps.clone();
    let d_close_children = deps.clone();
    let d_archive = deps.clone();
    let d_restore = deps.clone();
    let d_work_log = deps.clone();
    let d_detail = deps;

    let attachment_routes = Router::new()
        .route(
            "/concierge-operational-items/{item_id}/attachments",
            get(list_attachments).post(move |state, auth, path, multipart| {
                upload_attachment(state, auth, path, multipart, d_upload.clone())
            }),
        )
        .route(
            "/concierge-operational-items/{item_id}/attachments/{attachment_id}/download",
            get(move |state, auth, path| {
                download_attachment(state, auth, path, d_download.clone())
            }),
        )
        .route(
            "/concierge-operational-items/{item_id}/attachments/{attachment_id}",
            axum::routing::delete(move |state, auth, path| {
                delete_attachment(state, auth, path, d_del_att.clone())
            }),
        )
        .layer(DefaultBodyLimit::max(
            MAX_OPERATIONAL_ATTACHMENT_SIZE + 1024 * 1024,
        ));

    Router::new()
        .merge(attachment_routes)
        .route(
            "/concierge-operational-attachments",
            get(move |state, auth, query| {
                list_all_attachments(state, auth, query, d_all_att.clone())
            }),
        )
        .route(
            "/concierge-operational-items",
            get(move |state, auth, query| list_items(state, auth, query, d_list.clone()))
                .post(move |state, auth, body| create_item(state, auth, body, d_create.clone())),
        )
        .route("/concierge-operational-items/places", get(list_ride_places))
        .route(
            "/concierge-operational-items/assignees",
            get(list_assignees),
        )
        .route(
            "/concierge-operational-items/{item_id}/update",
            post(move |state, auth, path, body| {
                update_item(state, auth, path, body, d_update.clone())
            }),
        )
        .route(
            "/concierge-operational-items/{item_id}/status",
            post(move |state, auth, path, body| {
                update_item_status_with_deps(state, auth, path, body, d_status.clone())
            }),
        )
        .route(
            "/concierge-operational-items/{item_id}/close-children",
            post(move |state, auth, path, body| {
                close_children(state, auth, path, body, d_close_children.clone())
            }),
        )
        .route(
            "/concierge-operational-items/{item_id}/archive",
            post(move |state, auth, path| archive_item(state, auth, path, d_archive.clone())),
        )
        .route(
            "/concierge-operational-items/{item_id}/restore",
            post(move |state, auth, path| restore_item(state, auth, path, d_restore.clone())),
        )
        .route(
            "/concierge-operational-items/{item_id}/work-log",
            post(move |state, auth, path, body| {
                update_work_log(state, auth, path, d_work_log.clone(), body)
            }),
        )
        .route(
            "/concierge-operational-items/{item_id}/delete",
            post(delete_item),
        )
        .route(
            "/concierge-operational-items/{item_id}",
            get(move |state, auth, path| get_item_detail(state, auth, path, d_detail.clone()))
                .delete(delete_item),
        )
        .route(
            "/concierge-operational-items/{item_id}/comments",
            post(add_comment),
        )
        .route(
            "/concierge-operational-items/{item_id}/comments/{comment_id}/update",
            post(update_comment),
        )
        .route(
            "/concierge-operational-items/{item_id}/comments/{comment_id}/delete",
            post(delete_comment),
        )
        .route(
            "/concierge-operational-items/{item_id}/checklist",
            post(add_checklist_item),
        )
        .route(
            "/concierge-operational-items/{item_id}/checklist/{checklist_id}/update",
            post(update_checklist_item),
        )
        .route(
            "/concierge-operational-items/{item_id}/checklist/{checklist_id}/delete",
            post(delete_checklist_item),
        )
        .route(
            "/concierge-operational-items/{item_id}/checklist/{checklist_id}/toggle",
            post(toggle_checklist_item),
        )
}
