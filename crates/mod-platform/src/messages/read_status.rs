use super::*;

pub(super) async fn create_message_notification(
    state: &AppState,
    source_message_id: Uuid,
    from_user: Uuid,
    to_user: Uuid,
    is_attachment: bool,
    patient_id: Option<Uuid>,
) {
    let known_sender = sqlx::query_scalar::<_, Option<String>>(
        "SELECT COALESCE(NULLIF(name, ''), email) FROM users WHERE id = $1",
    )
    .bind(from_user)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .flatten();
    let sender_name = known_sender.as_deref().unwrap_or("Care team");

    let kind = if is_attachment {
        "direct_message_attachment"
    } else {
        "direct_message"
    };
    let title = if is_attachment {
        format!("New file from {sender_name}")
    } else {
        format!("New message from {sender_name}")
    };
    let body = "Open chat";

    match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id, source_message_id, patient_id, params
           )
           VALUES ($1, $2, $3, $4, 'message_peer', $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(to_user)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(from_user)
    .bind(source_message_id)
    .bind(patient_id)
    .bind(json!({ "sender_name": known_sender }))
    .fetch_one(&state.db)
    .await
    {
        Ok(notification_id) => {
            realtime::publish_notification_event(
                state,
                to_user,
                "notification.created",
                Some(notification_id),
                json!({ "entity_type": "message_peer", "entity_id": from_user }),
            )
            .await;
        }
        Err(e) => {
            tracing::warn!(error = %e, user_id = %to_user, "create message notification");
        }
    }
}

pub(super) async fn delete_message_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    message_id: Uuid,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let rows = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE source_message_id = $1
             AND entity_type = 'message_peer'
             AND kind IN ('direct_message', 'direct_message_attachment')
           RETURNING id, user_id"#,
    )
    .bind(message_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let id = row.try_get::<Uuid, _>("id").ok()?;
            let user_id = row.try_get::<Uuid, _>("user_id").ok()?;
            Some((id, user_id))
        })
        .collect())
}

pub(super) async fn write_message_peer_audit(
    state: &AppState,
    actor_user_id: Uuid,
    action: &str,
    peer_id: Uuid,
    context: Value,
) {
    state.audit_sender.try_send(audit::domain_event(
        action.to_string(),
        Some(actor_user_id),
        "message_peer",
        Some(peer_id),
        context,
    ));
}

pub(super) async fn mark_conversation_read<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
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
            tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %user_id, "begin mark conversation read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let (marked_read_count, last_read_at) = match sqlx::query(
        "UPDATE direct_messages
         SET is_read = true,
             read_at = COALESCE(read_at, now())
         WHERE from_user = $2
           AND to_user = $1
           AND ($3::uuid[] IS NULL OR patient_id = ANY($3))
           AND NOT is_read
           AND deleted_at IS NULL
           AND redacted_at IS NULL
           AND (expires_at IS NULL OR expires_at > now())
         RETURNING read_at",
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(allowed_patient_ids.as_deref())
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => {
            let last_read_at = rows
                .iter()
                .filter_map(|row| {
                    row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("read_at")
                        .ok()
                        .flatten()
                })
                .max()
                .map(|value| value.to_rfc3339());
            (rows.len() as u64, last_read_at)
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, peer_id = %user_id, "mark conversation read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let notifications_marked_read = match sqlx::query(
        r#"UPDATE user_notifications n
           SET is_read = true
           WHERE n.user_id = $1
             AND n.entity_type = 'message_peer'
             AND n.entity_id = $2
             AND n.kind IN ('direct_message', 'direct_message_attachment')
             AND NOT n.is_read
             AND (
                 $3::uuid[] IS NULL
                 OR COALESCE(
                     n.patient_id,
                     (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                 ) IS NULL
                 OR COALESCE(
                     n.patient_id,
                     (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                 ) = ANY($3)
             )"#,
    )
    .bind(auth.user_id)
    .bind(user_id)
    .bind(allowed_patient_ids.as_deref())
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %user_id, "mark message notifications read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %user_id, "commit mark conversation read");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if marked_read_count > 0 || notifications_marked_read > 0 {
        realtime::publish_notification_event(
            &state,
            auth.user_id,
            "notification.read",
            None,
            json!({
                "entity_type": "message_peer",
                "entity_id": user_id,
                "marked_read_count": notifications_marked_read,
            }),
        )
        .await;
    }
    let event_patient_id = allowed_patient_ids
        .as_ref()
        .and_then(|ids| (ids.len() == 1).then_some(ids[0]));
    publish_message_event(
        &state,
        auth.user_id,
        user_id,
        "conversation_read",
        None,
        event_patient_id,
    );
    publish_message_event(
        &state,
        user_id,
        auth.user_id,
        "conversation_read",
        None,
        event_patient_id,
    );
    write_message_peer_audit(
        &state,
        auth.user_id,
        "read_message_conversation",
        user_id,
        json!({
            "marked_read_count": marked_read_count,
            "last_read_at": last_read_at,
            "is_ceo_access": matches!(auth.role, Role::Ceo | Role::CeoAssistant),
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true, "marked_read_count": marked_read_count, "last_read_at": last_read_at})).into_response()
}

pub(super) async fn mark_all_conversations_read<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }

    let (marked_read_count, notifications_marked_read) = if auth.role == Role::Patient {
        let patient_scope = match deps.resolve_self_patient_id(&state, &auth).await {
            Ok(pid) => pid,
            Err(resp) => return resp,
        };
        let mut tx = match state.db.begin().await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "begin mark all conversations read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let marked_read_count = match sqlx::query(
            r#"UPDATE direct_messages
               SET is_read = true,
                   read_at = COALESCE(read_at, now())
               WHERE to_user = $1
                 AND patient_id = $2
                 AND portal_item_visible($2, 'chat', from_user::text)
                 AND NOT is_read
                 AND deleted_at IS NULL
                 AND redacted_at IS NULL
                 AND (expires_at IS NULL OR expires_at > now())"#,
        )
        .bind(auth.user_id)
        .bind(patient_scope)
        .execute(&mut *tx)
        .await
        {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "mark all direct messages read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let notifications_marked_read = match sqlx::query(
            r#"UPDATE user_notifications n
               SET is_read = true
               WHERE n.user_id = $1
                 AND n.entity_type = 'message_peer'
                 AND portal_item_visible($2, 'chat', n.entity_id::text)
                 AND n.kind IN ('direct_message', 'direct_message_attachment')
                 AND NOT n.is_read
                 AND (
                     COALESCE(
                         n.patient_id,
                         (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                     ) IS NULL
                     OR COALESCE(
                         n.patient_id,
                         (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                     ) = $2
                 )"#,
        )
        .bind(auth.user_id)
        .bind(patient_scope)
        .execute(&mut *tx)
        .await
        {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "mark all message notifications read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, user_id = %auth.user_id, "commit mark all conversations read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        (marked_read_count, notifications_marked_read)
    } else {
        let candidate_peers = match sqlx::query(
            r#"SELECT DISTINCT peer.id AS peer_id, peer.role AS peer_role
               FROM (
                   SELECT from_user AS peer_id
                   FROM direct_messages
                   WHERE to_user = $1
                     AND NOT is_read
                     AND deleted_at IS NULL
                     AND redacted_at IS NULL
                     AND (expires_at IS NULL OR expires_at > now())
                   UNION
                   SELECT entity_id AS peer_id
                   FROM user_notifications
                   WHERE user_id = $1
                     AND entity_type = 'message_peer'
                     AND kind IN ('direct_message', 'direct_message_attachment')
                     AND NOT is_read
               ) unread_peers
               JOIN users peer
                 ON peer.id = unread_peers.peer_id
                AND peer.is_active = true"#,
        )
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "load unread peers for mark all read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

        let mut scoped_peers: Vec<(Uuid, Option<Vec<Uuid>>)> = Vec::new();
        for row in candidate_peers {
            let Ok(peer_id) = row.try_get::<Uuid, _>("peer_id") else {
                continue;
            };
            let peer_role_name = row.try_get::<String, _>("peer_role").unwrap_or_default();
            let Some(peer_role) = parse_role_name(&peer_role_name) else {
                continue;
            };
            if peer_role == Role::Patient {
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
                scoped_peers.push((peer_id, Some(shared.into_iter().map(|p| p.id).collect())));
            } else if staff_roles_may_chat(auth.role, peer_role) {
                scoped_peers.push((peer_id, None));
            }
        }

        let mut tx = match state.db.begin().await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, user_id = %auth.user_id, "begin mark all conversations read");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let mut marked_read_count = 0_u64;
        let mut notifications_marked_read = 0_u64;
        for (peer_id, allowed_patient_ids) in &scoped_peers {
            match sqlx::query(
                r#"UPDATE direct_messages
                   SET is_read = true,
                       read_at = COALESCE(read_at, now())
                   WHERE from_user = $2
                     AND to_user = $1
                     AND ($3::uuid[] IS NULL OR patient_id = ANY($3))
                     AND NOT is_read
                     AND deleted_at IS NULL
                     AND redacted_at IS NULL
                     AND (expires_at IS NULL OR expires_at > now())"#,
            )
            .bind(auth.user_id)
            .bind(peer_id)
            .bind(allowed_patient_ids.as_deref())
            .execute(&mut *tx)
            .await
            {
                Ok(result) => marked_read_count += result.rows_affected(),
                Err(error) => {
                    tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %peer_id, "mark direct messages read");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
            match sqlx::query(
                r#"UPDATE user_notifications n
                   SET is_read = true
                   WHERE n.user_id = $1
                     AND n.entity_type = 'message_peer'
                     AND n.entity_id = $2
                     AND n.kind IN ('direct_message', 'direct_message_attachment')
                     AND NOT n.is_read
                     AND (
                         $3::uuid[] IS NULL
                         OR COALESCE(
                             n.patient_id,
                             (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                         ) IS NULL
                         OR COALESCE(
                             n.patient_id,
                             (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id)
                         ) = ANY($3)
                     )"#,
            )
            .bind(auth.user_id)
            .bind(peer_id)
            .bind(allowed_patient_ids.as_deref())
            .execute(&mut *tx)
            .await
            {
                Ok(result) => notifications_marked_read += result.rows_affected(),
                Err(error) => {
                    tracing::error!(error = %error, user_id = %auth.user_id, peer_id = %peer_id, "mark message notifications read");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, user_id = %auth.user_id, "commit mark all conversations read");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        (marked_read_count, notifications_marked_read)
    };

    realtime::publish_notification_event(
        &state,
        auth.user_id,
        "notification.read",
        None,
        json!({
            "entity_type": "message_peer",
            "all_conversations": true,
            "marked_read_count": notifications_marked_read,
        }),
    )
    .await;
    write_message_peer_audit(
        &state,
        auth.user_id,
        "read_all_message_conversations",
        auth.user_id,
        json!({
            "marked_read_count": marked_read_count,
            "notifications_marked_read": notifications_marked_read,
        }),
    )
    .await;

    Json(json!({
        "ok": true,
        "marked_read_count": marked_read_count,
        "notifications_marked_read": notifications_marked_read,
    }))
    .into_response()
}

pub(super) async fn unread_total<D: MessagesDeps>(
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
    let grouped = match sqlx::query(
        r#"SELECT dm.from_user, sender.role AS sender_role, dm.patient_id, count(*)::bigint AS cnt
             FROM direct_messages dm
             JOIN users sender
               ON sender.id = dm.from_user
              AND sender.is_active = true
            WHERE dm.to_user = $1
              AND ($2::uuid IS NULL OR dm.patient_id = $2)
              AND NOT dm.is_read
              AND dm.deleted_at IS NULL
              AND dm.redacted_at IS NULL
              AND (dm.expires_at IS NULL OR dm.expires_at > now())
            GROUP BY dm.from_user, sender.role, dm.patient_id"#,
    )
    .bind(auth.user_id)
    .bind(patient_scope)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, user_id = %auth.user_id, "count unread messages");
            return Json(serde_json::json!({"count": 0})).into_response();
        }
    };

    let mut peer_scopes: std::collections::HashMap<Uuid, Option<Option<Vec<Uuid>>>> =
        std::collections::HashMap::new();
    let mut count: i64 = 0;

    for row in grouped {
        let Ok(from_user) = row.try_get::<Uuid, _>("from_user") else {
            continue;
        };
        let sender_role_name = row.try_get::<String, _>("sender_role").unwrap_or_default();
        let Some(sender_role) = parse_role_name(&sender_role_name) else {
            continue;
        };
        let msg_patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
        let group_count = row.try_get::<i64, _>("cnt").unwrap_or(0);
        if group_count <= 0 {
            continue;
        }

        let scope = if let Some(cached) = peer_scopes.get(&from_user) {
            cached.clone()
        } else {
            let computed = if auth.role == Role::Patient {
                match can_message_known_peer(&deps, &state, &auth, from_user, sender_role).await {
                    Ok(true) => Some(patient_scope.map(|pid| vec![pid])),
                    _ => None,
                }
            } else if sender_role == Role::Patient {
                if !can_have_patient_chat(auth.role) {
                    None
                } else {
                    match load_shared_active_patients_for_staff_and_portal(
                        &deps, &state, &auth, from_user,
                    )
                    .await
                    {
                        Ok(shared) if !shared.is_empty() => {
                            Some(Some(shared.into_iter().map(|p| p.id).collect()))
                        }
                        _ => None,
                    }
                }
            } else if staff_roles_may_chat(auth.role, sender_role) {
                Some(None)
            } else {
                None
            };
            peer_scopes.insert(from_user, computed.clone());
            computed
        };

        let Some(allowed_patients) = scope else {
            continue;
        };
        if !message_in_patient_scope(allowed_patients.as_deref(), msg_patient_id) {
            continue;
        }
        count += group_count;
    }

    Json(serde_json::json!({"count": count})).into_response()
}
