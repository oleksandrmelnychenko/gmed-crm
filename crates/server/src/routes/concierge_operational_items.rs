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
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::{
    access, audit,
    auth::middleware::AuthUser,
    file_scan::{FileScanOutcome, scan_upload_bytes},
    file_sniff::validate_upload_magic_bytes,
    routes::documents::{read_document_storage_bytes, remove_document_blob, store_document_blob},
    state::AppState,
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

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

use acl::*;
use attachments::*;
use comments_checklist::*;
use crud::*;
use lifecycle::*;
use listing::*;
use models::*;
use notifications::*;
use service_sync::*;

#[allow(unused_imports)]
pub(crate) use acl::{
    TaskScope, can_manage_operational_role, can_mutate_operational_item,
    is_allowed_status_transition,
};
#[allow(unused_imports)]
pub(crate) use lifecycle::update_item_status;
#[allow(unused_imports)]
pub(crate) use models::UpdateItemStatusRequest;
pub use notifications::{
    run_concierge_task_reminder_scheduler_once, spawn_concierge_task_reminder_scheduler,
};

pub fn router() -> Router<AppState> {
    let attachment_routes = Router::new()
        .route(
            "/concierge-operational-items/{item_id}/attachments",
            get(list_attachments).post(upload_attachment),
        )
        .route(
            "/concierge-operational-items/{item_id}/attachments/{attachment_id}/download",
            get(download_attachment),
        )
        .route(
            "/concierge-operational-items/{item_id}/attachments/{attachment_id}",
            axum::routing::delete(delete_attachment),
        )
        .layer(DefaultBodyLimit::max(
            MAX_OPERATIONAL_ATTACHMENT_SIZE + 1024 * 1024,
        ));

    Router::new()
        .merge(attachment_routes)
        .route(
            "/concierge-operational-attachments",
            get(list_all_attachments),
        )
        .route(
            "/concierge-operational-items",
            get(list_items).post(create_item),
        )
        .route(
            "/concierge-operational-items/assignees",
            get(list_assignees),
        )
        .route(
            "/concierge-operational-items/{item_id}/update",
            post(update_item),
        )
        .route(
            "/concierge-operational-items/{item_id}/status",
            post(update_item_status),
        )
        .route(
            "/concierge-operational-items/{item_id}/close-children",
            post(close_children),
        )
        .route(
            "/concierge-operational-items/{item_id}/archive",
            post(archive_item),
        )
        .route(
            "/concierge-operational-items/{item_id}/restore",
            post(restore_item),
        )
        .route(
            "/concierge-operational-items/{item_id}/delete",
            post(delete_item),
        )
        .route(
            "/concierge-operational-items/{item_id}",
            get(get_item_detail).delete(delete_item),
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
