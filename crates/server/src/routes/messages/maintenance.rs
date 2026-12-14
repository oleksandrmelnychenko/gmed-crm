use super::*;

pub(super) const MAX_FILE_SIZE: usize = 20 * 1024 * 1024;

pub(super) const E2E_NONCE_SIZE: usize = 12;

pub(super) const MAX_ATTACHMENT_FILENAME_BYTES: usize = 255;

pub(super) const MAX_ATTACHMENT_MIME_BYTES: usize = 255;

pub(super) const MAX_CHAT_ATTACHMENT_BYTES_PER_USER: i64 = 500 * 1024 * 1024;

pub(super) const MAX_CHAT_ATTACHMENT_BYTES_GLOBAL: i64 = 20 * 1024 * 1024 * 1024;

pub(super) const MAX_MESSAGE_CHARS: usize = 10_000;

pub(super) const MIN_MESSAGE_EXPIRY_SECONDS: i64 = 60;

pub(super) const MAX_MESSAGE_EXPIRY_SECONDS: i64 = 30 * 24 * 60 * 60;

pub(super) const UPLOAD_DIR: &str = "uploads/chat";

pub const CHAT_UPLOAD_DIR: &str = UPLOAD_DIR;

pub async fn purge_expired_messages_batch(state: &AppState, user_id: Option<Uuid>) -> u64 {
    let rows = match sqlx::query(
        r#"SELECT id, from_user, to_user, patient_id, attachment_key
             FROM direct_messages
            WHERE ($1::uuid IS NULL OR from_user = $1 OR to_user = $1)
              AND deleted_at IS NULL
              AND expires_at IS NOT NULL
              AND expires_at <= now()
            ORDER BY expires_at
            LIMIT 100"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(error = %error, user_id = ?user_id, "load expired direct messages");
            return 0;
        }
    };

    let mut purged = 0_u64;
    for row in rows {
        let message_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        let from_user = row
            .try_get::<Uuid, _>("from_user")
            .unwrap_or_else(|_| Uuid::nil());
        let to_user = row
            .try_get::<Uuid, _>("to_user")
            .unwrap_or_else(|_| Uuid::nil());
        let patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
        let attachment_key = row
            .try_get::<Option<String>, _>("attachment_key")
            .ok()
            .flatten();

        let mut tx = match state.db.begin().await {
            Ok(tx) => tx,
            Err(error) => {
                tracing::warn!(error = %error, message_id = %message_id, "begin expired direct message purge");
                continue;
            }
        };
        let updated = sqlx::query(
            r#"UPDATE direct_messages
                  SET deleted_at = now(),
                      is_read = true,
                      read_at = COALESCE(read_at, now()),
                      message = NULL,
                      message_ciphertext = NULL,
                      message_nonce = NULL,
                      encryption_key_id = NULL,
                      e2e_algorithm = NULL,
                      e2e_ciphertext = NULL,
                      e2e_nonce = NULL,
                      e2e_salt = NULL,
                      sender_key_fingerprint = NULL,
                      recipient_key_fingerprint = NULL,
                      attachment_filename = NULL,
                      attachment_mime = NULL,
                      attachment_size = NULL,
                      attachment_key = NULL,
                      attachment_nonce = NULL,
                      attachment_e2e_algorithm = NULL,
                      attachment_e2e_nonce = NULL,
                      attachment_e2e_salt = NULL
                WHERE id = $1
                  AND deleted_at IS NULL"#,
        )
        .bind(message_id)
        .execute(&mut *tx)
        .await;

        match updated {
            Ok(result) if result.rows_affected() > 0 => {
                let deleted_notifications = match delete_message_notifications(&mut tx, message_id)
                    .await
                {
                    Ok(rows) => rows,
                    Err(error) => {
                        tracing::warn!(error = %error, message_id = %message_id, "delete expired chat message notifications");
                        continue;
                    }
                };
                if let Err(error) = tx.commit().await {
                    tracing::warn!(error = %error, message_id = %message_id, "commit expired direct message purge");
                    continue;
                }
                purged += result.rows_affected();
                if let Some(file_key) =
                    attachment_key.filter(|value| sanitize_filename(value) == *value)
                {
                    let path = std::path::Path::new(UPLOAD_DIR).join(file_key);
                    if let Err(error) = tokio::fs::remove_file(path).await
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!(error = %error, message_id = %message_id, "remove expired chat attachment");
                    }
                }
                for (notification_id, recipient_user_id) in deleted_notifications {
                    crate::realtime::publish_notification_event(
                        state,
                        recipient_user_id,
                        "notification.deleted",
                        Some(notification_id),
                        json!({
                            "entity_type": "message_peer",
                            "entity_id": from_user,
                            "message_id": message_id,
                        }),
                    )
                    .await;
                }
                publish_message_event(
                    state,
                    from_user,
                    to_user,
                    "message_deleted",
                    Some(message_id),
                    patient_id,
                );
                publish_message_event(
                    state,
                    to_user,
                    from_user,
                    "message_deleted",
                    Some(message_id),
                    patient_id,
                );
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %error, message_id = %message_id, "purge expired direct message");
            }
        }
    }
    if purged > 0 {
        metrics::counter!(crate::business_metrics::CHAT_LIFECYCLE_PURGED_TOTAL).increment(purged);
    }
    if user_id.is_none() {
        match sqlx::query_scalar::<_, f64>(
            r#"SELECT COALESCE(
                   EXTRACT(EPOCH FROM (now() - min(expires_at))),
                   0
               )::double precision
               FROM direct_messages
               WHERE expires_at <= now()
                 AND deleted_at IS NULL"#,
        )
        .fetch_one(&state.db)
        .await
        {
            Ok(lag_seconds) => {
                metrics::gauge!(crate::business_metrics::CHAT_PURGE_LAG_SECONDS)
                    .set(lag_seconds.max(0.0));
            }
            Err(error) => tracing::warn!(error = %error, "measure chat expiry purge lag"),
        }
    }
    purged
}

pub fn message_body_aad(from_user: Uuid, to_user: Uuid) -> String {
    format!("direct_messages:{from_user}:{to_user}:body")
}

pub(crate) fn message_attachment_aad(from_user: Uuid, to_user: Uuid) -> String {
    format!("direct_messages:{from_user}:{to_user}:attachment")
}

pub(super) async fn write_private_file_atomic(
    path: &std::path::Path,
    bytes: &[u8],
) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;

    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600);
    }
    let mut file = opts.open(path).await?;
    file.write_all(bytes).await?;
    file.sync_all().await?;
    Ok(())
}

pub async fn migrate_legacy_chat_attachments_batch(state: &AppState) -> (u64, u64) {
    let mut migrated = 0_u64;
    let mut errors = 0_u64;
    let upload_dir = std::path::Path::new(UPLOAD_DIR);
    if let Err(error) = tokio::fs::create_dir_all(upload_dir).await {
        tracing::warn!(error = %error, "create legacy chat migration directory");
        return (0, 1);
    }
    let active_key_id = state.message_keys.active_id().to_string();
    const TARGET_MIGRATED: u64 = 25;
    const MAX_SCANNED: u64 = 250;
    let mut scanned = 0_u64;
    let mut cursor: Option<(chrono::DateTime<chrono::Utc>, Uuid)> = None;

    while migrated < TARGET_MIGRATED && scanned < MAX_SCANNED {
        let candidates = match sqlx::query(
            r#"SELECT id, created_at
               FROM direct_messages
               WHERE attachment_key IS NOT NULL
                 AND attachment_nonce IS NULL
                 AND attachment_e2e_algorithm IS NULL
                 AND deleted_at IS NULL
                 AND ($1::timestamptz IS NULL OR (created_at, id) > ($1, $2))
               ORDER BY created_at, id
               LIMIT 25"#,
        )
        .bind(cursor.map(|(ts, _)| ts))
        .bind(cursor.map(|(_, id)| id))
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(error = %error, "load legacy chat attachments for migration");
                return (migrated, errors + 1);
            }
        };
        if candidates.is_empty() {
            break;
        }
        let fetched_len = candidates.len();

        for candidate in candidates {
            let Ok(message_id) = candidate.try_get::<Uuid, _>("id") else {
                continue;
            };
            let Ok(created_at) =
                candidate.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            else {
                continue;
            };
            cursor = Some((created_at, message_id));
            scanned += 1;
            if migrated >= TARGET_MIGRATED || scanned > MAX_SCANNED {
                break;
            }
            let mut tx = match state.db.begin().await {
                Ok(tx) => tx,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "begin legacy chat migration tx");
                    continue;
                }
            };
            let row = match sqlx::query(
                r#"SELECT from_user, to_user, attachment_key,
                          message_ciphertext, message_nonce, encryption_key_id
                   FROM direct_messages
                   WHERE id = $1
                     AND attachment_key IS NOT NULL
                     AND attachment_nonce IS NULL
                     AND attachment_e2e_algorithm IS NULL
                     AND deleted_at IS NULL
                   FOR UPDATE SKIP LOCKED"#,
            )
            .bind(message_id)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(Some(row)) => row,
                Ok(None) => continue,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "lock legacy chat attachment row");
                    continue;
                }
            };
            let from_user = row
                .try_get::<Uuid, _>("from_user")
                .unwrap_or_else(|_| Uuid::nil());
            let to_user = row
                .try_get::<Uuid, _>("to_user")
                .unwrap_or_else(|_| Uuid::nil());
            let Some(old_key) = row
                .try_get::<Option<String>, _>("attachment_key")
                .ok()
                .flatten()
                .filter(|value| sanitize_filename(value) == *value)
            else {
                errors += 1;
                continue;
            };
            let old_path = upload_dir.join(&old_key);
            let plaintext = match tokio::fs::read(&old_path).await {
                Ok(value) => value,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "read legacy chat attachment");
                    continue;
                }
            };

            let mut resealed_caption: Option<(Vec<u8>, Vec<u8>)> = None;
            if let (Some(caption_ct), Some(caption_nonce)) = (
                row.try_get::<Option<Vec<u8>>, _>("message_ciphertext")
                    .ok()
                    .flatten(),
                row.try_get::<Option<Vec<u8>>, _>("message_nonce")
                    .ok()
                    .flatten(),
            ) {
                let old_key_id = row
                    .try_get::<Option<String>, _>("encryption_key_id")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string());
                if old_key_id != active_key_id || !crate::crypto::is_v2_ciphertext(&caption_ct) {
                    let body_aad = message_body_aad(from_user, to_user);
                    match state
                        .message_keys
                        .decrypt_aad(
                            &old_key_id,
                            crate::crypto::Domain::DirectMessages,
                            body_aad.as_bytes(),
                            &caption_ct,
                            &caption_nonce,
                        )
                        .and_then(|pt| {
                            state.message_keys.encrypt_aad(
                                crate::crypto::Domain::DirectMessages,
                                body_aad.as_bytes(),
                                &pt,
                            )
                        }) {
                        Ok((new_ct, new_nonce, _)) => resealed_caption = Some((new_ct, new_nonce)),
                        Err(error) => {
                            errors += 1;
                            tracing::warn!(error = %error, message_id = %message_id, "reseal caption during legacy attachment migration");
                            continue;
                        }
                    }
                }
            }

            let att_aad = message_attachment_aad(from_user, to_user);
            let (ciphertext, nonce, key_id) = match state.message_keys.encrypt_aad(
                crate::crypto::Domain::ChatAttachments,
                att_aad.as_bytes(),
                &plaintext,
            ) {
                Ok(value) => value,
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "encrypt legacy chat attachment");
                    continue;
                }
            };
            let extension = std::path::Path::new(&old_key)
                .extension()
                .and_then(|value| value.to_str())
                .filter(|value| value.len() <= 16)
                .map(|value| format!(".{value}"))
                .unwrap_or_default();
            let new_key = format!("{}_migrated{extension}", Uuid::new_v4());
            let new_path = upload_dir.join(&new_key);
            if let Err(error) = write_private_file_atomic(&new_path, &ciphertext).await {
                errors += 1;
                tracing::warn!(error = %error, message_id = %message_id, "write migrated chat attachment");
                let _ = tokio::fs::remove_file(&new_path).await;
                continue;
            }

            let (new_caption_ct, new_caption_nonce) = match resealed_caption {
                Some((ct, n)) => (Some(ct), Some(n)),
                None => (None, None),
            };
            let updated = sqlx::query(
                r#"UPDATE direct_messages
                   SET attachment_key = $2,
                       attachment_nonce = $3,
                       encryption_key_id = $4,
                       message_ciphertext = COALESCE($6, message_ciphertext),
                       message_nonce = COALESCE($7, message_nonce)
                   WHERE id = $1
                     AND attachment_key = $5
                     AND attachment_nonce IS NULL
                     AND attachment_e2e_algorithm IS NULL"#,
            )
            .bind(message_id)
            .bind(&new_key)
            .bind(&nonce)
            .bind(&key_id)
            .bind(&old_key)
            .bind(new_caption_ct.as_deref())
            .bind(new_caption_nonce.as_deref())
            .execute(&mut *tx)
            .await;
            match updated {
                Ok(result) if result.rows_affected() == 1 => {
                    if let Err(error) = tx.commit().await {
                        errors += 1;
                        tracing::warn!(error = %error, message_id = %message_id, "commit migrated chat attachment");
                        let _ = tokio::fs::remove_file(&new_path).await;
                        continue;
                    }
                    migrated += 1;
                    if let Err(error) = tokio::fs::remove_file(&old_path).await
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!(error = %error, message_id = %message_id, "remove migrated legacy chat attachment");
                    }
                }
                Ok(_) => {
                    let _ = tokio::fs::remove_file(&new_path).await;
                }
                Err(error) => {
                    errors += 1;
                    tracing::warn!(error = %error, message_id = %message_id, "persist migrated chat attachment");
                    let _ = tokio::fs::remove_file(&new_path).await;
                }
            }
        }

        if fetched_len < 25 {
            break;
        }
    }
    (migrated, errors)
}

pub async fn reconcile_orphan_chat_attachments_batch(state: &AppState) -> (u64, u64) {
    const MAX_FILES_PER_SWEEP: usize = 100;
    const ORPHAN_GRACE_SECONDS: u64 = 60 * 60;

    let upload_dir = std::path::Path::new(UPLOAD_DIR);
    let mut entries = match tokio::fs::read_dir(upload_dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (0, 0),
        Err(error) => {
            tracing::warn!(error = %error, "open chat attachment directory for reconciliation");
            return (0, 1);
        }
    };
    let mut scanned = 0_usize;
    let mut deleted = 0_u64;
    let mut errors = 0_u64;

    while scanned < MAX_FILES_PER_SWEEP {
        let entry = match entries.next_entry().await {
            Ok(Some(entry)) => entry,
            Ok(None) => break,
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, "read chat attachment directory entry");
                break;
            }
        };
        let metadata = match entry.metadata().await {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => continue,
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, path = %entry.path().display(), "read chat attachment metadata");
                continue;
            }
        };
        scanned += 1;
        let is_old_enough = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age.as_secs() >= ORPHAN_GRACE_SECONDS);
        if !is_old_enough {
            continue;
        }
        let Some(file_key) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if sanitize_filename(&file_key) != file_key {
            continue;
        }
        let referenced = match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM direct_messages WHERE attachment_key = $1)",
        )
        .bind(&file_key)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, file_key = %file_key, "check orphan chat attachment reference");
                continue;
            }
        };
        if referenced {
            continue;
        }
        match tokio::fs::remove_file(entry.path()).await {
            Ok(()) => deleted += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                errors += 1;
                tracing::warn!(error = %error, file_key = %file_key, "remove orphan chat attachment");
            }
        }
    }

    match sqlx::query_scalar::<_, i64>(
        r#"SELECT COALESCE(sum(attachment_size), 0)::bigint
           FROM direct_messages
           WHERE attachment_key IS NOT NULL"#,
    )
    .fetch_one(&state.db)
    .await
    {
        Ok(used_bytes) => {
            metrics::gauge!(crate::business_metrics::CHAT_ATTACHMENT_STORAGE_BYTES)
                .set(used_bytes as f64);
            if used_bytes >= MAX_CHAT_ATTACHMENT_BYTES_GLOBAL * 4 / 5 {
                tracing::warn!(
                    used_bytes,
                    capacity_bytes = MAX_CHAT_ATTACHMENT_BYTES_GLOBAL,
                    "chat attachment storage is above 80 percent capacity"
                );
            }
        }
        Err(error) => {
            errors += 1;
            tracing::warn!(error = %error, "measure reconciled chat attachment storage");
        }
    }

    (deleted, errors)
}
