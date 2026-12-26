use super::*;

pub(super) async fn list_items<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListItemsQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    if auth.role == Role::Concierge
        && let Some(project_id) = query.project_id
        && !crate::projects::has_project_access(&state, &auth, project_id).await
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
    let visibility = match TaskPatientVisibility::load(&state, &auth, &deps).await {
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

/// Where a ride starts or ends: the active airports, hotels and clinics of the
/// partner list. Name and address only: the concierge does not read the
/// clinics themselves.
pub(super) async fn list_ride_places(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let rows = match sqlx::query(
        r#"SELECT place.id, place.name, place.kind,
                  place.address_street, place.address_zip, place.address_city
           FROM (
               SELECT provider.id, provider.name,
                      provider.address_street, provider.address_zip, provider.address_city,
                      CASE
                          WHEN provider.provider_type = 'medical' THEN 'clinic'
                          WHEN EXISTS (
                              SELECT 1 FROM provider_taxonomy_assignments assignment
                              JOIN provider_taxonomy_nodes node ON node.id = assignment.taxonomy_node_id
                              WHERE assignment.provider_id = provider.id
                                AND node.code = 'nonmedical_airports'
                          ) THEN 'airport'
                          WHEN EXISTS (
                              SELECT 1 FROM provider_taxonomy_assignments assignment
                              JOIN provider_taxonomy_nodes node ON node.id = assignment.taxonomy_node_id
                              WHERE assignment.provider_id = provider.id
                                AND node.code IN ('nonmedical_hotels', 'nonmedical_private_accommodation')
                          ) THEN 'hotel'
                      END AS kind
               FROM providers provider
               WHERE provider.is_active
           ) place
           WHERE place.kind IS NOT NULL
           ORDER BY place.name, place.id"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "list places of a ride");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let text = |row: &sqlx::postgres::PgRow, column: &str| {
        row.try_get::<Option<String>, _>(column).unwrap_or_default()
    };
    Json(
        rows.iter()
            .map(|row| {
                serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "kind": text(row, "kind"),
                    "name": text(row, "name"),
                    "address_street": text(row, "address_street"),
                    "address_zip": text(row, "address_zip"),
                    "address_city": text(row, "address_city"),
                })
            })
            .collect::<Vec<_>>(),
    )
    .into_response()
}

pub(super) async fn list_assignees(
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

pub(super) async fn get_item_detail<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_operational_role(&auth) {
        return response;
    }
    let visibility = match TaskPatientVisibility::load(&state, &auth, &deps).await {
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
        "history": event_rows
            .iter()
            .filter_map(|row| build_history_json(row, access::reads_concierge_work(auth.role)))
            .collect::<Vec<_>>(),
        "attachments": attachment_rows.iter().filter_map(build_attachment_json).collect::<Vec<_>>(),
    }))
    .into_response()
}
