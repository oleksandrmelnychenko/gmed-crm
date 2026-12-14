use super::*;

pub(super) async fn list_conversations<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let patient_scope = if auth.role == Role::Patient {
        match deps.resolve_self_patient_id(&state, &auth).await {
            Ok(pid) => Some(pid),
            Err(resp) => return resp,
        }
    } else {
        None
    };
    purge_expired_messages_batch_with_deps(&deps, &state, Some(auth.user_id)).await;
    match sqlx::query(
        r#"WITH latest AS (
            SELECT DISTINCT ON (peer)
                CASE WHEN from_user = $1 THEN to_user ELSE from_user END AS peer,
                message, message_ciphertext, message_nonce, encryption_key_id,
                e2e_algorithm, e2e_ciphertext, e2e_nonce, e2e_salt,
                sender_key_fingerprint, recipient_key_fingerprint,
                created_at, is_read, read_at,
                CASE WHEN from_user = $1 THEN true ELSE false END AS is_mine,
                attachment_filename
            FROM direct_messages
            WHERE (from_user = $1 OR to_user = $1)
              AND ($2::uuid IS NULL OR patient_id = $2)
              -- A closed cabinet lists only the kept conversations.
              AND ($2::uuid IS NULL OR portal_item_visible($2, 'chat', (CASE WHEN from_user = $1 THEN to_user ELSE from_user END)::text))
              AND deleted_at IS NULL
              AND redacted_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())
           ORDER BY peer, created_at DESC
        )
        SELECT l.peer AS peer, u.name AS name, u.email AS email, u.role AS role, u.is_active AS is_active,
               l.message AS legacy_message,
               l.message_ciphertext AS message_ciphertext,
               l.message_nonce AS message_nonce,
               l.encryption_key_id AS encryption_key_id,
               l.e2e_algorithm AS e2e_algorithm,
               l.e2e_ciphertext AS e2e_ciphertext,
               l.e2e_nonce AS e2e_nonce,
               l.e2e_salt AS e2e_salt,
               l.sender_key_fingerprint AS sender_key_fingerprint,
               l.recipient_key_fingerprint AS recipient_key_fingerprint,
               l.created_at AS last_at,
               l.is_read AS is_read, l.read_at AS last_read_at, l.is_mine AS is_mine,
               l.attachment_filename AS attachment_filename,
               (SELECT count(*)
                  FROM direct_messages
                 WHERE from_user = l.peer
                   AND to_user = $1
                   AND ($2::uuid IS NULL OR patient_id = $2)
                   AND NOT is_read
                   AND deleted_at IS NULL
                   AND redacted_at IS NULL
                   AND (expires_at IS NULL OR expires_at > now())) AS unread
        FROM latest l
        JOIN users u ON u.id = l.peer
        ORDER BY l.created_at DESC"#,
    )
    .bind(auth.user_id)
    .bind(patient_scope)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data = Vec::with_capacity(rows.len());
            for r in rows {
                if !r.try_get::<bool, _>("is_active").unwrap_or(false) {
                    continue;
                }
                let peer_id = r.try_get::<Uuid, _>("peer").unwrap_or_else(|_| Uuid::nil());
                let role_name = r.try_get::<String, _>("role").unwrap_or_default();
                let Some(peer_role) = parse_role_name(&role_name) else {
                    continue;
                };

                let (shared_patients_for_portal, scoped_row) =
                    if auth.role != Role::Patient && peer_role == Role::Patient {
                        if !can_have_patient_chat(auth.role) {
                            continue;
                        }
                        let shared = match load_shared_active_patients_for_staff_and_portal(
                            &deps, &state, &auth, peer_id,
                        )
                        .await
                        {
                            Ok(items) => items,
                            Err(resp) => return resp,
                        };
                        if shared.is_empty() {
                            continue;
                        }
                        let allowed_ids: Vec<Uuid> =
                            shared.iter().map(|patient| patient.id).collect();
                        let scoped = match sqlx::query(
                            r#"SELECT message AS legacy_message,
                                      message_ciphertext,
                                      message_nonce,
                                      encryption_key_id,
                                      e2e_algorithm,
                                      e2e_ciphertext,
                                      e2e_nonce,
                                      e2e_salt,
                                      sender_key_fingerprint,
                                      recipient_key_fingerprint,
                                      created_at AS last_at,
                                      is_read,
                                      read_at AS last_read_at,
                                      CASE WHEN from_user = $1 THEN true ELSE false END AS is_mine,
                                      attachment_filename,
                                      (SELECT count(*)
                                         FROM direct_messages
                                        WHERE from_user = $2
                                          AND to_user = $1
                                          AND patient_id = ANY($3)
                                          AND NOT is_read
                                          AND deleted_at IS NULL
                                          AND redacted_at IS NULL
                                          AND (expires_at IS NULL OR expires_at > now())) AS unread
                                 FROM direct_messages
                                WHERE ((from_user = $1 AND to_user = $2)
                                       OR (from_user = $2 AND to_user = $1))
                                  AND patient_id = ANY($3)
                                  AND deleted_at IS NULL
                                  AND redacted_at IS NULL
                                  AND (expires_at IS NULL OR expires_at > now())
                                ORDER BY created_at DESC, id DESC
                                LIMIT 1"#,
                        )
                        .bind(auth.user_id)
                        .bind(peer_id)
                        .bind(&allowed_ids)
                        .fetch_optional(&state.db)
                        .await
                        {
                            Ok(Some(row)) => row,
                            Ok(None) => continue,
                            Err(e) => {
                                tracing::error!(error = %e, peer_id = %peer_id, "load scoped portal conversation preview");
                                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                            }
                        };
                        (Some(shared), Some(scoped))
                    } else {
                        let allowed =
                            match can_message_known_peer(&deps, &state, &auth, peer_id, peer_role)
                                .await
                            {
                                Ok(value) => value,
                                Err(resp) => return resp,
                            };
                        if !allowed {
                            continue;
                        }
                        (None, None)
                    };

                let preview = scoped_row.as_ref().unwrap_or(&r);

                let is_e2e = preview
                    .try_get::<Option<Vec<u8>>, _>("e2e_ciphertext")
                    .ok()
                    .flatten()
                    .is_some();
                let ciphertext = preview
                    .try_get::<Option<Vec<u8>>, _>("message_ciphertext")
                    .ok()
                    .flatten();
                let nonce = preview
                    .try_get::<Option<Vec<u8>>, _>("message_nonce")
                    .ok()
                    .flatten();
                let key_id = preview
                    .try_get::<Option<String>, _>("encryption_key_id")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| crypto::LEGACY_KEY_ID.to_string());
                let is_mine = preview.try_get::<bool, _>("is_mine").unwrap_or(false);
                let (from_user, to_user) = if is_mine {
                    (auth.user_id, peer_id)
                } else {
                    (peer_id, auth.user_id)
                };
                let body_aad = message_body_aad(from_user, to_user);
                let last_message = if is_e2e {
                    "[Encrypted message]".to_string()
                } else {
                    match (ciphertext, nonce) {
                        (Some(ct), Some(n)) => state
                            .message_keys
                            .decrypt_to_string_aad(
                                &key_id,
                                crypto::Domain::DirectMessages,
                                body_aad.as_bytes(),
                                &ct,
                                &n,
                            )
                            .unwrap_or_default(),
                        _ => preview
                            .try_get::<Option<String>, _>("legacy_message")
                            .unwrap_or_default()
                            .unwrap_or_default(),
                    }
                };
                let last_msg = if last_message.is_empty() {
                    preview
                        .try_get::<Option<String>, _>("attachment_filename")
                        .unwrap_or_default()
                        .unwrap_or_default()
                } else {
                    last_message
                };
                let mut item = serde_json::json!({
                    "user_id": peer_id,
                    "name": r.try_get::<String, _>("name").unwrap_or_default(),
                    "email": if auth.role == Role::Patient {
                        String::new()
                    } else {
                        r.try_get::<String, _>("email").unwrap_or_default()
                    },
                    "role": role_name,
                    "last_message": last_msg,
                    "is_e2e": is_e2e,
                    "last_at": preview.try_get::<chrono::DateTime<chrono::Utc>, _>("last_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "is_read": preview.try_get::<bool, _>("is_read").unwrap_or(false),
                    "last_read_at": preview.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_read_at").ok().flatten().map(|value| value.to_rfc3339()),
                    "is_mine": is_mine,
                    "unread": preview.try_get::<i64, _>("unread").unwrap_or(0),
                });
                if let Some(shared) = shared_patients_for_portal
                    && let Some(obj) = item.as_object_mut()
                {
                    obj.insert(
                        "shared_patients".to_string(),
                        shared_patients_json(&shared),
                    );
                }
                data.push(item);
            }
            data.sort_by(|a, b| {
                let b_at = b.get("last_at").and_then(|v| v.as_str()).unwrap_or("");
                let a_at = a.get("last_at").and_then(|v| v.as_str()).unwrap_or("");
                b_at.cmp(a_at)
            });
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list conversations");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

#[derive(Deserialize)]
pub(super) struct PaginationQuery {
    pub(super) limit: Option<i64>,
    pub(super) before_created_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) before_id: Option<Uuid>,
}

pub(super) async fn get_conversation<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    Query(q): Query<PaginationQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    if q.before_created_at.is_some() != q.before_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Both before_created_at and before_id are required",
        );
    }
    let allowed_patient_ids =
        match ensure_message_peer_access_with_patient_scope(&deps, &state, &auth, user_id).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };
    purge_expired_messages_batch_with_deps(&deps, &state, Some(auth.user_id)).await;

    match sqlx::query(
        r#"SELECT id, from_user, to_user, patient_id, message, message_ciphertext, message_nonce, encryption_key_id,
                  e2e_algorithm, e2e_ciphertext, e2e_nonce, e2e_salt,
                  sender_key_fingerprint, recipient_key_fingerprint,
                  is_read, read_at, created_at, expires_at, client_message_id,
                  attachment_filename, attachment_mime, attachment_size, attachment_key,
                  attachment_e2e_algorithm, attachment_e2e_nonce, attachment_e2e_salt,
                  converted_from_e2e_at, converted_by,
                  attachment_converted_from_e2e_at, attachment_converted_by
           FROM direct_messages
           WHERE ((from_user = $1 AND to_user = $2) OR (from_user = $2 AND to_user = $1))
             AND ($6::uuid[] IS NULL OR patient_id = ANY($6))
             AND deleted_at IS NULL
             AND redacted_at IS NULL
             AND (expires_at IS NULL OR expires_at > now())
             AND (
                 $3::timestamptz IS NULL
                 OR (created_at, id) < ($3, $4)
             )
           ORDER BY created_at DESC, id DESC LIMIT $5"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(q.before_created_at)
    .bind(q.before_id)
    .bind(limit)
    .bind(allowed_patient_ids.as_deref())
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let attachment_count = rows
                .iter()
                .filter(|row| {
                    row.try_get::<Option<String>, _>("attachment_key")
                        .unwrap_or_default()
                        .is_some()
                })
                .count();
            let data: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    let e2e_ciphertext =
                        r.try_get::<Option<Vec<u8>>, _>("e2e_ciphertext").ok().flatten();
                    let e2e_nonce = r.try_get::<Option<Vec<u8>>, _>("e2e_nonce").ok().flatten();
                    let e2e_salt = r.try_get::<Option<Vec<u8>>, _>("e2e_salt").ok().flatten();
                    let attachment_e2e_nonce = r
                        .try_get::<Option<Vec<u8>>, _>("attachment_e2e_nonce")
                        .ok()
                        .flatten();
                    let attachment_e2e_salt = r
                        .try_get::<Option<Vec<u8>>, _>("attachment_e2e_salt")
                        .ok()
                        .flatten();
                    let ciphertext = r.try_get::<Option<Vec<u8>>, _>("message_ciphertext").ok().flatten();
                    let nonce = r.try_get::<Option<Vec<u8>>, _>("message_nonce").ok().flatten();
                    let key_id = r.try_get::<Option<String>, _>("encryption_key_id").ok().flatten()
                        .unwrap_or_else(|| crypto::LEGACY_KEY_ID.to_string());
                    let legacy_plain = r.try_get::<Option<String>, _>("message").unwrap_or_default();
                    let msg_from = r.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil());
                    let msg_to = r.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil());
                    let body_aad = message_body_aad(msg_from, msg_to);
                    let is_e2e = e2e_ciphertext.is_some();
                    let message_text = if is_e2e {
                        None::<String>
                    } else {
                        Some(match (ciphertext, nonce) {
                            (Some(ct), Some(n)) => state
                                .message_keys
                                .decrypt_to_string_aad(
                                    &key_id,
                                    crypto::Domain::DirectMessages,
                                    body_aad.as_bytes(),
                                    &ct,
                                    &n,
                                )
                                .unwrap_or_else(|_| "[decryption failed]".to_string()),
                            _ => legacy_plain.unwrap_or_default(),
                        })
                    };
                    serde_json::json!({
                        "id": r.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "from_user": r.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil()),
                        "to_user": r.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": r.try_get::<Option<Uuid>, _>("patient_id").ok().flatten(),
                        "message": message_text,
                        "is_e2e": is_e2e,
                        "e2e_algorithm": r.try_get::<Option<String>, _>("e2e_algorithm").unwrap_or_default(),
                        "e2e_ciphertext": e2e_ciphertext.map(|value| BASE64.encode(value)),
                        "e2e_nonce": e2e_nonce.map(|value| BASE64.encode(value)),
                        "e2e_salt": e2e_salt.map(|value| BASE64.encode(value)),
                        "sender_key_fingerprint": r.try_get::<Option<String>, _>("sender_key_fingerprint").unwrap_or_default(),
                        "recipient_key_fingerprint": r.try_get::<Option<String>, _>("recipient_key_fingerprint").unwrap_or_default(),
                        "is_read": r.try_get::<bool, _>("is_read").unwrap_or(false),
                        "read_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("read_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "expires_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "client_message_id": r.try_get::<Option<Uuid>, _>("client_message_id").ok().flatten(),
                        "attachment_filename": r.try_get::<Option<String>, _>("attachment_filename").unwrap_or_default(),
                        "attachment_mime": r.try_get::<Option<String>, _>("attachment_mime").unwrap_or_default(),
                        "attachment_size": r.try_get::<Option<i64>, _>("attachment_size").unwrap_or_default(),
                        "attachment_key": r.try_get::<Option<String>, _>("attachment_key").unwrap_or_default(),
                        "attachment_is_e2e": r.try_get::<Option<String>, _>("attachment_e2e_algorithm").unwrap_or_default().is_some(),
                        "attachment_e2e_algorithm": r.try_get::<Option<String>, _>("attachment_e2e_algorithm").unwrap_or_default(),
                        "attachment_e2e_nonce": attachment_e2e_nonce.map(|value| BASE64.encode(value)),
                        "attachment_e2e_salt": attachment_e2e_salt.map(|value| BASE64.encode(value)),
                        "converted_from_e2e_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("converted_from_e2e_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "converted_by": r.try_get::<Option<Uuid>, _>("converted_by").ok().flatten(),
                        "attachment_converted_from_e2e_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("attachment_converted_from_e2e_at").ok().flatten().map(|value| value.to_rfc3339()),
                        "attachment_converted_by": r.try_get::<Option<Uuid>, _>("attachment_converted_by").ok().flatten(),
                    })
                })
                .collect();
            write_message_peer_audit(
                &state,
                auth.user_id,
                "view_message_conversation",
                user_id,
                json!({
                    "limit": limit,
                    "before_created_at": q.before_created_at,
                    "before_id": q.before_id,
                    "returned_count": data.len(),
                    "attachment_count": attachment_count,
                    "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
                }),
            )
            .await;
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "get conversation");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

#[derive(Deserialize)]
pub(super) struct SendReq {
    pub(super) message: Option<String>,
    #[serde(default)]
    pub(super) patient_id: Option<Uuid>,
    pub(super) client_message_id: Option<Uuid>,
    pub(super) expires_in_seconds: Option<i64>,
    pub(super) e2e_algorithm: Option<String>,
    pub(super) e2e_ciphertext: Option<String>,
    pub(super) e2e_nonce: Option<String>,
    pub(super) e2e_salt: Option<String>,
    pub(super) sender_key_fingerprint: Option<String>,
    pub(super) recipient_key_fingerprint: Option<String>,
}

#[allow(clippy::result_large_err)]
pub(super) fn message_expires_at(
    expires_in_seconds: Option<i64>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, axum::response::Response> {
    let Some(seconds) = expires_in_seconds else {
        return Ok(None);
    };
    if !(MIN_MESSAGE_EXPIRY_SECONDS..=MAX_MESSAGE_EXPIRY_SECONDS).contains(&seconds) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid message expiration timer",
        ));
    }
    Ok(Some(
        chrono::Utc::now() + chrono::Duration::seconds(seconds),
    ))
}

pub(super) fn has_any_e2e_fields(body: &SendReq) -> bool {
    body.e2e_algorithm
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
        || body
            .e2e_ciphertext
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .e2e_nonce
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .e2e_salt
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .sender_key_fingerprint
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        || body
            .recipient_key_fingerprint
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
}

pub(super) async fn send_message<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<SendReq>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    if has_any_e2e_fields(&body) {
        return err(
            StatusCode::GONE,
            "End-to-end chat encryption has been retired",
        );
    }
    let explicit_patient_id = match body.patient_id {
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

    let trimmed_message = body
        .message
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let expires_at = match message_expires_at(body.expires_in_seconds) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let client_message_id = body.client_message_id;

    if trimmed_message.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Message is empty");
    }
    if trimmed_message.chars().count() > MAX_MESSAGE_CHARS {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "Message is too long");
    }

    let body_aad = message_body_aad(auth.user_id, user_id);
    let (ciphertext, nonce, key_id) = match state.message_keys.encrypt_str_aad(
        crypto::Domain::DirectMessages,
        body_aad.as_bytes(),
        &trimmed_message,
    ) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "encrypt outgoing message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to encrypt message",
            );
        }
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin send message");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let row = match sqlx::query(
        "INSERT INTO direct_messages (
             from_user, to_user, patient_id, message_ciphertext, message_nonce, encryption_key_id,
             client_message_id, expires_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (from_user, to_user, client_message_id)
             WHERE client_message_id IS NOT NULL
         DO UPDATE SET client_message_id = EXCLUDED.client_message_id
         RETURNING id, created_at, (xmax = 0) AS inserted",
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(chat_patient_id)
    .bind(&ciphertext)
    .bind(&nonce)
    .bind(&key_id)
    .bind(client_message_id)
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "send message");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let id: Uuid = row.try_get("id").unwrap_or_else(|_| Uuid::nil());
    let created_at: chrono::DateTime<chrono::Utc> = row
        .try_get("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let inserted = row.try_get::<bool, _>("inserted").unwrap_or(true);
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "send_message",
            Some(auth.user_id),
            "message_peer",
            Some(user_id),
            json!({
                "message_id": id,
                "patient_id": chat_patient_id,
                "message_length": trimmed_message.chars().count(),
                "is_e2e": false,
                "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, message_id = %id, "audit send message");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, message_id = %id, "commit send message");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if inserted {
        deps.record_chat_message_accepted("text", "false");
        create_message_notification(&state, id, auth.user_id, user_id, false, chat_patient_id)
            .await;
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
    }
    Json(serde_json::json!({
        "ok": true,
        "id": id,
        "patient_id": chat_patient_id,
        "created_at": created_at.to_rfc3339(),
        "expires_at": expires_at.map(|value| value.to_rfc3339()),
        "client_message_id": client_message_id,
        "duplicate": !inserted,
        "is_e2e": false,
    }))
    .into_response()
}

pub(super) async fn delete_message<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((user_id, message_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let allowed_patient_ids =
        match ensure_message_peer_access_with_patient_scope(&deps, &state, &auth, user_id).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "begin direct message deletion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete message",
            );
        }
    };
    let row = match sqlx::query(
        r#"WITH target AS (
               SELECT id, attachment_key, patient_id
                 FROM direct_messages
                WHERE id = $3
                  AND from_user = $1
                  AND to_user = $2
                  AND deleted_at IS NULL
                  AND ($4::uuid[] IS NULL OR patient_id = ANY($4))
                FOR UPDATE
           ), updated AS (
               UPDATE direct_messages AS dm
                  SET deleted_at = now(),
                      deleted_by = $1,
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
                 FROM target
                WHERE dm.id = target.id
               RETURNING dm.id
           )
           SELECT updated.id, target.attachment_key, target.patient_id
             FROM updated
             JOIN target ON true"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(message_id)
    .bind(allowed_patient_ids.as_deref())
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "Message not found or cannot be deleted",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "delete direct message");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete message",
            );
        }
    };

    let deleted_notifications = match delete_message_notifications(&mut tx, message_id).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, message_id = %message_id, "delete direct message notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete message",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "delete_message",
            Some(auth.user_id),
            "message_peer",
            Some(user_id),
            json!({ "message_id": message_id }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, message_id = %message_id, "audit direct message deletion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete message",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, message_id = %message_id, "commit direct message deletion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete message",
        );
    }

    if let Some(file_key) = row
        .try_get::<Option<String>, _>("attachment_key")
        .ok()
        .flatten()
        .filter(|value| is_safe_chat_file_key(value))
    {
        let path = std::path::Path::new(UPLOAD_DIR).join(file_key);
        if let Err(error) = tokio::fs::remove_file(path).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error = %error, message_id = %message_id, "remove deleted chat attachment");
        }
    }

    for (notification_id, recipient_user_id) in deleted_notifications {
        realtime::publish_notification_event(
            &state,
            recipient_user_id,
            "notification.deleted",
            Some(notification_id),
            json!({
                "entity_type": "message_peer",
                "entity_id": auth.user_id,
                "message_id": message_id,
            }),
        )
        .await;
    }
    let deleted_patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
    publish_message_event(
        &state,
        auth.user_id,
        user_id,
        "message_deleted",
        Some(message_id),
        deleted_patient_id,
    );
    publish_message_event(
        &state,
        user_id,
        auth.user_id,
        "message_deleted",
        Some(message_id),
        deleted_patient_id,
    );

    Json(json!({ "ok": true, "id": message_id })).into_response()
}
