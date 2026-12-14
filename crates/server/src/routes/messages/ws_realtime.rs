use super::*;

pub(super) async fn messages_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
) -> axum::response::Response {
    if !is_allowed_ws_origin(&headers, &state.cors_origin) {
        return err(StatusCode::FORBIDDEN, "WebSocket origin not allowed");
    }
    let client_ip =
        crate::rate_limit::effective_client_ip(&headers, peer.map(|Extension(c)| c.0.ip()));
    let client_ip_str = client_ip.map(|ip| ip.to_canonical().to_string());
    if crate::routes::auth::blocked_by_ip_whitelist(&state, client_ip_str.as_deref()).await {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "ip_blocked",
                "message": "Access denied from this IP address"
            })),
        )
            .into_response();
    }
    ws.max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_FRAME_BYTES)
        .on_upgrade(move |socket| handle_messages_ws(socket, state, client_ip, client_ip_str))
        .into_response()
}

pub(super) async fn is_lead_only_ws_user(state: &AppState, auth: &AuthUser) -> bool {
    if auth.role != Role::Patient {
        return false;
    }
    crate::routes::lead_portal_intake::is_lead_only_login(&state.db, auth.user_id)
        .await
        .unwrap_or(true)
}

pub(super) async fn handle_messages_ws(
    mut socket: WebSocket,
    state: AppState,
    client_ip: Option<std::net::IpAddr>,
    client_ip_str: Option<String>,
) {
    let Some(mut connection_permit) = state
        .websocket_connections
        .try_acquire_handshake_for_ip(client_ip)
    else {
        tracing::warn!("chat websocket handshake quota exceeded");
        return;
    };
    let mut auth = match authenticate_websocket(&mut socket, &state).await {
        Ok(auth) => auth,
        Err(_) => return,
    };
    if !release_workspace_allows_path(auth.role, "/messages/ws")
        || !websocket_policy_allows(&state, auth.role, client_ip_str.as_deref()).await
        || ensure_chat_workspace_role(&auth).is_err()
        || is_lead_only_ws_user(&state, &auth).await
        || crate::routes::portal_subscription::require_subscription_or_pause(&state, &auth)
            .await
            .is_err()
    {
        return;
    }
    if !connection_permit.try_bind_user(auth.user_id) {
        tracing::warn!(user_id = %auth.user_id, "chat websocket connection quota exceeded");
        return;
    }
    let _connection_permit = connection_permit;
    let mut receiver = state.message_events.subscribe();
    let mut authorization_check = tokio::time::interval(std::time::Duration::from_secs(15));
    authorization_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let expires_in = (auth.access_token_expires_at - chrono::Utc::now())
        .to_std()
        .unwrap_or_default();
    let expiry_check = tokio::time::sleep(expires_in);
    tokio::pin!(expiry_check);
    let mut last_pong = tokio::time::Instant::now();
    let user_id_string = auth.user_id.to_string();

    let connected = json!({ "type": "messages.connected", "user_id": auth.user_id });
    if !send_before_expiry(
        &mut socket,
        WsMessage::Text(connected.to_string().into()),
        auth.access_token_expires_at,
    )
    .await
    {
        return;
    }

    loop {
        let received = tokio::select! {
            _ = &mut expiry_check => break,
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(WsMessage::Pong(_))) => last_pong = tokio::time::Instant::now(),
                    Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
                    _ => {},
                }
                continue;
            }
            _ = authorization_check.tick() => {
                match revalidate_auth_user(&state, &auth).await {
                    Ok(current)
                        if release_workspace_allows_path(current.role, "/messages/ws")
                            && websocket_policy_allows(&state, current.role, client_ip_str.as_deref()).await
                            && ensure_chat_workspace_role(&current).is_ok() => {
                        auth = current;
                        if is_lead_only_ws_user(&state, &auth).await
                            || crate::routes::portal_subscription::require_subscription_or_pause(&state, &auth).await.is_err()
                        {
                            break;
                        }
                        if last_pong.elapsed() >= PONG_TIMEOUT
                            || !send_before_expiry(
                                &mut socket,
                                WsMessage::Ping(Default::default()),
                                auth.access_token_expires_at,
                            ).await
                        {
                            break;
                        }
                        continue;
                    }
                    _ => break,
                }
            }
            received = receiver.recv() => received,
        };
        let event = match received {
            Ok(event) => event,
            Err(_) => break,
        };
        let Some(target_user_id) = event.get("user_id").and_then(Value::as_str) else {
            continue;
        };
        if target_user_id != user_id_string {
            continue;
        }

        auth = match revalidate_auth_user(&state, &auth).await {
            Ok(current)
                if release_workspace_allows_path(current.role, "/messages/ws")
                    && websocket_policy_allows(&state, current.role, client_ip_str.as_deref())
                        .await
                    && ensure_chat_workspace_role(&current).is_ok() =>
            {
                current
            }
            _ => break,
        };

        if is_lead_only_ws_user(&state, &auth).await
            || crate::routes::portal_subscription::require_subscription_or_pause(&state, &auth)
                .await
                .is_err()
        {
            break;
        }
        if auth.role == Role::Patient {
            let peer = event
                .get("peer_id")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<Uuid>().ok());
            let event_patient_id = event
                .get("patient_id")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<Uuid>().ok());
            if let (Some(selected), Some(event_pid)) = (auth.selected_patient_id, event_patient_id)
                && selected != event_pid
            {
                continue;
            }
            let gate = if let Some(event_pid) = event_patient_id {
                crate::routes::patient_portal_closure::gate_for(&state, event_pid).await
            } else {
                crate::routes::patient_portal_closure::gate_for_request(&state, &auth).await
            };
            match gate {
                Ok(gate) if !gate.is_closed() => {}
                Ok(gate) if peer.is_some_and(|peer| gate.allows_id("chat", peer)) => {}
                Ok(_) => continue,
                Err(_) if auth.selected_patient_id.is_none() => continue,
                Err(_) => break,
            }
        }
        if !send_before_expiry(
            &mut socket,
            WsMessage::Text(event.to_string().into()),
            auth.access_token_expires_at,
        )
        .await
        {
            break;
        }
    }
}

pub(super) fn publish_message_event(
    state: &AppState,
    user_id: Uuid,
    peer_id: Uuid,
    event_type: &str,
    message_id: Option<Uuid>,
    patient_id: Option<Uuid>,
) {
    let _ = state.message_events.send(json!({
        "type": event_type,
        "user_id": user_id,
        "peer_id": peer_id,
        "message_id": message_id,
        "patient_id": patient_id,
    }));
}
