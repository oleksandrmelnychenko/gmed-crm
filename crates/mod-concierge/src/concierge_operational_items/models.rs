use super::*;

pub(super) const MAX_OPERATIONAL_ATTACHMENT_SIZE: usize = 20 * 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct ListItemsQuery {
    pub(super) status: Option<String>,
    pub(super) kind: Option<String>,
    pub(super) assigned_to: Option<Uuid>,
    pub(super) audience: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) project_id: Option<Uuid>,
    pub(super) archive: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ListAttachmentFilesQuery {
    pub(super) q: Option<String>,
    pub(super) kind: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateItemRequest {
    pub(super) request_id: Uuid,
    pub(super) parent_task_id: Option<Uuid>,
    pub(super) kind: String,
    pub(super) title: String,
    pub(super) note: Option<String>,
    pub(super) assigned_to: Option<Uuid>,
    pub(super) concierge_service_id: Option<Uuid>,
    pub(super) due_at: Option<String>,
    pub(super) starts_at: Option<String>,
    pub(super) ends_at: Option<String>,
    pub(super) location: Option<String>,
    pub(super) priority: Option<String>,
    pub(super) reminder_at: Option<String>,
    pub(super) task_audience: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) project_id: Option<Uuid>,
    pub(super) external_assignee_type: Option<String>,
    pub(super) external_assignee_name: Option<String>,
    pub(super) external_assignee_phone: Option<String>,
    pub(super) external_assignee_email: Option<String>,
    #[serde(default)]
    pub(super) order_id: Option<Uuid>,
    #[serde(default)]
    pub(super) lead_id: Option<Uuid>,
    #[serde(default)]
    pub(super) purchase_limit: Option<String>,
}

/// Tells a field that was not sent (keep) from an explicit null (clear).
fn sent_field<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

/// What the purchase may cost; an empty value means no limit.
pub(super) fn parse_purchase_limit(
    value: Option<&str>,
) -> Result<Option<Decimal>, axum::response::Response> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    value
        .parse::<Decimal>()
        .ok()
        .filter(|limit| {
            *limit > Decimal::ZERO && *limit <= Decimal::from(9_999_999) && limit.scale() <= 2
        })
        .map(Some)
        .ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "purchase_limit must be a positive amount",
            )
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateItemRequest {
    pub(super) expected_updated_at: String,
    pub(super) kind: String,
    pub(super) title: String,
    pub(super) note: Option<String>,
    pub(super) assigned_to: Option<Uuid>,
    pub(super) concierge_service_id: Option<Uuid>,
    pub(super) due_at: Option<String>,
    pub(super) starts_at: Option<String>,
    pub(super) ends_at: Option<String>,
    pub(super) location: Option<String>,
    pub(super) priority: String,
    pub(super) status: String,
    pub(super) reminder_at: Option<String>,
    pub(super) task_audience: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) project_id: Option<Uuid>,
    pub(super) external_assignee_type: Option<String>,
    pub(super) external_assignee_name: Option<String>,
    pub(super) external_assignee_phone: Option<String>,
    pub(super) external_assignee_email: Option<String>,
    #[serde(default, deserialize_with = "sent_field")]
    pub(super) purchase_limit: Option<Option<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateItemStatusRequest {
    pub(super) expected_updated_at: String,
    pub(super) status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CloseChildrenRequest {
    pub(super) status: String,
}

#[derive(Clone, Copy)]
pub(super) struct PendingNotification {
    pub(super) id: Uuid,
    pub(super) user_id: Uuid,
}

pub(super) struct TaskMutationContext {
    pub(super) assigned_to: Uuid,
    pub(super) assigned_by: Uuid,
    pub(super) title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddCommentRequest {
    pub(super) request_id: Uuid,
    pub(super) body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateCommentRequest {
    pub(super) request_id: Uuid,
    pub(super) body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChildDeleteRequest {
    pub(super) request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddChecklistItemRequest {
    pub(super) request_id: Uuid,
    pub(super) label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateChecklistItemRequest {
    pub(super) request_id: Uuid,
    pub(super) label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ToggleChecklistItemRequest {
    pub(super) request_id: Uuid,
    pub(super) completed: bool,
}

pub(super) struct ValidatedItemFields {
    pub(super) kind: String,
    pub(super) title: String,
    pub(super) note: Option<String>,
    pub(super) concierge_service_id: Option<Uuid>,
    pub(super) due_at: Option<DateTime<Utc>>,
    pub(super) starts_at: Option<DateTime<Utc>>,
    pub(super) ends_at: Option<DateTime<Utc>>,
    pub(super) location: Option<String>,
    pub(super) priority: String,
    pub(super) reminder_at: Option<DateTime<Utc>>,
    pub(super) task_audience: String,
    pub(super) patient_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) project_id: Option<Uuid>,
    pub(super) external_assignee_type: Option<String>,
    pub(super) external_assignee_name: Option<String>,
    pub(super) external_assignee_phone: Option<String>,
    pub(super) external_assignee_email: Option<String>,
}

pub(super) const OPERATIONAL_ITEM_RESPONSE_QUERY: &str = r#"SELECT t.id, t.title, t.description AS operational_note, t.assigned_to, t.assigned_by,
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
          t.concierge_service_type, t.concierge_details, t.work_summary,
          t.spent_minutes, t.mileage_km, t.work_logged_by,
          t.work_date, to_char(t.work_from, 'HH24:MI') AS work_from,
          to_char(t.work_to, 'HH24:MI') AS work_to,
          work_writer.name AS work_logged_by_name,
          (t.work_logged_at AT TIME ZONE 'Europe/Berlin')::date AS work_logged_on,
          t.currency AS task_currency, t.purchase_limit,
          concierge_task_receipts_total(t.id) AS receipts_total,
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
          assigner.role AS assigned_by_role, assignee.role AS assigned_to_role,
          (COALESCE(cs.billing_status, t.billing_status) IN ('billed', 'settled')
           AND (t.concierge_service_id IS NOT NULL OR t.service_status IS NOT NULL)) AS service_billing_locked,
                  t.concierge_service_id IS NOT NULL AS follows_service,
          NULLIF(BTRIM(CONCAT_WS(' ', patient.first_name, patient.last_name)), '') AS patient_name,
          patient.birth_date AS patient_birth_date,
          task_provider.name AS provider_name, task_provider.phone AS provider_phone,
          task_provider.email AS provider_email,
          t.patient_id IS NOT NULL AS has_patient,
          EXISTS (
              SELECT 1 FROM orders active_order
              WHERE active_order.patient_id = t.patient_id
                AND active_order.status = 'active' AND active_order.intake_state <> 'draft'
          ) AS patient_has_active_order,
          viewer_scope.project_access, viewer_scope.patient_access
   FROM tasks t
   JOIN users assignee ON assignee.id = t.assigned_to
   JOIN users assigner ON assigner.id = t.assigned_by
   LEFT JOIN users archiver ON archiver.id = t.archived_by
   LEFT JOIN users work_writer ON work_writer.id = t.work_logged_by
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

pub(super) const COMMENT_RESPONSE_QUERY: &str = r#"SELECT comment.id, comment.body, comment.created_by,
          author.name AS created_by_name, comment.created_at, comment.updated_at, comment.edited_at
   FROM concierge_operational_task_comments comment
   JOIN users author ON author.id = comment.created_by
   WHERE comment.id = $1 AND comment.deleted_at IS NULL"#;

pub(super) const CHECKLIST_ITEM_RESPONSE_QUERY: &str = r#"SELECT item.id, item.label, item.position, item.is_completed,
          item.completed_by, item.completed_at, item.created_by,
          creator.name AS created_by_name,
          completer.name AS completed_by_name,
          item.created_at, item.updated_at
   FROM concierge_operational_task_checklist_items item
   JOIN users creator ON creator.id = item.created_by
   LEFT JOIN users completer ON completer.id = item.completed_by
   WHERE item.id = $1 AND item.deleted_at IS NULL"#;

#[allow(clippy::too_many_arguments)]
#[allow(clippy::result_large_err)]
pub(super) fn validate_item_fields(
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
            .is_some_and(|value| !email_address::is_valid_email(value))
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

pub(super) fn create_item_payload_fingerprint(
    assigned_to: Uuid,
    fields: &ValidatedItemFields,
) -> String {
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
pub(super) fn normalize_text(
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
pub(super) fn parse_datetime(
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

pub(super) async fn load_item<D: ConciergeOperationalItemsDeps>(
    state: &AppState,
    auth: &AuthUser,
    item_id: Uuid,
    deps: &D,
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
    let visibility = TaskPatientVisibility::load(state, auth, deps).await?;
    Ok(build_item_json(auth, &visibility, &row))
}

pub(super) async fn load_item_in_transaction<R: crate::PatientViewRuleLookup>(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    visibility: &TaskPatientVisibility<R>,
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

pub(super) fn build_item_json<R: crate::PatientViewRuleLookup>(
    auth: &AuthUser,
    visibility: &TaskPatientVisibility<R>,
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
    let work_log = access::reads_concierge_work(auth.role);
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
        "assigned_to_active": row.try_get::<bool, _>("assigned_to_active").unwrap_or(true),
        "assigned_by": row.try_get::<Uuid, _>("assigned_by").ok()?,
        "assigned_by_name": row.try_get::<String, _>("assigned_by_name").unwrap_or_default(),
        "assigned_by_role": row.try_get::<String, _>("assigned_by_role").unwrap_or_default(),
        "assigned_to_role": row.try_get::<String, _>("assigned_to_role").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        // A booked service sets the time of its task, also when the service itself is not shown.
        "follows_service": row.try_get::<bool, _>("follows_service").unwrap_or(false),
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
        "patient_has_active_order": work_log && patient_visible
            && row.try_get::<bool, _>("patient_has_active_order").unwrap_or(false),
        "patient_birth_date": row.try_get::<Option<chrono::NaiveDate>, _>("patient_birth_date").unwrap_or_default().filter(|_| patient_visible).map(|value| value.to_string()),
        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "provider_phone": row.try_get::<Option<String>, _>("provider_phone").unwrap_or_default(),
        "provider_email": row.try_get::<Option<String>, _>("provider_email").unwrap_or_default(),
        "project_id": row.try_get::<Option<Uuid>, _>("project_id").unwrap_or_default(),
        "project_name": row.try_get::<Option<String>, _>("project_name").unwrap_or_default(),
        "service_type": row.try_get::<Option<String>, _>("concierge_service_type").unwrap_or_default().filter(|_| work_log),
        "service_details": row.try_get::<Option<serde_json::Value>, _>("concierge_details").unwrap_or_default().filter(|_| work_log),
        "work_summary": row.try_get::<Option<String>, _>("work_summary").unwrap_or_default().filter(|_| work_log),
        "spent_minutes": row.try_get::<Option<i32>, _>("spent_minutes").unwrap_or_default().filter(|_| work_log),
        "mileage_km": row.try_get::<Option<i32>, _>("mileage_km").unwrap_or_default().filter(|_| work_log),
        "work_date": row.try_get::<Option<chrono::NaiveDate>, _>("work_date").unwrap_or_default().filter(|_| work_log),
        "work_from": row.try_get::<Option<String>, _>("work_from").unwrap_or_default().filter(|_| work_log),
        "work_to": row.try_get::<Option<String>, _>("work_to").unwrap_or_default().filter(|_| work_log),
        "work_logged_by": row.try_get::<Option<Uuid>, _>("work_logged_by").unwrap_or_default().filter(|_| work_log),
        "work_logged_by_name": row.try_get::<Option<String>, _>("work_logged_by_name").unwrap_or_default().filter(|_| work_log),
        "work_logged_on": row.try_get::<Option<chrono::NaiveDate>, _>("work_logged_on").unwrap_or_default().filter(|_| work_log),
        "currency": row.try_get::<String, _>("task_currency").unwrap_or_else(|_| "EUR".to_string()),
        "purchase_limit": row.try_get::<Option<Decimal>, _>("purchase_limit").unwrap_or_default().filter(|_| work_log).map(|value| format!("{value:.2}")),
        "receipts_total": row.try_get::<Decimal, _>("receipts_total").ok().filter(|_| work_log).map(|value| format!("{value:.2}")),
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

pub(super) fn format_datetime(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<DateTime<Utc>>, _>(column)
        .unwrap_or_default()
        .map(|value| value.to_rfc3339())
}

/// The recorded work and the purchase limit stay out of the history of those
/// who do not get them on the task itself; stored events carry both.
pub(super) fn build_history_json(
    row: &sqlx::postgres::PgRow,
    reads_work: bool,
) -> Option<serde_json::Value> {
    let event_type = row.try_get::<String, _>("event_type").ok()?;
    if !reads_work && event_type == "work_log_updated" {
        return None;
    }
    let mut payload = row
        .try_get::<serde_json::Value, _>("payload")
        .unwrap_or_else(|_| serde_json::json!({}));
    if !reads_work && let Some(fields) = payload.as_object_mut() {
        fields.remove("purchase_limit");
        fields.remove("previous_purchase_limit");
    }
    Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "event_type": event_type,
        "actor_id": row.try_get::<Option<Uuid>, _>("actor_id").unwrap_or_default(),
        "actor_name": row.try_get::<Option<String>, _>("actor_name").unwrap_or_default(),
        "payload": payload,
        "created_at": format_datetime(row, "created_at"),
    }))
}

pub(super) fn is_valid_kind(value: &str) -> bool {
    matches!(value, "task" | "event")
}

pub(super) fn is_valid_audience(value: &str) -> bool {
    matches!(value, "internal" | "external")
}

pub(super) fn is_valid_external_assignee_type(value: &str) -> bool {
    matches!(value, "driver" | "hotel" | "clinic" | "partner" | "other")
}

pub(super) fn is_valid_priority(value: &str) -> bool {
    matches!(value, "low" | "normal" | "high" | "urgent")
}

pub(super) fn is_valid_status(value: &str) -> bool {
    matches!(
        value,
        "open" | "in_progress" | "on_hold" | "review" | "completed" | "cancelled"
    )
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(super) fn err_with_code(
    status: StatusCode,
    code: &str,
    message: &str,
) -> axum::response::Response {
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
