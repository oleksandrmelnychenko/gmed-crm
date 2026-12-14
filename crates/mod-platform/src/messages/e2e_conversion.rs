use super::*;

#[derive(Deserialize)]
pub(super) struct ConvertFromE2eReq {
    pub(super) text: Option<String>,
    pub(super) caption: Option<String>,
    pub(super) e2e_key: Option<String>,
}

pub(super) async fn load_convertible_message_peer<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    message_id: Uuid,
) -> Result<(Uuid, Uuid, Uuid), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT from_user, to_user, patient_id
             FROM direct_messages
            WHERE id = $1
              AND (from_user = $2 OR to_user = $2)
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())"#,
    )
    .bind(message_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, message_id = %message_id, "load message for e2e conversion");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert message",
        )
    })?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Message not found"));
    };
    let from_user = row
        .try_get::<Uuid, _>("from_user")
        .unwrap_or_else(|_| Uuid::nil());
    let to_user = row
        .try_get::<Uuid, _>("to_user")
        .unwrap_or_else(|_| Uuid::nil());
    let msg_patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
    let peer_id = if from_user == auth.user_id {
        to_user
    } else {
        from_user
    };
    let allowed_patient_ids =
        ensure_message_peer_access_with_patient_scope(deps, state, auth, peer_id).await?;
    if !message_in_patient_scope(allowed_patient_ids.as_deref(), msg_patient_id) {
        return Err(err(StatusCode::NOT_FOUND, "Message not found"));
    }
    Ok((peer_id, from_user, to_user))
}

pub(super) async fn convert_message_from_e2e<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(message_id): Path<Uuid>,
    Json(body): Json<ConvertFromE2eReq>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let text = match (body.text.as_deref(), body.caption.as_deref()) {
        (Some(text), Some(caption)) if text != caption => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Send the decrypted text either as text or as caption",
            );
        }
        (Some(value), _) | (None, Some(value)) => value,
        (None, None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Message is empty"),
    };
    if text.trim().is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Message is empty");
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "Message is too long");
    }
    let (peer_id, from_user, to_user) =
        match load_convertible_message_peer(&deps, &state, &auth, message_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "begin e2e message conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert message",
            );
        }
    };
    let locked = match sqlx::query(
        r#"SELECT e2e_ciphertext, e2e_nonce
             FROM direct_messages
            WHERE id = $1
              AND (from_user = $2 OR to_user = $2)
              AND e2e_ciphertext IS NOT NULL
              AND attachment_nonce IS NULL
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
            FOR UPDATE"#,
    )
    .bind(message_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(StatusCode::CONFLICT, "Message is not end-to-end encrypted");
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "lock e2e message for conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert message",
            );
        }
    };
    let stored_e2e_ct = locked
        .try_get::<Option<Vec<u8>>, _>("e2e_ciphertext")
        .ok()
        .flatten()
        .unwrap_or_default();
    let stored_e2e_nonce = locked
        .try_get::<Option<Vec<u8>>, _>("e2e_nonce")
        .ok()
        .flatten()
        .unwrap_or_default();
    if let Err(resp) = verify_e2e_decryption_proof(
        &deps,
        body.e2e_key.as_deref(),
        &stored_e2e_ct,
        &stored_e2e_nonce,
        text.as_bytes(),
    ) {
        return resp;
    }

    let body_aad = message_body_aad(from_user, to_user);
    let (ciphertext, nonce, key_id) = match state.message_keys.encrypt_str_aad(
        crypto::Domain::DirectMessages,
        body_aad.as_bytes(),
        text,
    ) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "encrypt converted e2e message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt message",
            );
        }
    };

    let row = match sqlx::query(
        r#"UPDATE direct_messages
              SET message_ciphertext = $2,
                  message_nonce = $3,
                  encryption_key_id = $4,
                  e2e_algorithm = NULL,
                  e2e_ciphertext = NULL,
                  e2e_nonce = NULL,
                  e2e_salt = NULL,
                  sender_key_fingerprint = CASE
                      WHEN attachment_e2e_algorithm IS NULL THEN NULL
                      ELSE sender_key_fingerprint
                  END,
                  recipient_key_fingerprint = CASE
                      WHEN attachment_e2e_algorithm IS NULL THEN NULL
                      ELSE recipient_key_fingerprint
                  END,
                  converted_from_e2e_at = now(),
                  converted_by = $5
            WHERE id = $1
              AND (from_user = $5 OR to_user = $5)
              AND e2e_ciphertext IS NOT NULL
              AND attachment_nonce IS NULL
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
          RETURNING from_user,
                    converted_from_e2e_at,
                    attachment_key IS NOT NULL AS has_attachment,
                    attachment_e2e_algorithm IS NOT NULL AS attachment_is_e2e"#,
    )
    .bind(message_id)
    .bind(&ciphertext)
    .bind(&nonce)
    .bind(&key_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(StatusCode::CONFLICT, "Message is not end-to-end encrypted");
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "convert e2e message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert message",
            );
        }
    };
    let from_user = row
        .try_get::<Uuid, _>("from_user")
        .unwrap_or_else(|_| Uuid::nil());
    let converted_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("converted_from_e2e_at")
        .ok()
        .flatten();
    let has_attachment = row.try_get::<bool, _>("has_attachment").unwrap_or(false);
    let attachment_is_e2e = row.try_get::<bool, _>("attachment_is_e2e").unwrap_or(false);

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "chat_message_converted_from_e2e",
            Some(auth.user_id),
            "message_peer",
            Some(peer_id),
            json!({
                "message_id": message_id,
                "converted_by_sender": from_user == auth.user_id,
                "message_length": text.chars().count(),
                "has_attachment": has_attachment,
                "attachment_still_e2e": attachment_is_e2e,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %message_id, "audit e2e message conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert message",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, message_id = %message_id, "commit e2e message conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert message",
        );
    }

    publish_message_event(
        &state,
        auth.user_id,
        peer_id,
        "message_updated",
        Some(message_id),
        None,
    );
    publish_message_event(
        &state,
        peer_id,
        auth.user_id,
        "message_updated",
        Some(message_id),
        None,
    );

    Json(json!({
        "ok": true,
        "id": message_id,
        "converted_from_e2e_at": converted_at.map(|value| value.to_rfc3339()),
        "converted_by": auth.user_id,
        "attachment_is_e2e": attachment_is_e2e,
    }))
    .into_response()
}

pub(super) async fn convert_attachment_from_e2e<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(message_id): Path<Uuid>,
    mut multipart: Multipart,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }

    let mut file_data: Option<Vec<u8>> = None;
    let mut e2e_key: Option<String> = None;
    while let Some(field) = match multipart.next_field().await {
        Ok(field) => field,
        Err(error) => return err(error.status(), "Failed to read multipart upload"),
    } {
        match field.name() {
            Some("file") => match field.bytes().await {
                Ok(bytes) => {
                    if bytes.len() > MAX_FILE_SIZE {
                        return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large (max 20MB)");
                    }
                    file_data = Some(bytes.to_vec());
                }
                Err(error) => {
                    tracing::error!(error = %error, message_id = %message_id, "read converted attachment");
                    return err(error.status(), "Failed to read file");
                }
            },
            Some("e2e_key") => {
                e2e_key = field.text().await.ok().map(|v| v.trim().to_string());
            }
            _ => {}
        }
    }
    let data = match file_data {
        Some(value) if !value.is_empty() => value,
        _ => return err(StatusCode::BAD_REQUEST, "No file uploaded"),
    };

    let (peer_id, from_user, to_user) =
        match load_convertible_message_peer(&deps, &state, &auth, message_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let current = match sqlx::query(
        r#"SELECT attachment_key, attachment_filename, attachment_mime, attachment_size,
                  attachment_e2e_algorithm, attachment_e2e_nonce, e2e_ciphertext,
                  message_ciphertext, message_nonce, encryption_key_id
             FROM direct_messages
            WHERE id = $1"#,
    )
    .bind(message_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Message not found"),
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "load attachment for e2e conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert attachment",
            );
        }
    };
    let attachment_is_e2e = current
        .try_get::<Option<String>, _>("attachment_e2e_algorithm")
        .ok()
        .flatten()
        .is_some();
    let Some(old_key) = current
        .try_get::<Option<String>, _>("attachment_key")
        .ok()
        .flatten()
        .filter(|value| is_safe_chat_file_key(value))
    else {
        return err(
            StatusCode::CONFLICT,
            "Attachment is not end-to-end encrypted",
        );
    };
    if !attachment_is_e2e {
        return err(
            StatusCode::CONFLICT,
            "Attachment is not end-to-end encrypted",
        );
    }
    if current
        .try_get::<Option<Vec<u8>>, _>("e2e_ciphertext")
        .ok()
        .flatten()
        .is_some()
    {
        return err(
            StatusCode::CONFLICT,
            "Convert the end-to-end encrypted caption first",
        );
    }
    let file_name = current
        .try_get::<Option<String>, _>("attachment_filename")
        .ok()
        .flatten()
        .unwrap_or_else(|| "file".to_string());
    let stored_mime = current
        .try_get::<Option<String>, _>("attachment_mime")
        .ok()
        .flatten()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let recorded_size = current
        .try_get::<Option<i64>, _>("attachment_size")
        .ok()
        .flatten()
        .unwrap_or_default();
    if i64::try_from(data.len()).ok() != Some(recorded_size) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Attachment size does not match the original",
        );
    }

    let stored_att_nonce = current
        .try_get::<Option<Vec<u8>>, _>("attachment_e2e_nonce")
        .ok()
        .flatten()
        .unwrap_or_default();
    let dir = std::path::Path::new(UPLOAD_DIR);
    let stored_att_ciphertext = match tokio::fs::read(dir.join(&old_key)).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "read stored e2e attachment ciphertext");
            return err(
                StatusCode::NOT_FOUND,
                "Stored attachment ciphertext not found",
            );
        }
    };
    if let Err(resp) = verify_e2e_decryption_proof(
        &deps,
        e2e_key.as_deref(),
        &stored_att_ciphertext,
        &stored_att_nonce,
        &data,
    ) {
        return resp;
    }

    let mut mime_type = stored_mime;
    match validate_upload_magic_bytes(Some(&file_name), Some(mime_type.as_str()), &data) {
        Ok(Some(validated_mime)) => mime_type = validated_mime,
        Ok(None) => {}
        Err(message) => return file_sniff::upload_refusal(message),
    }
    match scan_upload_bytes(
        Some(&file_name),
        &data,
        gmed_server_core::config::is_production_env_from_process(),
    )
    .await
    {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(message_id = %message_id, "virus scanner unavailable; converted chat attachment scan skipped");
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }

    let active_key_id = state.message_keys.active_id().to_string();
    let mut resealed_caption: Option<(Vec<u8>, Vec<u8>)> = None;
    if let (Some(caption_ciphertext), Some(caption_nonce)) = (
        current
            .try_get::<Option<Vec<u8>>, _>("message_ciphertext")
            .ok()
            .flatten(),
        current
            .try_get::<Option<Vec<u8>>, _>("message_nonce")
            .ok()
            .flatten(),
    ) {
        let caption_key_id = current
            .try_get::<Option<String>, _>("encryption_key_id")
            .ok()
            .flatten()
            .unwrap_or_else(|| crypto::LEGACY_KEY_ID.to_string());
        let body_aad = message_body_aad(from_user, to_user);
        if caption_key_id != active_key_id || !crypto::is_v2_ciphertext(&caption_ciphertext) {
            let resealed = state
                .message_keys
                .decrypt_aad(
                    &caption_key_id,
                    crypto::Domain::DirectMessages,
                    body_aad.as_bytes(),
                    &caption_ciphertext,
                    &caption_nonce,
                )
                .and_then(|plaintext| {
                    state.message_keys.encrypt_aad(
                        crypto::Domain::DirectMessages,
                        body_aad.as_bytes(),
                        &plaintext,
                    )
                });
            match resealed {
                Ok((ciphertext, nonce, _)) => resealed_caption = Some((ciphertext, nonce)),
                Err(error) => {
                    tracing::error!(error = %error, message_id = %message_id, key_id = %caption_key_id, "reseal caption for attachment conversion");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to convert attachment",
                    );
                }
            }
        }
    }

    let att_aad = message_attachment_aad(from_user, to_user);
    let (file_ciphertext, file_nonce, encryption_key_id) = match state.message_keys.encrypt_aad(
        crypto::Domain::ChatAttachments,
        att_aad.as_bytes(),
        &data,
    ) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "encrypt converted attachment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt attachment",
            );
        }
    };
    if let Err(error) = tokio::fs::create_dir_all(dir).await {
        tracing::error!(error = %error, "create upload dir for converted attachment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }
    let new_key = format!("{}_{}", Uuid::new_v4(), sanitize_filename(&file_name));
    let new_path = dir.join(&new_key);
    if let Err(error) = write_new_private_chat_file(&new_path, &file_ciphertext).await {
        tracing::error!(error = %error, message_id = %message_id, "write converted attachment");
        let _ = tokio::fs::remove_file(&new_path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error");
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "begin attachment conversion");
            let _ = tokio::fs::remove_file(&new_path).await;
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert attachment",
            );
        }
    };
    let (caption_ciphertext, caption_nonce) = match resealed_caption {
        Some((ciphertext, nonce)) => (Some(ciphertext), Some(nonce)),
        None => (None, None),
    };
    let updated = sqlx::query(
        r#"UPDATE direct_messages
              SET attachment_key = $2,
                  attachment_nonce = $3,
                  attachment_mime = $4,
                  encryption_key_id = $5,
                  message_ciphertext = COALESCE($6, message_ciphertext),
                  message_nonce = COALESCE($7, message_nonce),
                  attachment_e2e_algorithm = NULL,
                  attachment_e2e_nonce = NULL,
                  attachment_e2e_salt = NULL,
                  sender_key_fingerprint = NULL,
                  recipient_key_fingerprint = NULL,
                  attachment_converted_from_e2e_at = now(),
                  attachment_converted_by = $8
            WHERE id = $1
              AND (from_user = $8 OR to_user = $8)
              AND attachment_key = $9
              AND attachment_e2e_algorithm IS NOT NULL
              AND e2e_ciphertext IS NULL
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
          RETURNING from_user, attachment_converted_from_e2e_at"#,
    )
    .bind(message_id)
    .bind(&new_key)
    .bind(&file_nonce)
    .bind(mime_type.as_str())
    .bind(&encryption_key_id)
    .bind(caption_ciphertext.as_deref())
    .bind(caption_nonce.as_deref())
    .bind(auth.user_id)
    .bind(&old_key)
    .fetch_optional(&mut *tx)
    .await;
    let row = match updated {
        Ok(Some(row)) => row,
        Ok(None) => {
            let _ = tokio::fs::remove_file(&new_path).await;
            return err(
                StatusCode::CONFLICT,
                "Attachment is not end-to-end encrypted",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "convert e2e attachment");
            let _ = tokio::fs::remove_file(&new_path).await;
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert attachment",
            );
        }
    };
    let from_user = row
        .try_get::<Uuid, _>("from_user")
        .unwrap_or_else(|_| Uuid::nil());
    let converted_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("attachment_converted_from_e2e_at")
        .ok()
        .flatten();
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "chat_attachment_converted_from_e2e",
            Some(auth.user_id),
            "message_peer",
            Some(peer_id),
            json!({
                "message_id": message_id,
                "converted_by_sender": from_user == auth.user_id,
                "attachment_mime": mime_type.as_str(),
                "attachment_size": recorded_size,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %message_id, "audit attachment conversion");
        let _ = tokio::fs::remove_file(&new_path).await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert attachment",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, message_id = %message_id, "commit attachment conversion");
        let _ = tokio::fs::remove_file(&new_path).await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert attachment",
        );
    }

    if let Err(error) = tokio::fs::remove_file(dir.join(&old_key)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %error, message_id = %message_id, "remove converted e2e attachment ciphertext");
    }
    publish_message_event(
        &state,
        auth.user_id,
        peer_id,
        "message_updated",
        Some(message_id),
        None,
    );
    publish_message_event(
        &state,
        peer_id,
        auth.user_id,
        "message_updated",
        Some(message_id),
        None,
    );

    Json(json!({
        "ok": true,
        "id": message_id,
        "attachment_key": new_key,
        "attachment_mime": mime_type,
        "attachment_converted_from_e2e_at": converted_at.map(|value| value.to_rfc3339()),
        "attachment_converted_by": auth.user_id,
    }))
    .into_response()
}
