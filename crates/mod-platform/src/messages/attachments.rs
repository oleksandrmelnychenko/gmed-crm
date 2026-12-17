use super::*;

/// Shared by personal and conference messages. Never trust the browser's MIME.
pub async fn scan_chat_attachment(
    user_id: Uuid,
    name: &str,
    mime: &str,
    data: &[u8],
) -> Result<String, axum::response::Response> {
    if data.is_empty() || data.len() > MAX_FILE_SIZE {
        return Err(err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Invalid attachment size",
        ));
    }
    if name.len() > MAX_ATTACHMENT_FILENAME_BYTES
        || mime.len() > MAX_ATTACHMENT_MIME_BYTES
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid attachment filename or MIME",
        ));
    }
    let allowed = e2e_attachment_mime_type(name).ok_or_else(|| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment file type is not allowed",
        )
    })?;
    let detected = validate_upload_magic_bytes(Some(name), Some(mime), data)
        .map_err(file_sniff::upload_refusal)?;
    match scan_upload_bytes(
        Some(name),
        data,
        gmed_server_core::config::is_production_env_from_process(),
    )
    .await
    {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(%user_id, "virus scanner unavailable; chat attachment scan skipped");
        }
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, &message)),
    }
    Ok(detected.unwrap_or_else(|| allowed.to_owned()))
}

/// Serialize reservations across both kinds of chats until the insert commits.
pub async fn check_chat_attachment_quota(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: Uuid,
    size: i64,
) -> Result<i64, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, "check chat attachment quota");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error")
    };
    sqlx::query("SELECT pg_advisory_xact_lock(824_202_608_31)")
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 2))")
        .bind(user)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    let (mine, total): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(sum(attachment_size) FILTER (WHERE sender_id=$1),0)::bigint,
                COALESCE(sum(attachment_size),0)::bigint FROM chat_attachment_sizes",
    )
    .bind(user)
    .fetch_one(&mut **tx)
    .await
    .map_err(failed)?;
    if mine.saturating_add(size) > MAX_CHAT_ATTACHMENT_BYTES_PER_USER {
        return Err(err(
            StatusCode::INSUFFICIENT_STORAGE,
            "Chat attachment quota exceeded",
        ));
    }
    let projected = total.saturating_add(size);
    if projected > MAX_CHAT_ATTACHMENT_BYTES_GLOBAL {
        return Err(err(
            StatusCode::INSUFFICIENT_STORAGE,
            "Chat storage capacity exceeded",
        ));
    }
    if projected >= MAX_CHAT_ATTACHMENT_BYTES_GLOBAL * 4 / 5 {
        tracing::warn!(
            used_bytes = projected,
            capacity_bytes = MAX_CHAT_ATTACHMENT_BYTES_GLOBAL,
            "chat attachment storage is above 80 percent capacity"
        );
    }
    Ok(projected)
}

pub(super) async fn upload_file<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    headers: HeaderMap,
    mut multipart: Multipart,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }

    let mut file_data: Option<Vec<u8>> = None;
    let mut file_name = String::new();
    let mut mime_type = String::from("application/octet-stream");
    let mut message_text: Option<String> = None;
    let mut has_any_e2e_upload_field = false;
    let mut client_message_id: Option<Uuid> = None;
    let mut expires_in_seconds: Option<i64> = None;
    let mut requested_patient_id: Option<Uuid> = None;

    while let Some(field) = match multipart.next_field().await {
        Ok(field) => field,
        Err(error) => return err(error.status(), "Failed to read multipart upload"),
    } {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().unwrap_or("unnamed").to_string();
                if let Some(ct) = field.content_type() {
                    mime_type = ct.to_string();
                }
                match field.bytes().await {
                    Ok(bytes) => {
                        if bytes.len() > MAX_FILE_SIZE {
                            return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large (max 20MB)");
                        }
                        file_data = Some(bytes.to_vec());
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "read file field");
                        return err(e.status(), "Failed to read file");
                    }
                }
            }
            "message" => {
                if let Ok(text) = field.text().await {
                    let trimmed = text.trim().to_string();
                    if !trimmed.is_empty() {
                        message_text = Some(trimmed);
                    }
                }
            }
            "patient_id" => {
                if let Ok(text) = field.text().await {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        match Uuid::parse_str(trimmed) {
                            Ok(id) => requested_patient_id = Some(id),
                            Err(_) => {
                                return err(StatusCode::BAD_REQUEST, "Invalid patient selection");
                            }
                        }
                    }
                }
            }
            "e2e_algorithm"
            | "e2e_ciphertext"
            | "e2e_nonce"
            | "e2e_salt"
            | "attachment_e2e_algorithm"
            | "attachment_e2e_nonce"
            | "attachment_e2e_salt"
            | "sender_key_fingerprint"
            | "recipient_key_fingerprint" => {
                if field
                    .text()
                    .await
                    .ok()
                    .is_some_and(|v| !v.trim().is_empty())
                {
                    has_any_e2e_upload_field = true;
                }
            }
            "client_message_id" => {
                client_message_id = field
                    .text()
                    .await
                    .ok()
                    .and_then(|value| Uuid::parse_str(value.trim()).ok());
            }
            "expires_in_seconds" => {
                expires_in_seconds = field
                    .text()
                    .await
                    .ok()
                    .and_then(|value| value.trim().parse::<i64>().ok());
            }
            _ => {}
        }
    }

    if has_any_e2e_upload_field {
        return err(
            StatusCode::GONE,
            "End-to-end chat encryption has been retired",
        );
    }

    let explicit_patient_id = match requested_patient_id {
        Some(id) => Some(id),
        None => match parse_header_patient_id(&headers) {
            Ok(id) => id,
            Err(resp) => return resp,
        },
    };
    let chat_patient_id = match ensure_message_peer_write_access_with_deps(
        &deps,
        &state,
        &auth,
        user_id,
        explicit_patient_id,
    )
    .await
    {
        Ok(pid) => pid,
        Err(resp) => return resp,
    };

    let data = match file_data {
        Some(d) if !d.is_empty() => d,
        _ => return err(StatusCode::BAD_REQUEST, "No file uploaded"),
    };
    if file_name.len() > MAX_ATTACHMENT_FILENAME_BYTES {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment filename is too long",
        );
    }
    if mime_type.len() > MAX_ATTACHMENT_MIME_BYTES {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment MIME type is too long",
        );
    }
    if e2e_attachment_mime_type(&file_name).is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment file type is not allowed",
        );
    }
    if message_text
        .as_deref()
        .is_some_and(|value| value.chars().count() > MAX_MESSAGE_CHARS)
    {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "Message is too long");
    }
    let expires_at = match message_expires_at(expires_in_seconds) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if let Some(client_id) = client_message_id {
        match sqlx::query(
            r#"SELECT id, patient_id, created_at, expires_at,
                      attachment_key, attachment_filename, attachment_mime, attachment_size,
                      attachment_e2e_algorithm
                 FROM direct_messages
                WHERE from_user = $1
                  AND to_user = $2
                  AND client_message_id = $3
                LIMIT 1"#,
        )
        .bind(auth.user_id)
        .bind(user_id)
        .bind(client_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => {
                return Json(json!({
                    "ok": true,
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten(),
                    "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").ok().flatten().map(|value| value.to_rfc3339()),
                    "client_message_id": client_id,
                    "duplicate": true,
                    "attachment_key": row.try_get::<Option<String>, _>("attachment_key").ok().flatten(),
                    "attachment_filename": row.try_get::<Option<String>, _>("attachment_filename").ok().flatten(),
                    "attachment_mime": row.try_get::<Option<String>, _>("attachment_mime").ok().flatten(),
                    "attachment_size": row.try_get::<Option<i64>, _>("attachment_size").ok().flatten(),
                    "attachment_is_e2e": row.try_get::<Option<String>, _>("attachment_e2e_algorithm").ok().flatten().is_some(),
                }))
                .into_response();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, "check duplicate attachment message");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    mime_type = match scan_chat_attachment(auth.user_id, &file_name, &mime_type, &data).await {
        Ok(mime) => mime,
        Err(response) => return response,
    };

    let att_aad = message_attachment_aad(auth.user_id, user_id);
    let (stored_file_bytes, file_nonce, encryption_key_id) = match state.message_keys.encrypt_aad(
        crypto::Domain::ChatAttachments,
        att_aad.as_bytes(),
        &data,
    ) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "encrypt attachment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt attachment",
            );
        }
    };

    let mut msg_ciphertext: Option<Vec<u8>> = None;
    let mut msg_nonce: Option<Vec<u8>> = None;
    if let Some(text) = message_text.as_deref().filter(|text| !text.is_empty()) {
        let body_aad = message_body_aad(auth.user_id, user_id);
        let (caption_ciphertext, caption_nonce, _) = match state.message_keys.encrypt_str_aad(
            crypto::Domain::DirectMessages,
            body_aad.as_bytes(),
            text,
        ) {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "encrypt message caption");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to encrypt caption",
                );
            }
        };
        msg_ciphertext = Some(caption_ciphertext);
        msg_nonce = Some(caption_nonce);
    }

    let file_size = data.len() as i64;
    if file_size > MAX_FILE_SIZE as i64 {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large (max 20MB)");
    }
    let file_key = format!("{}_{}", Uuid::new_v4(), sanitize_filename(&file_name));

    let mut storage_tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin chat attachment storage transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
        }
    };
    let projected_global_used =
        match check_chat_attachment_quota(&mut storage_tx, auth.user_id, file_size).await {
            Ok(bytes) => bytes,
            Err(response) => return response,
        };

    let dir = std::path::Path::new(UPLOAD_DIR);
    if let Err(e) = tokio::fs::create_dir_all(dir).await {
        tracing::error!(error = %e, "create upload dir");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }

    let path = dir.join(&file_key);
    if let Err(e) = write_new_private_chat_file(&path, &stored_file_bytes).await {
        tracing::error!(error = %e, "write chat attachment file");
        let _ = tokio::fs::remove_file(&path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }

    let inserted_row = sqlx::query(
        r#"INSERT INTO direct_messages (
               from_user, to_user, patient_id,
               message_ciphertext, message_nonce,
               attachment_filename, attachment_mime, attachment_size, attachment_key,
               attachment_nonce, encryption_key_id, client_message_id, expires_at
           )
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           RETURNING id, created_at"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(chat_patient_id)
    .bind(msg_ciphertext.as_deref())
    .bind(msg_nonce.as_deref())
    .bind(file_name.as_str())
    .bind(mime_type.as_str())
    .bind(file_size)
    .bind(&file_key)
    .bind(file_nonce.as_slice())
    .bind(encryption_key_id.as_str())
    .bind(client_message_id)
    .bind(expires_at)
    .fetch_one(&mut *storage_tx)
    .await;
    let row = match inserted_row {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "insert message with attachment");
            let _ = tokio::fs::remove_file(&path).await;
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let id: Uuid = row.try_get("id").unwrap_or_else(|_| Uuid::nil());
    let created_at: chrono::DateTime<chrono::Utc> = row
        .try_get("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    if let Err(error) = audit::write_in_transaction(
        &mut storage_tx,
        &audit::domain_event(
            "upload_message_attachment",
            Some(auth.user_id),
            "message_peer",
            Some(user_id),
            json!({
                "message_id": id,
                "patient_id": chat_patient_id,
                "attachment_mime": mime_type.as_str(),
                "attachment_size": file_size,
                "has_message_text": message_text.is_some(),
                "is_e2e_attachment": false,
                "has_e2e_caption": false,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %id, "audit message attachment upload");
        let _ = tokio::fs::remove_file(&path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = storage_tx.commit().await {
        tracing::error!(error = %error, "commit message with attachment");
        let _ = tokio::fs::remove_file(&path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    deps.set_chat_attachment_storage_bytes(projected_global_used as f64);
    deps.record_chat_message_accepted("attachment", "false");

    create_message_notification(&state, id, auth.user_id, user_id, true, chat_patient_id).await;
    publish_message_event(
        &state,
        auth.user_id,
        user_id,
        "message_created",
        Some(id),
        chat_patient_id,
    );
    publish_message_event(
        &state,
        user_id,
        auth.user_id,
        "message_created",
        Some(id),
        chat_patient_id,
    );
    Json(serde_json::json!({
        "ok": true, "id": id, "patient_id": chat_patient_id, "created_at": created_at.to_rfc3339(),
        "expires_at": expires_at.map(|value| value.to_rfc3339()),
        "client_message_id": client_message_id,
        "duplicate": false,
        "attachment_key": file_key, "attachment_filename": file_name,
        "attachment_mime": mime_type, "attachment_size": file_size,
        "attachment_is_e2e": false,
    }))
    .into_response()
}

pub(super) async fn download_file<D: MessagesDeps>(
    Extension(auth): Extension<AuthUser>,
    Path(file_key): Path<String>,
    State(state): State<AppState>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    if !is_safe_chat_file_key(&file_key) {
        return err(StatusCode::NOT_FOUND, "File not found");
    }
    let row = sqlx::query(
        r#"SELECT id, from_user, to_user, patient_id, attachment_filename, attachment_mime, attachment_size,
                  attachment_nonce, attachment_e2e_algorithm, encryption_key_id
           FROM direct_messages
           WHERE attachment_key = $1
             AND (from_user = $2 OR to_user = $2)
             AND deleted_at IS NULL
             AND redacted_at IS NULL
             AND (expires_at IS NULL OR expires_at > now())
           LIMIT 1"#,
    )
    .bind(&file_key)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await;

    let (
        message_id,
        from_user,
        to_user,
        peer_id,
        msg_patient_id,
        filename,
        mime,
        attachment_size,
        attachment_nonce,
        attachment_e2e_algorithm,
        key_id,
    ) = match row {
        Ok(Some(r)) => {
            let from_user = r
                .try_get::<Uuid, _>("from_user")
                .unwrap_or_else(|_| Uuid::nil());
            let to_user = r
                .try_get::<Uuid, _>("to_user")
                .unwrap_or_else(|_| Uuid::nil());
            let peer_id = if from_user == auth.user_id {
                to_user
            } else {
                from_user
            };
            (
                r.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                from_user,
                to_user,
                peer_id,
                r.try_get::<Option<Uuid>, _>("patient_id").ok().flatten(),
                r.try_get::<Option<String>, _>("attachment_filename")
                    .unwrap_or_default()
                    .unwrap_or_else(|| "file".to_string()),
                r.try_get::<Option<String>, _>("attachment_mime")
                    .unwrap_or_default()
                    .unwrap_or_else(|| "application/octet-stream".to_string()),
                r.try_get::<Option<i64>, _>("attachment_size")
                    .unwrap_or_default()
                    .unwrap_or_default(),
                r.try_get::<Option<Vec<u8>>, _>("attachment_nonce")
                    .ok()
                    .flatten(),
                r.try_get::<Option<String>, _>("attachment_e2e_algorithm")
                    .ok()
                    .flatten(),
                r.try_get::<Option<String>, _>("encryption_key_id")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| crypto::LEGACY_KEY_ID.to_string()),
            )
        }
        _ => return err(StatusCode::NOT_FOUND, "File not found"),
    };

    let allowed_patient_ids =
        match ensure_message_peer_access_with_patient_scope(&deps, &state, &auth, peer_id).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };
    if !message_in_patient_scope(allowed_patient_ids.as_deref(), msg_patient_id) {
        return err(StatusCode::NOT_FOUND, "File not found");
    }

    let path = std::path::Path::new(UPLOAD_DIR).join(&file_key);
    let raw_bytes = match tokio::fs::read(&path).await {
        Ok(d) => d,
        Err(_) => {
            return deps.coded_err(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "File not found on disk",
            );
        }
    };

    let decrypted = if attachment_e2e_algorithm.is_some() {
        raw_bytes
    } else {
        let att_aad = message_attachment_aad(from_user, to_user);
        match attachment_nonce.as_deref() {
            Some(nonce) => match state.message_keys.decrypt_aad(
                &key_id,
                crypto::Domain::ChatAttachments,
                att_aad.as_bytes(),
                &raw_bytes,
                nonce,
            ) {
                Ok(bytes) => bytes,
                Err(e) => {
                    tracing::error!(error = %e, message_id = %message_id, key_id = %key_id, "decrypt attachment");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to decrypt attachment",
                    );
                }
            },
            None => {
                tracing::warn!(message_id = %message_id, "blocked legacy plaintext chat attachment download");
                return err(
                    StatusCode::GONE,
                    "Attachment is being migrated to secure storage",
                );
            }
        }
    };

    let body = Body::from(decrypted);
    let disposition = content_disposition::attachment(&filename);
    write_message_peer_audit(
        &state,
        auth.user_id,
        "download_message_attachment",
        peer_id,
        json!({
            "message_id": message_id,
            "attachment_mime": mime.as_str(),
            "attachment_size": attachment_size,
            "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
        }),
    )
    .await;

    match axum::response::Response::builder()
        .header("content-type", &mime)
        .header("content-disposition", &disposition)
        .header("cache-control", "private, no-store")
        .header("x-content-type-options", "nosniff")
        .body(body)
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(
                error = %error,
                message_id = %message_id,
                "build message attachment download response"
            );
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build attachment download",
            )
        }
    }
}
