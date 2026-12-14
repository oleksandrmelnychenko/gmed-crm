use super::*;

pub(super) async fn upload_interpreter_profile_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
    mut multipart: Multipart,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, true).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let mut file_data: Option<Vec<u8>> = None;
    let mut file_name: Option<String> = None;
    let mut mime_type = String::from("application/octet-stream");
    let mut document_kind = String::from("other");
    let mut auto_name: Option<String> = None;
    let mut notes: Option<String> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                if let Some(content_type) = field.content_type() {
                    mime_type = content_type.to_string();
                }
                match field.bytes().await {
                    Ok(bytes) => {
                        if bytes.len() > MAX_FILE_SIZE {
                            return crate::file_sniff::upload_too_large(MAX_FILE_SIZE);
                        }
                        file_data = Some(bytes.to_vec());
                    }
                    Err(error) => {
                        tracing::error!(error = %error, interpreter_id = %interpreter_id, "read interpreter profile document upload");
                        return crate::file_sniff::upload_read_failure(&error, MAX_FILE_SIZE);
                    }
                }
            }
            "document_kind" | "documentKind" => {
                document_kind = parse_multipart_text(field).await.unwrap_or_default();
            }
            "auto_name" | "autoName" => {
                auto_name = parse_multipart_optional_text(field).await;
            }
            "notes" => {
                notes = parse_multipart_optional_text(field).await;
            }
            _ => {}
        }
    }

    let Some(document_kind) = normalize_interpreter_profile_document_kind(&document_kind) else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid document kind");
    };
    if document_kind == "avv" && !can_manage_interpreter_pay_data(&auth) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the interpreter team lead or the CEO can upload a contract or AVV",
        );
    }
    let data = match file_data {
        Some(data) if !data.is_empty() => data,
        _ => return err(StatusCode::BAD_REQUEST, "No file uploaded"),
    };
    match validate_upload_magic_bytes(file_name.as_deref(), Some(mime_type.as_str()), &data) {
        Ok(Some(validated_mime)) => mime_type = validated_mime,
        Ok(None) => {}
        Err(message) => return crate::file_sniff::upload_refusal(message),
    }
    match scan_upload_bytes(file_name.as_deref(), &data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(
                size_bytes = data.len(),
                "virus scanner unavailable; interpreter profile document scan skipped"
            );
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }

    let original_filename = file_name.unwrap_or_else(|| "interpreter-profile-document".to_string());
    let resolved_auto_name = auto_name.unwrap_or_else(|| {
        format!(
            "{} - {}",
            interpreter_profile_document_kind_label(document_kind),
            original_filename
        )
    });
    let persist_input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id: None,
        lead_id: None,
        order_id: None,
        appointment_id: None,
        auto_name: resolved_auto_name.as_str(),
        original_filename: original_filename.as_str(),
        art: "interpreter_profile_document",
        category: Some(document_kind),
        status: "active",
        visibility: "internal",
        is_medical: false,
        mime_type: mime_type.as_str(),
        klinik: None,
        ursprung: Some("interpreter_profile"),
        notes: notes.as_deref(),
        document_direction: Some("incoming"),
        document_variant: Some("original"),
        document_language: None,
        access_category: Some("internal"),
        document_date: Some(crate::app_time::today()),
        source_person: Some("interpreter_profile"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: Some("GMED"),
        financial_status: None,
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: None,
        version_root_document_id: None,
        replaces_document_id: None,
        version_number: 1,
        uploaded_by: auth.user_id,
    };
    let (document_id, file_size, original_filename, _storage_key) =
        match persist_document_file(&state, &data, &persist_input).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let link_result = match profile_kind {
        InterpreterProfileKind::User => {
            sqlx::query(
                r#"INSERT INTO interpreter_profile_documents (
                        document_id, interpreter_id, document_kind, uploaded_by
                   ) VALUES ($1, $2, $3, $4)
                   ON CONFLICT (document_id)
                   DO UPDATE SET interpreter_id = EXCLUDED.interpreter_id,
                                 document_kind = EXCLUDED.document_kind,
                                 uploaded_by = EXCLUDED.uploaded_by"#,
            )
            .bind(document_id)
            .bind(interpreter_id)
            .bind(document_kind)
            .bind(auth.user_id)
            .execute(&state.db)
            .await
        }
        InterpreterProfileKind::Standalone => {
            sqlx::query(
                r#"INSERT INTO interpreter_standalone_profile_documents (
                        document_id, standalone_profile_id, document_kind, uploaded_by
                   ) VALUES ($1, $2, $3, $4)
                   ON CONFLICT (document_id)
                   DO UPDATE SET standalone_profile_id = EXCLUDED.standalone_profile_id,
                                 document_kind = EXCLUDED.document_kind,
                                 uploaded_by = EXCLUDED.uploaded_by"#,
            )
            .bind(document_id)
            .bind(interpreter_id)
            .bind(document_kind)
            .bind(auth.user_id)
            .execute(&state.db)
            .await
        }
    };

    if let Err(error) = link_result {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, document_id = %document_id, "link interpreter profile document");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link interpreter profile document",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "upload_interpreter_profile_document",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "interpreter_id": interpreter_id,
            "profile_kind": match profile_kind {
                InterpreterProfileKind::User => "user",
                InterpreterProfileKind::Standalone => "external",
            },
            "document_kind": document_kind,
            "mime_type": mime_type.as_str(),
            "file_size": file_size,
        }),
    ));

    Json(json!({
        "ok": true,
        "id": document_id,
        "document_id": document_id,
        "documentKind": document_kind,
        "original_filename": original_filename,
        "mime_type": mime_type,
        "file_size": file_size,
        "download_url": format!("/interpreters/{interpreter_id}/profile/documents/{document_id}/download"),
    }))
    .into_response()
}

pub(super) async fn download_interpreter_profile_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((interpreter_id, document_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, false).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let document_result = match profile_kind {
        InterpreterProfileKind::User => {
            sqlx::query(
                r#"SELECT d.auto_name, d.original_filename, d.mime_type, d.storage_key,
                          d.file_deleted_at, ipd.document_kind
                   FROM interpreter_profile_documents ipd
                   JOIN documents d ON d.id = ipd.document_id
                   WHERE ipd.interpreter_id = $1
                     AND ipd.document_id = $2"#,
            )
            .bind(interpreter_id)
            .bind(document_id)
            .fetch_optional(&state.db)
            .await
        }
        InterpreterProfileKind::Standalone => {
            sqlx::query(
                r#"SELECT d.auto_name, d.original_filename, d.mime_type, d.storage_key,
                          d.file_deleted_at, ipd.document_kind
                   FROM interpreter_standalone_profile_documents ipd
                   JOIN documents d ON d.id = ipd.document_id
                   WHERE ipd.standalone_profile_id = $1
                     AND ipd.document_id = $2"#,
            )
            .bind(interpreter_id)
            .bind(document_id)
            .fetch_optional(&state.db)
            .await
        }
    };

    let row = match document_result {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, document_id = %document_id, "load interpreter profile document");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter profile document",
            );
        }
    };

    let Some(storage_key) = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        if row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
            .unwrap_or_default()
            .is_some()
        {
            return err(StatusCode::GONE, "Document file was deleted");
        }
        return err(StatusCode::NOT_FOUND, "Document file is not stored");
    };
    let mime_type = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let auto_name = row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "document".to_string());
    let filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default()
        .unwrap_or_else(|| auto_name.clone());
    let data = match read_document_storage_bytes(
        document_id,
        storage_key.as_str(),
        Some(mime_type.as_str()),
        Some(filename.as_str()),
        Some(auto_name.as_str()),
    )
    .await
    {
        Ok(data) => data,
        Err(_) => {
            return crate::routes::contracts::coded_err(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "Document file not found on disk",
            );
        }
    };

    let safe_mime_type = sanitize_download_header_value(&mime_type, "application/octet-stream");
    let disposition = crate::content_disposition::attachment(&filename);
    match axum::response::Response::builder()
        .header("content-type", safe_mime_type)
        .header("content-disposition", disposition)
        .body(Body::from(data))
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, document_id = %document_id, "build interpreter profile document download response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build document download",
            )
        }
    }
}

fn normalize_interpreter_profile_document_kind(value: &str) -> Option<&'static str> {
    match value.trim() {
        "credential" => Some("credential"),
        "confidentiality" => Some("confidentiality"),
        "avv" => Some("avv"),
        "gdpr_training" | "gdprTraining" => Some("gdpr_training"),
        "work_permit" | "workPermit" => Some("work_permit"),
        "" | "other" => Some("other"),
        _ => None,
    }
}

fn interpreter_profile_document_kind_label(kind: &str) -> &'static str {
    match kind {
        "credential" => "Credential",
        "confidentiality" => "Confidentiality",
        "avv" => "AVV",
        "gdpr_training" => "GDPR training",
        "work_permit" => "Work permit",
        _ => "Interpreter profile document",
    }
}

fn sanitize_download_header_value(value: &str, fallback: &str) -> String {
    let sanitized = value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if sanitized.is_empty() {
        fallback.to_string()
    } else {
        sanitized
    }
}

async fn parse_multipart_text(field: axum::extract::multipart::Field<'_>) -> Option<String> {
    field
        .text()
        .await
        .ok()
        .map(|value| value.trim().to_string())
}

async fn parse_multipart_optional_text(
    field: axum::extract::multipart::Field<'_>,
) -> Option<String> {
    parse_multipart_text(field)
        .await
        .filter(|value| !value.is_empty())
}
