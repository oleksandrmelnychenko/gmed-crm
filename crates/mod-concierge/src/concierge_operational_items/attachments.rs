use super::*;

pub(super) async fn list_attachments(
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

pub(super) async fn list_all_attachments<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAttachmentFilesQuery>,
    deps: D,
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
    let visibility = match TaskPatientVisibility::load(&state, &auth, &deps).await {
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

pub(super) async fn upload_attachment<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(item_id): Path<Uuid>,
    mut multipart: Multipart,
    deps: D,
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
    let file_name_for_check = file_name.clone();
    let (validation_result, data) = match tokio::task::spawn_blocking(move || {
        let validated = validate_upload_magic_bytes(
            Some(file_name_for_check.as_str()),
            Some(claimed_mime.as_str()),
            &data,
        );
        let result = match validated {
            Err(message) => Err(file_sniff::upload_refusal(message)),
            Ok(sniffed) => {
                let mut mime_type = sniffed.unwrap_or(claimed_mime);
                let lower_name = file_name_for_check.to_ascii_lowercase();
                if lower_name.ends_with(".docx")
                    && matches!(
                        mime_type.as_str(),
                        "application/zip"
                            | "application/x-zip-compressed"
                            | "application/octet-stream"
                    )
                {
                    mime_type =
                        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                            .to_string();
                } else if lower_name.ends_with(".doc") && mime_type == "application/octet-stream" {
                    mime_type = "application/msword".to_string();
                }
                if !is_allowed_operational_attachment(&file_name_for_check, &mime_type, &data) {
                    Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Only PDF, PNG, JPG, JPEG, WebP, DOC and DOCX files are allowed",
                    ))
                } else {
                    Ok(mime_type)
                }
            }
        };
        (result, data)
    })
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "validate operational task attachment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate file");
        }
    };
    let mime_type = match validation_result {
        Ok(value) => value,
        Err(response) => return response,
    };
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
    let file_size = data.len();
    let attachment_id = Uuid::new_v4();
    let aad = format!("concierge_task_attachments:{item_id}:{attachment_id}");
    let message_keys = state.message_keys.clone();
    let (encrypted, nonce, key_id) = match tokio::task::spawn_blocking(move || {
        message_keys.encrypt_aad(
            crypto::Domain::ConciergeTaskAttachments,
            aad.as_bytes(),
            &data,
        )
    })
    .await
    {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => {
            tracing::error!(error = %error, item_id = %item_id, "encrypt operational task attachment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to encrypt file");
        }
        Err(error) => {
            tracing::error!(error = %error, item_id = %item_id, "encrypt operational task attachment task");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to encrypt file");
        }
    };
    let (_, storage_key, stored_name) = match deps.store_document_blob(&encrypted, &file_name).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            deps.remove_document_blob(&storage_key).await;
            tracing::error!(error = %error, item_id = %item_id, "begin operational attachment upload");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let context = match lock_task_attachment_context(&mut tx, &auth, item_id).await {
        Ok((context, _)) => context,
        Err(response) => {
            deps.remove_document_blob(&storage_key).await;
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
    .bind(file_size as i64)
    .bind(&storage_key)
    .bind(nonce)
    .bind(key_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        deps.remove_document_blob(&storage_key).await;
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
        "file_size": file_size,
    }))
    .execute(&mut *tx)
    .await
    {
        deps.remove_document_blob(&storage_key).await;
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
                deps.remove_document_blob(&storage_key).await;
                return response;
            }
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        deps.remove_document_blob(&storage_key).await;
        tracing::error!(error = %error, item_id = %item_id, "commit operational attachment upload");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "upload_concierge_operational_attachment",
        Some(auth.user_id),
        "task_attachment",
        Some(attachment_id),
        serde_json::json!({ "task_id": item_id, "mime_type": mime_type, "file_size": file_size }),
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

pub(super) async fn download_attachment<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, attachment_id)): Path<(Uuid, Uuid)>,
    deps: D,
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
    let encrypted = match deps
        .read_document_storage_bytes(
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
    let message_keys = state.message_keys.clone();
    let decrypted = match tokio::task::spawn_blocking(move || {
        message_keys.decrypt_aad(
            &key_id,
            crypto::Domain::ConciergeTaskAttachments,
            aad.as_bytes(),
            &encrypted,
            &nonce,
        )
    })
    .await
    {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => {
            tracing::error!(error = %error, attachment_id = %attachment_id, "decrypt operational task attachment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decrypt file");
        }
        Err(error) => {
            tracing::error!(error = %error, attachment_id = %attachment_id, "decrypt operational task attachment task");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decrypt file");
        }
    };
    let disposition = content_disposition::attachment(&file_name);
    axum::response::Response::builder()
        .header("content-type", mime_type)
        .header("content-disposition", disposition)
        .body(Body::from(decrypted))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub(super) async fn delete_attachment<D: ConciergeOperationalItemsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((item_id, attachment_id)): Path<(Uuid, Uuid)>,
    deps: D,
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
    deps.remove_document_blob(&storage_key).await;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AttachmentAccess {
    Manage,
    AssigneeUploads,
}

pub(super) fn attachment_access(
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

pub(super) const ATTACHMENT_ACCESS_DENIED: &str =
    "Only the task assignee, creator, or a higher role can change attachments";

pub(super) async fn ensure_operational_attachment_upload_access(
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

pub(super) async fn lock_task_attachment_context(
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

pub(super) async fn load_attachments(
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

pub(super) async fn load_attachment(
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

pub(super) fn build_attachment_json(row: &sqlx::postgres::PgRow) -> Option<serde_json::Value> {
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

pub(super) fn is_allowed_operational_attachment(
    file_name: &str,
    mime_type: &str,
    data: &[u8],
) -> bool {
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

pub(super) fn is_docx_container(data: &[u8]) -> bool {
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
