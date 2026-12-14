use super::*;

#[derive(Debug, Default, Clone, serde::Serialize)]
pub(crate) struct DocumentDerivedContentPurge {
    pub extracted_texts: u64,
    pub translation_requests: u64,
    pub translations: u64,
    pub clinical_import_drafts: u64,
    pub auto_naming_results: u64,
    pub translated_documents: u64,
    #[serde(skip)]
    pub translated_document_files: Vec<String>,
}

pub(crate) const SOURCE_DOCUMENT_DELETED_REASON: &str = "source_document_deleted";

pub(crate) async fn translated_documents_of_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    document_ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut seen: HashSet<Uuid> = document_ids.iter().copied().collect();
    let mut derived = Vec::new();
    let mut frontier = document_ids.to_vec();
    while !frontier.is_empty() {
        let found: Vec<Uuid> = sqlx::query_scalar(
            r#"WITH translated AS (
                   SELECT translated_document_id AS id
                   FROM document_translation_requests
                   WHERE document_id = ANY($1) AND translated_document_id IS NOT NULL
                   UNION
                   SELECT translated_document_id
                   FROM document_translations
                   WHERE document_id = ANY($1) AND translated_document_id IS NOT NULL
               )
               SELECT DISTINCT version.id
               FROM translated
               JOIN documents translation ON translation.id = translated.id
               JOIN documents version
                 ON COALESCE(version.version_root_document_id, version.id)
                    = COALESCE(translation.version_root_document_id, translation.id)"#,
        )
        .bind(&frontier)
        .fetch_all(&mut **tx)
        .await?;
        frontier = found.into_iter().filter(|id| seen.insert(*id)).collect();
        derived.extend(frontier.iter().copied());
    }
    Ok(derived)
}

pub(super) async fn any_document_delivery_protected(
    executor: impl sqlx::PgExecutor<'_>,
    document_ids: &[Uuid],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM documents protected_document
               WHERE protected_document.id = ANY($1)
                 AND (
                   protected_document.signed_at IS NOT NULL
                   OR EXISTS(SELECT 1 FROM document_shares protected_share
                             WHERE protected_share.document_id = protected_document.id)
                   OR EXISTS(SELECT 1 FROM document_review_events review_event
                             WHERE review_event.document_id = protected_document.id)
                   OR EXISTS(SELECT 1 FROM document_signature_requests signature_request
                             WHERE signature_request.source_document_id = protected_document.id
                                OR signature_request.result_document_id = protected_document.id)
                   OR EXISTS(SELECT 1 FROM document_signature_attachments signature_attachment
                             WHERE signature_attachment.document_id = protected_document.id)
                   OR EXISTS(SELECT 1 FROM document_signature_members signature_member
                             WHERE signature_member.document_id = protected_document.id
                                OR signature_member.result_document_id = protected_document.id)
                 )
           )"#,
    )
    .bind(document_ids)
    .fetch_one(executor)
    .await
}

pub(crate) async fn purge_document_derived_content_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    document_ids: &[Uuid],
    actor_id: Option<Uuid>,
) -> Result<DocumentDerivedContentPurge, sqlx::Error> {
    if document_ids.is_empty() {
        return Ok(DocumentDerivedContentPurge::default());
    }
    let translated = translated_documents_of_in_tx(tx, document_ids).await?;
    let translated_rows: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        r#"SELECT id, storage_key
           FROM documents
           WHERE id = ANY($1)
             AND COALESCE(ursprung, '') NOT IN ('electronic_signature', 'electronic_signature_package')
           FOR UPDATE"#,
    )
    .bind(&translated)
    .fetch_all(&mut **tx)
    .await?;
    let translated_ids: Vec<Uuid> = translated_rows.iter().map(|(id, _)| *id).collect();
    let translated_document_files: Vec<String> = translated_rows
        .into_iter()
        .filter_map(|(_, key)| key.filter(|key| !key.trim().is_empty()))
        .collect();
    let mut translated_documents = 0;
    if !translated_ids.is_empty() {
        sqlx::query(
            "UPDATE document_shares SET revoked_at = now() WHERE document_id = ANY($1) AND revoked_at IS NULL",
        )
        .bind(&translated_ids)
        .execute(&mut **tx)
        .await?;
        translated_documents = sqlx::query(
            r#"UPDATE documents
               SET status = 'archived',
                   visibility = 'internal',
                   storage_key = NULL,
                   file_deleted_at = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                          THEN now() ELSE file_deleted_at END,
                   file_deleted_by = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                          THEN $2 ELSE file_deleted_by END,
                   file_delete_reason = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                             THEN $3 ELSE file_delete_reason END
               WHERE id = ANY($1)"#,
        )
        .bind(&translated_ids)
        .bind(actor_id)
        .bind(SOURCE_DOCUMENT_DELETED_REASON)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    }
    let all_ids: Vec<Uuid> = document_ids
        .iter()
        .chain(translated_ids.iter())
        .copied()
        .collect();
    let document_ids = all_ids.as_slice();
    let extracted_texts = sqlx::query(
        r#"UPDATE documents
           SET extracted_text = NULL,
               text_extraction_status = 'not_started',
               text_extraction_method = NULL,
               text_extracted_at = NULL,
               text_extracted_by = NULL,
               generated_manual_text = NULL,
               generated_bindings = NULL
           WHERE id = ANY($1)
             AND (extracted_text IS NOT NULL
                  OR text_extraction_status <> 'not_started'
                  OR generated_manual_text IS NOT NULL
                  OR generated_bindings IS NOT NULL)"#,
    )
    .bind(document_ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let cancelled_translation_request_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE document_translation_requests
           SET source_text = NULL,
               translated_text = NULL,
               status = CASE WHEN status IN ('pending', 'in_progress') THEN 'cancelled'
                             ELSE status END
           WHERE document_id = ANY($1) OR translated_document_id = ANY($1)
           RETURNING id"#,
    )
    .bind(document_ids)
    .fetch_all(&mut **tx)
    .await?;
    let translation_requests = cancelled_translation_request_ids.len() as u64;
    if !cancelled_translation_request_ids.is_empty() {
        sqlx::query(
            r#"UPDATE tasks
               SET status = 'cancelled',
                   completed_at = NULL,
                   updated_at = now()
               WHERE source_translation_request_id = ANY($1)
                 AND deleted_at IS NULL
                 AND status NOT IN ('completed', 'cancelled')"#,
        )
        .bind(&cancelled_translation_request_ids)
        .execute(&mut **tx)
        .await?;
    }
    let translations = sqlx::query(
        r#"UPDATE document_translations
           SET source_text = NULL,
               translated_text = ''
           WHERE document_id = ANY($1) OR translated_document_id = ANY($1)"#,
    )
    .bind(document_ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let clinical_import_drafts = sqlx::query(
        r#"UPDATE clinical_document_imports
           SET draft = '{"candidates":[],"warnings":[]}'::jsonb,
               reviewed_draft = NULL,
               prepared_candidate_payloads = '{}'::jsonb,
               status = CASE WHEN status IN ('queued', 'processing', 'review_required')
                             THEN 'failed' ELSE status END,
               error_message = CASE WHEN status IN ('queued', 'processing', 'review_required')
                                    THEN 'DOCUMENT_FILE_DELETED' ELSE error_message END,
               completed_at = CASE WHEN status IN ('queued', 'processing', 'review_required')
                                   THEN COALESCE(completed_at, now()) ELSE completed_at END,
               locked_at = NULL,
               worker_id = NULL
           WHERE document_id = ANY($1)"#,
    )
    .bind(document_ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let auto_naming_results = sqlx::query(
        r#"UPDATE document_auto_naming_jobs
           SET result = '{}'::jsonb,
               status = CASE WHEN status IN ('queued', 'processing') THEN 'failed'
                             ELSE status END,
               error_code = CASE WHEN status IN ('queued', 'processing')
                                 THEN 'document_file_deleted' ELSE error_code END,
               locked_at = NULL,
               worker_id = NULL
           WHERE document_id = ANY($1)"#,
    )
    .bind(document_ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(DocumentDerivedContentPurge {
        extracted_texts,
        translation_requests,
        translations,
        clinical_import_drafts,
        auto_naming_results,
        translated_documents,
        translated_document_files,
    })
}

pub(super) async fn delete_document_file(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<DeleteDocumentFileRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Billing]) {
        return resp;
    }

    let reason = body.reason.trim();
    if reason.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document deletion reason is required",
        );
    }

    let current = match fetch_document_row(&state, id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    if auth.role == Role::Billing {
        let uploaded_by = current
            .try_get::<Option<Uuid>, _>("uploaded_by")
            .unwrap_or_default();
        let art = current.try_get::<String, _>("art").unwrap_or_default();
        let origin = current
            .try_get::<Option<String>, _>("ursprung")
            .unwrap_or_default();
        if uploaded_by != Some(auth.user_id)
            || art != "invoice_document"
            || origin.as_deref() != Some("invoice_import")
        {
            return err(
                StatusCode::FORBIDDEN,
                "Billing can only replace its own unfinished invoice import",
            );
        }
    }
    let invoice_source_in_use = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM external_invoices WHERE source_document_id = $1)",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, document_id = %id, "validate invoice source before delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate document references",
            );
        }
    };
    if invoice_source_in_use {
        return err(
            StatusCode::CONFLICT,
            "Invoice source document is already in use",
        );
    }
    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let baseline_view = can_view_document_row(&auth, &current, &assignment_set);
    for capability in [AccessCapability::View, AccessCapability::Edit] {
        let allowed = match document_row_capability_allowed(
            &state,
            &auth,
            &current,
            capability,
            baseline_view,
        )
        .await
        {
            Ok(allowed) => allowed,
            Err(response) => return response,
        };
        if !allowed {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
    }
    if let Some(patient_id) = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        && let Err(resp) =
            crate::routes::patients::ensure_patient_processing_not_restricted(&state, patient_id)
                .await
    {
        return resp;
    }

    let upload_lead_id = current
        .try_get::<Option<Uuid>, _>("upload_lead_id")
        .unwrap_or_default();

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, document_id = %id, "begin document delete transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete document file",
            );
        }
    };
    let current = match sqlx::query(
        "SELECT status,visibility,patient_id,storage_key,file_deleted_at,signed_at FROM documents WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(error) => {
            tracing::error!(error = %error, document_id = %id, "lock document before file deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete document file");
        }
    };

    let previous_status = current
        .try_get::<String, _>("status")
        .unwrap_or_else(|_| "active".to_string());
    let previous_visibility = current
        .try_get::<String, _>("visibility")
        .unwrap_or_else(|_| "internal".to_string());
    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let had_storage_key = current
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default();
    let already_deleted_at = current
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
        .unwrap_or_default();

    if already_deleted_at.is_some() {
        return err(StatusCode::CONFLICT, "Document file was already deleted");
    }

    let delivery_protected = match any_document_delivery_protected(&mut *tx, &[id]).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, document_id = %id, "validate signature evidence before delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate document references",
            );
        }
    };
    if delivery_protected {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error":"document_delivery_protected",
                "message":"Sent or signed documents cannot be deleted"})),
        )
            .into_response();
    }
    let translation_protected = match translated_documents_of_in_tx(&mut tx, &[id]).await {
        Ok(translations) if translations.is_empty() => Ok(false),
        Ok(translations) => any_document_delivery_protected(&mut *tx, &translations).await,
        Err(error) => Err(error),
    };
    match translation_protected {
        Ok(false) => {}
        Ok(true) => {
            return (
                StatusCode::CONFLICT,
                Json(json!({"error":"document_translation_delivery_protected",
                    "message":"A translation of this document was sent or signed; the document and its translations are kept"})),
            )
                .into_response();
        }
        Err(error) => {
            tracing::error!(error = %error, document_id = %id, "validate translation evidence before delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate document references",
            );
        }
    }

    let staged_delete = match stage_document_file_delete(had_storage_key.as_deref()).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let revoked_rows = match sqlx::query(
        r#"UPDATE document_shares
           SET revoked_at = now()
           WHERE document_id = $1
             AND revoked_at IS NULL
           RETURNING id"#,
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            if let Some(staged) = staged_delete.as_ref() {
                rollback_staged_document_delete(staged).await;
            }
            tracing::error!(error = %error, document_id = %id, "revoke document shares for delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete document file",
            );
        }
    };

    let questionnaire_source_bytes_removed = match sqlx::query(
        r#"UPDATE lead_attachments
           SET data = ''::bytea,
               size_bytes = 0
           WHERE imported_document_id = $1
             AND (octet_length(data) > 0 OR size_bytes <> 0)"#,
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected() > 0,
        Err(error) => {
            if let Some(staged) = staged_delete.as_ref() {
                rollback_staged_document_delete(staged).await;
            }
            tracing::error!(error = %error, document_id = %id, "remove questionnaire source bytes");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete document file",
            );
        }
    };

    let derived_content = match purge_document_derived_content_in_tx(
        &mut tx,
        &[id],
        Some(auth.user_id),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            if let Some(staged) = staged_delete.as_ref() {
                rollback_staged_document_delete(staged).await;
            }
            tracing::error!(error = %error, document_id = %id, "remove derived document content");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete document file",
            );
        }
    };

    match sqlx::query(
        r#"UPDATE documents
           SET status = 'archived',
               visibility = 'internal',
               storage_key = NULL,
               file_deleted_at = now(),
               file_deleted_by = $2,
               file_delete_reason = $3
           WHERE id = $1 AND file_deleted_at IS NULL"#,
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() == 0 => {
            if let Some(staged) = staged_delete.as_ref() {
                rollback_staged_document_delete(staged).await;
            }
            return err(StatusCode::CONFLICT, "Document file was already deleted");
        }
        Ok(_) => {}
        Err(error) => {
            if let Some(staged) = staged_delete.as_ref() {
                rollback_staged_document_delete(staged).await;
            }
            tracing::error!(error = %error, document_id = %id, "mark document file deleted");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete document file",
            );
        }
    }

    if upload_lead_id.is_some() {
        let withdrawn = match crate::routes::lead_portal_intake::portal_update_time(&mut tx).await {
            Ok(withdrawn_at) => sqlx::query(
                "UPDATE lead_portal_uploads SET withdrawn_at = $2
                 WHERE document_id = $1 AND withdrawn_at IS NULL",
            )
            .bind(id)
            .bind(withdrawn_at)
            .execute(&mut *tx)
            .await
            .map(|_| ()),
            Err(error) => Err(error),
        };
        if let Err(error) = withdrawn {
            if let Some(staged) = staged_delete.as_ref() {
                rollback_staged_document_delete(staged).await;
            }
            tracing::error!(error = %error, document_id = %id, "withdraw the cabinet upload of a deleted file");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete document file",
            );
        }
    }

    if let Err(error) = tx.commit().await {
        if let Some(staged) = staged_delete.as_ref() {
            rollback_staged_document_delete(staged).await;
        }
        tracing::error!(error = %error, document_id = %id, "commit document delete transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete document file",
        );
    }

    if let Some(staged) = staged_delete.as_ref() {
        finalize_staged_document_delete(staged).await;
    }
    for storage_key in &derived_content.translated_document_files {
        remove_document_blob(storage_key).await;
    }

    let revoked_share_ids: Vec<_> = revoked_rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();

    state.audit_sender.try_send(audit::domain_event(
        "delete_document_file",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "patient_id": patient_id,
            "reason": reason,
            "previous_status": previous_status,
            "previous_visibility": previous_visibility,
            "had_stored_file": had_storage_key.is_some(),
            "file_removed_from_disk": staged_delete.is_some(),
            "questionnaire_source_bytes_removed": questionnaire_source_bytes_removed,
            "revoked_share_ids": revoked_share_ids,
            "derived_content_removed": derived_content,
        }),
    ));

    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.deleted",
        id,
        json!({
            "patient_id": patient_id,
            "previous_status": previous_status,
            "previous_visibility": previous_visibility,
            "revoked_share_count": revoked_share_ids.len(),
            "file_removed_from_disk": staged_delete.is_some(),
            "questionnaire_source_bytes_removed": questionnaire_source_bytes_removed,
        }),
    )
    .await;
    if let Some(lead_id) = upload_lead_id {
        crate::realtime::publish_lead_event(
            &state,
            Some(auth.user_id),
            "lead.portal_updated",
            lead_id,
            json!({ "change": "document_withdrawn", "document_id": id, "access_kind": "staff" }),
        )
        .await;
    }

    let fresh_row = match fetch_document_row(&state, id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    Json(json!({
        "ok": true,
        "document": document_json(&fresh_row),
        "revoked_share_count": revoked_share_ids.len(),
        "file_removed_from_disk": staged_delete.is_some(),
    }))
    .into_response()
}

pub(super) async fn release_document_to_patient_portal_internal(
    state: &AppState,
    actor_user_id: Uuid,
    id: Uuid,
    requires_confirmation: bool,
) -> Result<PortalReleaseResult, axum::response::Response> {
    release_document_to_patient_portal_as(
        state,
        actor_user_id,
        Some(actor_user_id),
        id,
        requires_confirmation,
    )
    .await
}

pub(super) async fn release_document_to_patient_portal_as(
    state: &AppState,
    actor_user_id: Uuid,
    audit_actor: Option<Uuid>,
    id: Uuid,
    requires_confirmation: bool,
) -> Result<PortalReleaseResult, axum::response::Response> {
    let row = match sqlx::query(
        r#"SELECT id, patient_id, visibility, status, auto_name, storage_key, file_deleted_at
           FROM documents
           WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Err(err(StatusCode::NOT_FOUND, "Document not found")),
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "load document for portal release");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release document to the portal",
            ));
        }
    };

    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only patient-linked documents can be released to the portal",
        ));
    };

    let current_visibility = row
        .try_get::<String, _>("visibility")
        .unwrap_or_else(|_| "internal".to_string());
    let doc_status = row.try_get::<String, _>("status").unwrap_or_default();
    if doc_status == "archived" {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "document_archived_not_releasable",
                "message": "Archived document versions cannot be released to the portal",
            })),
        )
            .into_response());
    }
    if doc_status == "draft" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Draft documents cannot be released to the patient portal",
        ));
    }
    let has_deleted_file = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
        .unwrap_or_default()
        .is_some();
    let has_storage_key = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
        .is_some_and(|key| !key.trim().is_empty());
    if has_deleted_file || !has_storage_key {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Documents without a stored file cannot be released to the patient portal",
        ));
    }
    let auto_name = row.try_get::<String, _>("auto_name").unwrap_or_default();
    let channel = "patient_portal".to_string();
    let today = crate::app_time::today();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "begin patient portal release tx");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to release document to the portal",
            ));
        }
    };
    let recipients = match sqlx::query(
        r#"SELECT DISTINCT u.id
           FROM users u
           JOIN patient_assignments pa ON pa.user_id = u.id
           JOIN patients p ON p.id = pa.patient_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'patient'
             AND NOT (pa.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                      AND p.birth_date <= ($2::date - INTERVAL '18 years')::date)
           ORDER BY u.id"#,
    )
    .bind(patient_id)
    .bind(today)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows
            .into_iter()
            .filter_map(|recipient| recipient.try_get::<Uuid, _>("id").ok())
            .collect::<Vec<_>>(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, document_id = %id, "load patient portal recipients");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient portal recipients",
            ));
        }
    };

    if recipients.is_empty() {
        return Err(err(
            StatusCode::CONFLICT,
            "No active patient portal user is linked to this patient",
        ));
    }

    if current_visibility != "patient_visible"
        && let Err(e) =
            sqlx::query("UPDATE documents SET visibility = 'patient_visible' WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
    {
        tracing::error!(error = %e, document_id = %id, "set patient portal visibility");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release document to the portal",
        ));
    }

    let existing_rows = match sqlx::query(
        r#"SELECT ds.id, ds.shared_with_user_id
           FROM document_shares ds
           JOIN users u ON u.id = ds.shared_with_user_id
           JOIN patient_assignments pa ON pa.user_id = u.id
           JOIN patients p ON p.id = pa.patient_id
           WHERE ds.document_id = $1
             AND pa.patient_id = $2
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'patient'
             AND ds.revoked_at IS NULL
             AND NOT (pa.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                      AND p.birth_date <= ($3::date - INTERVAL '18 years')::date)"#,
    )
    .bind(id)
    .bind(patient_id)
    .bind(today)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, patient_id = %patient_id, "load existing patient portal shares");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load existing portal releases",
            ));
        }
    };

    let existing_recipients: HashSet<_> = existing_rows
        .iter()
        .filter_map(|share| share.try_get::<Uuid, _>("shared_with_user_id").ok())
        .collect();
    let mut created_share_ids = Vec::new();
    let mut pending_notifications = Vec::new();

    for recipient_id in recipients.iter().copied() {
        if existing_recipients.contains(&recipient_id) {
            continue;
        }

        let inserted = match sqlx::query(
            r#"INSERT INTO document_shares (
                    document_id, shared_with_user_id, shared_by, channel, requires_confirmation
               ) VALUES ($1, $2, $3, $4, $5)
               RETURNING id"#,
        )
        .bind(id)
        .bind(recipient_id)
        .bind(actor_user_id)
        .bind(channel.as_str())
        .bind(requires_confirmation)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::error!(error = %e, document_id = %id, recipient_id = %recipient_id, "create patient portal share");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create patient portal release",
                ));
            }
        };

        let share_id = inserted
            .try_get::<Uuid, _>("id")
            .unwrap_or_else(|_| Uuid::nil());
        created_share_ids.push(share_id);

        if let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params, patient_id)
               VALUES ($1, 'document_release', $2, $3, 'document', $4, $5, $6)
               RETURNING id"#,
        )
        .bind(recipient_id)
        .bind(format!("New document released: {auto_name}"))
        .bind("A new document is available in your patient portal.")
        .bind(id)
        .bind(json!({ "document_name": auto_name }))
        .bind(patient_id)
        .fetch_one(&mut *tx)
        .await
        {
            pending_notifications.push((recipient_id, notification_id));
        }
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, document_id = %id, "commit patient portal release tx");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to release document to the portal",
        ));
    }
    for (recipient_id, notification_id) in pending_notifications {
        crate::realtime::publish_notification_event(
            state,
            recipient_id,
            "notification.created",
            Some(notification_id),
            json!({
                "entity_type": "document",
                "entity_id": id,
            }),
        )
        .await;
    }

    state.audit_sender.try_send(audit::domain_event(
        "release_document_to_patient_portal",
        audit_actor,
        "document",
        Some(id),
        json!({
            "patient_id": patient_id,
            "previous_visibility": current_visibility,
            "new_visibility": "patient_visible",
            "channel": channel,
            "requires_confirmation": requires_confirmation,
            "recipient_count": recipients.len(),
            "created_share_ids": created_share_ids,
        }),
    ));

    crate::realtime::publish_document_event(
        state,
        audit_actor,
        "document.portal_released",
        id,
        json!({
            "patient_id": patient_id,
            "visibility": "patient_visible",
            "requires_confirmation": requires_confirmation,
            "recipient_count": recipients.len(),
            "created_share_count": created_share_ids.len(),
        }),
    )
    .await;

    Ok(PortalReleaseResult {
        document_id: id,
        patient_id,
        visibility: "patient_visible",
        recipient_count: recipients.len(),
        created_share_count: created_share_ids.len(),
        requires_confirmation,
    })
}

pub(crate) async fn auto_send_provider_preparation_documents_for_confirmed_appointment(
    state: &AppState,
    actor_user_id: Uuid,
    appointment_id: Uuid,
) -> Result<AutoPreparationDocumentSendResult, axum::response::Response> {
    let appointment = match sqlx::query(
        r#"SELECT patient_id, order_id, provider_id, doctor_id, appointment_type, status,
                  (portal_released_at IS NOT NULL) AS portal_released
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Ok(AutoPreparationDocumentSendResult::default()),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %appointment_id, "load appointment for auto preparation documents");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to auto-send preparation documents",
            ));
        }
    };

    if appointment
        .try_get::<String, _>("appointment_type")
        .unwrap_or_default()
        != "medical"
        || appointment
            .try_get::<String, _>("status")
            .unwrap_or_default()
            != "confirmed"
    {
        return Ok(AutoPreparationDocumentSendResult::default());
    }
    if !appointment
        .try_get::<bool, _>("portal_released")
        .unwrap_or(false)
    {
        return Ok(AutoPreparationDocumentSendResult::default());
    }

    let Some(patient_id) = appointment
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return Ok(AutoPreparationDocumentSendResult::default());
    };
    match crate::routes::patients::ensure_patient_processing_allows(
        state,
        patient_id,
        "sending preparation documents",
    )
    .await
    {
        Ok(()) => {}
        Err(response) if response.status() == StatusCode::LOCKED => {
            return Ok(AutoPreparationDocumentSendResult::default());
        }
        Err(response) => return Err(response),
    }
    let Some(order_id) = appointment
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
    else {
        return Ok(AutoPreparationDocumentSendResult::default());
    };
    let Some(provider_id) = appointment
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default()
    else {
        return Ok(AutoPreparationDocumentSendResult::default());
    };
    let doctor_id = appointment
        .try_get::<Option<Uuid>, _>("doctor_id")
        .unwrap_or_default();

    let templates =
        load_provider_document_templates_for_confirmed_appointment(state, provider_id, doctor_id)
            .await?;
    if templates.is_empty() {
        return Ok(AutoPreparationDocumentSendResult::default());
    }

    let mut result = AutoPreparationDocumentSendResult {
        template_count: templates.len(),
        ..Default::default()
    };

    for template in templates {
        let template_id = template.id;
        let ursprung = format!(
            "auto_preparation:{}:{}",
            appointment_id,
            provider_template_public_id(template.id)
        );

        let claimed_delivery = claim_appointment_provider_template_delivery(
            state,
            ProviderTemplateDeliveryRecord {
                appointment_id,
                template_id,
                document_id: None,
                triggered_by: actor_user_id,
                delivery_status: "processing",
                error_message: None,
                delivered_at: None,
            },
        )
        .await?;

        let existing_document_id = if claimed_delivery {
            find_existing_auto_preparation_document(state, appointment_id, &ursprung).await?
        } else {
            wait_for_delivered_auto_preparation_document(state, appointment_id, template_id)
                .await?
                .or(
                    find_existing_auto_preparation_document(state, appointment_id, &ursprung)
                        .await?,
                )
        };

        let document_id = if let Some(value) = existing_document_id {
            result.reused_document_count += 1;
            value
        } else {
            if !claimed_delivery {
                record_appointment_provider_template_delivery(
                    state,
                    ProviderTemplateDeliveryRecord {
                        appointment_id,
                        template_id,
                        document_id: None,
                        triggered_by: actor_user_id,
                        delivery_status: "processing",
                        error_message: None,
                        delivered_at: None,
                    },
                )
                .await?;
            }

            let generated = match generate_provider_document_from_template_internal(
                state,
                actor_user_id,
                &GenerateDocumentRequest {
                    template_id: provider_template_public_id(template.id),
                    patient_id: Some(patient_id),
                    order_id: Some(order_id),
                    appointment_id: Some(appointment_id),
                    auto_name: None,
                    status: Some("active".to_string()),
                    visibility: Some("released_internal".to_string()),
                    ursprung: Some(ursprung),
                    ..GenerateDocumentRequest::default()
                },
                template,
            )
            .await
            {
                Ok(value) => value,
                Err(resp) => {
                    let _ = record_appointment_provider_template_delivery(
                        state,
                        ProviderTemplateDeliveryRecord {
                            appointment_id,
                            template_id,
                            document_id: None,
                            triggered_by: actor_user_id,
                            delivery_status: "failed",
                            error_message: Some("document_generation_failed"),
                            delivered_at: None,
                        },
                    )
                    .await;
                    return Err(resp);
                }
            };
            result.generated_document_count += 1;
            generated.id
        };

        let release = match release_document_to_patient_portal_internal(
            state,
            actor_user_id,
            document_id,
            true,
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => {
                let _ = record_appointment_provider_template_delivery(
                    state,
                    ProviderTemplateDeliveryRecord {
                        appointment_id,
                        template_id,
                        document_id: Some(document_id),
                        triggered_by: actor_user_id,
                        delivery_status: "failed",
                        error_message: Some("patient_portal_release_failed"),
                        delivered_at: None,
                    },
                )
                .await;
                return Err(resp);
            }
        };
        result.portal_release_count += release.created_share_count;

        record_appointment_provider_template_delivery(
            state,
            ProviderTemplateDeliveryRecord {
                appointment_id,
                template_id,
                document_id: Some(document_id),
                triggered_by: actor_user_id,
                delivery_status: "delivered",
                error_message: None,
                delivered_at: Some(chrono::Utc::now()),
            },
        )
        .await?;
    }

    if result.generated_document_count > 0
        || result.reused_document_count > 0
        || result.portal_release_count > 0
    {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO order_planning_preparation (
                    order_id, preparation_documents_status, preparation_documents_sent_at, preparation_documents_sent_by
               )
               SELECT o.id, 'sent', now(), $2
               FROM orders o
               WHERE o.id = $1
                 AND o.status NOT IN ('completed', 'cancelled')
               ON CONFLICT (order_id) DO UPDATE
               SET preparation_documents_status = 'sent',
                   preparation_documents_sent_at = COALESCE(order_planning_preparation.preparation_documents_sent_at, now()),
                   preparation_documents_sent_by = COALESCE(order_planning_preparation.preparation_documents_sent_by, $2)"#,
        )
        .bind(order_id)
        .bind(actor_user_id)
        .execute(&state.db)
        .await
        {
            tracing::error!(error = %error, order_id = %order_id, appointment_id = %appointment_id, "mark preparation documents sent after auto portal release");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update preparation document status",
            ));
        }

        state.audit_sender.try_send(audit::domain_event(
            "auto_send_partner_preparation_documents",
            Some(actor_user_id),
            "appointment",
            Some(appointment_id),
            json!({
                "order_id": order_id,
                "patient_id": patient_id,
                "template_count": result.template_count,
                "generated_document_count": result.generated_document_count,
                "reused_document_count": result.reused_document_count,
                "portal_release_count": result.portal_release_count,
            }),
        ));
        result.marked_sent = true;
    }

    Ok(result)
}

pub(super) async fn release_document_to_patient_portal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<PortalReleaseRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsManage) {
        return resp;
    }
    let channel =
        match normalize_share_channel(Some(body.channel.as_deref().unwrap_or("patient_portal"))) {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if channel != "patient_portal" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient portal release channel must be patient_portal",
        );
    }

    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let row = match fetch_document_row(&state, id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    for capability in [AccessCapability::View, AccessCapability::Edit] {
        let allowed =
            match document_row_capability_allowed(&state, &auth, &row, capability, baseline_view)
                .await
            {
                Ok(allowed) => allowed,
                Err(response) => return response,
            };
        if !allowed {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
    }

    match release_document_to_patient_portal_internal(
        &state,
        auth.user_id,
        id,
        body.requires_confirmation.unwrap_or(true),
    )
    .await
    {
        Ok(result) => Json(json!({
            "ok": true,
            "document_id": result.document_id,
            "patient_id": result.patient_id,
            "visibility": result.visibility,
            "recipient_count": result.recipient_count,
            "created_share_count": result.created_share_count,
            "requires_confirmation": result.requires_confirmation,
        }))
        .into_response(),
        Err(resp) => resp,
    }
}

pub(crate) async fn move_portal_release_to_version<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    from_document: Uuid,
    to_document: Uuid,
) -> Result<u64, sqlx::Error> {
    let today = crate::app_time::today();
    sqlx::query(
        r#"WITH ended AS (
               UPDATE document_shares ds
               SET revoked_at = now()
               FROM documents d
               WHERE d.id = ds.document_id
                 AND ds.document_id = $1
                 AND ds.channel = 'patient_portal'
                 AND ds.revoked_at IS NULL
                 AND d.visibility = 'patient_visible'
               RETURNING ds.shared_with_user_id, ds.shared_by, ds.requires_confirmation, d.patient_id
           ), eligible AS (
               SELECT e.shared_with_user_id, e.shared_by, e.requires_confirmation
               FROM ended e
               WHERE e.patient_id IS NULL
                  OR EXISTS (
                      SELECT 1
                      FROM patient_assignments pa
                      JOIN patients p ON p.id = pa.patient_id
                      WHERE pa.patient_id = e.patient_id
                        AND pa.user_id = e.shared_with_user_id
                        AND pa.revoked_at IS NULL
                        AND NOT (pa.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                                 AND p.birth_date <= ($3::date - INTERVAL '18 years')::date)
                  )
           ), released AS (
               UPDATE documents
               SET visibility = 'patient_visible'
               WHERE id = $2 AND EXISTS (SELECT 1 FROM eligible)
           )
           INSERT INTO document_shares (
               document_id, shared_with_user_id, shared_by, channel, requires_confirmation
           )
           SELECT $2, shared_with_user_id, shared_by, 'patient_portal', requires_confirmation
           FROM eligible"#,
    )
    .bind(from_document)
    .bind(to_document)
    .bind(today)
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

pub(super) async fn revoke_document_from_patient_portal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsManage) {
        return resp;
    }

    let row = match fetch_document_row(&state, id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    for capability in [AccessCapability::View, AccessCapability::Edit] {
        let allowed =
            match document_row_capability_allowed(&state, &auth, &row, capability, baseline_view)
                .await
            {
                Ok(allowed) => allowed,
                Err(response) => return response,
            };
        if !allowed {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
    }

    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only patient-linked documents can be revoked from the portal",
        );
    };

    let revoke_failed = |e: sqlx::Error| {
        tracing::error!(error = %e, document_id = %id, patient_id = %patient_id, "revoke patient portal release");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to revoke patient portal release",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return revoke_failed(e),
    };
    let revoked_rows = match sqlx::query(
        r#"UPDATE document_shares ds
           SET revoked_at = now()
           WHERE ds.document_id = $1
             AND ds.revoked_at IS NULL
             AND (ds.channel = 'patient_portal'
                  OR EXISTS (SELECT 1 FROM users u
                             WHERE u.id = ds.shared_with_user_id AND u.role = 'patient'))
           RETURNING ds.id, ds.shared_with_user_id"#,
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(e) => return revoke_failed(e),
    };

    if revoked_rows.is_empty() {
        return err(StatusCode::NOT_FOUND, "Patient portal release not found");
    }

    if let Err(e) = sqlx::query(
        "UPDATE documents SET visibility = 'internal' WHERE id = $1 AND visibility = 'patient_visible'",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    {
        return revoke_failed(e);
    }

    let revoked_share_ids: Vec<_> = revoked_rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();

    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "revoke_document_from_patient_portal",
            Some(auth.user_id),
            "document",
            Some(id),
            json!({
                "patient_id": patient_id,
                "revoked_share_ids": revoked_share_ids,
                "previous_visibility": row.try_get::<String, _>("visibility").unwrap_or_default(),
            }),
        ),
    )
    .await
    {
        return revoke_failed(e);
    }
    if let Err(e) = tx.commit().await {
        return revoke_failed(e);
    }

    let revoked_login_ids: Vec<Uuid> = revoked_rows
        .iter()
        .filter_map(|row| {
            row.try_get::<Option<Uuid>, _>("shared_with_user_id")
                .ok()
                .flatten()
        })
        .collect();
    let revoked_title = crate::patient_notice_language::Texts::new(
        "Dokument zurückgezogen",
        "Документ отозван",
        "Документ відкликано",
        "Document withdrawn",
    );
    let revoked_body = crate::patient_notice_language::Texts::new(
        "Ein Dokument ist in Ihrem Portal nicht mehr verfügbar.",
        "Документ больше не доступен в вашем портале.",
        "Документ більше не доступний у вашому порталі.",
        "A document is no longer available in your portal.",
    );
    let today = crate::app_time::today();
    let revoked_notice_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params, patient_id)
           SELECT u.id, 'document_release_revoked',
                  {title_sql},
                  {body_sql},
                  'document', $1, $3, $6
           FROM users u
           WHERE u.id = ANY($2) AND u.is_active = true AND u.role = 'patient'
             AND EXISTS (
                 SELECT 1
                 FROM patient_assignments pa
                 JOIN patients p ON p.id = pa.patient_id
                 WHERE pa.patient_id = $6
                   AND pa.user_id = u.id
                   AND pa.revoked_at IS NULL
                   AND NOT (pa.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                            AND p.birth_date <= ($7::date - INTERVAL '18 years')::date)
             )
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$4", "u", "$6::uuid"),
        body_sql = crate::patient_notice_language::text_sql("$5", "u", "$6::uuid"),
    );
    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&revoked_notice_sql))
        .bind(id)
        .bind(&revoked_login_ids)
        .bind(json!({
            "document_name": row.try_get::<String, _>("auto_name").unwrap_or_default(),
        }))
        .bind(revoked_title.to_json())
        .bind(revoked_body.to_json())
        .bind(patient_id)
        .bind(today)
        .fetch_all(&state.db)
        .await
    {
        Ok(notified) => {
            for notice in notified {
                if let (Ok(notification_id), Ok(user_id)) = (
                    notice.try_get::<Uuid, _>("id"),
                    notice.try_get::<Uuid, _>("user_id"),
                ) {
                    crate::realtime::publish_notification_event(
                        &state,
                        user_id,
                        "notification.created",
                        Some(notification_id),
                        json!({ "entity_type": "document", "entity_id": id }),
                    )
                    .await;
                }
            }
        }
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "notify patient of revoked document")
        }
    }

    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.portal_revoked",
        id,
        json!({
            "patient_id": patient_id,
            "revoked_share_count": revoked_share_ids.len(),
        }),
    )
    .await;

    Json(json!({
        "ok": true,
        "document_id": id,
        "patient_id": patient_id,
        "revoked_share_count": revoked_share_ids.len(),
    }))
    .into_response()
}
