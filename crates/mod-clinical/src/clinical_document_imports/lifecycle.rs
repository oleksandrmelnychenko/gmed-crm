use super::*;

pub(super) async fn create_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<CreateImportRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }

    let document = match sqlx::query(
        r#"SELECT id, patient_id, is_medical, storage_key, mime_type,
                  original_filename, auto_name
           FROM documents
           WHERE id = $1 AND file_deleted_at IS NULL"#,
    )
    .bind(body.document_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(error) => {
            tracing::error!(error = %error, document_id = %body.document_id, "load import source document");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load document");
        }
    };
    let document_patient_id: Option<Uuid> = document.try_get("patient_id").unwrap_or_default();
    if document_patient_id != Some(patient_id) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document does not belong to this patient",
        );
    }
    if !document.try_get::<bool, _>("is_medical").unwrap_or(false) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Clinical import requires a medical document",
        );
    }
    if let Err(response) =
        ensure_document_access(&deps, &state, &auth, body.document_id, true).await
    {
        return response;
    }
    let Some(storage_key) = document
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        return err(StatusCode::CONFLICT, "Document file is unavailable");
    };
    let mime_type = document
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default();
    let original_filename = document
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default();
    let auto_name = document
        .try_get::<Option<String>, _>("auto_name")
        .unwrap_or_default();
    let data = match deps
        .read_document_storage_bytes(
            body.document_id,
            storage_key.as_str(),
            mime_type.as_deref(),
            original_filename.as_deref(),
            auto_name.as_deref(),
        )
        .await
    {
        Ok(data) => data,
        Err(error) => {
            tracing::error!(error = %error, document_id = %body.document_id, "read clinical import source document");
            return err(StatusCode::CONFLICT, "Document file is unavailable");
        }
    };
    if data.len() > MAX_IMPORT_FILE_BYTES {
        return err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Document exceeds the clinical import size limit",
        );
    }
    if let Err(message) =
        validate_clinical_import_file(original_filename.as_deref(), mime_type.as_deref(), &data)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    match scan_upload_bytes(
        original_filename.as_deref(),
        &data,
        is_production_env_from_process(),
    )
    .await
    {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(document_id = %body.document_id, "clinical import malware scan skipped");
        }
        Err(error) => {
            tracing::warn!(document_id = %body.document_id, %error, "clinical import rejected by malware scan");
            return err(StatusCode::UNPROCESSABLE_ENTITY, &error);
        }
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, document_id = %body.document_id, "begin clinical document import");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create import");
        }
    };
    let row = match sqlx::query(
        r#"INSERT INTO clinical_document_imports
               (patient_id, document_id, requested_by)
           VALUES ($1, $2, $3)
           ON CONFLICT (document_id) WHERE status IN ('queued', 'processing', 'review_required', 'applying')
                                             AND deleted_at IS NULL
           DO UPDATE SET updated_at = clinical_document_imports.updated_at
           RETURNING id, patient_id, document_id, status, document_type, source_language,
                     parser_version, draft, reviewed_draft, prepared_source_country,
                     prepared_patient_identity_confirmed, prepared_identity_gate_version,
                     prepared_at,
                     applied_counts, error_message, worker_id,
                     requested_by, reviewed_by, applied_by, locked_at, completed_at,
                     applied_at, created_at, updated_at, force_reextract,
                     replaces_import_id"#,
    )
    .bind(patient_id)
    .bind(body.document_id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, document_id = %body.document_id, "create clinical document import");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create import");
        }
    };

    let import_id: Uuid = row.get("id");
    let create_audit = audit::domain_event(
        "clinical_document_import_requested",
        Some(auth.user_id),
        "clinical_document_import",
        Some(import_id),
        json!({ "patient_id": patient_id, "document_id": body.document_id }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &create_audit).await {
        tracing::error!(error = %error, import_id = %import_id, "audit clinical document import request");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create import");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit clinical document import request");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create import");
    }

    let payload = match fetch_import(&state, patient_id, import_id).await {
        Ok(Some(full_row)) => import_json(&full_row),
        _ => import_json(&row),
    };
    (StatusCode::CREATED, Json(payload)).into_response()
}

pub(super) async fn list_imports<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{} WHERE i.patient_id = $1 AND i.deleted_at IS NULL ORDER BY i.created_at DESC LIMIT 50",
        import_list_select()
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "list clinical document imports");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load imports");
        }
    };
    let assignments = match deps.load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let document_id: Uuid = row.get("document_id");
        match deps
            .caller_can_view_document(&state, &auth, document_id, &assignments)
            .await
        {
            Ok(true) => items.push(import_summary_json(row)),
            Ok(false) => {}
            Err(response) => return response,
        }
    }
    Json(json!({ "items": items })).into_response()
}

pub(super) async fn get_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    match fetch_import(&state, patient_id, import_id).await {
        Ok(Some(row)) => {
            let document_id: Uuid = row.get("document_id");
            if let Err(response) =
                ensure_document_access(&deps, &state, &auth, document_id, false).await
            {
                return response;
            }
            Json(import_json(&row)).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Import not found"),
        Err(response) => response,
    }
}

pub(super) async fn delete_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, patient_id = %patient_id, "begin delete clinical document import");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete import");
        }
    };
    let row = match sqlx::query(
        r#"UPDATE clinical_document_imports
           SET deleted_at = now(), worker_id = NULL, locked_at = NULL, updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
             AND status <> 'applying'
           RETURNING document_id, status"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            let applying = sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1 FROM clinical_document_imports
                       WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
                         AND status = 'applying'
                   )"#,
            )
            .bind(import_id)
            .bind(patient_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap_or(false);
            return if applying {
                err(
                    StatusCode::CONFLICT,
                    "Applying imports cannot be deleted before completion",
                )
            } else {
                err(StatusCode::NOT_FOUND, "Import not found")
            };
        }
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, patient_id = %patient_id, "delete clinical document import");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete import");
        }
    };

    let delete_audit = audit::domain_event(
        "clinical_document_import_deleted",
        Some(auth.user_id),
        "clinical_document_import",
        Some(import_id),
        json!({
            "patient_id": patient_id,
            "document_id": row.get::<Uuid, _>("document_id"),
            "previous_status": row.get::<String, _>("status"),
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &delete_audit).await {
        tracing::error!(error = %error, import_id = %import_id, "audit delete clinical document import");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete import");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit delete clinical document import");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete import");
    }

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn retry_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let existing_document_id: Option<Uuid> = match sqlx::query_scalar(
        r#"SELECT document_id
           FROM clinical_document_imports
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "load clinical document import for retry");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to retry import");
        }
    };
    let Some(existing_document_id) = existing_document_id else {
        return err(StatusCode::NOT_FOUND, "Import not found");
    };
    if let Err(response) =
        ensure_document_access(&deps, &state, &auth, existing_document_id, true).await
    {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "begin retry clinical document import");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to retry import");
        }
    };
    let row = match sqlx::query(
        r#"UPDATE clinical_document_imports
           SET status = 'queued', error_message = NULL, worker_id = NULL,
               locked_at = NULL, completed_at = NULL, attempts = 0, updated_at = now()
           WHERE id = $1
             AND patient_id = $2
             AND status = 'failed'
             AND deleted_at IS NULL
             AND EXISTS (
                 SELECT 1 FROM documents d
                 WHERE d.id = clinical_document_imports.document_id
                   AND d.file_deleted_at IS NULL
                   AND d.storage_key IS NOT NULL
             )
           RETURNING id, patient_id, document_id, status, document_type, source_language,
                     parser_version, draft, reviewed_draft, applied_counts, error_message, worker_id,
                     requested_by, reviewed_by, applied_by, locked_at, completed_at,
                     applied_at, created_at, updated_at, force_reextract,
                     replaces_import_id"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "Only failed imports whose source document file is still stored can be retried",
            );
        }
        Err(sqlx::Error::Database(db_error))
            if db_error.code().as_deref() == Some("23505")
                && db_error.constraint() == Some("uq_clinical_document_imports_document_open") =>
        {
            return err(
                StatusCode::CONFLICT,
                "An open clinical import already exists for this document",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "retry clinical document import");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to retry import");
        }
    };
    let retry_audit = audit::domain_event(
        "clinical_document_import_retried",
        Some(auth.user_id),
        "clinical_document_import",
        Some(import_id),
        json!({
            "patient_id": patient_id,
            "document_id": row.get::<Uuid, _>("document_id"),
            "previous_status": "failed",
            "status": "queued",
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &retry_audit).await {
        tracing::error!(error = %error, import_id = %import_id, "audit retry clinical document import");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to retry import");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit retry clinical document import");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to retry import");
    }
    let payload = match fetch_import(&state, patient_id, import_id).await {
        Ok(Some(full_row)) => import_json(&full_row),
        _ => import_json(&row),
    };
    Json(payload).into_response()
}

pub(super) async fn abandon_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<AbandonImportRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let reason = body.reason.trim().to_string();
    if !(10..=2000).contains(&reason.chars().count()) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A reason of 10 to 2000 characters is required",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "begin abandon clinical import");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to abandon import",
            );
        }
    };
    let updated = sqlx::query(
        r#"UPDATE clinical_document_imports
           SET status = 'abandoned', abandoned_at = now(), abandoned_by = $3,
               abandon_reason = $4, worker_id = NULL, locked_at = NULL, updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND status = 'applying' AND deleted_at IS NULL
           RETURNING document_id, prepared_at"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&reason)
    .fetch_optional(&mut *tx)
    .await;
    let updated = match updated {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "Only an import in the apply stage can be abandoned",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "abandon clinical import");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to abandon import",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "clinical_document_import_abandoned",
            Some(auth.user_id),
            "clinical_document_import",
            Some(import_id),
            json!({
                "patient_id": patient_id,
                "document_id": updated.get::<Uuid, _>("document_id"),
                "previous_status": "applying",
                "status": "abandoned",
                "prepared_at": updated.get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepared_at"),
                "reason": reason,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, import_id = %import_id, "audit abandon clinical import");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to abandon import");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit abandon clinical import");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to abandon import",
        );
    }
    match fetch_import(&state, patient_id, import_id).await {
        Ok(Some(row)) => Json(import_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Import not found"),
        Err(response) => response,
    }
}

pub(super) async fn rescan_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "begin clinical document rescan");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to rescan import");
        }
    };
    let source = match sqlx::query(
        r#"SELECT id, document_id, status
           FROM clinical_document_imports
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Import not found"),
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "lock clinical document import for rescan");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to rescan import");
        }
    };
    let source_status: String = source.get("status");
    if !matches!(
        source_status.as_str(),
        "review_required" | "failed" | "applied"
    ) {
        return err(
            StatusCode::CONFLICT,
            "Only failed, review-ready, or applied imports can be rescanned",
        );
    }
    let document_id: Uuid = source.get("document_id");
    if let Err(response) = ensure_document_access(&deps, &state, &auth, document_id, true).await {
        return response;
    }

    let document_invalidated = match sqlx::query(
        r#"UPDATE documents
           SET extracted_text = NULL, text_extraction_status = 'not_started',
               text_extraction_method = NULL, text_extracted_at = NULL,
               text_extracted_by = NULL
           WHERE id = $1 AND patient_id = $2 AND file_deleted_at IS NULL"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected() == 1,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, document_id = %document_id, "invalidate document extraction cache for rescan");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to rescan import");
        }
    };
    if !document_invalidated {
        return err(StatusCode::CONFLICT, "Document file is unavailable");
    }

    let is_replacement = source_status == "applied";
    let row_result = if is_replacement {
        sqlx::query(
            r#"INSERT INTO clinical_document_imports
                   (patient_id, document_id, requested_by, force_reextract, replaces_import_id)
               VALUES ($1, $2, $3, true, $4)
               RETURNING id, patient_id, document_id, status, document_type, source_language,
                         parser_version, draft, reviewed_draft, prepared_source_country,
                         prepared_patient_identity_confirmed, prepared_identity_gate_version,
                         prepared_at, applied_counts, error_message, worker_id,
                         requested_by, reviewed_by, applied_by, locked_at, completed_at,
                         applied_at, created_at, updated_at, force_reextract,
                         replaces_import_id"#,
        )
        .bind(patient_id)
        .bind(document_id)
        .bind(auth.user_id)
        .bind(import_id)
        .fetch_one(&mut *tx)
        .await
    } else {
        sqlx::query(
            r#"UPDATE clinical_document_imports
               SET status = 'queued', document_type = NULL, source_language = NULL,
                   parser_version = NULL,
                   draft = '{"candidates":[],"warnings":[]}'::jsonb,
                   reviewed_draft = NULL, applied_counts = '{}'::jsonb,
                   error_message = NULL, reviewed_by = NULL, applied_by = NULL,
                   worker_id = NULL, locked_at = NULL, completed_at = NULL,
                   applied_at = NULL, prepared_payload_fingerprint = NULL,
                   prepared_source_country = NULL, prepared_candidate_payloads = '{}'::jsonb,
                   prepared_patient_identity_confirmed = false,
                   prepared_identity_gate_version = 0, prepared_at = NULL,
                   force_reextract = true, attempts = 0, updated_at = now()
               WHERE id = $1 AND patient_id = $2
                 AND status IN ('review_required', 'failed')
                 AND deleted_at IS NULL
               RETURNING id, patient_id, document_id, status, document_type, source_language,
                         parser_version, draft, reviewed_draft, prepared_source_country,
                         prepared_patient_identity_confirmed, prepared_identity_gate_version,
                         prepared_at, applied_counts, error_message, worker_id,
                         requested_by, reviewed_by, applied_by, locked_at, completed_at,
                         applied_at, created_at, updated_at, force_reextract,
                         replaces_import_id"#,
        )
        .bind(import_id)
        .bind(patient_id)
        .fetch_one(&mut *tx)
        .await
    };
    let row = match row_result {
        Ok(row) => row,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(
                StatusCode::CONFLICT,
                "A rescan attempt for this document is already active",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "queue clinical document rescan");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to rescan import");
        }
    };
    let queued_import_id: Uuid = row.get("id");
    let rescan_audit = audit::domain_event(
        "rescan_clinical_document_import",
        Some(auth.user_id),
        "clinical_document_import",
        Some(queued_import_id),
        json!({
            "patient_id": patient_id,
            "document_id": document_id,
            "status": "queued",
            "source_import_id": import_id,
            "replacement_attempt": is_replacement,
            "force_reextract": true,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &rescan_audit).await {
        tracing::error!(error = %error, import_id = %import_id, "audit clinical document rescan");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to rescan import");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit clinical document rescan");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to rescan import");
    }
    let payload = match fetch_import(&state, patient_id, queued_import_id).await {
        Ok(Some(full_row)) => import_json(&full_row),
        _ => import_json(&row),
    };
    Json(payload).into_response()
}
