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

const MAX_OPERATIONAL_ATTACHMENT_SIZE: usize = 20 * 1024 * 1024;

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

#[derive(Deserialize)]
struct ListItemsQuery {
    status: Option<String>,
    kind: Option<String>,
    assigned_to: Option<Uuid>,
    audience: Option<String>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    project_id: Option<Uuid>,
    archive: Option<String>,
}

#[derive(Deserialize)]
struct ListAttachmentFilesQuery {
    q: Option<String>,
    kind: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateItemRequest {
    request_id: Uuid,
    parent_task_id: Option<Uuid>,
    kind: String,
    title: String,
    note: Option<String>,
    assigned_to: Option<Uuid>,
    concierge_service_id: Option<Uuid>,
    due_at: Option<String>,
    starts_at: Option<String>,
    ends_at: Option<String>,
    location: Option<String>,
    priority: Option<String>,
    reminder_at: Option<String>,
    task_audience: Option<String>,
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    project_id: Option<Uuid>,
    external_assignee_type: Option<String>,
    external_assignee_name: Option<String>,
    external_assignee_phone: Option<String>,
    external_assignee_email: Option<String>,
    #[serde(default)]
    order_id: Option<Uuid>,
    #[serde(default)]
    lead_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateItemRequest {
    expected_updated_at: String,
    kind: String,
    title: String,
    note: Option<String>,
    assigned_to: Option<Uuid>,
    concierge_service_id: Option<Uuid>,
    due_at: Option<String>,
    starts_at: Option<String>,
    ends_at: Option<String>,
    location: Option<String>,
    priority: String,
    status: String,
    reminder_at: Option<String>,
    task_audience: Option<String>,
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    project_id: Option<Uuid>,
    external_assignee_type: Option<String>,
    external_assignee_name: Option<String>,
    external_assignee_phone: Option<String>,
    external_assignee_email: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateItemStatusRequest {
    expected_updated_at: String,
    status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseChildrenRequest {
    /// `completed` or `cancelled`: the status the parent is closed with.
    status: String,
}

#[derive(Clone, Copy)]
struct PendingNotification {
    id: Uuid,
    user_id: Uuid,
}

struct TaskMutationContext {
    assigned_to: Uuid,
    assigned_by: Uuid,
    title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddCommentRequest {
    request_id: Uuid,
    body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateCommentRequest {
    request_id: Uuid,
    body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChildDeleteRequest {
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddChecklistItemRequest {
    request_id: Uuid,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateChecklistItemRequest {
    request_id: Uuid,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToggleChecklistItemRequest {
    request_id: Uuid,
    completed: bool,
}

struct ValidatedItemFields {
    kind: String,
    title: String,
    note: Option<String>,
    concierge_service_id: Option<Uuid>,
    due_at: Option<DateTime<Utc>>,
    starts_at: Option<DateTime<Utc>>,
    ends_at: Option<DateTime<Utc>>,
    location: Option<String>,
    priority: String,
    reminder_at: Option<DateTime<Utc>>,
    task_audience: String,
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    project_id: Option<Uuid>,
    external_assignee_type: Option<String>,
    external_assignee_name: Option<String>,
    external_assignee_phone: Option<String>,
    external_assignee_email: Option<String>,
}

const OPERATIONAL_ITEM_RESPONSE_QUERY: &str = r#"SELECT t.id, t.title, t.description AS operational_note, t.assigned_to, t.assigned_by,
          CASE
              WHEN cs.assigned_concierge_id = t.assigned_to
               AND (cs.provider_id IS NULL OR linked_provider.provider_type = 'non_medical')
               AND (cs.appointment_id IS NULL OR linked_appointment.appointment_type = 'non_medical')
              THEN t.concierge_service_id
              ELSE NULL
          END AS concierge_service_id,
          t.task_kind, t.due_date, t.starts_at, t.ends_at, t.parent_task_id,
          (SELECT COUNT(*) FROM tasks child WHERE child.parent_task_id = t.id AND child.deleted_at IS NULL) AS child_count,
          (SELECT COUNT(*) FROM tasks child WHERE child.parent_task_id = t.id AND child.deleted_at IS NULL AND child.status = 'completed') AS child_completed_count,
          (SELECT COUNT(*) FROM tasks child WHERE child.parent_task_id = t.id AND child.deleted_at IS NULL AND child.status NOT IN ('completed', 'cancelled')) AS child_open_count,
          -- A ride shows its pickup place, not the partner office the booking
          -- copied into the address (QA final-A F1 2026-11-13); a place staff
          -- typed into the task stays.
          CASE
              WHEN cs.service_kind IN ('transfer', 'chauffeur')
               AND NULLIF(BTRIM(cs.details->>'pickup_place'), '') IS NOT NULL
               AND (NULLIF(BTRIM(t.location), '') IS NULL
                    OR t.location IS NOT DISTINCT FROM cs.service_address)
              THEN BTRIM(cs.details->>'pickup_place')
              ELSE t.location
          END AS location,
          t.priority, t.status, t.reminder_at, t.reminder_sent_at,
          t.completed_at, t.archived_at, t.archived_by, archiver.name AS archived_by_name,
          t.created_at, t.updated_at, t.task_audience, t.patient_id, t.provider_id,
          t.project_id, project.name AS project_name,
          t.order_id, linked_order.order_number AS order_number,
          t.lead_id, NULLIF(BTRIM(CONCAT_WS(' ', linked_lead.first_name, linked_lead.last_name)), '') AS lead_name,
          checklist_link.id AS workflow_checklist_item_id,
          checklist_link.scope_type AS workflow_checklist_scope_type,
          checklist_link.scope_id AS workflow_checklist_scope_id,
          -- Reopening this task would revive checklist work of a cancelled or
          -- completed order: the server refuses it, the work center hides it.
          EXISTS (
              SELECT 1
              FROM workflow_checklist_items closed_item
              LEFT JOIN orders closed_order ON closed_order.id = closed_item.order_id
              WHERE closed_item.linked_task_id = t.id
                AND closed_item.is_completed
                AND (closed_item.not_required_reason = 'order_cancelled'
                     OR closed_order.status IN ('cancelled', 'completed'))
          ) AS order_checklist_closed,
          t.external_assignee_type, t.external_assignee_name,
          t.external_assignee_phone, t.external_assignee_email,
          (SELECT COUNT(*) FROM concierge_operational_task_checklist_items ci WHERE ci.task_id = t.id AND ci.deleted_at IS NULL) AS checklist_total,
          (SELECT COUNT(*) FROM concierge_operational_task_checklist_items ci WHERE ci.task_id = t.id AND ci.deleted_at IS NULL AND ci.is_completed) AS checklist_completed,
          (SELECT COUNT(*) FROM concierge_operational_task_comments cc WHERE cc.task_id = t.id AND cc.deleted_at IS NULL) AS comment_count,
          (SELECT COUNT(*) FROM concierge_operational_task_attachments attachment WHERE attachment.task_id = t.id AND attachment.deleted_at IS NULL) AS attachment_count,
          assignee.name AS assigned_to_name, assignee.is_active AS assigned_to_active, assigner.name AS assigned_by_name,
          assigner.role AS assigned_by_role,
          (COALESCE(cs.billing_status, t.billing_status) IN ('billed', 'settled')
           AND (t.concierge_service_id IS NOT NULL OR t.service_status IS NOT NULL)) AS service_billing_locked,
          NULLIF(BTRIM(CONCAT_WS(' ', patient.first_name, patient.last_name)), '') AS patient_name,
          patient.birth_date AS patient_birth_date,
          task_provider.name AS provider_name, task_provider.phone AS provider_phone,
          task_provider.email AS provider_email,
          t.patient_id IS NOT NULL AS has_patient,
          viewer_scope.project_access, viewer_scope.patient_access
   FROM tasks t
   JOIN users assignee ON assignee.id = t.assigned_to
   JOIN users assigner ON assigner.id = t.assigned_by
   LEFT JOIN users archiver ON archiver.id = t.archived_by
   LEFT JOIN concierge_services cs ON cs.id = t.concierge_service_id
   LEFT JOIN providers linked_provider ON linked_provider.id = cs.provider_id
   LEFT JOIN appointments linked_appointment ON linked_appointment.id = cs.appointment_id
   LEFT JOIN patients patient ON patient.id = t.patient_id
   LEFT JOIN providers task_provider ON task_provider.id = t.provider_id
   LEFT JOIN crm_projects project ON project.id = t.project_id
   LEFT JOIN orders linked_order ON linked_order.id = t.order_id
   LEFT JOIN leads linked_lead ON linked_lead.id = t.lead_id
   LEFT JOIN LATERAL (
       SELECT link.id, link.scope_type, link.scope_id
       FROM workflow_checklist_items link
       WHERE link.linked_task_id = t.id
       ORDER BY link.created_at
       LIMIT 1
   ) checklist_link ON true
   CROSS JOIN LATERAL (
       SELECT
           EXISTS (
               SELECT 1
               FROM crm_projects visible_project
               WHERE visible_project.id = t.project_id
                 AND visible_project.archived_at IS NULL
                 AND (
                     CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                     OR EXISTS (
                         SELECT 1 FROM crm_project_members visible_member
                         WHERE visible_member.project_id = visible_project.id
                           AND visible_member.user_id = $2
                     )) END
                 )
           ) AS project_access,
           EXISTS (
               SELECT 1
               FROM patient_assignments visible_assignment
               WHERE visible_assignment.patient_id = t.patient_id
                 AND visible_assignment.user_id = $2
                 AND visible_assignment.revoked_at IS NULL
           ) AS patient_access
   ) viewer_scope
   WHERE t.id = $1
     AND t.task_scope IN ('general', 'concierge_operational')
     AND t.deleted_at IS NULL
     -- A task made from a doctor's recommendation carries its title: only the
     -- patient manager and the CEO side read it (owner 2026-11-28).
     AND (t.source_recommendation_id IS NULL
          OR (SELECT role FROM users WHERE id = $2) IN ('ceo', 'ceo_assistant', 'patient_manager'))"#;

const COMMENT_RESPONSE_QUERY: &str = r#"SELECT comment.id, comment.body, comment.created_by,
          author.name AS created_by_name, comment.created_at, comment.updated_at, comment.edited_at
   FROM concierge_operational_task_comments comment
   JOIN users author ON author.id = comment.created_by
   WHERE comment.id = $1 AND comment.deleted_at IS NULL"#;

const CHECKLIST_ITEM_RESPONSE_QUERY: &str = r#"SELECT item.id, item.label, item.position, item.is_completed,
          item.completed_by, item.completed_at, item.created_by,
          creator.name AS created_by_name,
          completer.name AS completed_by_name,
          item.created_at, item.updated_at
   FROM concierge_operational_task_checklist_items item
   JOIN users creator ON creator.id = item.created_by
   LEFT JOIN users completer ON completer.id = item.completed_by
   WHERE item.id = $1 AND item.deleted_at IS NULL"#;

async fn list_items(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListItemsQuery>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if auth.role == Role::Concierge
        && let Some(project_id) = query.project_id
        && !super::projects::has_project_access(&state, &auth, project_id).await
    {
        return err(StatusCode::FORBIDDEN, "Project not accessible");
    }
    if let Some(status) = query.status.as_deref()
        && !is_valid_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    if let Some(kind) = query.kind.as_deref()
        && !is_valid_kind(kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid kind");
    }
    if let Some(audience) = query.audience.as_deref()
        && !is_valid_audience(audience)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid audience");
    }
    let archive = query.archive.as_deref().unwrap_or("active");
    if !matches!(archive, "active" | "archived" | "all") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid archive filter");
    }

    let assignee_filter = query.assigned_to;
    let Some(actor_role) = operational_role_name(auth.role) else {
        return err(StatusCode::FORBIDDEN, "Forbidden");
    };
    let visibility = match TaskPatientVisibility::load(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let rows = match sqlx::query(
        r#"SELECT t.id, t.title, t.description AS operational_note, t.assigned_to, t.assigned_by,
                  CASE
                      WHEN cs.assigned_concierge_id = t.assigned_to
                       AND (cs.provider_id IS NULL OR linked_provider.provider_type = 'non_medical')
                       AND (cs.appointment_id IS NULL OR linked_appointment.appointment_type = 'non_medical')
                      THEN t.concierge_service_id
                      ELSE NULL
                  END AS concierge_service_id,
                  t.task_kind, t.due_date, t.starts_at, t.ends_at, t.parent_task_id,
                  (SELECT COUNT(*) FROM tasks child WHERE child.parent_task_id = t.id AND child.deleted_at IS NULL) AS child_count,
                  (SELECT COUNT(*) FROM tasks child WHERE child.parent_task_id = t.id AND child.deleted_at IS NULL AND child.status = 'completed') AS child_completed_count,
                  (SELECT COUNT(*) FROM tasks child WHERE child.parent_task_id = t.id AND child.deleted_at IS NULL AND child.status NOT IN ('completed', 'cancelled')) AS child_open_count,
                  -- A ride shows its pickup place, not the partner office the booking
                  -- copied into the address (QA final-A F1 2026-11-13); a place staff
                  -- typed into the task stays.
                  CASE
                      WHEN cs.service_kind IN ('transfer', 'chauffeur')
                       AND NULLIF(BTRIM(cs.details->>'pickup_place'), '') IS NOT NULL
                       AND (NULLIF(BTRIM(t.location), '') IS NULL
                            OR t.location IS NOT DISTINCT FROM cs.service_address)
                      THEN BTRIM(cs.details->>'pickup_place')
                      ELSE t.location
                  END AS location,
                  t.priority, t.status, t.reminder_at, t.reminder_sent_at,
                  t.completed_at, t.archived_at, t.archived_by, archiver.name AS archived_by_name,
                  t.created_at, t.updated_at, t.task_audience, t.patient_id, t.provider_id,
                  t.project_id, project.name AS project_name,
                  t.order_id, linked_order.order_number AS order_number,
                  t.lead_id, NULLIF(BTRIM(CONCAT_WS(' ', linked_lead.first_name, linked_lead.last_name)), '') AS lead_name,
                  checklist_link.id AS workflow_checklist_item_id,
                  checklist_link.scope_type AS workflow_checklist_scope_type,
                  checklist_link.scope_id AS workflow_checklist_scope_id,
                  -- Reopening this task would revive checklist work of a cancelled or
                  -- completed order: the server refuses it, the work center hides it.
                  EXISTS (
                      SELECT 1
                      FROM workflow_checklist_items closed_item
                      LEFT JOIN orders closed_order ON closed_order.id = closed_item.order_id
                      WHERE closed_item.linked_task_id = t.id
                        AND closed_item.is_completed
                        AND (closed_item.not_required_reason = 'order_cancelled'
                             OR closed_order.status IN ('cancelled', 'completed'))
                  ) AS order_checklist_closed,
                  t.external_assignee_type, t.external_assignee_name,
                  t.external_assignee_phone, t.external_assignee_email,
                  (SELECT COUNT(*) FROM concierge_operational_task_checklist_items ci WHERE ci.task_id = t.id AND ci.deleted_at IS NULL) AS checklist_total,
                  (SELECT COUNT(*) FROM concierge_operational_task_checklist_items ci WHERE ci.task_id = t.id AND ci.deleted_at IS NULL AND ci.is_completed) AS checklist_completed,
                  (SELECT COUNT(*) FROM concierge_operational_task_comments cc WHERE cc.task_id = t.id AND cc.deleted_at IS NULL) AS comment_count,
                  (SELECT COUNT(*) FROM concierge_operational_task_attachments attachment WHERE attachment.task_id = t.id AND attachment.deleted_at IS NULL) AS attachment_count,
                  assignee.name AS assigned_to_name, assignee.is_active AS assigned_to_active, assigner.name AS assigned_by_name,
                  assigner.role AS assigned_by_role,
                  (COALESCE(cs.billing_status, t.billing_status) IN ('billed', 'settled')
                   AND (t.concierge_service_id IS NOT NULL OR t.service_status IS NOT NULL)) AS service_billing_locked,
                  NULLIF(BTRIM(CONCAT_WS(' ', patient.first_name, patient.last_name)), '') AS patient_name,
                  patient.birth_date AS patient_birth_date,
                  task_provider.name AS provider_name, task_provider.phone AS provider_phone,
                  task_provider.email AS provider_email,
                  t.patient_id IS NOT NULL AS has_patient,
                  viewer_scope.project_access, viewer_scope.patient_access
           FROM tasks t
           JOIN users assignee ON assignee.id = t.assigned_to
           JOIN users assigner ON assigner.id = t.assigned_by
           LEFT JOIN users archiver ON archiver.id = t.archived_by
           LEFT JOIN concierge_services cs ON cs.id = t.concierge_service_id
           LEFT JOIN providers linked_provider ON linked_provider.id = cs.provider_id
           LEFT JOIN appointments linked_appointment ON linked_appointment.id = cs.appointment_id
           LEFT JOIN patients patient ON patient.id = t.patient_id
           LEFT JOIN providers task_provider ON task_provider.id = t.provider_id
           LEFT JOIN crm_projects project ON project.id = t.project_id
           LEFT JOIN orders linked_order ON linked_order.id = t.order_id
           LEFT JOIN leads linked_lead ON linked_lead.id = t.lead_id
           LEFT JOIN LATERAL (
               SELECT link.id, link.scope_type, link.scope_id
               FROM workflow_checklist_items link
               WHERE link.linked_task_id = t.id
               ORDER BY link.created_at
               LIMIT 1
           ) checklist_link ON true
           CROSS JOIN LATERAL (
               SELECT
                   EXISTS (
                       SELECT 1
                       FROM crm_projects visible_project
                       WHERE visible_project.id = t.project_id
                         AND visible_project.archived_at IS NULL
                         AND (
                             CASE WHEN (SELECT role FROM users WHERE id = $9) = 'concierge' THEN (visible_project.created_by = $9 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $9)) ELSE (visible_project.owner_id = $9
                             OR EXISTS (
                                 SELECT 1 FROM crm_project_members visible_member
                                 WHERE visible_member.project_id = visible_project.id
                                   AND visible_member.user_id = $9
                             )) END
                         )
                   ) AS project_access,
                   EXISTS (
                       SELECT 1
                       FROM patient_assignments visible_assignment
                       WHERE visible_assignment.patient_id = t.patient_id
                         AND visible_assignment.user_id = $9
                         AND visible_assignment.revoked_at IS NULL
                   ) AS patient_access
           ) viewer_scope
           WHERE t.task_scope IN ('general', 'concierge_operational')
             AND t.deleted_at IS NULL
             AND (t.source_recommendation_id IS NULL
                  OR (SELECT role FROM users WHERE id = $9) IN ('ceo', 'ceo_assistant', 'patient_manager'))
             AND ($1::uuid IS NULL OR t.assigned_to = $1)
             AND ($2::text IS NULL OR t.status = $2)
             AND ($3::text IS NULL OR t.task_kind = $3)
             AND ($4::text IS NULL OR t.task_audience = $4)
             AND ($5::uuid IS NULL OR t.patient_id = $5)
             AND ($11::uuid IS NULL OR t.order_id = $11)
             AND ($12::uuid IS NULL OR t.lead_id = $12)
             AND ($6::uuid IS NULL OR t.provider_id = $6)
             AND ($7::uuid IS NULL OR t.project_id = $7)
             AND (
                 $8::text = 'all'
                 OR ($8::text = 'active' AND t.archived_at IS NULL)
                 OR ($8::text = 'archived' AND t.archived_at IS NOT NULL)
             )
             -- Same rule as `can_view_operational_item`.
             AND (
                 $10::text IN ('ceo', 'ceo_assistant')
                 OR t.assigned_to = $9
                 OR t.assigned_by = $9
                 OR viewer_scope.project_access
                 OR ($10::text IN ('patient_manager', 'teamlead_interpreter')
                     AND viewer_scope.patient_access)
                 OR ($10::text = 'patient_manager' AND t.lead_id IS NOT NULL)
                 OR ($10::text = 'teamlead_interpreter' AND assigner.role = 'interpreter')
             )
           ORDER BY
               CASE t.status
                   WHEN 'open' THEN 0
                   WHEN 'in_progress' THEN 1
                   WHEN 'review' THEN 2
                   WHEN 'completed' THEN 3
                   ELSE 4
               END,
               CASE t.priority WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'normal' THEN 2 ELSE 3 END,
               COALESCE(t.starts_at, t.due_date) NULLS LAST,
               t.created_at DESC"#,
    )
    .bind(assignee_filter)
    .bind(query.status)
    .bind(query.kind)
    .bind(query.audience)
    .bind(query.patient_id)
    .bind(query.provider_id)
    .bind(query.project_id)
    .bind(archive)
    .bind(auth.user_id)
    .bind(actor_role)
    .bind(query.order_id)
    .bind(query.lead_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "list concierge operational items");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    Json(
        rows.iter()
            .filter_map(|row| build_item_json(&auth, &visibility, row))
            .collect::<Vec<_>>(),
    )
    .into_response()
}

async fn list_assignees(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let rows = match sqlx::query(
        r#"SELECT id, name, email, role, is_active
           FROM users
           WHERE is_active = true
             AND role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')
           ORDER BY name, email, id"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "list operational task assignees");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    Json(
        rows.iter()
            .map(|row| {
                serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "email": row.try_get::<String, _>("email").unwrap_or_default(),
                    "role": row.try_get::<String, _>("role").unwrap_or_default(),
                    "is_active": row.try_get::<bool, _>("is_active").unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>(),
    )
    .into_response()
}

async fn list_attachments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if let Err(response) = ensure_operational_view_access(&state, &auth, item_id).await {
        return response;
    }
    match load_attachments(&state, item_id).await {
        Ok(value) => Json(value).into_response(),
        Err(response) => response,
    }
}

async fn list_all_attachments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAttachmentFilesQuery>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if let Some(kind) = query.kind.as_deref()
        && !is_valid_kind(kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid kind");
    }
    let Some(actor_role) = operational_role_name(auth.role) else {
        return err(StatusCode::FORBIDDEN, "Forbidden");
    };
    let visibility = match TaskPatientVisibility::load(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{value}%"));
    let rows = match sqlx::query(
        r#"SELECT attachment.id, attachment.task_id, attachment.file_name,
                  attachment.mime_type, attachment.file_size, attachment.uploaded_by,
                  uploader.name AS uploaded_by_name, attachment.created_at,
                  task.title AS task_title, task.task_kind, task.status AS task_status,
                  task.patient_id, task.provider_id,
                  NULLIF(BTRIM(CONCAT_WS(' ', patient.first_name, patient.last_name)), '') AS patient_name,
                  provider.name AS provider_name,
                  ($2::text IS NOT NULL
                   AND NOT (attachment.file_name ILIKE $2
                            OR task.title ILIKE $2
                            OR COALESCE(provider.name, '') ILIKE $2)) AS matched_by_patient_only
           FROM concierge_operational_task_attachments attachment
           JOIN tasks task ON task.id = attachment.task_id
           JOIN users task_creator ON task_creator.id = task.assigned_by
           JOIN users uploader ON uploader.id = attachment.uploaded_by
           LEFT JOIN patients patient ON patient.id = task.patient_id
           LEFT JOIN providers provider ON provider.id = task.provider_id
           WHERE attachment.deleted_at IS NULL
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL
                  OR $4::text IN ('ceo', 'ceo_assistant', 'patient_manager'))
             AND ($1::text IS NULL OR task.task_kind = $1)
             AND ($2::text IS NULL
                  OR attachment.file_name ILIKE $2
                  OR task.title ILIKE $2
                  OR COALESCE(patient.first_name, '') ILIKE $2
                  OR COALESCE(patient.last_name, '') ILIKE $2
                  OR COALESCE(provider.name, '') ILIKE $2)
             -- Same rule as `can_view_operational_item`.
             AND (
                 $4::text IN ('ceo', 'ceo_assistant')
                 OR task.assigned_to = $3
                 OR task.assigned_by = $3
                 OR (task.project_id IS NOT NULL AND EXISTS (
                     SELECT 1
                     FROM crm_projects visible_project
                     WHERE visible_project.id = task.project_id
                       AND visible_project.archived_at IS NULL
                       AND (
                           CASE WHEN (SELECT role FROM users WHERE id = $3) = 'concierge' THEN (visible_project.created_by = $3 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $3)) ELSE (visible_project.owner_id = $3
                           OR EXISTS (
                               SELECT 1 FROM crm_project_members visible_member
                               WHERE visible_member.project_id = visible_project.id
                                 AND visible_member.user_id = $3
                           )) END
                     )
                 ))
                 OR ($4::text IN ('patient_manager', 'teamlead_interpreter')
                     AND task.patient_id IS NOT NULL AND EXISTS (
                     SELECT 1
                     FROM patient_assignments visible_assignment
                     WHERE visible_assignment.patient_id = task.patient_id
                       AND visible_assignment.user_id = $3
                       AND visible_assignment.revoked_at IS NULL
                 ))
                 OR ($4::text = 'teamlead_interpreter' AND task_creator.role = 'interpreter')
             )
           ORDER BY attachment.created_at DESC, attachment.id DESC
           LIMIT 1000"#,
    )
    .bind(query.kind)
    .bind(search)
    .bind(auth.user_id)
    .bind(actor_role)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "list all operational task attachments");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load attachments");
        }
    };
    Json(
        rows.iter()
            .filter_map(|row| {
                // The patient's name is shown, and searched, only for a
                // patient the caller may open. An explicit DENY rule on the
                // patient hides its task attachments completely (H29).
                let patient_id = row
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .unwrap_or_default();
                if patient_id.is_some_and(|id| visibility.is_explicitly_denied(id)) {
                    return None;
                }
                let patient_visible = patient_id.is_some_and(|id| visibility.allows(id));
                if !patient_visible
                    && row
                        .try_get::<bool, _>("matched_by_patient_only")
                        .unwrap_or(false)
                {
                    return None;
                }
                Some(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").ok()?,
                    "task_id": row.try_get::<Uuid, _>("task_id").ok()?,
                    "task_title": row.try_get::<String, _>("task_title").unwrap_or_default(),
                    "task_kind": row.try_get::<String, _>("task_kind").unwrap_or_default(),
                    "task_status": row.try_get::<String, _>("task_status").unwrap_or_default(),
                    "file_name": row.try_get::<String, _>("file_name").unwrap_or_default(),
                    "mime_type": row.try_get::<String, _>("mime_type").unwrap_or_default(),
                    "file_size": row.try_get::<i64, _>("file_size").unwrap_or_default(),
                    "patient_id": patient_id,
                    "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default().filter(|_| patient_visible),
                    "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                    "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                    "uploaded_by": row.try_get::<Uuid, _>("uploaded_by").ok()?,
                    "uploaded_by_name": row.try_get::<String, _>("uploaded_by_name").unwrap_or_default(),
                    "created_at": format_datetime(row, "created_at"),
                }))
            })
            .collect::<Vec<_>>(),
    )
    .into_response()
}

async fn upload_attachment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    mut multipart: Multipart,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if let Err(response) = ensure_operational_attachment_upload_access(&state, &auth, item_id).await
    {
        return response;
    }
    let mut upload: Option<(String, String, Vec<u8>)> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() != Some("file") {
            continue;
        }
        let file_name = field
            .file_name()
            .unwrap_or("file")
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("file")
            .trim()
            .to_string();
        let claimed_mime = field
            .content_type()
            .unwrap_or("application/octet-stream")
            .to_string();
        let bytes = match field.bytes().await {
            Ok(value) => value,
            Err(_) => return err(StatusCode::BAD_REQUEST, "Failed to read file"),
        };
        if bytes.is_empty() {
            return err(StatusCode::BAD_REQUEST, "File is empty");
        }
        if bytes.len() > MAX_OPERATIONAL_ATTACHMENT_SIZE {
            return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large (max 20MB)");
        }
        upload = Some((file_name, claimed_mime, bytes.to_vec()));
        break;
    }
    let Some((file_name, claimed_mime, data)) = upload else {
        return err(StatusCode::BAD_REQUEST, "No file uploaded");
    };
    if file_name.is_empty()
        || file_name.chars().count() > 255
        || file_name.chars().any(char::is_control)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid file name");
    }
    let mut mime_type = match validate_upload_magic_bytes(
        Some(file_name.as_str()),
        Some(claimed_mime.as_str()),
        &data,
    ) {
        Ok(Some(value)) => value,
        Ok(None) => claimed_mime,
        Err(message) => return crate::file_sniff::upload_refusal(message),
    };
    let lower_name = file_name.to_ascii_lowercase();
    if lower_name.ends_with(".docx")
        && matches!(
            mime_type.as_str(),
            "application/zip" | "application/x-zip-compressed" | "application/octet-stream"
        )
    {
        mime_type =
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document".to_string();
    } else if lower_name.ends_with(".doc") && mime_type == "application/octet-stream" {
        mime_type = "application/msword".to_string();
    }
    if !is_allowed_operational_attachment(&file_name, &mime_type, &data) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only PDF, PNG, JPG, JPEG, WebP, DOC and DOCX files are allowed",
        );
    }
    match scan_upload_bytes(Some(file_name.as_str()), &data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(
                size_bytes = data.len(),
                "virus scanner unavailable; operational task attachment scan skipped"
            );
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }
    let attachment_id = Uuid::new_v4();
    let aad = format!("concierge_task_attachments:{item_id}:{attachment_id}");
    let (encrypted, nonce, key_id) = match state.message_keys.encrypt_aad(
        crate::crypto::Domain::ConciergeTaskAttachments,
        aad.as_bytes(),
        &data,
    ) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "encrypt operational task attachment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to encrypt file");
        }
    };
    let (_, storage_key, stored_name) = match store_document_blob(&encrypted, &file_name).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            remove_document_blob(&storage_key).await;
            tracing::error!(error = %error, item_id = %item_id, "begin operational attachment upload");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let context = match lock_task_attachment_context(&mut tx, &auth, item_id).await {
        Ok((context, _)) => context,
        Err(response) => {
            remove_document_blob(&storage_key).await;
            return response;
        }
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_attachments (
               id, task_id, file_name, mime_type, file_size, storage_key,
               file_nonce, encryption_key_id, uploaded_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"#,
    )
    .bind(attachment_id)
    .bind(item_id)
    .bind(&stored_name)
    .bind(&mime_type)
    .bind(data.len() as i64)
    .bind(&storage_key)
    .bind(nonce)
    .bind(key_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        remove_document_blob(&storage_key).await;
        tracing::error!(error = %error, item_id = %item_id, "store operational task attachment metadata");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to attach file");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, 'attachment_added', $2, $3)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "attachment_id": attachment_id,
        "file_name": stored_name,
        "mime_type": mime_type,
        "file_size": data.len(),
    }))
    .execute(&mut *tx)
    .await
    {
        remove_document_blob(&storage_key).await;
        tracing::error!(error = %error, item_id = %item_id, "record operational attachment upload");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let creator_notification = if auth.user_id != context.assigned_by {
        match insert_task_notification(
            &mut tx,
            context.assigned_by,
            "operational_task_updated",
            "Task attachment added",
            &context.title,
            item_id,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => {
                remove_document_blob(&storage_key).await;
                return response;
            }
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        remove_document_blob(&storage_key).await;
        tracing::error!(error = %error, item_id = %item_id, "commit operational attachment upload");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "upload_concierge_operational_attachment",
        Some(auth.user_id),
        "task_attachment",
        Some(attachment_id),
        serde_json::json!({ "task_id": item_id, "mime_type": mime_type, "file_size": data.len() }),
    ));
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.attachment_added",
        item_id,
        context.assigned_to,
        serde_json::json!({ "attachment_id": attachment_id }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    match load_attachment(&state, item_id, attachment_id).await {
        Ok(Some(value)) => (StatusCode::CREATED, Json(value)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Attachment not found"),
        Err(response) => response,
    }
}

async fn download_attachment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, attachment_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if let Err(response) = ensure_operational_view_access(&state, &auth, item_id).await {
        return response;
    }
    let row = match sqlx::query(
        r#"SELECT attachment.file_name, attachment.mime_type, attachment.storage_key,
                  attachment.file_nonce, attachment.encryption_key_id
           FROM concierge_operational_task_attachments attachment
           JOIN tasks task ON task.id = attachment.task_id
           WHERE attachment.id = $1 AND attachment.task_id = $2
             AND attachment.deleted_at IS NULL
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL"#,
    )
    .bind(attachment_id)
    .bind(item_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Attachment not found"),
        Err(error) => {
            tracing::error!(error = %error, attachment_id = %attachment_id, "load operational task attachment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to download file");
        }
    };
    let file_name = row
        .try_get::<String, _>("file_name")
        .unwrap_or_else(|_| "file".to_string());
    let mime_type = row
        .try_get::<String, _>("mime_type")
        .unwrap_or_else(|_| "application/octet-stream".to_string());
    let storage_key = row.try_get::<String, _>("storage_key").unwrap_or_default();
    let nonce = row.try_get::<Vec<u8>, _>("file_nonce").unwrap_or_default();
    let key_id = row
        .try_get::<String, _>("encryption_key_id")
        .unwrap_or_default();
    let encrypted = match read_document_storage_bytes(
        item_id,
        &storage_key,
        Some(&mime_type),
        Some(&file_name),
        None,
    )
    .await
    {
        Ok(value) => value,
        Err(_) => return err(StatusCode::NOT_FOUND, "File not found"),
    };
    let aad = format!("concierge_task_attachments:{item_id}:{attachment_id}");
    let decrypted = match state.message_keys.decrypt_aad(
        &key_id,
        crate::crypto::Domain::ConciergeTaskAttachments,
        aad.as_bytes(),
        &encrypted,
        &nonce,
    ) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, attachment_id = %attachment_id, "decrypt operational task attachment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decrypt file");
        }
    };
    let disposition = crate::content_disposition::attachment(&file_name);
    axum::response::Response::builder()
        .header("content-type", mime_type)
        .header("content-disposition", disposition)
        .body(Body::from(decrypted))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn delete_attachment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, attachment_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin operational attachment deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let (context, access) = match lock_task_attachment_context(&mut tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if access == AttachmentAccess::AssigneeUploads {
        let uploaded_by = match sqlx::query_scalar::<_, Uuid>(
            r#"SELECT uploaded_by FROM concierge_operational_task_attachments
               WHERE id = $1 AND task_id = $2 AND deleted_at IS NULL"#,
        )
        .bind(attachment_id)
        .bind(item_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Attachment not found"),
            Err(error) => {
                tracing::error!(error = %error, attachment_id = %attachment_id, "load operational task attachment owner");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete file");
            }
        };
        if uploaded_by != auth.user_id {
            return err(
                StatusCode::FORBIDDEN,
                "The task assignee can remove only the attachments it uploaded",
            );
        }
    }
    let attachment = match sqlx::query(
        r#"UPDATE concierge_operational_task_attachments
           SET deleted_at = now(), deleted_by = $3
           WHERE id = $1 AND task_id = $2 AND deleted_at IS NULL
           RETURNING storage_key, file_name"#,
    )
    .bind(attachment_id)
    .bind(item_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Attachment not found"),
        Err(error) => {
            tracing::error!(error = %error, attachment_id = %attachment_id, "delete operational task attachment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete file");
        }
    };
    let storage_key = attachment
        .try_get::<String, _>("storage_key")
        .unwrap_or_default();
    let file_name = attachment
        .try_get::<String, _>("file_name")
        .unwrap_or_default();
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, 'attachment_deleted', $2, $3)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(serde_json::json!({ "attachment_id": attachment_id, "file_name": file_name }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record operational attachment deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let creator_notification = if auth.user_id != context.assigned_by {
        match insert_task_notification(
            &mut tx,
            context.assigned_by,
            "operational_task_updated",
            "Task attachment deleted",
            &context.title,
            item_id,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit operational attachment deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    remove_document_blob(&storage_key).await;
    state.audit_sender.try_send(audit::domain_event(
        "delete_concierge_operational_attachment",
        Some(auth.user_id),
        "task_attachment",
        Some(attachment_id),
        serde_json::json!({ "task_id": item_id }),
    ));
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.attachment_deleted",
        item_id,
        context.assigned_to,
        serde_json::json!({ "attachment_id": attachment_id }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn create_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let assigned_to = match requested_assignee(&auth, body.assigned_to) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let fields = match validate_item_fields(
        &body.kind,
        &body.title,
        body.note.as_deref(),
        body.concierge_service_id,
        body.due_at.as_deref(),
        body.starts_at.as_deref(),
        body.ends_at.as_deref(),
        body.location.as_deref(),
        body.priority.as_deref().unwrap_or("normal"),
        body.reminder_at.as_deref(),
        body.task_audience.as_deref().unwrap_or("internal"),
        body.patient_id,
        body.provider_id,
        body.project_id,
        body.external_assignee_type.as_deref(),
        body.external_assignee_name.as_deref(),
        body.external_assignee_phone.as_deref(),
        body.external_assignee_email.as_deref(),
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Some(patient_id) = fields.patient_id
        && let Err(response) = ensure_task_patient_access(&state, &auth, patient_id).await
    {
        return response;
    }
    let mut payload_fingerprint = create_item_payload_fingerprint(assigned_to, &fields);
    if let Some(parent_id) = body.parent_task_id {
        payload_fingerprint.push_str(&format!(":parent:{parent_id}"));
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge operational item transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(body.request_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %error, request_id = %body.request_id, "lock concierge operational create request");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let replay = match sqlx::query(
        r#"SELECT create_request.actor_id, create_request.task_id,
                  create_request.payload_fingerprint, task.assigned_to
           FROM concierge_operational_item_create_requests create_request
           JOIN tasks task ON task.id = create_request.task_id
           WHERE create_request.request_id = $1
           FOR SHARE OF task"#,
    )
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, request_id = %body.request_id, "load concierge operational create replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        if replay.try_get::<Uuid, _>("actor_id").ok() != Some(auth.user_id)
            || replay
                .try_get::<String, _>("payload_fingerprint")
                .ok()
                .as_deref()
                != Some(payload_fingerprint.as_str())
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let replayed_item_id = replay
            .try_get::<Uuid, _>("task_id")
            .unwrap_or_else(|_| Uuid::nil());
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, request_id = %body.request_id, "commit concierge operational create replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_item(&state, &auth, replayed_item_id).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
            Err(response) => response,
        };
    }
    if let Err(response) =
        validate_active_operational_assignee_in_transaction(&mut tx, auth.role, assigned_to).await
    {
        return response;
    }
    if let Some(service_id) = fields.concierge_service_id {
        if let Err(response) = ensure_service_assignment_in_transaction(
            &state,
            &mut tx,
            &auth,
            service_id,
            assigned_to,
            fields.patient_id,
            auth.role == Role::Ceo,
        )
        .await
        {
            return response;
        }
        if let Err(response) =
            ensure_service_not_converted_in_transaction(&mut tx, service_id, None).await
        {
            return response;
        }
    }
    if let Some(provider_id) = fields.provider_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
                .bind(provider_id)
                .fetch_one(&mut *tx)
                .await
                .unwrap_or(false);
        if !exists {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_id must reference a provider",
            );
        }
    }
    if let Some(project_id) = fields.project_id
        && let Err(response) = ensure_project_access_in_transaction(
            &mut tx,
            project_id,
            auth.user_id,
            auth.role == Role::Ceo,
            auth.role == Role::Concierge,
        )
        .await
    {
        return response;
    }
    if let Some(parent_id) = body.parent_task_id {
        let parent = match sqlx::query(
            "SELECT t.assigned_to, t.assigned_by, u.role AS creator_role, t.task_kind, t.status, t.archived_at FROM tasks t JOIN users u ON u.id = t.assigned_by WHERE t.id = $1 AND t.deleted_at IS NULL FOR UPDATE OF t",
        ).bind(parent_id).fetch_optional(&mut *tx).await {
            Ok(Some(parent)) => parent,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Parent task not found"),
            Err(error) => {
                tracing::error!(%error, "load parent task");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let parent_scope = match load_task_scope(&mut *tx, &auth, parent_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_collaborate_on_operational_item(
            &auth,
            parent.get("assigned_to"),
            parent.get("assigned_by"),
            parent.get::<String, _>("creator_role").as_str(),
            parent_scope,
        ) {
            return err(StatusCode::FORBIDDEN, "No access to parent task");
        }
        if parent.get::<String, _>("task_kind") != "task"
            || parent
                .get::<Option<DateTime<Utc>>, _>("archived_at")
                .is_some()
            || matches!(
                parent.get::<String, _>("status").as_str(),
                "completed" | "cancelled"
            )
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Parent must be an active task",
            );
        }
    }
    let validated_order_id = if let Some(order_id) = body.order_id {
        let order_row = sqlx::query("SELECT patient_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, %order_id, "validate task order_id");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            });
        let order_row = match order_row {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"),
            Err(resp) => return resp,
        };
        let order_patient_id: Option<Uuid> = order_row.try_get("patient_id").unwrap_or_default();
        if let (Some(task_pid), Some(ord_pid)) = (fields.patient_id, order_patient_id)
            && task_pid != ord_pid
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_id does not belong to patient_id",
            );
        }
        Some(order_id)
    } else {
        None
    };

    let (validated_lead_id, effective_patient_id) = if let Some(lead_id) = body.lead_id {
        let lead_row = sqlx::query("SELECT converted_patient_id FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, %lead_id, "validate task lead_id");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            });
        let lead_row = match lead_row {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Lead not found"),
            Err(resp) => return resp,
        };
        let converted_patient_id: Option<Uuid> =
            lead_row.try_get("converted_patient_id").unwrap_or_default();
        (Some(lead_id), fields.patient_id.or(converted_patient_id))
    } else {
        (None, fields.patient_id)
    };

    let item_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO tasks (
               title, description, assigned_to, assigned_by, due_date, priority,
               task_scope, task_kind, concierge_service_id, starts_at, ends_at, location,
               reminder_at, task_audience, patient_id, provider_id, external_assignee_type,
               external_assignee_name, external_assignee_phone, external_assignee_email, project_id, parent_task_id, order_id, lead_id
           ) VALUES ($1, $2, $3, $4, $5, $6, 'general', $7, $8, $9, $10, $11, $12,
                     $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23)
           RETURNING id"#,
    )
    .bind(&fields.title)
    .bind(fields.note.as_deref())
    .bind(assigned_to)
    .bind(auth.user_id)
    .bind(fields.due_at.as_ref())
    .bind(&fields.priority)
    .bind(&fields.kind)
    .bind(fields.concierge_service_id)
    .bind(fields.starts_at.as_ref())
    .bind(fields.ends_at.as_ref())
    .bind(fields.location.as_deref())
    .bind(fields.reminder_at.as_ref())
    .bind(&fields.task_audience)
    .bind(effective_patient_id)
    .bind(fields.provider_id)
    .bind(fields.external_assignee_type.as_deref())
    .bind(fields.external_assignee_name.as_deref())
    .bind(fields.external_assignee_phone.as_deref())
    .bind(fields.external_assignee_email.as_deref())
    .bind(fields.project_id)
    .bind(body.parent_task_id)
    .bind(validated_order_id)
    .bind(validated_lead_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "create concierge operational item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'created', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "kind": fields.kind.as_str(),
        "status": "open",
        "parent_task_id": body.parent_task_id,
        "concierge_service_id": fields.concierge_service_id,
        "reminder_at": fields.reminder_at.as_ref().map(|value| value.to_rfc3339()),
        "task_audience": fields.task_audience.as_str(),
        "patient_id": fields.patient_id,
        "provider_id": fields.provider_id,
        "project_id": fields.project_id,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task creation history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_item_create_requests (
               request_id, actor_id, task_id, payload_fingerprint
           ) VALUES ($1, $2, $3, $4)"#,
    )
    .bind(body.request_id)
    .bind(auth.user_id)
    .bind(item_id)
    .bind(&payload_fingerprint)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, request_id = %body.request_id, item_id = %item_id, "persist concierge operational create request");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    // Work the creator gives itself needs no "new task" notice (concierge QA
    // A F4: the bell filled with the creator's own tasks).
    let assignment_notification = if assigned_to != auth.user_id {
        match insert_task_notification(
            &mut tx,
            assigned_to,
            "operational_task_assigned",
            "New task",
            &fields.title,
            item_id,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge operational item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "create_concierge_operational_item",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "kind": fields.kind.as_str(),
            "concierge_service_id": fields.concierge_service_id,
        }),
    ));
    publish_operational_event(
        &state,
        &auth,
        "concierge_operational_item.created",
        item_id,
        assigned_to,
        &fields,
        "open",
    )
    .await;
    if let Some(notification) = assignment_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }

    match load_item(&state, &auth, item_id).await {
        Ok(Some(value)) => (StatusCode::CREATED, Json(value)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}

async fn update_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<UpdateItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if !is_valid_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    let expected_updated_at = match parse_datetime(
        Some(&body.expected_updated_at),
        "Invalid expected_updated_at (RFC3339)",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expected_updated_at is required",
            );
        }
        Err(response) => return response,
    };
    // Checked before the task row is locked; applied below only when the
    // update links a different patient (a kept link stays editable).
    let requested_patient_access = match body.patient_id {
        Some(patient_id) => Some(ensure_task_patient_access(&state, &auth, patient_id).await),
        None => None,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let existing = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.status, task.reminder_at,
                  task.concierge_service_id, task.patient_id,
                  task.title, task.due_date, task.starts_at, task.ends_at,
                  task.archived_at,
                  task.updated_at, creator.role AS assigned_by_role,
                  EXISTS(SELECT 1 FROM tasks child WHERE child.parent_task_id = task.id AND child.deleted_at IS NULL) AS has_children
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge operational item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let existing_assignee = existing
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let existing_status = existing.try_get::<String, _>("status").unwrap_or_default();
    let existing_reminder_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("reminder_at")
        .unwrap_or_default();
    let existing_service_id = existing
        .try_get::<Option<Uuid>, _>("concierge_service_id")
        .unwrap_or_default();
    let assigned_by = existing
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = existing
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let scope = match load_task_scope(&mut *tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_mutate_operational_item(&auth, assigned_by, &assigned_by_role, scope) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can change this task",
        );
    }
    if body.kind == "event" && existing.get::<bool, _>("has_children") {
        return err(
            StatusCode::CONFLICT,
            "Task with children cannot be converted to an event",
        );
    }
    if existing
        .try_get::<Option<DateTime<Utc>>, _>("archived_at")
        .unwrap_or_default()
        .is_some()
    {
        return err(
            StatusCode::CONFLICT,
            "Restore the archived task before editing it",
        );
    }
    if existing.try_get::<DateTime<Utc>, _>("updated_at").ok() != Some(expected_updated_at) {
        return err(
            StatusCode::CONFLICT,
            "Operational item was changed by another user",
        );
    }
    if existing_status != body.status
        && !is_allowed_status_transition(&existing_status, &body.status, true)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid task status transition",
        );
    }
    let requested_assignee = body.assigned_to.or(Some(existing_assignee));
    let assigned_to = match resolve_assignee(&state, &auth, requested_assignee).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let fields = match validate_item_fields(
        &body.kind,
        &body.title,
        body.note.as_deref(),
        body.concierge_service_id,
        body.due_at.as_deref(),
        body.starts_at.as_deref(),
        body.ends_at.as_deref(),
        body.location.as_deref(),
        &body.priority,
        body.reminder_at.as_deref(),
        body.task_audience.as_deref().unwrap_or("internal"),
        body.patient_id,
        body.provider_id,
        body.project_id,
        body.external_assignee_type.as_deref(),
        body.external_assignee_name.as_deref(),
        body.external_assignee_phone.as_deref(),
        body.external_assignee_email.as_deref(),
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Some(service_id) = fields.concierge_service_id {
        if let Err(response) = ensure_service_assignment_in_transaction(
            &state,
            &mut tx,
            &auth,
            service_id,
            assigned_to,
            fields.patient_id,
            existing_service_id == Some(service_id),
        )
        .await
        {
            return response;
        }
        if let Err(response) =
            ensure_service_not_converted_in_transaction(&mut tx, service_id, Some(item_id)).await
        {
            return response;
        }
    }
    let existing_patient_id = existing
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if fields.patient_id != existing_patient_id
        && let Some(Err(response)) = requested_patient_access
    {
        return response;
    }
    if let Some(provider_id) = fields.provider_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
                .bind(provider_id)
                .fetch_one(&mut *tx)
                .await
                .unwrap_or(false);
        if !exists {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_id must reference a provider",
            );
        }
    }

    if let Some(project_id) = fields.project_id
        && let Err(response) = ensure_project_access_in_transaction(
            &mut tx,
            project_id,
            auth.user_id,
            auth.role == Role::Ceo,
            auth.role == Role::Concierge,
        )
        .await
    {
        return response;
    }

    if existing_status != body.status
        && matches!(body.status.as_str(), "completed" | "cancelled")
        && let Err(response) = ensure_no_open_translation_request_in_tx(&mut tx, item_id).await
    {
        return response;
    }
    if let Err(response) =
        ensure_billed_service_stays_completed(&mut tx, item_id, &existing_status, &body.status)
            .await
    {
        return response;
    }
    if existing_status != body.status
        && let Err(response) = crate::services::concierge_service_tasks::prepare_task_status_change(
            &mut tx,
            item_id,
            &body.status,
            auth.user_id,
            auth.role,
        )
        .await
    {
        return response;
    }
    let service_before = if existing_status != body.status {
        match load_linked_service_row(&mut *tx, item_id).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "load linked concierge service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        None
    };
    // What the history names when the task moves (concierge QA A F1).
    let previous_title = existing.try_get::<String, _>("title").unwrap_or_default();
    let previous_due_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("due_date")
        .unwrap_or_default();
    let previous_starts_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("starts_at")
        .unwrap_or_default();
    let previous_ends_at = existing
        .try_get::<Option<DateTime<Utc>>, _>("ends_at")
        .unwrap_or_default();
    let result = sqlx::query(
        r#"UPDATE tasks
           SET title = $2,
               description = $3,
               assigned_to = $4,
               due_date = $5,
               priority = $6,
               status = $7,
               completed_at = CASE WHEN $7 = 'completed' THEN COALESCE(completed_at, now()) ELSE NULL END,
               task_kind = $8,
               concierge_service_id = $9,
               starts_at = $10,
               ends_at = $11,
               location = $12,
               reminder_sent_at = CASE
                   WHEN reminder_at IS DISTINCT FROM $13 THEN NULL
                   ELSE reminder_sent_at
               END,
               reminder_at = $13,
               task_audience = $14,
               patient_id = $15,
               provider_id = $16,
               external_assignee_type = $17,
               external_assignee_name = $18,
               external_assignee_phone = $19,
               external_assignee_email = $20,
               project_id = $21,
               updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(&fields.title)
    .bind(fields.note.as_deref())
    .bind(assigned_to)
    .bind(fields.due_at.as_ref())
    .bind(&fields.priority)
    .bind(&body.status)
    .bind(&fields.kind)
    .bind(fields.concierge_service_id)
    .bind(fields.starts_at.as_ref())
    .bind(fields.ends_at.as_ref())
    .bind(fields.location.as_deref())
    .bind(fields.reminder_at.as_ref())
    .bind(&fields.task_audience)
    .bind(fields.patient_id)
    .bind(fields.provider_id)
    .bind(fields.external_assignee_type.as_deref())
    .bind(fields.external_assignee_name.as_deref())
    .bind(fields.external_assignee_phone.as_deref())
    .bind(fields.external_assignee_email.as_deref())
    .bind(fields.project_id)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            if let Some(response) = recommendation_task_conflict_response(&error) {
                return response;
            }
            if let Some(response) =
                crate::services::concierge_service_tasks::service_state_error_response(&error)
            {
                return response;
            }
            tracing::error!(error = %error, item_id = %item_id, "update concierge operational item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let event_type = if existing_assignee != assigned_to {
        "reassigned"
    } else if existing_status != body.status {
        "status_changed"
    } else if existing_reminder_at != fields.reminder_at {
        "reminder_changed"
    } else {
        "updated"
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, payload
           ) VALUES ($1, $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(event_type)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "previous_assigned_to": existing_assignee,
        "kind": fields.kind.as_str(),
        "status": body.status.as_str(),
        "previous_status": existing_status,
        "concierge_service_id": fields.concierge_service_id,
        "reminder_at": fields.reminder_at.as_ref().map(|value| value.to_rfc3339()),
        "previous_reminder_at": existing_reminder_at.map(|value| value.to_rfc3339()),
        "title": fields.title.as_str(),
        "previous_title": previous_title,
        "due_at": fields.due_at.map(|value| value.to_rfc3339()),
        "previous_due_at": previous_due_at.map(|value| value.to_rfc3339()),
        "starts_at": fields.starts_at.map(|value| value.to_rfc3339()),
        "previous_starts_at": previous_starts_at.map(|value| value.to_rfc3339()),
        "ends_at": fields.ends_at.map(|value| value.to_rfc3339()),
        "previous_ends_at": previous_ends_at.map(|value| value.to_rfc3339()),
        "task_audience": fields.task_audience.as_str(),
        "patient_id": fields.patient_id,
        "provider_id": fields.provider_id,
        "project_id": fields.project_id,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task update history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_changes = match sync_linked_checklist_items(
        &mut tx,
        item_id,
        &existing_status,
        &body.status,
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    // A reassigned task is new work for its next assignee, exactly like a
    // newly created one; without this they only find it by chance.
    let reassignment_notification =
        if existing_assignee != assigned_to && assigned_to != auth.user_id {
            match insert_task_notification(
                &mut tx,
                assigned_to,
                "operational_task_assigned",
                "New task",
                &fields.title,
                item_id,
            )
            .await
            {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        } else {
            None
        };
    let creator_notified_as_assignee =
        reassignment_notification.is_some() && assigned_to == assigned_by;
    let creator_notification = if auth.user_id != assigned_by && !creator_notified_as_assignee {
        let (title, params) = if existing_status != body.status {
            (
                "Task status changed",
                Some(status_notification_params(&existing_status, &body.status)),
            )
        } else {
            ("Task updated", None)
        };
        match insert_task_notification_with_params(
            &mut tx,
            assigned_by,
            "operational_task_updated",
            title,
            &fields.title,
            item_id,
            params,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    // The kept assignee hears that the creator (or a higher role) reopened,
    // paused or cancelled its task in the edit dialog, as on the status path.
    let assignee_status_notification = match assignee_notice(&existing_status, &body.status) {
        Some((kind, notice))
            if existing_status != body.status
                && existing_assignee == assigned_to
                && auth.user_id != assigned_to
                && assigned_to != assigned_by =>
        {
            match insert_task_notification_with_params(
                &mut tx,
                assigned_to,
                kind,
                notice,
                &fields.title,
                item_id,
                Some(status_notification_params(&existing_status, &body.status)),
            )
            .await
            {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        }
        _ => None,
    };
    let cancelled_slot = if existing_status != body.status && body.status == "cancelled" {
        match cancel_slot_of_task_service_in_tx(&mut tx, item_id, auth.user_id).await {
            Ok(value) => value,
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    crate::routes::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    crate::routes::appointments::publish_cancelled_service_slot(
        &state,
        auth.user_id,
        cancelled_slot,
    )
    .await;
    state.audit_sender.try_send(audit::domain_event(
        "update_concierge_operational_item",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "kind": fields.kind.as_str(),
            "status": body.status.as_str(),
            "concierge_service_id": fields.concierge_service_id,
        }),
    ));
    publish_operational_event_with_previous_assignee(
        &state,
        &auth,
        "concierge_operational_item.updated",
        item_id,
        assigned_to,
        (existing_assignee != assigned_to).then_some(existing_assignee),
        &fields,
        &body.status,
    )
    .await;
    if let Some(notification) = reassignment_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    if let Some(notification) = assignee_status_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    notify_patient_after_service_task_move(&state, service_before, item_id, auth.user_id).await;

    match load_item(&state, &auth, item_id).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}

/// Status change of any task (`general` and `concierge_operational`). Also
/// mounted at the legacy `/tasks/{id}/status` path, so appointment tasks get
/// the same review step, optimistic lock, archive check, history and creator
/// notification.
pub(crate) async fn update_item_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<UpdateItemStatusRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if !is_valid_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    let expected_updated_at = match parse_datetime(
        Some(&body.expected_updated_at),
        "Invalid expected_updated_at (RFC3339)",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expected_updated_at is required",
            );
        }
        Err(response) => return response,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task status update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let existing = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.title, task.status,
                  task.archived_at, task.updated_at, creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task status context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = existing
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = existing
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = existing
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let scope = match load_task_scope(&mut *tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let can_review = can_mutate_operational_item(&auth, assigned_by, &assigned_by_role, scope);
    if auth.user_id != assigned_to && !can_review {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task assignee, creator, or a higher role can change task status",
        );
    }
    if existing
        .try_get::<Option<DateTime<Utc>>, _>("archived_at")
        .unwrap_or_default()
        .is_some()
    {
        return err(
            StatusCode::CONFLICT,
            "Restore the archived task before changing its status",
        );
    }
    if existing.try_get::<DateTime<Utc>, _>("updated_at").ok() != Some(expected_updated_at) {
        return err(
            StatusCode::CONFLICT,
            "Operational item was changed by another user",
        );
    }
    let previous_status = existing.try_get::<String, _>("status").unwrap_or_default();
    let title = existing.try_get::<String, _>("title").unwrap_or_default();
    if !is_allowed_status_transition(&previous_status, &body.status, can_review) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid task status transition",
        );
    }
    if previous_status == body.status {
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit idempotent concierge task status update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_item(&state, &auth, item_id).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
            Err(response) => response,
        };
    }
    // A portal translation request task must be fulfilled or cancelled via
    // `/documents/translation-requests`, never closed directly in Work Center
    // while the linked translation request is still open.
    if matches!(body.status.as_str(), "completed" | "cancelled")
        && let Err(response) = ensure_no_open_translation_request_in_tx(&mut tx, item_id).await
    {
        return response;
    }
    // A billed service stays completed (concierge QA B S2-2).
    if let Err(response) =
        ensure_billed_service_stays_completed(&mut tx, item_id, &previous_status, &body.status)
            .await
    {
        return response;
    }
    // A concierge service follows its task; a billed one cannot be cancelled.
    if let Err(response) = crate::services::concierge_service_tasks::prepare_task_status_change(
        &mut tx,
        item_id,
        &body.status,
        auth.user_id,
        auth.role,
    )
    .await
    {
        return response;
    }
    let service_before = match load_linked_service_row(&mut *tx, item_id).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load linked concierge service");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(error) = sqlx::query(
        r#"UPDATE tasks
           SET status = $2,
               completed_at = CASE
                   WHEN $2 = 'completed' THEN COALESCE(completed_at, now())
                   ELSE NULL
               END,
               updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(&body.status)
    .execute(&mut *tx)
    .await
    {
        if let Some(response) = recommendation_task_conflict_response(&error) {
            return response;
        }
        if let Some(response) =
            crate::services::concierge_service_tasks::service_state_error_response(&error)
        {
            return response;
        }
        tracing::error!(error = %error, item_id = %item_id, "update concierge task status");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, payload
           ) VALUES ($1, 'status_changed', $2, $3)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "status": body.status.as_str(),
        "previous_status": previous_status,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task status history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_changes = match sync_linked_checklist_items(
        &mut tx,
        item_id,
        &previous_status,
        &body.status,
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let creator_notification = if auth.user_id != assigned_by {
        match insert_task_notification_with_params(
            &mut tx,
            assigned_by,
            "operational_task_updated",
            "Task status changed",
            &title,
            item_id,
            Some(status_notification_params(&previous_status, &body.status)),
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    // The assignee learns how the author decided on the work it handed in,
    // and that its task was cancelled, reopened or paused.
    let assignee_notification = match assignee_notice(&previous_status, &body.status) {
        Some((kind, decision))
            if auth.user_id != assigned_to && assigned_to != assigned_by && can_review =>
        {
            match insert_task_notification_with_params(
                &mut tx,
                assigned_to,
                kind,
                decision,
                &title,
                item_id,
                Some(status_notification_params(&previous_status, &body.status)),
            )
            .await
            {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        }
        _ => None,
    };
    let cancelled_slot = if body.status == "cancelled" {
        match cancel_slot_of_task_service_in_tx(&mut tx, item_id, auth.user_id).await {
            Ok(value) => value,
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task status update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    notify_patient_after_service_task_move(&state, service_before, item_id, auth.user_id).await;
    crate::routes::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    crate::routes::appointments::publish_cancelled_service_slot(
        &state,
        auth.user_id,
        cancelled_slot,
    )
    .await;
    state.audit_sender.try_send(audit::domain_event(
        "update_concierge_operational_item_status",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "status": body.status.as_str(),
            "previous_status": previous_status,
        }),
    ));
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.updated",
        item_id,
        assigned_to,
        serde_json::json!({
            "status": body.status.as_str(),
            "previous_status": previous_status,
        }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    if let Some(notification) = assignee_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }

    match load_item(&state, &auth, item_id).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}

/// Closes every open sub-task and event below a task (any depth) with the
/// status its parent is about to be closed with. The work center asks first
/// whether open sub-tasks should be closed or kept when a parent is completed
/// or archived; this is the "close them all" answer. Each child gets its own
/// history entry, checklist sync, creator notification and audit event.
async fn close_children(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<CloseChildrenRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if !matches!(body.status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Sub-tasks can only be closed as completed or cancelled",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin closing sub-tasks");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let parent = match sqlx::query(
        r#"SELECT task.assigned_by, creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load parent for closing sub-tasks");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let parent_assigned_by = parent
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let parent_creator_role = parent
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let parent_scope = match load_task_scope(&mut *tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_mutate_operational_item(
        &auth,
        parent_assigned_by,
        &parent_creator_role,
        parent_scope,
    ) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can close its sub-tasks",
        );
    }
    let children = match sqlx::query(
        r#"WITH RECURSIVE branch AS (
               SELECT id, ARRAY[id] AS path FROM tasks
               WHERE parent_task_id = $1 AND deleted_at IS NULL
               UNION ALL
               SELECT child.id, branch.path || child.id
               FROM tasks child
               JOIN branch ON child.parent_task_id = branch.id
               WHERE child.deleted_at IS NULL
                 AND NOT child.id = ANY(branch.path)
           )
           SELECT task.id, task.title, task.status, task.assigned_to, task.assigned_by,
                  creator.role AS assigned_by_role
           FROM tasks task
           JOIN branch ON branch.id = task.id
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id <> $1
             AND task.archived_at IS NULL
             AND task.status NOT IN ('completed', 'cancelled')
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           ORDER BY task.created_at, task.id
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_all(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load open sub-tasks");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    struct OpenChild {
        id: Uuid,
        title: String,
        status: String,
        assigned_to: Uuid,
        assigned_by: Uuid,
    }
    // The review rule holds per sub-task (owner decision 2026-09-28): only
    // its creator or a higher role may complete or cancel it. Sub-tasks the
    // actor may not close stay open and are reported back as skipped.
    let mut open_children = Vec::with_capacity(children.len());
    let mut skipped_ids = Vec::new();
    for row in &children {
        let child = OpenChild {
            id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
            title: row.try_get("title").unwrap_or_default(),
            status: row.try_get("status").unwrap_or_default(),
            assigned_to: row.try_get("assigned_to").unwrap_or_else(|_| Uuid::nil()),
            assigned_by: row.try_get("assigned_by").unwrap_or_else(|_| Uuid::nil()),
        };
        let creator_role = row
            .try_get::<String, _>("assigned_by_role")
            .unwrap_or_default();
        let child_scope = match load_task_scope(&mut *tx, &auth, child.id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_mutate_operational_item(&auth, child.assigned_by, &creator_role, child_scope) {
            skipped_ids.push(child.id);
            continue;
        }
        open_children.push(child);
    }

    let mut checklist_changes = Vec::new();
    let mut notifications = Vec::new();
    let mut services_before = Vec::new();
    let mut cancelled_slots = Vec::new();
    for child in &open_children {
        if let Err(response) = ensure_no_open_translation_request_in_tx(&mut tx, child.id).await {
            return response;
        }
        if let Err(response) = crate::services::concierge_service_tasks::prepare_task_status_change(
            &mut tx,
            child.id,
            &body.status,
            auth.user_id,
            auth.role,
        )
        .await
        {
            return response;
        }
        match load_linked_service_row(&mut *tx, child.id).await {
            Ok(value) => services_before.push((value, child.id)),
            Err(error) => {
                tracing::error!(error = %error, item_id = %child.id, "load linked concierge service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
        if let Err(error) = sqlx::query(
            r#"UPDATE tasks
               SET status = $2,
                   completed_at = CASE
                       WHEN $2 = 'completed' THEN COALESCE(completed_at, now())
                       ELSE NULL
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(child.id)
        .bind(&body.status)
        .execute(&mut *tx)
        .await
        {
            if let Some(response) = recommendation_task_conflict_response(&error) {
                return response;
            }
            if let Some(response) =
                crate::services::concierge_service_tasks::service_state_error_response(&error)
            {
                return response;
            }
            tracing::error!(error = %error, item_id = %child.id, "close sub-task");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(child.id)
        .bind(auth.user_id)
        .bind(serde_json::json!({
            "assigned_to": child.assigned_to,
            "status": body.status.as_str(),
            "previous_status": child.status,
            "reason": "parent_closed",
            "parent_task_id": item_id,
        }))
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, item_id = %child.id, "record sub-task closing");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        match sync_linked_checklist_items(
            &mut tx,
            child.id,
            &child.status,
            &body.status,
            auth.user_id,
        )
        .await
        {
            Ok(changes) => checklist_changes.extend(changes),
            Err(response) => return response,
        }
        if auth.user_id != child.assigned_by {
            match insert_task_notification_with_params(
                &mut tx,
                child.assigned_by,
                "operational_task_updated",
                "Task status changed",
                &child.title,
                child.id,
                Some(status_notification_params(&child.status, &body.status)),
            )
            .await
            {
                Ok(value) => notifications.push((value, child.id)),
                Err(response) => return response,
            }
        }
        if let Some((kind, title)) = assignee_notice(&child.status, &body.status)
            && auth.user_id != child.assigned_to
            && child.assigned_to != child.assigned_by
        {
            match insert_task_notification_with_params(
                &mut tx,
                child.assigned_to,
                kind,
                title,
                &child.title,
                child.id,
                Some(status_notification_params(&child.status, &body.status)),
            )
            .await
            {
                Ok(value) => notifications.push((value, child.id)),
                Err(response) => return response,
            }
        }
        if body.status == "cancelled" {
            match cancel_slot_of_task_service_in_tx(&mut tx, child.id, auth.user_id).await {
                Ok(value) => cancelled_slots.push(value),
                Err(response) => return response,
            }
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit closing sub-tasks");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    crate::routes::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    for slot in cancelled_slots {
        crate::routes::appointments::publish_cancelled_service_slot(&state, auth.user_id, slot)
            .await;
    }
    for child in &open_children {
        state.audit_sender.try_send(audit::domain_event(
            "update_concierge_operational_item_status",
            Some(auth.user_id),
            "task",
            Some(child.id),
            serde_json::json!({
                "assigned_to": child.assigned_to,
                "status": body.status.as_str(),
                "previous_status": child.status,
                "reason": "parent_closed",
                "parent_task_id": item_id,
            }),
        ));
        publish_operational_child_event(
            &state,
            &auth,
            "concierge_operational_item.updated",
            child.id,
            child.assigned_to,
            serde_json::json!({
                "status": body.status.as_str(),
                "previous_status": child.status,
            }),
        )
        .await;
    }
    for (notification, child_id) in notifications {
        publish_pending_notification(&state, notification, child_id).await;
    }
    for (service_before, child_id) in services_before {
        notify_patient_after_service_task_move(&state, service_before, child_id, auth.user_id)
            .await;
    }

    Json(serde_json::json!({
        "closed_count": open_children.len(),
        "closed_ids": open_children.iter().map(|child| child.id).collect::<Vec<_>>(),
        "skipped_count": skipped_ids.len(),
        "skipped_ids": skipped_ids,
    }))
    .into_response()
}

/// The notification title for the assignee when the author (or a higher
/// role) decides on a task the assignee handed in for review: accepted
/// (completed), returned (back in progress) or cancelled.
fn review_decision_title(previous_status: &str, status: &str) -> Option<&'static str> {
    if previous_status != "review" {
        return None;
    }
    match status {
        "completed" => Some("Task accepted"),
        "in_progress" | "open" => Some("Task returned for rework"),
        "cancelled" => Some("Task cancelled after review"),
        _ => None,
    }
}

/// What the assignee hears when someone else changes its task: the author's
/// decision on handed-in work (Q9), and a cancellation at any stage (QA C-25:
/// a manager learned of a cancelled task only by looking). Kind and title.
fn assignee_notice(previous_status: &str, status: &str) -> Option<(&'static str, &'static str)> {
    if let Some(title) = review_decision_title(previous_status, status) {
        return Some(("operational_task_review_decision", title));
    }
    match (previous_status, status) {
        (_, "cancelled") => Some(("operational_task_cancelled", "Task cancelled")),
        // Concierge QA A F3: a reopened or paused task silently returned to
        // or stopped in the assignee's queue.
        ("completed" | "cancelled", "in_progress" | "open") => {
            Some(("operational_task_reopened", "Task reopened"))
        }
        (_, "on_hold") => Some(("operational_task_paused", "Task paused")),
        _ => None,
    }
}

async fn archive_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
) -> axum::response::Response {
    change_item_archive_state(&state, &auth, item_id, true).await
}

async fn restore_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
) -> axum::response::Response {
    change_item_archive_state(&state, &auth, item_id, false).await
}

async fn change_item_archive_state(
    state: &AppState,
    auth: &AuthUser,
    item_id: Uuid,
    archive: bool,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task archive mutation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.title, task.status,
                  task.archived_at, creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task archive context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = task
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = task
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = task
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let title = task.try_get::<String, _>("title").unwrap_or_default();
    let status = task.try_get::<String, _>("status").unwrap_or_default();
    let archived_at = task
        .try_get::<Option<DateTime<Utc>>, _>("archived_at")
        .unwrap_or_default();
    let scope = match load_task_scope(&mut *tx, auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_mutate_operational_item(auth, assigned_by, &assigned_by_role, scope) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can archive this task",
        );
    }
    if archive && !matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only completed or cancelled tasks can be archived",
        );
    }
    if archive == archived_at.is_some() {
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit idempotent concierge task archive mutation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_item(state, auth, item_id).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
            Err(response) => response,
        };
    }

    let result = sqlx::query(
        r#"UPDATE tasks
           SET archived_at = CASE WHEN $2 THEN now() ELSE NULL END,
               archived_by = CASE WHEN $2 THEN $3 ELSE NULL END,
               updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(archive)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, archive, "change concierge task archive state");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let event_type = if archive { "archived" } else { "restored" };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(event_type)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "status": status,
        "assigned_to": assigned_to,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task archive history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let creator_notification = if auth.user_id != assigned_by {
        let (kind, notification_title) = if archive {
            ("operational_task_archived", "Task archived")
        } else {
            ("operational_task_restored", "Task restored from archive")
        };
        match insert_task_notification(
            &mut tx,
            assigned_by,
            kind,
            notification_title,
            &title,
            item_id,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task archive mutation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let audit_action = if archive {
        "archive_concierge_operational_item"
    } else {
        "restore_concierge_operational_item"
    };
    state.audit_sender.try_send(audit::domain_event(
        audit_action,
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({
            "assigned_to": assigned_to,
            "status": status,
        }),
    ));
    let realtime_event = if archive {
        "concierge_operational_item.archived"
    } else {
        "concierge_operational_item.restored"
    };
    crate::realtime::publish_concierge_operational_task_event(
        state,
        Some(auth.user_id),
        realtime_event,
        item_id,
        assigned_to,
        serde_json::json!({
            "assigned_to": assigned_to,
            "status": status,
            "archived": archive,
        }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(state, notification, item_id).await;
    }
    match load_item(state, auth, item_id).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => response,
    }
}

async fn delete_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task = match sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.title, task.status,
                  task.archived_at,
                  EXISTS(SELECT 1 FROM concierge_operational_task_comments comment WHERE comment.task_id = task.id AND comment.deleted_at IS NULL) AS has_comments,
                  EXISTS(SELECT 1 FROM concierge_operational_task_checklist_items checklist WHERE checklist.task_id = task.id AND checklist.deleted_at IS NULL) AS has_checklist,
                  EXISTS(SELECT 1 FROM concierge_operational_task_attachments attachment WHERE attachment.task_id = task.id AND attachment.deleted_at IS NULL) AS has_attachments,
                  EXISTS(SELECT 1 FROM tasks child WHERE child.parent_task_id = task.id AND child.deleted_at IS NULL) AS has_children,
                  EXISTS(SELECT 1 FROM workflow_checklist_items checklist_link WHERE checklist_link.linked_task_id = task.id) AS workflow_checklist_task,
                  EXISTS(SELECT 1 FROM concierge_expense_submissions exp WHERE exp.task_id = task.id) AS has_expenses,
                  EXISTS(SELECT 1 FROM concierge_service_partner_interactions pi WHERE pi.task_id = task.id)
                      OR EXISTS(SELECT 1 FROM concierge_service_key_events ke WHERE ke.task_id = task.id) AS has_service_history,
                  EXISTS(
                      SELECT 1 FROM concierge_services cs
                      WHERE cs.id = task.concierge_service_id
                        AND cs.billing_status IN ('billed', 'settled')
                  ) AS has_billed_service,
                  creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if task.try_get::<bool, _>("has_expenses").unwrap_or(false) {
        return super::contracts::coded_err(
            StatusCode::CONFLICT,
            "task_has_submitted_expenses",
            "Tasks with submitted concierge expenses cannot be deleted; cancel or archive instead",
        );
    }
    if task
        .try_get::<bool, _>("has_service_history")
        .unwrap_or(false)
    {
        return super::contracts::coded_err(
            StatusCode::CONFLICT,
            "task_has_service_history",
            "Tasks with partner interaction or key custody history cannot be deleted; cancel or archive instead",
        );
    }
    if task
        .try_get::<bool, _>("has_billed_service")
        .unwrap_or(false)
    {
        return super::contracts::coded_err(
            StatusCode::CONFLICT,
            "task_has_billed_service",
            "Tasks linked to a billed or settled concierge service cannot be deleted",
        );
    }
    let assigned_to = task
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = task
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = task
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let title = task.try_get::<String, _>("title").unwrap_or_default();
    let status = task.try_get::<String, _>("status").unwrap_or_default();
    let scope = match load_task_scope(&mut *tx, &auth, item_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let deletion = OperationalItemDeletion {
        assigned_by,
        assigned_by_role: &assigned_by_role,
        scope,
        status: &status,
        archived: task
            .try_get::<Option<DateTime<Utc>>, _>("archived_at")
            .unwrap_or_default()
            .is_some(),
        has_work: task.try_get::<bool, _>("has_comments").unwrap_or(true)
            || task.try_get::<bool, _>("has_checklist").unwrap_or(true)
            || task.try_get::<bool, _>("has_attachments").unwrap_or(true),
        has_children: task.try_get::<bool, _>("has_children").unwrap_or(true),
        workflow_checklist_task: task
            .try_get::<bool, _>("workflow_checklist_task")
            .unwrap_or(true),
    };
    if let Err((status, message)) = validate_operational_item_deletion(&auth, &deletion) {
        if message == WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE {
            return (
                status,
                Json(serde_json::json!({
                    "error": status.canonical_reason().unwrap_or("error"),
                    "code": WORKFLOW_CHECKLIST_TASK_DELETE_CODE,
                    "message": message,
                })),
            )
                .into_response();
        }
        return err(status, message);
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, 'deleted', $2, $3)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(serde_json::json!({
        "assigned_to": assigned_to,
        "assigned_by": assigned_by,
        "previous_status": status,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge task deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let result = sqlx::query(
        r#"UPDATE tasks
           SET deleted_at = now(), deleted_by = $2, status = 'cancelled', updated_at = now()
           WHERE id = $1
             AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "soft delete concierge task");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    // Deleting a worked-on task is a soft deletion. Keep its comments,
    // checklist, attachment metadata and blobs for audit/recovery. Access to
    // these resources still requires a non-deleted parent task.
    let creator_notification = if auth.user_id != assigned_by {
        match insert_task_notification(
            &mut tx,
            assigned_by,
            "operational_task_deleted",
            "Task deleted",
            &title,
            item_id,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "delete_concierge_operational_item",
        Some(auth.user_id),
        "task",
        Some(item_id),
        serde_json::json!({ "assigned_to": assigned_to }),
    ));
    crate::realtime::publish_concierge_operational_task_event(
        &state,
        Some(auth.user_id),
        "concierge_operational_item.deleted",
        item_id,
        assigned_to,
        serde_json::json!({ "assigned_to": assigned_to }),
    )
    .await;
    if let Some(notification) = creator_notification {
        publish_pending_notification(&state, notification, item_id).await;
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn get_item_detail(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    // Loaded before the task row is locked, so the read holds one connection.
    let visibility = match TaskPatientVisibility::load(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task detail");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(response) = lock_item_access(&mut tx, &auth, item_id, false).await {
        return response;
    }
    let item = match load_item_in_transaction(&mut tx, &auth, &visibility, item_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(response) => return response,
    };
    let checklist_rows = match sqlx::query(
        r#"SELECT item.id, item.label, item.position, item.is_completed,
                  item.completed_by, item.completed_at, item.created_by,
                  creator.name AS created_by_name,
                  completer.name AS completed_by_name,
                  item.created_at, item.updated_at
           FROM concierge_operational_task_checklist_items item
           JOIN users creator ON creator.id = item.created_by
           LEFT JOIN users completer ON completer.id = item.completed_by
           WHERE item.task_id = $1 AND item.deleted_at IS NULL
           ORDER BY item.position, item.created_at, item.id"#,
    )
    .bind(item_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task checklist");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let comment_rows = match sqlx::query(
        r#"SELECT comment.id, comment.body, comment.created_by,
                  author.name AS created_by_name, comment.created_at,
                  comment.updated_at, comment.edited_at
           FROM concierge_operational_task_comments comment
           JOIN users author ON author.id = comment.created_by
           WHERE comment.task_id = $1 AND comment.deleted_at IS NULL
           ORDER BY comment.created_at, comment.id"#,
    )
    .bind(item_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task comments");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    // Besides the recorded events (concierge QA A F5 / B S3-2): a task the
    // system created without a "created" event (concierge service start,
    // order checklist) shows its creation, and every expense submitted on
    // the task is listed (vendor only; amounts stay in the expense section,
    // which not every reader of the task sees).
    let event_rows = match sqlx::query(
        r#"SELECT history.id, history.event_type, history.actor_id,
                  history.actor_name, history.payload, history.created_at
           FROM (
               SELECT event.id, event.event_type::text AS event_type, event.actor_id,
                      actor.name AS actor_name, event.payload, event.created_at
               FROM concierge_operational_task_events event
               LEFT JOIN users actor ON actor.id = event.actor_id
               WHERE event.task_id = $1
               UNION ALL
               SELECT task.id, 'created'::text, task.assigned_by,
                      creator.name,
                      jsonb_build_object(
                          'system', true,
                          'concierge_service_id', task.concierge_service_id,
                          'order_id', task.order_id
                      ),
                      task.created_at
               FROM tasks task
               LEFT JOIN users creator ON creator.id = task.assigned_by
               WHERE task.id = $1
                 AND NOT EXISTS (
                     SELECT 1 FROM concierge_operational_task_events created
                     WHERE created.task_id = task.id AND created.event_type = 'created'
                 )
               UNION ALL
               SELECT submission.id, 'expense_submitted'::text, submission.submitted_by,
                      submitter.name,
                      jsonb_build_object('vendor_name', submission.vendor_name),
                      submission.created_at
               FROM concierge_expense_submissions submission
               LEFT JOIN users submitter ON submitter.id = submission.submitted_by
               WHERE submission.task_id = $1
           ) history
           ORDER BY history.created_at DESC, history.id DESC
           LIMIT 200"#,
    )
    .bind(item_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task history");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let attachment_rows = match sqlx::query(
        r#"SELECT attachment.id, attachment.file_name, attachment.mime_type,
                  attachment.file_size, attachment.uploaded_by,
                  uploader.name AS uploaded_by_name, attachment.created_at
           FROM concierge_operational_task_attachments attachment
           JOIN users uploader ON uploader.id = attachment.uploaded_by
           JOIN tasks task ON task.id = attachment.task_id
           WHERE attachment.task_id = $1 AND attachment.deleted_at IS NULL
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
           ORDER BY attachment.created_at, attachment.id"#,
    )
    .bind(item_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task attachments");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task detail read");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    Json(serde_json::json!({
        "item": item,
        "checklist": checklist_rows.iter().filter_map(build_checklist_json).collect::<Vec<_>>(),
        "comments": comment_rows.iter().filter_map(build_comment_json).collect::<Vec<_>>(),
        "history": event_rows.iter().filter_map(build_history_json).collect::<Vec<_>>(),
        "attachments": attachment_rows.iter().filter_map(build_attachment_json).collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn add_comment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<AddCommentRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let comment_body = body.body.trim();
    if comment_body.is_empty() || comment_body.chars().count() > 4_000 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Comment is required (max 4000)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge task comment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (assigned_by, task_title) = match sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT assigned_by, title
           FROM tasks
           WHERE id = $1 AND task_scope IN ('general', 'concierge_operational')
             AND deleted_at IS NULL AND archived_at IS NULL"#,
    )
    .bind(item_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Operational item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge task comment notification context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let inserted_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_operational_task_comments (
               task_id, body, created_by, request_id
           ) VALUES ($1, $2, $3, $4)
           ON CONFLICT (task_id, request_id) DO NOTHING
           RETURNING id"#,
    )
    .bind(item_id)
    .bind(comment_body)
    .bind(auth.user_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "insert concierge task comment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let inserted = inserted_id.is_some();
    let comment_id = if let Some(value) = inserted_id {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, request_id, payload
               ) VALUES ($1, 'comment_added', $2, $3, $4)"#,
        )
        .bind(item_id)
        .bind(auth.user_id)
        .bind(body.request_id)
        .bind(serde_json::json!({ "comment_id": value }))
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, item_id = %item_id, "record concierge task comment history");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        value
    } else {
        let existing = match sqlx::query(
            r#"SELECT id, body, created_by
               FROM concierge_operational_task_comments
               WHERE task_id = $1 AND request_id = $2"#,
        )
        .bind(item_id)
        .bind(body.request_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::CONFLICT, "Request replay could not be resolved"),
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "load replayed concierge task comment");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if existing.try_get::<String, _>("body").ok().as_deref() != Some(comment_body)
            || existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        existing
            .try_get::<Uuid, _>("id")
            .unwrap_or_else(|_| Uuid::nil())
    };
    let comment = match load_comment_in_transaction(&mut tx, comment_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(response) => return response,
    };
    let mut comment_notifications = Vec::new();
    if inserted {
        let mut recipient_ids = Vec::new();
        for recipient_id in [assigned_by, assigned_to] {
            if recipient_id != auth.user_id
                && recipient_id != Uuid::nil()
                && !recipient_ids.contains(&recipient_id)
            {
                recipient_ids.push(recipient_id);
            }
        }
        for recipient_id in recipient_ids {
            match insert_task_notification(
                &mut tx,
                recipient_id,
                "operational_task_comment_added",
                "New task comment",
                &task_title,
                item_id,
            )
            .await
            {
                Ok(value) => comment_notifications.push(value),
                Err(response) => return response,
            }
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge task comment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if inserted {
        publish_operational_child_event(
            &state,
            &auth,
            "concierge_operational_item.comment_added",
            item_id,
            assigned_to,
            serde_json::json!({ "comment_id": comment_id }),
        )
        .await;
    }
    for notification in comment_notifications {
        publish_pending_notification(&state, notification, item_id).await;
    }
    Json(comment).into_response()
}

async fn update_comment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, comment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateCommentRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let comment_body = body.body.trim();
    if comment_body.is_empty() || comment_body.chars().count() > 4_000 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Comment is required (max 4000)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge comment update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge comment update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let comment_id_text = comment_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "comment_edited"
            || payload.get("comment_id").and_then(|value| value.as_str())
                != Some(comment_id_text.as_str())
            || payload.get("body").and_then(|value| value.as_str()) != Some(comment_body)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let comment = match load_comment_in_transaction(&mut tx, comment_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
            Err(response) => return response,
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge comment update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return Json(comment).into_response();
    }
    let existing = match sqlx::query(
        r#"SELECT body, created_by
           FROM concierge_operational_task_comments
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "load concierge comment for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id) {
        return err(StatusCode::FORBIDDEN, "Only the comment author can edit it");
    }
    let previous_body = existing.try_get::<String, _>("body").unwrap_or_default();
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_comments
           SET body = $3, updated_at = now(), edited_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .bind(comment_body)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "update concierge comment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'comment_edited', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "comment_id": comment_id,
        "previous_body": previous_body,
        "body": comment_body,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "record concierge comment update history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let comment = match load_comment_in_transaction(&mut tx, comment_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge comment update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.comment_edited",
        item_id,
        assigned_to,
        serde_json::json!({ "comment_id": comment_id }),
    )
    .await;
    Json(comment).into_response()
}

async fn delete_comment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, comment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ChildDeleteRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge comment deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge comment deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let comment_id_text = comment_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "comment_deleted"
            || payload.get("comment_id").and_then(|value| value.as_str())
                != Some(comment_id_text.as_str())
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge comment deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return StatusCode::NO_CONTENT.into_response();
    }
    let existing = match sqlx::query(
        r#"SELECT body, created_by
           FROM concierge_operational_task_comments
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Comment not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "load concierge comment for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the comment author can delete it",
        );
    }
    let previous_body = existing.try_get::<String, _>("body").unwrap_or_default();
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_comments
           SET deleted_at = now(), deleted_by = $3, updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(comment_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "delete concierge comment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'comment_deleted', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({ "comment_id": comment_id, "previous_body": previous_body }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, comment_id = %comment_id, "record concierge comment deletion history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge comment deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.comment_deleted",
        item_id,
        assigned_to,
        serde_json::json!({ "comment_id": comment_id }),
    )
    .await;
    StatusCode::NO_CONTENT.into_response()
}

async fn add_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    Json(body): Json<AddChecklistItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 500 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Checklist label is required (max 500)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let inserted_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_operational_task_checklist_items (
               task_id, label, position, created_by, request_id
           ) VALUES (
               $1, $2,
               COALESCE((SELECT MAX(position) + 1 FROM concierge_operational_task_checklist_items WHERE task_id = $1), 0),
               $3, $4
           )
           ON CONFLICT (task_id, request_id) DO NOTHING
           RETURNING id"#,
    )
    .bind(item_id)
    .bind(label)
    .bind(auth.user_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "insert concierge checklist item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let inserted = inserted_id.is_some();
    let checklist_id = if let Some(value) = inserted_id {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, request_id, payload
               ) VALUES ($1, 'checklist_item_added', $2, $3, $4)"#,
        )
        .bind(item_id)
        .bind(auth.user_id)
        .bind(body.request_id)
        .bind(serde_json::json!({ "checklist_id": value, "label": label }))
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, item_id = %item_id, "record concierge checklist history");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        value
    } else {
        let existing = match sqlx::query(
            r#"SELECT id, label, created_by
               FROM concierge_operational_task_checklist_items
               WHERE task_id = $1 AND request_id = $2"#,
        )
        .bind(item_id)
        .bind(body.request_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::CONFLICT, "Request replay could not be resolved"),
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "load replayed concierge checklist item");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if existing.try_get::<String, _>("label").ok().as_deref() != Some(label)
            || existing.try_get::<Uuid, _>("created_by").ok() != Some(auth.user_id)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        existing
            .try_get::<Uuid, _>("id")
            .unwrap_or_else(|_| Uuid::nil())
    };
    let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if inserted {
        publish_operational_child_event(
            &state,
            &auth,
            "concierge_operational_item.checklist_item_added",
            item_id,
            assigned_to,
            serde_json::json!({ "checklist_id": checklist_id }),
        )
        .await;
    }
    Json(checklist_item).into_response()
}

async fn update_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, checklist_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateChecklistItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 500 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Checklist label is required (max 500)",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge checklist update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let checklist_id_text = checklist_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "checklist_item_edited"
            || payload.get("checklist_id").and_then(|value| value.as_str())
                != Some(checklist_id_text.as_str())
            || payload.get("label").and_then(|value| value.as_str()) != Some(label)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
            Err(response) => return response,
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist update replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return Json(checklist_item).into_response();
    }
    let (previous_label, step_author) = match sqlx::query_as::<_, (String, Uuid)>(
        r#"SELECT label, created_by
           FROM concierge_operational_task_checklist_items
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "load concierge checklist item for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if step_author != auth.user_id {
        let manages_task = match actor_manages_task(&mut tx, &auth, item_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_edit_checklist_step(auth.user_id, step_author, manages_task) {
            return err(StatusCode::FORBIDDEN, CHECKLIST_STEP_AUTHOR_ONLY);
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_checklist_items
           SET label = $3, updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .bind(label)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "update concierge checklist item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'checklist_item_edited', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "checklist_id": checklist_id,
        "previous_label": previous_label,
        "label": label,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "record concierge checklist update history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.checklist_item_edited",
        item_id,
        assigned_to,
        serde_json::json!({ "checklist_id": checklist_id }),
    )
    .await;
    Json(checklist_item).into_response()
}

async fn delete_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, checklist_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ChildDeleteRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge checklist deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        let checklist_id_text = checklist_id.to_string();
        if replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default()
            != "checklist_item_deleted"
            || payload.get("checklist_id").and_then(|value| value.as_str())
                != Some(checklist_id_text.as_str())
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist deletion replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return StatusCode::NO_CONTENT.into_response();
    }
    let (previous_label, step_author) = match sqlx::query_as::<_, (String, Uuid)>(
        r#"SELECT label, created_by
           FROM concierge_operational_task_checklist_items
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "load concierge checklist item for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if step_author != auth.user_id {
        let manages_task = match actor_manages_task(&mut tx, &auth, item_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !can_edit_checklist_step(auth.user_id, step_author, manages_task) {
            return err(StatusCode::FORBIDDEN, CHECKLIST_STEP_AUTHOR_ONLY);
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_operational_task_checklist_items
           SET deleted_at = now(), deleted_by = $3, updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "delete concierge checklist item");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'checklist_item_deleted', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "checklist_id": checklist_id,
        "previous_label": previous_label,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "record concierge checklist deletion history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.checklist_item_deleted",
        item_id,
        assigned_to,
        serde_json::json!({ "checklist_id": checklist_id }),
    )
    .await;
    StatusCode::NO_CONTENT.into_response()
}

async fn toggle_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, checklist_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ToggleChecklistItemRequest>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "begin concierge checklist toggle");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_to = match lock_item_access(&mut tx, &auth, item_id, true).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let replay = match sqlx::query(
        r#"SELECT event_type, payload
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(item_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "load concierge checklist replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(replay) = replay {
        let event_type = replay
            .try_get::<String, _>("event_type")
            .unwrap_or_default();
        let checklist_id_text = checklist_id.to_string();
        let payload = replay
            .try_get::<serde_json::Value, _>("payload")
            .unwrap_or_else(|_| serde_json::json!({}));
        if event_type != "checklist_item_toggled"
            || payload.get("checklist_id").and_then(|value| value.as_str())
                != Some(checklist_id_text.as_str())
            || payload.get("completed").and_then(|value| value.as_bool()) != Some(body.completed)
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        let checklist_item = match load_checklist_item_in_transaction(&mut tx, checklist_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
            Err(response) => return response,
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist toggle replay");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return Json(checklist_item).into_response();
    }
    let (updated, toggled_label) = match sqlx::query_as::<_, (Uuid, String)>(
        r#"UPDATE concierge_operational_task_checklist_items
           SET is_completed = $3,
               completed_by = CASE WHEN $3 THEN $4 ELSE NULL END,
               completed_at = CASE WHEN $3 THEN now() ELSE NULL END,
               updated_at = now()
           WHERE id = $2 AND task_id = $1 AND deleted_at IS NULL
           RETURNING id, label"#,
    )
    .bind(item_id)
    .bind(checklist_id)
    .bind(body.completed)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, checklist_id = %checklist_id, "toggle concierge checklist item");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, request_id, payload
           ) VALUES ($1, 'checklist_item_toggled', $2, $3, $4)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(body.request_id)
    .bind(serde_json::json!({
        "checklist_id": checklist_id,
        "completed": body.completed,
        "label": toggled_label,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, item_id = %item_id, "record concierge checklist toggle history");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let checklist_item = match load_checklist_item_in_transaction(&mut tx, updated).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Checklist item not found"),
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, item_id = %item_id, "commit concierge checklist toggle");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_operational_child_event(
        &state,
        &auth,
        "concierge_operational_item.checklist_item_toggled",
        item_id,
        assigned_to,
        serde_json::json!({
            "checklist_id": checklist_id,
            "completed": body.completed,
        }),
    )
    .await;
    Json(checklist_item).into_response()
}

fn can_access_recommendation_tasks(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::CeoAssistant | Role::PatientManager)
}

async fn lock_item_access(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    item_id: Uuid,
    for_update: bool,
) -> Result<Uuid, axum::response::Response> {
    let query = if for_update {
        r#"SELECT task.assigned_to, task.assigned_by, creator.role AS assigned_by_role,
                  task.patient_id,
                  task.patient_id IS NOT NULL AS has_patient,
                  task.archived_at IS NOT NULL AS archived,
                  EXISTS (
                      SELECT 1
                      FROM crm_projects visible_project
                      WHERE visible_project.id = task.project_id
                        AND visible_project.archived_at IS NULL
                        AND (
                            CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                            OR EXISTS (
                                SELECT 1 FROM crm_project_members visible_member
                                WHERE visible_member.project_id = visible_project.id
                                  AND visible_member.user_id = $2
                            )) END
                        )
                  ) AS project_access,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments visible_assignment
                      WHERE visible_assignment.patient_id = task.patient_id
                        AND visible_assignment.user_id = $2
                        AND visible_assignment.revoked_at IS NULL
                  ) AS patient_access
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $3::bool)
           FOR UPDATE OF task"#
    } else {
        r#"SELECT task.assigned_to, task.assigned_by, creator.role AS assigned_by_role,
                  task.patient_id,
                  task.patient_id IS NOT NULL AS has_patient,
                  EXISTS (
                      SELECT 1
                      FROM crm_projects visible_project
                      WHERE visible_project.id = task.project_id
                        AND visible_project.archived_at IS NULL
                        AND (
                            CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                            OR EXISTS (
                                SELECT 1 FROM crm_project_members visible_member
                                WHERE visible_member.project_id = visible_project.id
                                  AND visible_member.user_id = $2
                            )) END
                        )
                  ) AS project_access,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments visible_assignment
                      WHERE visible_assignment.patient_id = task.patient_id
                        AND visible_assignment.user_id = $2
                        AND visible_assignment.revoked_at IS NULL
                  ) AS patient_access
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $3::bool)
           FOR SHARE OF task"#
    };
    let row = sqlx::query(query)
        .bind(item_id)
        .bind(auth.user_id)
        .bind(can_access_recommendation_tasks(auth.role))
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, item_id = %item_id, "authorize concierge task access");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Operational item not found"))?;
    let assigned_to = row
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = row
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = row
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let patient_denied = is_patient_explicitly_denied(&mut **tx, auth, patient_id).await?;
    let scope = TaskScope::from_row(&row).with_patient_denied(patient_denied);
    let allowed = if for_update {
        can_collaborate_on_operational_item(
            auth,
            assigned_to,
            assigned_by,
            &assigned_by_role,
            scope,
        )
    } else {
        can_view_operational_item(auth, assigned_to, assigned_by, &assigned_by_role, scope)
    };
    if !allowed {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Only the task assignee, creator, project member, or a higher role can access this task",
        ));
    }
    // Concierge QA A F7: a change to an archived task answered 404 although
    // the task exists; the caller who may work on it learns why instead.
    if for_update && row.try_get::<bool, _>("archived").unwrap_or(false) {
        return Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Conflict",
                "code": "task_archived",
                "message": "The task is archived; restore it before changing it",
            })),
        )
            .into_response());
    }
    Ok(assigned_to)
}

async fn ensure_operational_view_access(
    state: &AppState,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, creator.role AS assigned_by_role,
                  task.patient_id,
                  task.patient_id IS NOT NULL AS has_patient,
                  EXISTS (
                      SELECT 1
                      FROM crm_projects visible_project
                      WHERE visible_project.id = task.project_id
                        AND visible_project.archived_at IS NULL
                        AND (
                            CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                            OR EXISTS (
                                SELECT 1 FROM crm_project_members visible_member
                                WHERE visible_member.project_id = visible_project.id
                                  AND visible_member.user_id = $2
                            )) END
                        )
                  ) AS project_access,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments visible_assignment
                      WHERE visible_assignment.patient_id = task.patient_id
                        AND visible_assignment.user_id = $2
                        AND visible_assignment.revoked_at IS NULL
                  ) AS patient_access
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $3::bool)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "validate operational task for attachment access");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Operational item not found"))?;
    let assigned_to = row
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = row
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = row
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let patient_denied = is_patient_explicitly_denied(&state.db, auth, patient_id).await?;
    let scope = TaskScope::from_row(&row).with_patient_denied(patient_denied);
    if !can_view_operational_item(auth, assigned_to, assigned_by, &assigned_by_role, scope) {
        return Err(err(StatusCode::FORBIDDEN, "Forbidden"));
    }
    Ok(())
}

/// Files of a task: the creator or a higher role manages all of them; the
/// assignee attaches files to its own task (to document its work) and removes
/// only the files it uploaded itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttachmentAccess {
    Manage,
    AssigneeUploads,
}

fn attachment_access(
    auth: &AuthUser,
    assigned_to: Uuid,
    assigned_by: Uuid,
    assigned_by_role: &str,
    scope: TaskScope,
) -> Option<AttachmentAccess> {
    if can_mutate_operational_item(auth, assigned_by, assigned_by_role, scope) {
        Some(AttachmentAccess::Manage)
    } else if auth.user_id == assigned_to {
        Some(AttachmentAccess::AssigneeUploads)
    } else {
        None
    }
}

const ATTACHMENT_ACCESS_DENIED: &str =
    "Only the task assignee, creator, or a higher role can change attachments";

async fn ensure_operational_attachment_upload_access(
    state: &AppState,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND task.archived_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "pre-authorize operational attachment upload");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Operational item not found"))?;
    let assigned_to = row
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = row
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = row
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let scope = load_task_scope(&state.db, auth, item_id).await?;
    if attachment_access(auth, assigned_to, assigned_by, &assigned_by_role, scope).is_none() {
        return Err(err(StatusCode::FORBIDDEN, ATTACHMENT_ACCESS_DENIED));
    }
    Ok(())
}

async fn lock_task_attachment_context(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<(TaskMutationContext, AttachmentAccess), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, task.title,
                  creator.role AS assigned_by_role
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND task.archived_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $2::bool)
           FOR UPDATE OF task"#,
    )
    .bind(item_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "authorize operational task attachment mutation");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Operational item not found"))?;
    let assigned_to = row
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = row
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = row
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let scope = load_task_scope(&mut **tx, auth, item_id).await?;
    let Some(access) = attachment_access(auth, assigned_to, assigned_by, &assigned_by_role, scope)
    else {
        return Err(err(StatusCode::FORBIDDEN, ATTACHMENT_ACCESS_DENIED));
    };
    Ok((
        TaskMutationContext {
            assigned_to,
            assigned_by,
            title: row.try_get::<String, _>("title").unwrap_or_default(),
        },
        access,
    ))
}

async fn load_attachments(
    state: &AppState,
    item_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT attachment.id, attachment.file_name, attachment.mime_type,
                  attachment.file_size, attachment.uploaded_by,
                  uploader.name AS uploaded_by_name, attachment.created_at
           FROM concierge_operational_task_attachments attachment
           JOIN users uploader ON uploader.id = attachment.uploaded_by
           JOIN tasks task ON task.id = attachment.task_id
           WHERE attachment.task_id = $1 AND attachment.deleted_at IS NULL
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
           ORDER BY attachment.created_at, attachment.id"#,
    )
    .bind(item_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "load operational task attachments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load attachments",
        )
    })?;
    Ok(rows.iter().filter_map(build_attachment_json).collect())
}

async fn load_attachment(
    state: &AppState,
    item_id: Uuid,
    attachment_id: Uuid,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT attachment.id, attachment.file_name, attachment.mime_type,
                  attachment.file_size, attachment.uploaded_by,
                  uploader.name AS uploaded_by_name, attachment.created_at
           FROM concierge_operational_task_attachments attachment
           JOIN users uploader ON uploader.id = attachment.uploaded_by
           JOIN tasks task ON task.id = attachment.task_id
           WHERE attachment.id = $1 AND attachment.task_id = $2
             AND attachment.deleted_at IS NULL
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL"#,
    )
    .bind(attachment_id)
    .bind(item_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, attachment_id = %attachment_id, "load operational task attachment response");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load attachment")
    })?;
    Ok(row.as_ref().and_then(build_attachment_json))
}

fn build_attachment_json(row: &sqlx::postgres::PgRow) -> Option<serde_json::Value> {
    Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "file_name": row.try_get::<String, _>("file_name").ok()?,
        "mime_type": row.try_get::<String, _>("mime_type").unwrap_or_default(),
        "file_size": row.try_get::<i64, _>("file_size").unwrap_or_default(),
        "uploaded_by": row.try_get::<Uuid, _>("uploaded_by").ok()?,
        "uploaded_by_name": row.try_get::<String, _>("uploaded_by_name").unwrap_or_default(),
        "created_at": format_datetime(row, "created_at"),
    }))
}

async fn load_comment_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    comment_id: Uuid,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let row = sqlx::query(COMMENT_RESPONSE_QUERY)
        .bind(comment_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, comment_id = %comment_id, "load concierge task comment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(row.as_ref().and_then(build_comment_json))
}

async fn load_checklist_item_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    checklist_id: Uuid,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let row = sqlx::query(CHECKLIST_ITEM_RESPONSE_QUERY)
        .bind(checklist_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, checklist_id = %checklist_id, "load concierge checklist item");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(row.as_ref().and_then(build_checklist_json))
}

fn build_checklist_json(row: &sqlx::postgres::PgRow) -> Option<serde_json::Value> {
    Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "label": row.try_get::<String, _>("label").ok()?,
        "position": row.try_get::<i32, _>("position").unwrap_or_default(),
        "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or_default(),
        "completed_by": row.try_get::<Option<Uuid>, _>("completed_by").unwrap_or_default(),
        "completed_by_name": row.try_get::<Option<String>, _>("completed_by_name").unwrap_or_default(),
        "completed_at": format_datetime(row, "completed_at"),
        "created_by": row.try_get::<Uuid, _>("created_by").ok()?,
        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
        "created_at": format_datetime(row, "created_at"),
        "updated_at": format_datetime(row, "updated_at"),
    }))
}

fn build_comment_json(row: &sqlx::postgres::PgRow) -> Option<serde_json::Value> {
    Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "body": row.try_get::<String, _>("body").ok()?,
        "created_by": row.try_get::<Uuid, _>("created_by").ok()?,
        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
        "created_at": format_datetime(row, "created_at"),
        "updated_at": format_datetime(row, "updated_at"),
        "edited_at": format_datetime(row, "edited_at"),
    }))
}

fn build_history_json(row: &sqlx::postgres::PgRow) -> Option<serde_json::Value> {
    Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "event_type": row.try_get::<String, _>("event_type").ok()?,
        "actor_id": row.try_get::<Option<Uuid>, _>("actor_id").unwrap_or_default(),
        "actor_name": row.try_get::<Option<String>, _>("actor_name").unwrap_or_default(),
        "payload": row.try_get::<serde_json::Value, _>("payload").unwrap_or_else(|_| serde_json::json!({})),
        "created_at": format_datetime(row, "created_at"),
    }))
}

async fn resolve_assignee(
    state: &AppState,
    auth: &AuthUser,
    requested: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    let assigned_to = requested_assignee(auth, requested)?;

    let assignee_role = sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true AND role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')",
    )
    .bind(assigned_to)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, assigned_to = %assigned_to, "validate operational item assignee");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(assignee_role) = assignee_role else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "assigned_to must reference an active task-manager user",
        ));
    };
    if !can_assign_operational_role(auth.role, &assignee_role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Tasks can only be assigned to the same or a lower role",
        ));
    }
    Ok(assigned_to)
}

#[allow(clippy::result_large_err)]
fn requested_assignee(
    auth: &AuthUser,
    requested: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    Ok(requested.unwrap_or(auth.user_id))
}

async fn validate_active_operational_assignee_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    actor_role: Role,
    assigned_to: Uuid,
) -> Result<(), axum::response::Response> {
    let assignee_role = sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true AND role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')",
    )
    .bind(assigned_to)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, assigned_to = %assigned_to, "validate operational item assignee");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(assignee_role) = assignee_role else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "assigned_to must reference an active task-manager user",
        ));
    };
    if !can_assign_operational_role(actor_role, &assignee_role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Tasks can only be assigned to the same or a lower role",
        ));
    }
    Ok(())
}

fn can_link_concierge_service(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::PatientManager | Role::Concierge)
}

async fn ensure_no_open_translation_request_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Uuid,
) -> Result<(), axum::response::Response> {
    let open_translation_request: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM tasks t
               JOIN document_translation_requests dtr
                 ON dtr.id = t.source_translation_request_id
               WHERE t.id = $1
                 AND dtr.status IN ('pending', 'in_progress')
           )"#,
    )
    .bind(item_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "check linked translation request status");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if open_translation_request {
        return Err(err_with_code(
            StatusCode::CONFLICT,
            "translation_request_open",
            "Complete or cancel the linked translation request under /documents/translation-requests instead of closing this task directly",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn ensure_service_assignment_in_transaction(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    service_id: Uuid,
    assigned_to: Uuid,
    requested_patient_id: Option<Uuid>,
    allow_reassignment: bool,
) -> Result<(), axum::response::Response> {
    if !can_link_concierge_service(auth.role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Your role cannot link tasks to concierge services",
        ));
    }
    let service = sqlx::query(
        r#"SELECT cs.patient_id,
                  cs.assigned_concierge_id,
                  (cs.provider_id IS NULL OR p.provider_type = 'non_medical')
                  AND (cs.appointment_id IS NULL OR a.appointment_type = 'non_medical')
                      AS is_non_medical
           FROM concierge_services cs
           LEFT JOIN providers p ON p.id = cs.provider_id
           LEFT JOIN appointments a ON a.id = cs.appointment_id
           WHERE cs.id = $1
           FOR UPDATE OF cs"#,
    )
    .bind(service_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "validate operational service link");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(service) = service else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id must reference an assigned non-medical service",
        ));
    };
    let service_patient_id = service
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    if requested_patient_id.is_some_and(|patient_id| patient_id != service_patient_id) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id does not belong to the selected patient",
        ));
    }
    if is_patient_explicitly_denied(&mut **tx, auth, Some(service_patient_id)).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "A task can only link a concierge service for a patient you have access to",
        ));
    }
    if !service
        .try_get::<bool, _>("is_non_medical")
        .unwrap_or(false)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id must reference an assigned non-medical service",
        ));
    }
    let current_assignee = service
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    // The concierge the service is assigned to already works on it: a task on
    // the own service names no patient the author could not see before.
    if current_assignee != Some(auth.user_id) {
        ensure_task_patient_access(state, auth, service_patient_id).await?;
    }
    if current_assignee == Some(assigned_to) {
        return Ok(());
    }
    if current_assignee.is_some() && !allow_reassignment {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_id must reference an assigned non-medical service",
        ));
    }
    let assignee_is_concierge = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND is_active = true AND role = 'concierge')",
    )
    .bind(assigned_to)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, assigned_to = %assigned_to, "check concierge role for linked service task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if !assignee_is_concierge {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A task linked to a concierge service must be assigned to an active concierge",
        ));
    }
    sqlx::query(
        r#"UPDATE concierge_services
           SET assigned_concierge_id = $2,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(service_id)
    .bind(assigned_to)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, assigned_to = %assigned_to, "synchronize operational service assignee");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(())
}

async fn ensure_service_not_converted_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
    current_task_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let already_converted = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM tasks task
               WHERE task.concierge_service_id = $1
                 AND task.task_scope IN ('general', 'concierge_operational')
                 AND task.deleted_at IS NULL
                 AND ($2::uuid IS NULL OR task.id <> $2)
           )"#,
    )
    .bind(service_id)
    .bind(current_task_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "check concierge service task conversion");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if already_converted {
        return Err(err(
            StatusCode::CONFLICT,
            "Concierge service request already converted to a task",
        ));
    }
    // The service follows its task: a new task would reopen a closed service
    // behind the back of the people who closed it.
    let closed = sqlx::query_scalar::<_, bool>(
        r#"SELECT service.status IN ('completed', 'cancelled')
           FROM concierge_services service
           WHERE service.id = $1
             AND NOT EXISTS (
                 SELECT 1 FROM tasks task
                 WHERE task.id = $2 AND task.concierge_service_id = service.id
             )"#,
    )
    .bind(service_id)
    .bind(current_task_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "check closed concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if closed == Some(true) {
        return Err(err(
            StatusCode::CONFLICT,
            "The concierge service is already closed; reopen it before linking a task",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::result_large_err)]
fn validate_item_fields(
    kind: &str,
    title: &str,
    note: Option<&str>,
    concierge_service_id: Option<Uuid>,
    due_at: Option<&str>,
    starts_at: Option<&str>,
    ends_at: Option<&str>,
    location: Option<&str>,
    priority: &str,
    reminder_at: Option<&str>,
    task_audience: &str,
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    project_id: Option<Uuid>,
    external_assignee_type: Option<&str>,
    external_assignee_name: Option<&str>,
    external_assignee_phone: Option<&str>,
    external_assignee_email: Option<&str>,
) -> Result<ValidatedItemFields, axum::response::Response> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 255 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Title is required (max 255)",
        ));
    }
    if !is_valid_kind(kind) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid kind"));
    }
    if !is_valid_priority(priority) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid priority"));
    }
    let note = normalize_text(note, 4_000, "Note is too long")?;
    let location = normalize_text(location, 500, "Location is too long")?;
    let due_at = parse_datetime(due_at, "Invalid due_at (RFC3339)")?;
    let starts_at = parse_datetime(starts_at, "Invalid starts_at (RFC3339)")?;
    let ends_at = parse_datetime(ends_at, "Invalid ends_at (RFC3339)")?;
    let reminder_at = parse_datetime(reminder_at, "Invalid reminder_at (RFC3339)")?;
    if !is_valid_audience(task_audience) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid task_audience",
        ));
    }
    let mut external_assignee_type = normalize_text(
        external_assignee_type,
        50,
        "External assignee type is too long",
    )?;
    let mut external_assignee_name = normalize_text(
        external_assignee_name,
        255,
        "External assignee name is too long",
    )?;
    let mut external_assignee_phone = normalize_text(
        external_assignee_phone,
        100,
        "External assignee phone is too long",
    )?;
    let mut external_assignee_email = normalize_text(
        external_assignee_email,
        255,
        "External assignee email is too long",
    )?;
    if task_audience == "external" {
        if !external_assignee_type
            .as_deref()
            .is_some_and(is_valid_external_assignee_type)
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid external_assignee_type",
            ));
        }
        if external_assignee_name.is_none() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "external_assignee_name is required",
            ));
        }
        if external_assignee_email
            .as_deref()
            .is_some_and(|value| !crate::email_address::is_valid_email(value))
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid external_assignee_email",
            ));
        }
    } else {
        external_assignee_type = None;
        external_assignee_name = None;
        external_assignee_phone = None;
        external_assignee_email = None;
    }

    if kind == "event" {
        if starts_at.is_none() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "starts_at is required for an event",
            ));
        }
        if due_at.is_some() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "due_at is only allowed for a task",
            ));
        }
    } else if ends_at.is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ends_at is only allowed for an event; use due_at for a task",
        ));
    }
    if kind == "task"
        && let (Some(start), Some(end)) = (starts_at.as_ref(), due_at.as_ref())
        && end <= start
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "due_at must be after starts_at",
        ));
    }
    if ends_at.is_some() && starts_at.is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "starts_at is required with ends_at",
        ));
    }
    if let (Some(start), Some(end)) = (starts_at.as_ref(), ends_at.as_ref())
        && end <= start
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ends_at must be after starts_at",
        ));
    }

    Ok(ValidatedItemFields {
        kind: kind.to_string(),
        title: title.to_string(),
        note,
        concierge_service_id,
        due_at,
        starts_at,
        ends_at,
        location,
        priority: priority.to_string(),
        reminder_at,
        task_audience: task_audience.to_string(),
        patient_id,
        provider_id,
        project_id,
        external_assignee_type,
        external_assignee_name,
        external_assignee_phone,
        external_assignee_email,
    })
}

async fn ensure_project_access_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    project_id: Uuid,
    actor_id: Uuid,
    is_ceo: bool,
    is_concierge: bool,
) -> Result<(), axum::response::Response> {
    let accessible = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
             SELECT 1
             FROM crm_projects project
             WHERE project.id = $1
               AND project.archived_at IS NULL
               AND (CASE WHEN $4::boolean THEN project.created_by = $3 ELSE ($2::boolean OR project.owner_id = $3 OR EXISTS (
                 SELECT 1 FROM crm_project_members member
                 WHERE member.project_id = project.id AND member.user_id = $3
               )) END)
           )"#,
    )
    .bind(project_id)
    .bind(is_ceo)
    .bind(actor_id)
    .bind(is_concierge)
    .fetch_one(&mut **tx)
    .await
    .unwrap_or(false);
    if accessible {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "project_id must reference an accessible project",
        ))
    }
}

fn create_item_payload_fingerprint(assigned_to: Uuid, fields: &ValidatedItemFields) -> String {
    let payload = serde_json::json!({
        "assigned_to": assigned_to,
        "kind": fields.kind,
        "title": fields.title,
        "note": fields.note,
        "concierge_service_id": fields.concierge_service_id,
        "due_at": fields.due_at.as_ref().map(DateTime::to_rfc3339),
        "starts_at": fields.starts_at.as_ref().map(DateTime::to_rfc3339),
        "ends_at": fields.ends_at.as_ref().map(DateTime::to_rfc3339),
        "location": fields.location,
        "priority": fields.priority,
        "reminder_at": fields.reminder_at.as_ref().map(DateTime::to_rfc3339),
        "task_audience": fields.task_audience,
        "patient_id": fields.patient_id,
        "provider_id": fields.provider_id,
        "project_id": fields.project_id,
        "external_assignee_type": fields.external_assignee_type,
        "external_assignee_name": fields.external_assignee_name,
        "external_assignee_phone": fields.external_assignee_phone,
        "external_assignee_email": fields.external_assignee_email,
    });
    format!(
        "sha256:{}",
        hex::encode(Sha256::digest(payload.to_string().as_bytes())),
    )
}

#[allow(clippy::result_large_err)]
fn normalize_text(
    value: Option<&str>,
    max_len: usize,
    message: &'static str,
) -> Result<Option<String>, axum::response::Response> {
    let value = value.map(str::trim).filter(|value| !value.is_empty());
    if value.is_some_and(|value| value.chars().count() > max_len) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }
    Ok(value.map(str::to_string))
}

#[allow(clippy::result_large_err)]
fn parse_datetime(
    value: Option<&str>,
    message: &'static str,
) -> Result<Option<DateTime<Utc>>, axum::response::Response> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => DateTime::parse_from_rfc3339(value)
            .map(|value| Some(value.with_timezone(&Utc)))
            .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, message)),
        None => Ok(None),
    }
}

async fn load_item(
    state: &AppState,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let row = sqlx::query(OPERATIONAL_ITEM_RESPONSE_QUERY)
        .bind(item_id)
        .bind(auth.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, item_id = %item_id, "load concierge operational item response");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    let Some(row) = row else {
        return Ok(None);
    };
    let visibility = TaskPatientVisibility::load(state, auth).await?;
    Ok(build_item_json(auth, &visibility, &row))
}

async fn load_item_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    visibility: &TaskPatientVisibility,
    item_id: Uuid,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    let row = sqlx::query(OPERATIONAL_ITEM_RESPONSE_QUERY)
        .bind(item_id)
        .bind(auth.user_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, item_id = %item_id, "load locked concierge operational item response");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(row
        .as_ref()
        .and_then(|row| build_item_json(auth, visibility, row)))
}

/// Item payload for `auth`: `can_manage` tells the client whether the caller
/// may edit, close, archive or delete the task (creator or a higher role
/// whose reach covers it), so the UI offers only what the server accepts.
/// The patient's name and birth date are left out for a caller who may not
/// open the patient (see `TaskPatientVisibility`).
fn build_item_json(
    auth: &AuthUser,
    visibility: &TaskPatientVisibility,
    row: &sqlx::postgres::PgRow,
) -> Option<serde_json::Value> {
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if patient_id.is_some_and(|id| visibility.is_explicitly_denied(id)) {
        return None;
    }
    let patient_visible = patient_id.is_some_and(|id| visibility.allows(id));
    let assigned_by_role = row
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let can_manage = can_mutate_operational_item(
        auth,
        row.try_get::<Uuid, _>("assigned_by").ok()?,
        &assigned_by_role,
        TaskScope::from_row(row),
    );
    Some(serde_json::json!({
        "can_manage": can_manage,
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "kind": row.try_get::<String, _>("task_kind").ok()?,
        "parent_task_id": row.try_get::<Option<Uuid>, _>("parent_task_id").unwrap_or_default(),
        "child_count": row.try_get::<i64, _>("child_count").unwrap_or_default(),
        "child_completed_count": row.try_get::<i64, _>("child_completed_count").unwrap_or_default(),
        "child_open_count": row.try_get::<i64, _>("child_open_count").unwrap_or_default(),
        "title": row.try_get::<String, _>("title").ok()?,
        "note": row.try_get::<Option<String>, _>("operational_note").unwrap_or_default(),
        "assigned_to": row.try_get::<Uuid, _>("assigned_to").ok()?,
        "assigned_to_name": row.try_get::<String, _>("assigned_to_name").unwrap_or_default(),
        // A deactivated assignee is flagged; the task is not reassigned
        // automatically (owner decision 2026-09-28).
        "assigned_to_active": row.try_get::<bool, _>("assigned_to_active").unwrap_or(true),
        "assigned_by": row.try_get::<Uuid, _>("assigned_by").ok()?,
        "assigned_by_name": row.try_get::<String, _>("assigned_by_name").unwrap_or_default(),
        "assigned_by_role": row.try_get::<String, _>("assigned_by_role").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        // The task's concierge service is billed or settled: it stays
        // completed (concierge QA B S2-2), so the UI offers no reopen.
        "service_billing_locked": row.try_get::<Option<bool>, _>("service_billing_locked").unwrap_or_default().unwrap_or(false),
        "due_at": format_datetime(row, "due_date"),
        "starts_at": format_datetime(row, "starts_at"),
        "ends_at": format_datetime(row, "ends_at"),
        "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
        "priority": row.try_get::<String, _>("priority").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "reminder_at": format_datetime(row, "reminder_at"),
        "reminder_sent_at": format_datetime(row, "reminder_sent_at"),
        "checklist_total": row.try_get::<i64, _>("checklist_total").unwrap_or_default(),
        "checklist_completed": row.try_get::<i64, _>("checklist_completed").unwrap_or_default(),
        "comment_count": row.try_get::<i64, _>("comment_count").unwrap_or_default(),
        "attachment_count": row.try_get::<i64, _>("attachment_count").unwrap_or_default(),
        "completed_at": format_datetime(row, "completed_at"),
        "archived_at": format_datetime(row, "archived_at"),
        "archived_by": row.try_get::<Option<Uuid>, _>("archived_by").unwrap_or_default(),
        "archived_by_name": row.try_get::<Option<String>, _>("archived_by_name").unwrap_or_default(),
        "created_at": format_datetime(row, "created_at"),
        "updated_at": format_datetime(row, "updated_at"),
        "task_audience": row.try_get::<String, _>("task_audience").unwrap_or_else(|_| "internal".to_string()),
        "patient_id": patient_id,
        "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default().filter(|_| patient_visible),
        "patient_birth_date": row.try_get::<Option<chrono::NaiveDate>, _>("patient_birth_date").unwrap_or_default().filter(|_| patient_visible).map(|value| value.to_string()),
        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "provider_phone": row.try_get::<Option<String>, _>("provider_phone").unwrap_or_default(),
        "provider_email": row.try_get::<Option<String>, _>("provider_email").unwrap_or_default(),
        "project_id": row.try_get::<Option<Uuid>, _>("project_id").unwrap_or_default(),
        "project_name": row.try_get::<Option<String>, _>("project_name").unwrap_or_default(),
        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "lead_id": row.try_get::<Option<Uuid>, _>("lead_id").unwrap_or_default(),
        "lead_name": row.try_get::<Option<String>, _>("lead_name").unwrap_or_default(),
        "workflow_checklist_item_id": row.try_get::<Option<Uuid>, _>("workflow_checklist_item_id").unwrap_or_default(),
        "workflow_checklist_scope_type": row.try_get::<Option<String>, _>("workflow_checklist_scope_type").unwrap_or_default(),
        "workflow_checklist_scope_id": row.try_get::<Option<Uuid>, _>("workflow_checklist_scope_id").unwrap_or_default(),
        "order_checklist_closed": row.try_get::<bool, _>("order_checklist_closed").unwrap_or(false),
        "external_assignee_type": row.try_get::<Option<String>, _>("external_assignee_type").unwrap_or_default(),
        "external_assignee_name": row.try_get::<Option<String>, _>("external_assignee_name").unwrap_or_default(),
        "external_assignee_phone": row.try_get::<Option<String>, _>("external_assignee_phone").unwrap_or_default(),
        "external_assignee_email": row.try_get::<Option<String>, _>("external_assignee_email").unwrap_or_default(),
    }))
}

fn format_datetime(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<DateTime<Utc>>, _>(column)
        .unwrap_or_default()
        .map(|value| value.to_rfc3339())
}

async fn publish_operational_child_event(
    state: &AppState,
    auth: &AuthUser,
    event_type: &str,
    item_id: Uuid,
    assigned_to: Uuid,
    mut payload: serde_json::Value,
) {
    if let Some(object) = payload.as_object_mut() {
        object.insert(
            "assigned_to".to_owned(),
            serde_json::Value::String(assigned_to.to_string()),
        );
    }
    crate::realtime::publish_concierge_operational_task_event(
        state,
        Some(auth.user_id),
        event_type,
        item_id,
        assigned_to,
        payload,
    )
    .await;
}

async fn publish_operational_event(
    state: &AppState,
    auth: &AuthUser,
    event_type: &str,
    item_id: Uuid,
    assigned_to: Uuid,
    fields: &ValidatedItemFields,
    status: &str,
) {
    publish_operational_event_with_previous_assignee(
        state,
        auth,
        event_type,
        item_id,
        assigned_to,
        None,
        fields,
        status,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn publish_operational_event_with_previous_assignee(
    state: &AppState,
    auth: &AuthUser,
    event_type: &str,
    item_id: Uuid,
    assigned_to: Uuid,
    previous_assigned_to: Option<Uuid>,
    fields: &ValidatedItemFields,
    status: &str,
) {
    let mut payload = serde_json::json!({
        "assigned_to": assigned_to,
        "kind": fields.kind.as_str(),
        "status": status,
        "concierge_service_id": fields.concierge_service_id,
        "due_at": fields.due_at.as_ref().map(|value| value.to_rfc3339()),
        "starts_at": fields.starts_at.as_ref().map(|value| value.to_rfc3339()),
        "ends_at": fields.ends_at.as_ref().map(|value| value.to_rfc3339()),
        "task_audience": fields.task_audience.as_str(),
        "patient_id": fields.patient_id,
        "provider_id": fields.provider_id,
        "project_id": fields.project_id,
    });
    if let Some(prev) = previous_assigned_to {
        payload["previous_assigned_to"] = serde_json::json!(prev);
    }
    crate::realtime::publish_concierge_operational_task_event(
        state,
        Some(auth.user_id),
        event_type,
        item_id,
        assigned_to,
        payload,
    )
    .await;
}

fn recommendation_task_conflict_response(error: &sqlx::Error) -> Option<axum::response::Response> {
    if let sqlx::Error::Database(db_err) = error
        && db_err.code().as_deref() == Some("23505")
        && db_err.constraint() == Some("uq_tasks_live_source_recommendation")
    {
        return Some(err_with_code(
            StatusCode::CONFLICT,
            "recommendation_active_task_exists",
            "Another active task already exists for this clinical recommendation",
        ));
    }
    None
}

/// Order and patient checklist items follow their linked task when it is
/// completed, cancelled or reopened from the work center or the patient card.
async fn sync_linked_checklist_items(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Uuid,
    previous_status: &str,
    status: &str,
    actor_id: Uuid,
) -> Result<Vec<crate::routes::workflow_checklists::ChecklistItemSync>, axum::response::Response> {
    // Reopening a task must not revive a checklist item of a cancelled or
    // completed order (QA F05); the whole status change is refused.
    if previous_status != status
        && matches!(previous_status, "completed" | "cancelled")
        && !matches!(status, "completed" | "cancelled")
    {
        match crate::routes::workflow_checklists::task_reopen_blocked_by_closed_order(tx, item_id)
            .await
        {
            Ok(false) => {}
            Ok(true) => return Err(crate::routes::workflow_checklists::order_checklist_closed()),
            Err(error) => {
                tracing::error!(error = %error, item_id = %item_id, "check checklist items of a reopened task");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        }
    }
    crate::routes::workflow_checklists::sync_checklist_items_for_task_status(
        tx,
        item_id,
        previous_status,
        status,
        actor_id,
    )
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "sync workflow checklist items with task status");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })
}

async fn insert_task_notification(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    item_id: Uuid,
) -> Result<PendingNotification, axum::response::Response> {
    insert_task_notification_with_params(tx, user_id, kind, title, body, item_id, None).await
}

/// The facts of a status change for the notification (`params`): the bell
/// words "old → new" from them, like the task history.
fn status_notification_params(previous_status: &str, status: &str) -> serde_json::Value {
    serde_json::json!({ "previous_status": previous_status, "status": status })
}

async fn insert_task_notification_with_params(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    item_id: Uuid,
    params: Option<serde_json::Value>,
) -> Result<PendingNotification, axum::response::Response> {
    let row = sqlx::query(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id, params
           ) VALUES ($1, $2, $3, $4, 'concierge_task', $5, $6)
           RETURNING id, user_id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(item_id)
    .bind(params)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, user_id = %user_id, "create concierge task notification");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(PendingNotification {
        id: row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        user_id: row
            .try_get::<Uuid, _>("user_id")
            .unwrap_or_else(|_| Uuid::nil()),
    })
}

async fn publish_pending_notification(
    state: &AppState,
    notification: PendingNotification,
    item_id: Uuid,
) {
    if notification.id == Uuid::nil() || notification.user_id == Uuid::nil() {
        return;
    }
    crate::realtime::publish_notification_event(
        state,
        notification.user_id,
        "notification.created",
        Some(notification.id),
        serde_json::json!({
            "entity_type": "concierge_task",
            "entity_id": item_id,
        }),
    )
    .await;
}

/// The concierge service a task drives, with the columns the patient notice
/// of `concierge_services` reads.
async fn load_linked_service_row<'e, E>(
    executor: E,
    task_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"SELECT service.id, service.patient_id, service.title, service.status,
                  service.starts_at, service.ends_at
           FROM tasks task
           JOIN concierge_services service ON service.id = task.concierge_service_id
           WHERE task.id = $1"#,
    )
    .bind(task_id)
    .fetch_optional(executor)
    .await
}

/// The task drives its concierge service (the database derives the service
/// status), so the patient hears of a completed or cancelled service exactly
/// as from the service form (concierge QA B S2-1). The change is saved; a
/// failure here is logged and changes nothing.
async fn notify_patient_after_service_task_move(
    state: &AppState,
    before: Option<sqlx::postgres::PgRow>,
    task_id: Uuid,
    actor_id: Uuid,
) {
    let Some(before) = before else {
        return;
    };
    match load_linked_service_row(&state.db, task_id).await {
        // Same service only: an edit may relink the task to another one.
        Ok(Some(after))
            if before.try_get::<Uuid, _>("id").ok() == after.try_get::<Uuid, _>("id").ok() =>
        {
            crate::routes::concierge_services::notify_patient_of_service_change(
                state, &before, &after, actor_id,
            )
            .await;
        }
        Ok(_) => {}
        Err(error) => {
            tracing::warn!(error = %error, task_id = %task_id, "load concierge service for the patient notice");
        }
    }
}

/// QA 2026-12-08 T7-05: a task cancelled in the work center cancels its
/// concierge service (the database derives it), and with it the calendar
/// slot the order plan made for that service. Call after the task moved to
/// `cancelled`; publish the result after commit.
async fn cancel_slot_of_task_service_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    task_id: Uuid,
    actor_id: Uuid,
) -> Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response> {
    let service_id = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT concierge_service_id FROM tasks WHERE id = $1",
    )
    .bind(task_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, task_id = %task_id, "load the concierge service of a cancelled task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .flatten();
    match service_id {
        Some(service_id) => {
            crate::routes::appointments::cancel_slot_of_cancelled_service_in_tx(
                tx, service_id, actor_id,
            )
            .await
        }
        None => Ok(None),
    }
}

const SERVICE_BILLED_REOPEN_CODE: &str = "concierge_service_billed_reopen";
const SERVICE_BILLED_REOPEN_MESSAGE: &str = "This service is already billed and cannot go back to work; reverse the invoice or issue a credit note first";

/// A move that takes completed work back into progress (reopen). Closing it
/// as cancelled has its own billed rule (`prepare_task_status_change`).
fn reopens_completed_work(previous_status: &str, next_status: &str) -> bool {
    previous_status == "completed" && !matches!(next_status, "completed" | "cancelled")
}

/// A billed or settled concierge service leaves "completed" only through a
/// billing reversal or credit note (concierge QA B S2-2): its task is not
/// reopened in the work center. The same lock the cancel path has.
async fn ensure_billed_service_stays_completed(
    conn: &mut sqlx::PgConnection,
    task_id: Uuid,
    previous_status: &str,
    next_status: &str,
) -> Result<(), axum::response::Response> {
    if !reopens_completed_work(previous_status, next_status) {
        return Ok(());
    }
    let billing = sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT COALESCE(service.billing_status, task.billing_status)
           FROM tasks task
           LEFT JOIN concierge_services service ON service.id = task.concierge_service_id
           WHERE task.id = $1
             AND (task.concierge_service_id IS NOT NULL OR task.service_status IS NOT NULL)"#,
    )
    .bind(task_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, task_id = %task_id, "load service billing before reopening a task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .flatten();
    if billing
        .as_deref()
        .is_some_and(crate::services::concierge_service_tasks::is_financially_locked)
    {
        return Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Conflict",
                "code": SERVICE_BILLED_REOPEN_CODE,
                "message": SERVICE_BILLED_REOPEN_MESSAGE,
            })),
        )
            .into_response());
    }
    Ok(())
}

/// Whether the actor may change the text of a checklist step or delete it
/// (owner decision 2026-11-12 on concierge QA A F2): its own steps always;
/// steps of others only as the task's creator or a higher role. Ticking a
/// step stays open to every collaborator.
fn can_edit_checklist_step(actor_id: Uuid, step_author: Uuid, manages_task: bool) -> bool {
    actor_id == step_author || manages_task
}

/// Whether the actor is the task's creator or a higher role within its reach.
async fn actor_manages_task(
    conn: &mut sqlx::PgConnection,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let row = sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT task.assigned_by, creator.role::text
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1"#,
    )
    .bind(item_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "load task creator for a checklist change");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some((assigned_by, assigned_by_role)) = row else {
        return Ok(false);
    };
    let scope = load_task_scope(&mut *conn, auth, item_id).await?;
    Ok(can_mutate_operational_item(
        auth,
        assigned_by,
        &assigned_by_role,
        scope,
    ))
}

const CHECKLIST_STEP_AUTHOR_ONLY: &str = "Only the step's author, the task creator or a higher role can edit or delete this checklist step";

const CONCIERGE_TASK_REMINDER_INTERVAL_SECS: u64 = 60;

pub async fn run_concierge_task_reminder_scheduler_once(state: &AppState) -> i64 {
    let candidates = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT task.id
           FROM tasks task
           JOIN users assignee ON assignee.id = task.assigned_to
           WHERE task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND task.status IN ('open', 'in_progress')
             AND task.reminder_at IS NOT NULL
             AND task.reminder_at <= now()
             AND task.reminder_sent_at IS NULL
             AND assignee.is_active = true
             AND assignee.role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')
           ORDER BY task.reminder_at, task.id
           LIMIT 100"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "scan due concierge task reminders");
            return 0;
        }
    };

    let mut delivered = 0_i64;
    for task_id in candidates {
        let rows = match sqlx::query(
            r#"WITH claimed AS (
                   UPDATE tasks task
                   SET reminder_sent_at = now(), updated_at = now()
                   WHERE task.id = $1
                     AND task.task_scope IN ('general', 'concierge_operational')
                     AND task.deleted_at IS NULL
                     AND task.status IN ('open', 'in_progress')
                     AND task.reminder_at IS NOT NULL
                     AND task.reminder_at <= now()
                     AND task.reminder_sent_at IS NULL
                     AND EXISTS (
                         SELECT 1 FROM users assignee
                         WHERE assignee.id = task.assigned_to
                           AND assignee.is_active = true
                           AND assignee.role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')
                     )
                   RETURNING task.id, task.assigned_to, task.title, task.reminder_at
               ), history AS (
                   INSERT INTO concierge_operational_task_events (
                       task_id, event_type, actor_id, payload
                   )
                   SELECT id, 'reminder_sent', NULL,
                          jsonb_build_object('reminder_at', reminder_at)
                   FROM claimed
                   RETURNING task_id
               )
               INSERT INTO user_notifications (
                   user_id, kind, title, body, entity_type, entity_id
               )
               SELECT claimed.assigned_to,
                      'concierge_task_reminder',
                      'Task reminder',
                      claimed.title,
                      'concierge_task',
                      claimed.id
               FROM claimed
               JOIN history ON history.task_id = claimed.id
               RETURNING id, user_id"#,
        )
        .bind(task_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, task_id = %task_id, "deliver concierge task reminder");
                continue;
            }
        };
        for row in rows {
            let notification_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            let user_id = row
                .try_get::<Uuid, _>("user_id")
                .unwrap_or_else(|_| Uuid::nil());
            if notification_id == Uuid::nil() || user_id == Uuid::nil() {
                continue;
            }
            delivered += 1;
            crate::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                serde_json::json!({
                    "entity_type": "concierge_task",
                    "entity_id": task_id,
                }),
            )
            .await;
            crate::realtime::publish_concierge_operational_task_event(
                state,
                None,
                "concierge_operational_item.reminder_sent",
                task_id,
                user_id,
                serde_json::json!({
                    "assigned_to": user_id,
                }),
            )
            .await;
        }
    }
    delivered
}

pub fn spawn_concierge_task_reminder_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            CONCIERGE_TASK_REMINDER_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let delivered = run_concierge_task_reminder_scheduler_once(&state).await;
            if delivered > 0 {
                tracing::info!(delivered, "Concierge task reminders delivered");
            }
        }
    });
}

#[allow(clippy::result_large_err)]
fn require_operational_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::Billing,
        Role::PatientManager,
        Role::Sales,
        Role::Concierge,
        Role::TeamleadInterpreter,
        Role::Interpreter,
    ])
}

/// What opens a task to the caller beyond being its assignee or creator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskScope {
    /// A project the caller works in shares the task.
    project_access: bool,
    /// The caller is assigned to the task's patient.
    patient_access: bool,
    /// The task names a patient.
    has_patient: bool,
    /// An explicit access rule denies the caller access to the task's patient.
    patient_denied: bool,
}

impl TaskScope {
    /// Nothing opens the task (also the fallback for unreadable rows).
    const NONE: Self = Self {
        project_access: false,
        patient_access: false,
        has_patient: true,
        patient_denied: false,
    };

    /// The caller already holds access to the task's patient through the
    /// surface it acts on (a concierge service, which is opened by patient
    /// access), so a patient manager's rank reaches the task.
    pub(crate) const PATIENT_OPENED: Self = Self {
        project_access: false,
        patient_access: true,
        has_patient: true,
        patient_denied: false,
    };

    /// Reads the `project_access`, `patient_access`, `has_patient` and
    /// optional `patient_denied` columns of a task row.
    fn from_row(row: &sqlx::postgres::PgRow) -> Self {
        let patient_denied = row.try_get::<bool, _>("patient_denied").unwrap_or(false);
        Self {
            project_access: row.try_get::<bool, _>("project_access").unwrap_or(false),
            patient_access: !patient_denied
                && row.try_get::<bool, _>("patient_access").unwrap_or(false),
            has_patient: row.try_get::<bool, _>("has_patient").unwrap_or(true),
            patient_denied,
        }
    }

    fn with_patient_denied(mut self, denied: bool) -> Self {
        if denied {
            self.patient_access = false;
            self.patient_denied = true;
        }
        self
    }
}

/// Which patients the caller may see on a task. A task can be visible without
/// its patient (shared through a project, assigned by someone else), so the
/// patient's name and birth date follow the patient access rule of the rest
/// of the code: `patients.view`, then `patients::has_patient_access` (the CEO
/// every patient; explicit access rules; otherwise the role baseline: every
/// patient for roles outside the assignment model, the patient assignment
/// and, for the concierge, its own tasks). Loaded once per response so a
/// task list does not check each row separately.
struct TaskPatientVisibility {
    every: bool,
    none: bool,
    rules: crate::routes::patients::PatientViewRuleScope,
    baseline_every: bool,
    baseline: HashSet<Uuid>,
}

impl TaskPatientVisibility {
    async fn load(state: &AppState, auth: &AuthUser) -> Result<Self, axum::response::Response> {
        let mut visibility = Self {
            every: auth.role == Role::Ceo,
            none: !auth.can(Capability::PatientsView),
            rules: Default::default(),
            baseline_every: !access::requires_patient_assignment(auth.role),
            baseline: HashSet::new(),
        };
        if visibility.every || visibility.none {
            return Ok(visibility);
        }
        visibility.rules =
            crate::routes::patients::load_patient_view_rule_scope(state, auth).await?;
        if !visibility.baseline_every {
            let failed = |error: sqlx::Error| {
                tracing::error!(error = %error, user_id = %auth.user_id, "load task patient visibility");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            };
            visibility.baseline =
                access::load_active_patient_assignment_set(&state.db, auth.user_id)
                    .await
                    .map_err(failed)?;
            if auth.role == Role::Concierge {
                visibility.baseline.extend(
                    access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                        .await
                        .map_err(failed)?,
                );
            }
        }
        Ok(visibility)
    }

    fn allows(&self, patient_id: Uuid) -> bool {
        if self.every {
            return true;
        }
        if self.none {
            return false;
        }
        self.rules
            .decision(patient_id)
            .unwrap_or_else(|| self.baseline_every || self.baseline.contains(&patient_id))
    }

    fn is_explicitly_denied(&self, patient_id: Uuid) -> bool {
        !self.every && self.rules.decision(patient_id) == Some(false)
    }
}

async fn is_patient_explicitly_denied<'e, E>(
    executor: E,
    auth: &AuthUser,
    patient_id: Option<Uuid>,
) -> Result<bool, axum::response::Response>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let Some(patient_id) = patient_id else {
        return Ok(false);
    };
    if auth.role == Role::Ceo {
        return Ok(false);
    }
    let effect: Option<String> = sqlx::query_scalar(
        r#"WITH candidates AS (
               SELECT direct.effect,
                      2::int AS source_priority,
                      CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_user_access_rules direct
               WHERE direct.user_id = $1
                 AND direct.granted_for_role = $2
                 AND direct.resource_type = 'patient'
                 AND direct.capability = 'view'
                 AND direct.revoked_at IS NULL
                 AND direct.valid_from <= now()
                 AND (direct.valid_until IS NULL OR direct.valid_until > now())
                 AND (
                      direct.scope_type = 'all'
                      OR (direct.scope_type = 'record' AND direct.resource_id = $3)
                 )

               UNION ALL

               SELECT rule.effect,
                      1::int AS source_priority,
                      CASE rule.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_access_profile_assignments assignment
               JOIN staff_access_profiles profile
                 ON profile.id = assignment.profile_id
                AND profile.is_active = true
               JOIN staff_access_profile_roles profile_role
                 ON profile_role.profile_id = profile.id
                AND profile_role.role = $2
               JOIN staff_access_profile_rules rule
                 ON rule.profile_id = profile.id
               WHERE assignment.user_id = $1
                 AND assignment.assigned_for_role = $2
                 AND assignment.revoked_at IS NULL
                 AND assignment.valid_from <= now()
                 AND (assignment.valid_until IS NULL OR assignment.valid_until > now())
                 AND rule.resource_type = 'patient'
                 AND rule.capability = 'view'
                 AND (
                      rule.scope_type = 'all'
                      OR (rule.scope_type = 'record' AND rule.resource_id = $3)
                 )
           )
           SELECT effect
           FROM candidates
           ORDER BY source_priority DESC,
                    specificity DESC,
                    CASE effect WHEN 'deny' THEN 1 ELSE 0 END DESC
           LIMIT 1"#,
    )
    .bind(auth.user_id)
    .bind(auth.role.as_str())
    .bind(patient_id)
    .fetch_optional(executor)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %auth.user_id, patient_id = %patient_id, "evaluate patient deny rule for operational task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(effect.as_deref() == Some("deny"))
}

/// A task names only a patient its author may open (`patients.view` and the
/// shared patient access rule); otherwise the task would hand the patient's
/// name and birth date to its author. The CEO links any patient; sales (no
/// `patients.view`) and assignment roles outside their pool get 403.
async fn ensure_task_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_id, "validate task patient");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            })?;
    if !exists {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "patient_id must reference a patient",
        ));
    }
    if auth.can(Capability::PatientsView)
        && crate::routes::patients::has_patient_access(state, auth, patient_id).await?
    {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "A task can only name a patient you have access to",
        ))
    }
}

/// The caller's scope for one task: the project that shares it, the
/// assignment to its patient, and any explicit patient DENY rule (H29).
const TASK_SCOPE_QUERY: &str = r#"SELECT task.patient_id,
          task.patient_id IS NOT NULL AS has_patient,
          EXISTS (
              SELECT 1
              FROM crm_projects visible_project
              WHERE visible_project.id = task.project_id
                AND visible_project.archived_at IS NULL
                AND (
                    CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                    OR EXISTS (
                        SELECT 1 FROM crm_project_members visible_member
                        WHERE visible_member.project_id = visible_project.id
                          AND visible_member.user_id = $2
                    )) END
                )
          ) AS project_access,
          EXISTS (
              SELECT 1
              FROM patient_assignments visible_assignment
              WHERE visible_assignment.patient_id = task.patient_id
                AND visible_assignment.user_id = $2
                AND visible_assignment.revoked_at IS NULL
          ) AS patient_access,
          (task.patient_id IS NOT NULL
           AND $3::text <> 'ceo'
           AND COALESCE((
               SELECT candidate.effect = 'deny'
               FROM (
                   SELECT direct.effect,
                          2::int AS source_priority,
                          CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
                   FROM staff_user_access_rules direct
                   WHERE direct.user_id = $2
                     AND direct.granted_for_role = $3
                     AND direct.resource_type = 'patient'
                     AND direct.capability = 'view'
                     AND direct.revoked_at IS NULL
                     AND direct.valid_from <= now()
                     AND (direct.valid_until IS NULL OR direct.valid_until > now())
                     AND (
                          direct.scope_type = 'all'
                          OR (direct.scope_type = 'record' AND direct.resource_id = task.patient_id)
                     )
                   UNION ALL
                   SELECT rule.effect,
                          1::int AS source_priority,
                          CASE rule.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
                   FROM staff_access_profile_assignments assignment
                   JOIN staff_access_profiles profile
                     ON profile.id = assignment.profile_id
                    AND profile.is_active = true
                   JOIN staff_access_profile_roles profile_role
                     ON profile_role.profile_id = profile.id
                    AND profile_role.role = $3
                   JOIN staff_access_profile_rules rule
                     ON rule.profile_id = profile.id
                   WHERE assignment.user_id = $2
                     AND assignment.assigned_for_role = $3
                     AND assignment.revoked_at IS NULL
                     AND assignment.valid_from <= now()
                     AND (assignment.valid_until IS NULL OR assignment.valid_until > now())
                     AND rule.resource_type = 'patient'
                     AND rule.capability = 'view'
                     AND (
                          rule.scope_type = 'all'
                          OR (rule.scope_type = 'record' AND rule.resource_id = task.patient_id)
                     )
               ) candidate
               ORDER BY candidate.source_priority DESC,
                        candidate.specificity DESC,
                        CASE candidate.effect WHEN 'deny' THEN 1 ELSE 0 END DESC
               LIMIT 1
           ), false)) AS patient_denied
   FROM tasks task
   WHERE task.id = $1"#;

async fn load_task_scope<'e, E>(
    executor: E,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<TaskScope, axum::response::Response>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(TASK_SCOPE_QUERY)
        .bind(item_id)
        .bind(auth.user_id)
        .bind(auth.role.as_str())
        .fetch_optional(executor)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, item_id = %item_id, "load operational task scope");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(row.as_ref().map_or(TaskScope::NONE, TaskScope::from_row))
}

/// The creator changes its task; a higher role (see
/// `can_manage_operational_role`) changes it only within its reach (see
/// `rank_reaches_task`).
pub(crate) fn can_mutate_operational_item(
    auth: &AuthUser,
    assigned_by: Uuid,
    assigned_by_role: &str,
    scope: TaskScope,
) -> bool {
    if scope.patient_denied {
        return false;
    }
    if auth.user_id == assigned_by {
        return true;
    }
    can_manage_operational_role(auth.role, assigned_by_role) && rank_reaches_task(auth.role, scope)
}

struct OperationalItemDeletion<'a> {
    assigned_by: Uuid,
    assigned_by_role: &'a str,
    scope: TaskScope,
    status: &'a str,
    archived: bool,
    has_work: bool,
    has_children: bool,
    /// The task backs an order or patient checklist item.
    workflow_checklist_task: bool,
}

const WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE: &str = "This task belongs to an order or patient checklist item and cannot be deleted; mark the checklist item as not required instead";
const WORKFLOW_CHECKLIST_TASK_DELETE_CODE: &str = "workflow_checklist_task_delete";

fn validate_operational_item_deletion(
    auth: &AuthUser,
    task: &OperationalItemDeletion<'_>,
) -> Result<(), (StatusCode, &'static str)> {
    if !can_mutate_operational_item(auth, task.assigned_by, task.assigned_by_role, task.scope) {
        return Err((
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can delete this task",
        ));
    }
    // A deleted checklist task would leave its checklist item open behind a
    // task nobody can see, blocking the order; "not required" closes both.
    if task.workflow_checklist_task {
        return Err((StatusCode::CONFLICT, WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE));
    }
    if task.archived {
        return Err((
            StatusCode::CONFLICT,
            "Restore the archived task before deleting it",
        ));
    }
    if task.has_children {
        return Err((
            StatusCode::CONFLICT,
            "Delete subtasks and events before deleting this task",
        ));
    }
    let concierge_creator = auth.role == Role::Concierge && auth.user_id == task.assigned_by;
    if !concierge_creator && (task.status != "open" || task.has_work) {
        return Err((
            StatusCode::CONFLICT,
            "Only an untouched open task can be deleted; cancel or archive it instead",
        ));
    }
    Ok(())
}

fn operational_role_name(role: Role) -> Option<&'static str> {
    match role {
        Role::Ceo => Some("ceo"),
        Role::CeoAssistant => Some("ceo_assistant"),
        Role::Billing => Some("billing"),
        Role::PatientManager => Some("patient_manager"),
        Role::Sales => Some("sales"),
        Role::Concierge => Some("concierge"),
        Role::TeamleadInterpreter => Some("teamlead_interpreter"),
        Role::Interpreter => Some("interpreter"),
        _ => None,
    }
}

/// Rank over the creator's role: the CEO over every task, a manager over
/// concierge tasks, the interpreter team lead over interpreter tasks. A rank
/// may edit, close, archive and review the task within its reach (see
/// `rank_reaches_task`). The CEO assistant is read-only (owner decision
/// 2026-09-28): it reads every task and may create tasks and change the ones
/// it created, but has no higher-role rights over the tasks of others.
pub(crate) fn can_manage_operational_role(actor_role: Role, creator_role: &str) -> bool {
    match actor_role {
        Role::Ceo => true,
        Role::Billing | Role::PatientManager | Role::Sales => creator_role == "concierge",
        Role::TeamleadInterpreter => creator_role == "interpreter",
        _ => false,
    }
}

/// How far a rank over the creator reaches (owner decision 2026-09-28). The
/// CEO and the interpreter team lead keep their organisation-wide reach. A
/// patient manager supervises concierge work for the patients of its pool;
/// billing and sales supervise none of it by patient. Every manager keeps a
/// patient-less task a project shares with it.
fn rank_reaches_task(actor_role: Role, scope: TaskScope) -> bool {
    let shared_without_patient = scope.project_access && !scope.has_patient;
    match actor_role {
        Role::Ceo | Role::TeamleadInterpreter => true,
        Role::PatientManager => scope.patient_access || shared_without_patient,
        Role::Billing | Role::Sales => shared_without_patient,
        _ => false,
    }
}

fn can_assign_operational_role(actor_role: Role, target_role: &str) -> bool {
    let Some(actor_role_name) = operational_role_name(actor_role) else {
        return false;
    };
    if actor_role_name == target_role {
        return true;
    }
    match actor_role {
        Role::Ceo => matches!(
            target_role,
            "ceo_assistant"
                | "billing"
                | "patient_manager"
                | "sales"
                | "concierge"
                | "teamlead_interpreter"
                | "interpreter"
        ),
        Role::CeoAssistant | Role::Billing | Role::PatientManager | Role::Sales => {
            target_role == "concierge"
        }
        Role::TeamleadInterpreter => target_role == "interpreter",
        _ => false,
    }
}

/// Only the patient manager and the interpreter team lead see the tasks of
/// the patients they are assigned to. Executors (concierge, interpreter) work
/// on their own tasks only: assigned to them, created by them or shared with
/// them through a project (RBAC matrix: task manager "W (свої)"); billing and
/// sales likewise see only their own tasks (owner decision 2026-09-28).
fn patient_scope_opens_tasks(role: Role) -> bool {
    matches!(role, Role::PatientManager | Role::TeamleadInterpreter)
}

/// The CEO sees every task; the CEO assistant reads every task.
fn sees_every_operational_item(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::CeoAssistant)
}

fn can_collaborate_on_operational_item(
    auth: &AuthUser,
    assigned_to: Uuid,
    assigned_by: Uuid,
    assigned_by_role: &str,
    scope: TaskScope,
) -> bool {
    if scope.patient_denied {
        return false;
    }
    auth.user_id == assigned_to
        || can_mutate_operational_item(auth, assigned_by, assigned_by_role, scope)
}

/// Task visibility; `list_items` and `list_all_attachments` apply the same
/// rule in SQL.
fn can_view_operational_item(
    auth: &AuthUser,
    assigned_to: Uuid,
    assigned_by: Uuid,
    assigned_by_role: &str,
    scope: TaskScope,
) -> bool {
    if scope.patient_denied {
        return false;
    }
    sees_every_operational_item(auth.role)
        || can_collaborate_on_operational_item(
            auth,
            assigned_to,
            assigned_by,
            assigned_by_role,
            scope,
        )
        || scope.project_access
        || (scope.patient_access && patient_scope_opens_tasks(auth.role))
}

pub(crate) fn is_allowed_status_transition(from: &str, to: &str, can_review: bool) -> bool {
    if from == to {
        return true;
    }
    if matches!(
        (from, to),
        ("open" | "in_progress", "on_hold") | ("on_hold", "in_progress")
    ) {
        return true;
    }
    if can_review {
        return matches!(
            (from, to),
            ("open", "in_progress")
                | ("on_hold", "open" | "cancelled")
                | ("open", "cancelled")
                | ("in_progress", "open")
                | ("in_progress", "review")
                | ("in_progress", "completed")
                | ("in_progress", "cancelled")
                | ("review", "in_progress")
                | ("review", "completed")
                | ("review", "cancelled")
                | ("completed", "in_progress")
                | ("cancelled", "open")
        );
    }
    matches!(
        (from, to),
        ("open", "in_progress") | ("in_progress", "review") | ("review", "in_progress")
    )
}

fn is_allowed_operational_attachment(file_name: &str, mime_type: &str, data: &[u8]) -> bool {
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, value)| value.trim().to_ascii_lowercase());
    let mime = mime_type
        .split(';')
        .next()
        .unwrap_or(mime_type)
        .trim()
        .to_ascii_lowercase();
    match extension.as_deref() {
        Some("pdf") => mime == "application/pdf",
        Some("png") => mime == "image/png",
        Some("jpg" | "jpeg") => mime == "image/jpeg",
        Some("webp") => mime == "image/webp",
        Some("docx") => {
            mime == "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                && is_docx_container(data)
        }
        Some("doc") => {
            matches!(
                mime.as_str(),
                "application/msword" | "application/octet-stream"
            ) && data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
        }
        _ => false,
    }
}

fn is_docx_container(data: &[u8]) -> bool {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(data)) else {
        return false;
    };
    if archive.by_name("[Content_Types].xml").is_err() {
        return false;
    }
    (0..archive.len()).any(|index| {
        archive
            .by_index(index)
            .is_ok_and(|entry| entry.name().is_ok_and(|name| name.starts_with("word/")))
    })
}

fn is_valid_kind(value: &str) -> bool {
    matches!(value, "task" | "event")
}

fn is_valid_audience(value: &str) -> bool {
    matches!(value, "internal" | "external")
}

fn is_valid_external_assignee_type(value: &str) -> bool {
    matches!(value, "driver" | "hotel" | "clinic" | "partner" | "other")
}

fn is_valid_priority(value: &str) -> bool {
    matches!(value, "low" | "normal" | "high" | "urgent")
}

fn is_valid_status(value: &str) -> bool {
    matches!(
        value,
        "open" | "in_progress" | "on_hold" | "review" | "completed" | "cancelled"
    )
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

fn err_with_code(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "code": code,
            "message": message,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod work_center_tests {
    use super::*;

    #[test]
    fn the_assignee_hears_of_reopen_pause_cancel_and_review_decisions() {
        assert_eq!(
            assignee_notice("completed", "in_progress"),
            Some(("operational_task_reopened", "Task reopened"))
        );
        assert_eq!(
            assignee_notice("cancelled", "open"),
            Some(("operational_task_reopened", "Task reopened"))
        );
        assert_eq!(
            assignee_notice("in_progress", "on_hold"),
            Some(("operational_task_paused", "Task paused"))
        );
        assert_eq!(
            assignee_notice("open", "cancelled"),
            Some(("operational_task_cancelled", "Task cancelled"))
        );
        assert_eq!(
            assignee_notice("review", "in_progress"),
            Some((
                "operational_task_review_decision",
                "Task returned for rework"
            ))
        );
        assert_eq!(assignee_notice("open", "in_progress"), None);
        assert_eq!(assignee_notice("on_hold", "in_progress"), None);
    }

    #[test]
    fn only_completed_work_going_back_to_work_counts_as_a_reopen() {
        assert!(reopens_completed_work("completed", "in_progress"));
        assert!(reopens_completed_work("completed", "open"));
        assert!(!reopens_completed_work("completed", "completed"));
        assert!(!reopens_completed_work("completed", "cancelled"));
        assert!(!reopens_completed_work("review", "in_progress"));
    }

    #[test]
    fn checklist_steps_of_others_need_the_task_creator_or_a_higher_role() {
        let actor = Uuid::new_v4();
        let creator = Uuid::new_v4();
        assert!(can_edit_checklist_step(actor, actor, false));
        assert!(!can_edit_checklist_step(actor, creator, false));
        assert!(can_edit_checklist_step(actor, creator, true));
    }

    #[test]
    fn docx_container_accepts_utf8_and_cp437_entry_names() {
        use std::io::Write;

        let filename = "word/ä.xml";
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("[Content_Types].xml", options).unwrap();
        writer.write_all(b"<Types/>").unwrap();
        writer.start_file(filename, options).unwrap();
        writer.write_all(b"<document/>").unwrap();
        let mut bytes = writer.finish().unwrap().into_inner();
        assert!(is_docx_container(&bytes));

        let offsets: Vec<_> = bytes
            .windows(filename.len())
            .enumerate()
            .filter_map(|(offset, value)| (value == filename.as_bytes()).then_some(offset))
            .collect();
        assert_eq!(offsets.len(), 2);
        // CP437 filenames retain the word/ prefix used to recognize DOCX.
        for offset in offsets {
            bytes[offset + "word/".len()] = 0xff;
        }
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert!(archive.by_index(1).unwrap().name().is_ok());
        assert!(is_docx_container(&bytes));
        assert!(!is_docx_container(b"not a ZIP archive"));
    }

    fn actor(user_id: Uuid, role: Role) -> AuthUser {
        AuthUser {
            selected_patient_id: None,
            user_id,
            role,
            family_id: Uuid::new_v4(),
            access_token_jti: Uuid::new_v4(),
            access_token_expires_at: Utc::now(),
        }
    }

    #[test]
    fn assignee_attaches_files_and_creator_manages_them() {
        let creator = Uuid::new_v4();
        let assignee = Uuid::new_v4();
        assert_eq!(
            attachment_access(
                &actor(assignee, Role::Interpreter),
                assignee,
                creator,
                "patient_manager",
                TaskScope::NONE
            ),
            Some(AttachmentAccess::AssigneeUploads)
        );
        assert_eq!(
            attachment_access(
                &actor(creator, Role::PatientManager),
                assignee,
                creator,
                "patient_manager",
                TaskScope::NONE
            ),
            Some(AttachmentAccess::Manage)
        );
        assert_eq!(
            attachment_access(
                &actor(Uuid::new_v4(), Role::Concierge),
                assignee,
                creator,
                "patient_manager",
                TaskScope::NONE
            ),
            None
        );
    }

    #[test]
    fn executors_do_not_see_patient_tasks_of_others() {
        assert!(!patient_scope_opens_tasks(Role::Concierge));
        assert!(!patient_scope_opens_tasks(Role::Interpreter));
        assert!(patient_scope_opens_tasks(Role::PatientManager));
        assert!(patient_scope_opens_tasks(Role::TeamleadInterpreter));
        // Billing and sales see only their own tasks (owner decision 2026-09-28).
        assert!(!patient_scope_opens_tasks(Role::Billing));
        assert!(!patient_scope_opens_tasks(Role::Sales));
    }

    #[test]
    fn manager_reach_over_concierge_tasks_stays_within_its_scope() {
        let concierge = Uuid::new_v4();
        let assignee = Uuid::new_v4();
        let foreign_patient = TaskScope::NONE;
        let own_patient = TaskScope {
            patient_access: true,
            ..TaskScope::NONE
        };
        let shared_foreign_patient = TaskScope {
            project_access: true,
            ..TaskScope::NONE
        };
        let shared_without_patient = TaskScope {
            project_access: true,
            patient_access: false,
            has_patient: false,
            patient_denied: false,
        };
        let unshared_without_patient = TaskScope {
            has_patient: false,
            ..TaskScope::NONE
        };
        let view = |role: Role, scope: TaskScope| {
            can_view_operational_item(
                &actor(Uuid::new_v4(), role),
                assignee,
                concierge,
                "concierge",
                scope,
            )
        };
        let manage = |role: Role, scope: TaskScope| {
            can_mutate_operational_item(&actor(Uuid::new_v4(), role), concierge, "concierge", scope)
        };

        // Patient manager: its own patients and patient-less shared tasks.
        assert!(!view(Role::PatientManager, foreign_patient));
        assert!(!manage(Role::PatientManager, foreign_patient));
        assert!(view(Role::PatientManager, own_patient));
        assert!(manage(Role::PatientManager, own_patient));
        assert!(view(Role::PatientManager, shared_foreign_patient));
        assert!(!manage(Role::PatientManager, shared_foreign_patient));
        assert!(manage(Role::PatientManager, shared_without_patient));
        assert!(!view(Role::PatientManager, unshared_without_patient));

        // Billing and sales: own and project-shared tasks only.
        for role in [Role::Billing, Role::Sales] {
            assert!(!view(role, foreign_patient), "{role:?}");
            assert!(!view(role, own_patient), "{role:?}");
            assert!(!view(role, unshared_without_patient), "{role:?}");
            assert!(view(role, shared_foreign_patient), "{role:?}");
            assert!(!manage(role, shared_foreign_patient), "{role:?}");
            assert!(manage(role, shared_without_patient), "{role:?}");
        }

        // The CEO sees and changes everything; the CEO assistant only reads.
        assert!(view(Role::Ceo, foreign_patient));
        assert!(manage(Role::Ceo, foreign_patient));
        for scope in [foreign_patient, own_patient, shared_without_patient] {
            assert!(view(Role::CeoAssistant, scope));
            assert!(!manage(Role::CeoAssistant, scope));
        }
        let assistant = actor(Uuid::new_v4(), Role::CeoAssistant);
        assert!(can_mutate_operational_item(
            &assistant,
            assistant.user_id,
            "ceo_assistant",
            TaskScope::NONE
        ));

        // The interpreter team lead keeps its team-wide reach.
        assert!(can_view_operational_item(
            &actor(Uuid::new_v4(), Role::TeamleadInterpreter),
            assignee,
            Uuid::new_v4(),
            "interpreter",
            TaskScope::NONE
        ));
    }

    #[test]
    fn concierge_deletion_is_creator_only_in_every_status() {
        let creator = Uuid::new_v4();
        let owner = actor(creator, Role::Concierge);
        let peer_or_assignee = actor(Uuid::new_v4(), Role::Concierge);
        for status in [
            "open",
            "in_progress",
            "on_hold",
            "review",
            "completed",
            "cancelled",
        ] {
            for has_work in [false, true] {
                let task = OperationalItemDeletion {
                    assigned_by: creator,
                    assigned_by_role: "concierge",
                    scope: TaskScope::NONE,
                    status,
                    archived: false,
                    has_work,
                    has_children: false,
                    workflow_checklist_task: false,
                };
                assert!(validate_operational_item_deletion(&owner, &task).is_ok());
                assert_eq!(
                    validate_operational_item_deletion(&peer_or_assignee, &task)
                        .unwrap_err()
                        .0,
                    StatusCode::FORBIDDEN
                );
            }
        }
    }

    #[test]
    fn task_deletion_retains_children_archive_and_other_role_guards() {
        let creator = Uuid::new_v4();
        let owner = actor(creator, Role::Concierge);
        let manager = actor(Uuid::new_v4(), Role::PatientManager);
        let mut task = OperationalItemDeletion {
            assigned_by: creator,
            assigned_by_role: "concierge",
            // The manager supervises this patient.
            scope: TaskScope {
                patient_access: true,
                ..TaskScope::NONE
            },
            status: "open",
            archived: false,
            has_work: false,
            has_children: false,
            workflow_checklist_task: false,
        };
        assert!(validate_operational_item_deletion(&manager, &task).is_ok());
        task.has_work = true;
        assert_eq!(
            validate_operational_item_deletion(&manager, &task)
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        task.has_children = true;
        assert_eq!(
            validate_operational_item_deletion(&owner, &task)
                .unwrap_err()
                .1,
            "Delete subtasks and events before deleting this task"
        );
        task.has_children = false;
        task.archived = true;
        assert_eq!(
            validate_operational_item_deletion(&owner, &task)
                .unwrap_err()
                .1,
            "Restore the archived task before deleting it"
        );
    }

    #[test]
    fn checklist_tasks_cannot_be_deleted_even_by_their_creator() {
        let creator = Uuid::new_v4();
        let task = OperationalItemDeletion {
            assigned_by: creator,
            assigned_by_role: "concierge",
            scope: TaskScope::NONE,
            status: "open",
            archived: false,
            has_work: false,
            has_children: false,
            workflow_checklist_task: true,
        };
        for auth in [
            actor(creator, Role::Concierge),
            actor(Uuid::new_v4(), Role::Ceo),
        ] {
            assert_eq!(
                validate_operational_item_deletion(&auth, &task).unwrap_err(),
                (StatusCode::CONFLICT, WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE)
            );
        }
    }

    #[test]
    fn concierge_can_assign_to_self_and_collaborate_on_an_assigned_parent() {
        let concierge = actor(Uuid::new_v4(), Role::Concierge);
        let manager = Uuid::new_v4();
        assert!(can_assign_operational_role(concierge.role, "concierge"));
        assert!(can_collaborate_on_operational_item(
            &concierge,
            concierge.user_id,
            manager,
            "ceo",
            TaskScope::NONE
        ));
        assert!(!can_mutate_operational_item(
            &concierge,
            manager,
            "ceo",
            TaskScope::NONE
        ));
        assert!(!can_collaborate_on_operational_item(
            &concierge,
            Uuid::new_v4(),
            manager,
            "ceo",
            TaskScope::NONE
        ));
    }

    #[test]
    fn ceo_assistant_changes_only_its_own_tasks_and_reads_concierge_tasks() {
        let assistant = actor(Uuid::new_v4(), Role::CeoAssistant);
        let concierge = Uuid::new_v4();
        // Tasks of the concierge: visible, but not editable or closable.
        assert!(!can_mutate_operational_item(
            &assistant,
            concierge,
            "concierge",
            TaskScope::PATIENT_OPENED
        ));
        assert!(!can_collaborate_on_operational_item(
            &assistant,
            Uuid::new_v4(),
            concierge,
            "concierge",
            TaskScope::PATIENT_OPENED
        ));
        assert!(can_view_operational_item(
            &assistant,
            Uuid::new_v4(),
            concierge,
            "concierge",
            TaskScope::NONE
        ));
        // Its own tasks stay fully in its hands.
        assert!(can_mutate_operational_item(
            &assistant,
            assistant.user_id,
            "ceo_assistant",
            TaskScope::NONE
        ));
        // It may still create tasks for the concierge.
        assert!(can_assign_operational_role(Role::CeoAssistant, "concierge"));
        // The other management roles keep their rights within their reach.
        let shared_without_patient = TaskScope {
            project_access: true,
            patient_access: false,
            has_patient: false,
            patient_denied: false,
        };
        for (role, scope) in [
            (Role::PatientManager, TaskScope::PATIENT_OPENED),
            (Role::Billing, shared_without_patient),
            (Role::Sales, shared_without_patient),
        ] {
            assert!(can_mutate_operational_item(
                &actor(Uuid::new_v4(), role),
                concierge,
                "concierge",
                scope
            ));
        }
    }

    #[test]
    fn hold_transitions_preserve_approval_permissions() {
        for can_review in [false, true] {
            assert!(is_valid_status("on_hold"));
            assert!(is_allowed_status_transition("open", "on_hold", can_review));
            assert!(is_allowed_status_transition(
                "in_progress",
                "on_hold",
                can_review
            ));
            assert!(is_allowed_status_transition(
                "on_hold",
                "in_progress",
                can_review
            ));
            assert!(!is_allowed_status_transition(
                "completed",
                "on_hold",
                can_review
            ));
            assert!(!is_allowed_status_transition(
                "cancelled",
                "on_hold",
                can_review
            ));
            assert!(!is_allowed_status_transition(
                "on_hold",
                "completed",
                can_review
            ));
        }
        assert!(!is_allowed_status_transition("on_hold", "cancelled", false));
        assert!(is_allowed_status_transition("on_hold", "cancelled", true));
    }

    fn valid_schedule(
        kind: &str,
        start: Option<&str>,
        end: Option<&str>,
        due: Option<&str>,
    ) -> bool {
        validate_item_fields(
            kind, "Test", None, None, due, start, end, None, "normal", None, "internal", None,
            None, None, None, None, None, None,
        )
        .is_ok()
    }

    #[test]
    fn task_intervals_validate_without_requiring_dates_on_legacy_tasks() {
        let early = Some("2026-09-10T09:00:00Z");
        let late = Some("2026-09-10T10:00:00Z");
        assert!(valid_schedule("task", early, None, late));
        assert!(valid_schedule("task", None, None, late));
        assert!(valid_schedule("task", early, None, None));
        assert!(valid_schedule("task", None, None, None));
        assert!(!valid_schedule("task", early, None, early));
        assert!(!valid_schedule("task", late, None, early));
        assert!(!valid_schedule("task", early, late, None));
        assert!(!valid_schedule("task", Some("bad-date"), None, late));
    }

    #[test]
    fn event_schedule_invariants_are_preserved() {
        let early = Some("2026-09-10T09:00:00Z");
        let late = Some("2026-09-10T10:00:00Z");
        assert!(valid_schedule("event", early, late, None));
        assert!(valid_schedule("event", early, None, None));
        assert!(!valid_schedule("event", None, late, None));
        assert!(!valid_schedule("event", late, early, None));
        assert!(!valid_schedule("event", early, late, late));
    }

    #[test]
    fn explicit_patient_deny_blocks_view_collaboration_and_mutation() {
        let creator = Uuid::new_v4();
        let assignee = Uuid::new_v4();
        let denied_scope = TaskScope::PATIENT_OPENED.with_patient_denied(true);
        assert!(!denied_scope.patient_access);
        assert!(denied_scope.patient_denied);
        for role in [
            Role::CeoAssistant,
            Role::PatientManager,
            Role::TeamleadInterpreter,
        ] {
            let user = actor(Uuid::new_v4(), role);
            assert!(!can_view_operational_item(
                &user,
                assignee,
                creator,
                "concierge",
                denied_scope,
            ));
            assert!(!can_collaborate_on_operational_item(
                &user,
                assignee,
                creator,
                "concierge",
                denied_scope,
            ));
            assert!(!can_mutate_operational_item(
                &user,
                creator,
                "concierge",
                denied_scope,
            ));
        }
    }

    #[test]
    fn only_concierge_service_roles_can_link_tasks_to_services() {
        for role in [Role::Ceo, Role::PatientManager, Role::Concierge] {
            assert!(can_link_concierge_service(role));
        }
        for role in [
            Role::CeoAssistant,
            Role::Billing,
            Role::Sales,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(!can_link_concierge_service(role));
        }
    }
}
