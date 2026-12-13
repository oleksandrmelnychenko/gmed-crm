use axum::{
    Extension, Json, Router,
    extract::{
        ConnectInfo, Query, State, WebSocketUpgrade,
        ws::{Message as WsMessage, WebSocket},
    },
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::get,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::access;
use crate::auth::middleware::{
    AuthUser, authenticate_websocket, release_workspace_allows_path,
    release_workspace_allows_realtime_event, revalidate_auth_user, websocket_policy_allows,
};
use crate::realtime::RealtimeEvent;
use crate::state::AppState;
use crate::websocket::{
    MAX_WS_FRAME_BYTES, MAX_WS_MESSAGE_BYTES, PONG_TIMEOUT, is_allowed_ws_origin,
    send_before_expiry,
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

const REPLAY_BATCH_LIMIT: i64 = 250;
const REPLAY_TOTAL_LIMIT: usize = 1_000;

pub fn public_router() -> Router<AppState> {
    Router::new().route("/events/ws", get(events_ws))
}

#[derive(Deserialize)]
struct EventsSocketQuery {
    #[serde(default)]
    last_seq: Option<i64>,
}

async fn events_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    Query(query): Query<EventsSocketQuery>,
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
            Json(serde_json::json!({
                "error": "ip_blocked",
                "message": "Access denied from this IP address"
            })),
        )
            .into_response();
    }
    let requested_last_seq = query.last_seq.filter(|seq| *seq > 0);

    ws.max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_FRAME_BYTES)
        .on_upgrade(move |socket| {
            handle_events_ws(socket, state, requested_last_seq, client_ip, client_ip_str)
        })
        .into_response()
}

async fn handle_events_ws(
    mut socket: WebSocket,
    state: AppState,
    requested_last_seq: Option<i64>,
    client_ip: Option<std::net::IpAddr>,
    client_ip_str: Option<String>,
) {
    let Some(mut connection_permit) = state
        .websocket_connections
        .try_acquire_handshake_for_ip(client_ip)
    else {
        tracing::warn!("realtime websocket handshake quota exceeded");
        return;
    };
    let mut auth = match authenticate_websocket(&mut socket, &state).await {
        Ok(auth) => auth,
        Err(_) => return,
    };
    if !release_workspace_allows_path(auth.role, "/events/ws")
        || !websocket_policy_allows(&state, auth.role, client_ip_str.as_deref()).await
    {
        return;
    }
    if !connection_permit.try_bind_user(auth.user_id) {
        tracing::warn!(user_id = %auth.user_id, "realtime websocket connection quota exceeded");
        return;
    }
    let _connection_permit = connection_permit;
    let mut receiver = state.realtime_events.subscribe();
    let mut authorization_check = tokio::time::interval(std::time::Duration::from_secs(15));
    authorization_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let expires_in = (auth.access_token_expires_at - chrono::Utc::now())
        .to_std()
        .unwrap_or_default();
    let expiry_check = tokio::time::sleep(expires_in);
    tokio::pin!(expiry_check);
    let mut last_pong = tokio::time::Instant::now();
    // Fresh connections without a prior cursor start at the live head so they
    // never trigger a 48h historical replay storm; broadcast subscription above
    // ensures zero gap between reading the head and streaming new events.
    let should_replay = requested_last_seq.is_some();
    let mut cursor_seq = match requested_last_seq {
        Some(seq) => seq,
        None => crate::realtime::latest_realtime_event_seq(&state)
            .await
            .unwrap_or(0),
    };

    let connected = serde_json::json!({
        "type": "realtime.connected",
        "entity_type": "realtime",
        "entity_id": auth.user_id,
        "seq": (cursor_seq > 0).then_some(cursor_seq),
        "payload": {
            "replay_after_seq": cursor_seq,
        },
        "occurred_at": chrono::Utc::now().to_rfc3339(),
    });
    if !send_text_before_expiry(
        &mut socket,
        connected.to_string(),
        auth.access_token_expires_at,
    )
    .await
    {
        return;
    }

    if should_replay
        && !replay_events_after(
            &mut socket,
            &state,
            &mut auth,
            &mut cursor_seq,
            client_ip_str.as_deref(),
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
                        if release_workspace_allows_path(current.role, "/events/ws")
                            && websocket_policy_allows(&state, current.role, client_ip_str.as_deref()).await =>
                    {
                        auth = current;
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
            Err(broadcast::error::RecvError::Lagged(_)) => {
                auth = match revalidate_auth_user(&state, &auth).await {
                    Ok(current)
                        if release_workspace_allows_path(current.role, "/events/ws")
                            && websocket_policy_allows(
                                &state,
                                current.role,
                                client_ip_str.as_deref(),
                            )
                            .await =>
                    {
                        current
                    }
                    _ => break,
                };
                if !replay_events_after(
                    &mut socket,
                    &state,
                    &mut auth,
                    &mut cursor_seq,
                    client_ip_str.as_deref(),
                )
                .await
                {
                    break;
                }
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => break,
        };

        if let Some(seq) = event.seq {
            if seq <= cursor_seq {
                continue;
            }
            cursor_seq = seq;
        }

        // Fast in-memory pre-filter BEFORE hitting PostgreSQL to revalidate
        // the user's session: avoids O(active_ws * events_per_sec) DB storms
        // on unrelated traffic while still revalidating right before any
        // event is authorized or sent (and every 15s on idle sockets).
        if !release_workspace_allows_realtime_event(auth.role, &event.event_type) {
            continue;
        }
        if (matches!(event.entity_type.as_str(), "notification" | "message_peer")
            || event.event_type == "announcement.dismissed")
            && !event.target_user_ids.contains(&auth.user_id)
        {
            continue;
        }
        if event.event_type == crate::realtime::LEAD_PORTAL_ACCESS_ENDED
            && (auth.role != Role::Patient || !event.target_user_ids.contains(&auth.user_id))
        {
            continue;
        }

        auth = match revalidate_auth_user(&state, &auth).await {
            Ok(current)
                if release_workspace_allows_path(current.role, "/events/ws")
                    && websocket_policy_allows(&state, current.role, client_ip_str.as_deref())
                        .await =>
            {
                current
            }
            _ => break,
        };

        match can_receive_event(&state, &auth, &event).await {
            Ok(true) => {
                if !send_event(&mut socket, &auth, &event).await {
                    break;
                }
            }
            Ok(false) => {}
            Err(response) => {
                tracing::warn!(
                    status = ?response.status(),
                    user_id = %auth.user_id,
                    event_id = %event.id,
                    event_type = %event.event_type,
                    "failed to evaluate realtime event visibility"
                );
            }
        }
    }
}

async fn replay_events_after(
    socket: &mut WebSocket,
    state: &AppState,
    auth: &mut AuthUser,
    cursor_seq: &mut i64,
    client_ip_str: Option<&str>,
) -> bool {
    let mut scanned = 0usize;

    loop {
        *auth = match revalidate_auth_user(state, auth).await {
            Ok(current)
                if release_workspace_allows_path(current.role, "/events/ws")
                    && websocket_policy_allows(state, current.role, client_ip_str).await =>
            {
                current
            }
            _ => {
                record_replay_events(scanned);
                return false;
            }
        };
        if scanned >= REPLAY_TOTAL_LIMIT {
            *cursor_seq = crate::realtime::latest_realtime_event_seq(state)
                .await
                .unwrap_or(*cursor_seq)
                .max(*cursor_seq);
            record_replay_events(scanned);
            return send_resync_required(socket, auth, Some(*cursor_seq)).await;
        }

        let remaining = REPLAY_TOTAL_LIMIT - scanned;
        let limit = REPLAY_BATCH_LIMIT.min(remaining as i64);
        let events =
            match crate::realtime::load_realtime_events_after(state, *cursor_seq, limit).await {
                Ok(events) => events,
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        user_id = %auth.user_id,
                        cursor_seq = *cursor_seq,
                        "failed to replay realtime events"
                    );
                    *cursor_seq = crate::realtime::latest_realtime_event_seq(state)
                        .await
                        .unwrap_or(*cursor_seq)
                        .max(*cursor_seq);
                    record_replay_events(scanned);
                    return send_resync_required(socket, auth, Some(*cursor_seq)).await;
                }
            };

        if events.is_empty() {
            record_replay_events(scanned);
            return true;
        }

        let batch_len = events.len();
        scanned += batch_len;

        for event in events {
            if let Some(seq) = event.seq {
                *cursor_seq = (*cursor_seq).max(seq);
            }

            match can_receive_event(state, auth, &event).await {
                Ok(true) => {
                    if !send_event(socket, auth, &event).await {
                        record_replay_events(scanned);
                        return false;
                    }
                }
                Ok(false) => {}
                Err(response) => {
                    tracing::warn!(
                        status = ?response.status(),
                        user_id = %auth.user_id,
                        event_id = %event.id,
                        event_type = %event.event_type,
                        "failed to evaluate replayed realtime event visibility"
                    );
                }
            }
        }

        if batch_len < limit as usize {
            record_replay_events(scanned);
            return true;
        }
    }
}

fn record_replay_events(scanned: usize) {
    metrics::histogram!(crate::business_metrics::CHAT_REALTIME_REPLAY_EVENTS)
        .record(scanned as f64);
}

fn project_event_for_role(
    event: &RealtimeEvent,
    role: Role,
) -> std::borrow::Cow<'_, RealtimeEvent> {
    if event.entity_type == "feedback"
        && crate::routes::feedback::feedback_role_redacts_clinical(role)
    {
        let mut cloned = event.clone();
        if let Some(map) = cloned.payload.as_object_mut() {
            map.remove("appointment_id");
            map.remove("provider_id");
            map.remove("doctor_id");
        }
        return std::borrow::Cow::Owned(cloned);
    }
    // A portal login reads an order event only in the portal's view (F-029),
    // also for a copy persisted before that view existed.
    if event.entity_type == "order" && role == Role::Patient {
        let mut cloned = event.clone();
        cloned.payload =
            crate::realtime::portal_order_event_payload(&event.event_type, &event.payload)
                .unwrap_or_else(|| serde_json::json!({}));
        return std::borrow::Cow::Owned(cloned);
    }
    std::borrow::Cow::Borrowed(event)
}

#[derive(Serialize)]
struct WireRealtimeEvent<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    seq: Option<i64>,
    id: Uuid,
    #[serde(rename = "type")]
    event_type: &'a str,
    entity_type: &'a str,
    entity_id: Uuid,
    patient_id: Option<Uuid>,
    actor_user_id: Option<Uuid>,
    payload: &'a serde_json::Value,
    occurred_at: &'a str,
}

fn build_wire_event<'a>(event: &'a RealtimeEvent, auth: &AuthUser) -> WireRealtimeEvent<'a> {
    // Strip internal routing metadata (`target_user_ids`, `role_names`) from
    // every WebSocket frame. For portal logins, also redact staff actor UUIDs
    // while keeping self-actor so multi-tab own-edit suppression still works.
    let actor_user_id = if auth.role == Role::Patient {
        event.actor_user_id.filter(|actor| *actor == auth.user_id)
    } else {
        event.actor_user_id
    };
    WireRealtimeEvent {
        seq: event.seq,
        id: event.id,
        event_type: &event.event_type,
        entity_type: &event.entity_type,
        entity_id: event.entity_id,
        patient_id: event.patient_id,
        actor_user_id,
        payload: &event.payload,
        occurred_at: &event.occurred_at,
    }
}

async fn send_event(socket: &mut WebSocket, auth: &AuthUser, event: &RealtimeEvent) -> bool {
    let projected = project_event_for_role(event, auth.role);
    let wire = build_wire_event(projected.as_ref(), auth);
    let Ok(payload) = serde_json::to_string(&wire) else {
        return true;
    };
    send_text_before_expiry(socket, payload, auth.access_token_expires_at).await
}

async fn send_text_before_expiry(
    socket: &mut WebSocket,
    payload: String,
    expires_at: chrono::DateTime<chrono::Utc>,
) -> bool {
    send_before_expiry(socket, WsMessage::Text(payload.into()), expires_at).await
}

async fn send_resync_required(
    socket: &mut WebSocket,
    auth: &AuthUser,
    cursor_seq: Option<i64>,
) -> bool {
    let resync = serde_json::json!({
        "type": "realtime.resync_required",
        "entity_type": "realtime",
        "entity_id": auth.user_id,
        "seq": cursor_seq,
        "payload": {
            "cursor_seq": cursor_seq,
        },
        "occurred_at": chrono::Utc::now().to_rfc3339(),
    });
    send_text_before_expiry(socket, resync.to_string(), auth.access_token_expires_at).await
}

#[allow(clippy::result_large_err)]
async fn can_receive_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    if !release_workspace_allows_realtime_event(auth.role, &event.event_type) {
        return Ok(false);
    }
    // The cabinet logins that just lost a request (deleted by the retention
    // sweep, or the parents' access ended at 18): only the logins named, and
    // without the access check below, which by now fails by design. It
    // carries the reason only, never a value; staff have their own events.
    if event.event_type == crate::realtime::LEAD_PORTAL_ACCESS_ENDED {
        return Ok(auth.role == Role::Patient && event.target_user_ids.contains(&auth.user_id));
    }
    // The lead cabinet: `lead.portal_updated` (metadata only: what changed,
    // never a value) reaches the lead's and the parents' logins it names
    // while the login still reaches the request, so a second parent's open
    // cabinet re-reads what the other one saved (owner decision 2026-10-23).
    // Every other lead event stays with staff.
    if auth.role == Role::Patient && event.entity_type == "lead" {
        if event.event_type != "lead.portal_updated"
            || !event.target_user_ids.contains(&auth.user_id)
        {
            return Ok(false);
        }
        let reachable =
            super::lead_portal_intake::accessible_leads(&state.db, auth.user_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, lead_id = %event.entity_id, "check realtime lead access");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
                })?;
        return Ok(reachable
            .iter()
            .any(|(lead_id, _)| *lead_id == event.entity_id));
    }

    // Live updates of the own orders need no tariff, like the HTTP reads
    // (owner decision 9, 2026-11-13): the portal allow-list below decides,
    // and it checks the event's patient against the login's own patients.

    // A portal login hears only what the portal itself shows: an allow-list,
    // so a staff event of the login's own patient (the staff copy of an order
    // event, a case, a task, a hidden invoice) never reaches it.
    if auth.role == Role::Patient {
        return can_receive_portal_event(state, auth, event).await;
    }

    // Patient-scoped persisted events must always be checked against current
    // access. A historical direct target or role target must not resurrect an
    // event after an assignment has been revoked.
    if !requires_current_entity_authorization(event) {
        if event.target_user_ids.contains(&auth.user_id) {
            return Ok(true);
        }

        let Some(role_name) = access::role_db_name(auth.role) else {
            return Ok(false);
        };
        if event.role_names.iter().any(|role| role == role_name) {
            return Ok(true);
        }
    }

    // A document event reaches only who may open the document (as
    // `GET /documents/{id}`): Billing, the concierge and the team lead hear
    // nothing about a paper closed to them. An interpreter sees only the
    // documents opened to him, not every document of a patient he is linked
    // to (owner decision 2026-09-28), so for him the document rule replaces
    // the patient link — both ways: a document shared to him reaches him
    // without a patient link. The other roles need the patient too.
    if event.entity_type == "document" && auth.role != Role::Ceo {
        if auth.role != Role::Interpreter {
            let Some(patient_id) = event.patient_id else {
                return Ok(false);
            };
            if !can_receive_patient_event(state, auth, patient_id).await? {
                return Ok(false);
            }
        }
        return crate::routes::documents::current_user_can_view_document(
            state,
            auth,
            event.entity_id,
        )
        .await;
    }
    if auth.role == Role::Interpreter
        && event.entity_type == "patient"
        && let Some(document_id) = payload_uuid(event, "document_id")
        && !crate::routes::documents::current_user_can_view_document(state, auth, document_id)
            .await?
    {
        return Ok(false);
    }

    match event.entity_type.as_str() {
        "patient" => {
            let patient_id = event.patient_id.unwrap_or(event.entity_id);
            can_receive_patient_event(state, auth, patient_id).await
        }
        "appointment" => can_receive_appointment_event(state, auth, event).await,
        "appointment_request" => {
            if let Some(patient_id) = event.patient_id {
                can_receive_patient_event(state, auth, patient_id).await
            } else {
                Ok(false)
            }
        }
        "concierge_service" => {
            if let Some(patient_id) = event.patient_id {
                can_receive_patient_event(state, auth, patient_id).await
            } else {
                can_receive_concierge_service_event(state, auth, event.entity_id).await
            }
        }
        "task" => can_receive_task_event(state, auth, event).await,
        // Checklist and reminder events belong to one appointment: they follow
        // the appointment row scope, not the patient scope.
        "appointment_checklist" | "reminder" if payload_appointment_id(event).is_some() => {
            let appointment_id = payload_appointment_id(event).unwrap_or_default();
            can_receive_appointment_row_event(state, auth, appointment_id).await
        }
        // An order checklist item is part of the order pipeline: closed to
        // the concierge's and the team lead's order projection and to roles
        // without `orders.view`, as `GET /orders/{id}/workflow-checklist`.
        "workflow_checklist_item" if is_order_checklist_event(event) => {
            if !crate::routes::orders::reads_full_orders(auth) {
                return Ok(false);
            }
            if let Some(patient_id) = event.patient_id {
                can_receive_patient_event(state, auth, patient_id).await
            } else {
                Ok(false)
            }
        }
        "feedback" => can_receive_feedback_event(state, auth, event).await,
        "privacy_request" => {
            if auth.role == Role::ItAdmin {
                return Ok(true);
            }
            if let Some(patient_id) = event.patient_id {
                can_receive_patient_event(state, auth, patient_id).await
            } else {
                Ok(false)
            }
        }
        "invoice" => {
            if let Some(patient_id) = event.patient_id {
                can_receive_patient_event(state, auth, patient_id).await
            } else {
                Ok(matches!(
                    auth.role,
                    Role::Ceo | Role::CeoAssistant | Role::Billing
                ))
            }
        }
        "document" | "workflow_checklist_item" | "appointment_checklist" | "reminder" => {
            if let Some(patient_id) = event.patient_id {
                can_receive_patient_event(state, auth, patient_id).await
            } else {
                Ok(false)
            }
        }
        "order" => can_receive_order_event(state, auth, event).await,
        "framework_contract" | "quote" => can_receive_contract_event(state, auth, event).await,
        "case" => can_receive_case_event(state, auth, event).await,
        "provider" => Ok(matches!(
            auth.role,
            Role::Ceo | Role::PatientManager | Role::Concierge | Role::Billing | Role::Sales
        )),
        "lead" => Ok(auth.role.can(Capability::LeadsView)),
        "user"
        | "system_setting"
        | "security"
        | "access_policy"
        | "custom_field"
        | "notification_channel"
        | "session"
        | "pending_login" => Ok(matches!(auth.role, Role::Ceo | Role::ItAdmin)),
        "announcement" => Ok(false),
        "message_peer" => Ok(false),
        "notification" => Ok(false),
        _ => Ok(false),
    }
}

fn is_order_checklist_event(event: &RealtimeEvent) -> bool {
    event
        .payload
        .get("scope_type")
        .and_then(|value| value.as_str())
        == Some("order")
}

fn payload_appointment_id(event: &RealtimeEvent) -> Option<Uuid> {
    payload_uuid(event, "appointment_id")
}

fn payload_uuid(event: &RealtimeEvent, key: &str) -> Option<Uuid> {
    event
        .payload
        .get(key)
        .and_then(|value| value.as_str())
        .and_then(|value| Uuid::parse_str(value).ok())
}

fn requires_current_entity_authorization(event: &RealtimeEvent) -> bool {
    matches!(
        event.entity_type.as_str(),
        "patient"
            | "lead"
            | "appointment"
            | "appointment_request"
            | "concierge_service"
            | "document"
            | "invoice"
            | "privacy_request"
            | "feedback"
            | "task"
            | "workflow_checklist_item"
            | "appointment_checklist"
            | "reminder"
            | "order"
            | "framework_contract"
            | "quote"
            | "case"
    )
}

/// How a portal (patient) login's right to an event is decided. An allow-list:
/// what is not named in [`portal_event_rule`] stays with staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PortalEventRule {
    Never,
    /// Sent to the login itself or to every patient login (no entity scope).
    Addressed,
    /// Of the login's own patient.
    OwnPatient,
    /// Names the login (the copy without the staff's notes) and is of its
    /// own patient.
    AddressedOwnPatient,
    /// A released appointment of the own patient.
    Appointment,
    /// A portal-visible recommendation of the own patient.
    Recommendation,
    /// A portal-visible service package of the own patient.
    ServicePackage,
    /// An invoice `/me/invoices` shows with its amounts.
    Invoice,
    /// A document `/me/documents` shows.
    Document,
}

fn portal_event_rule(event: &RealtimeEvent) -> PortalEventRule {
    if !requires_current_entity_authorization(event) {
        return PortalEventRule::Addressed;
    }
    let event_type = event.event_type.as_str();
    match event.entity_type.as_str() {
        // Of the patient events the portal shows recommendations and service
        // packages (when marked `portal_visible = true`), and `patient.updated`
        // carries no payload; clinical, assignment, balance and consent events
        // are the staff's.
        "patient" if event_type == "patient.updated" => PortalEventRule::OwnPatient,
        "patient" if event_type.starts_with("recommendation.") => PortalEventRule::Recommendation,
        "patient" if event_type.starts_with("service_package.") => PortalEventRule::ServicePackage,
        "appointment" => PortalEventRule::Appointment,
        "appointment_request" | "privacy_request" | "feedback" => PortalEventRule::OwnPatient,
        // The portal's service list; expenses, partner contacts, keys and
        // cost estimates stay with staff.
        "concierge_service"
            if matches!(
                event_type,
                "concierge_service.created"
                    | "concierge_service.updated"
                    | "concierge_service.cancelled"
                    | "concierge_service.deleted"
                    | "concierge_service.billing_ready"
            ) =>
        {
            PortalEventRule::OwnPatient
        }
        // Only the copy `publish_order_event` addresses to the patient's
        // logins, never the staff copy, and only of an order event the portal
        // has a view of (F-029): supplier invoices, costs and settlements stay
        // with staff.
        "order"
            if crate::realtime::portal_order_event_payload(
                event_type,
                &serde_json::Value::Null,
            )
            .is_some() =>
        {
            PortalEventRule::AddressedOwnPatient
        }
        "invoice" => PortalEventRule::Invoice,
        "document" => PortalEventRule::Document,
        // Cases, quotes, framework contracts, tasks, checklists and reminders
        // have no portal view.
        _ => PortalEventRule::Never,
    }
}

/// A document the portal no longer lists after the event: the login hears of
/// it when the document was shared to it before.
fn is_portal_document_withdrawal(event_type: &str) -> bool {
    matches!(event_type, "document.portal_revoked" | "document.deleted")
}

/// The login's own upload in the portal (a payment proof), which
/// `/me/documents` lists only once staff release it.
fn is_portal_document_upload(event_type: &str) -> bool {
    matches!(
        event_type,
        "document.uploaded" | "document.payment_proof_uploaded"
    )
}

async fn can_receive_portal_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    // A cabinet staff closed (owner decision 2026-11-30) hears only of the
    // patient's own privacy requests and feedback, of calls addressed to them
    // (the server addresses a closed cabinet only after
    // `cabinet_allows_direct_call`) and of announcements; the pages of kept
    // items show their state on the next load.
    if !matches!(
        event.entity_type.as_str(),
        "privacy_request" | "feedback" | "video_call"
    ) && !event.event_type.starts_with("announcement")
        && super::patient_portal_closure::gate_for_request(state, auth)
            .await?
            .is_closed()
    {
        return Ok(false);
    }
    let addressed = event.target_user_ids.contains(&auth.user_id);
    let own_patient = async {
        let patient_id = event
            .patient_id
            .or_else(|| (event.entity_type == "patient").then_some(event.entity_id));
        match patient_id {
            Some(patient_id) => can_receive_patient_event(state, auth, patient_id).await,
            None => Ok(false),
        }
    };
    match portal_event_rule(event) {
        PortalEventRule::Never => Ok(false),
        PortalEventRule::Addressed => {
            Ok(addressed || event.role_names.iter().any(|role| role == "patient"))
        }
        PortalEventRule::OwnPatient => own_patient.await,
        PortalEventRule::AddressedOwnPatient => {
            if !addressed {
                return Ok(false);
            }
            own_patient.await
        }
        PortalEventRule::Appointment => can_receive_appointment_event(state, auth, event).await,
        PortalEventRule::Recommendation => {
            let Some(patient_id) = super::me::resolve_linked_patient_id(state, auth).await? else {
                return Ok(false);
            };
            let event_patient_id = event
                .patient_id
                .or_else(|| (event.entity_type == "patient").then_some(event.entity_id));
            if event_patient_id != Some(patient_id) {
                return Ok(false);
            }
            if event.event_type == "recommendation.deleted" {
                return Ok(event
                    .payload
                    .get("portal_visible")
                    .and_then(|value| value.as_bool())
                    == Some(true));
            }
            let Some(recommendation_id) = payload_uuid(event, "recommendation_id") else {
                return Ok(false);
            };
            sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1
                       FROM patient_recommendations
                       WHERE id = $1
                         AND patient_id = $2
                         AND portal_visible = true
                   )"#,
            )
            .bind(recommendation_id)
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, recommendation_id = %recommendation_id, "check realtime portal recommendation visibility");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
            })
        }
        PortalEventRule::ServicePackage => {
            let Some(patient_id) = super::me::resolve_linked_patient_id(state, auth).await? else {
                return Ok(false);
            };
            let event_patient_id = event
                .patient_id
                .or_else(|| (event.entity_type == "patient").then_some(event.entity_id));
            if event_patient_id != Some(patient_id) {
                return Ok(false);
            }
            if let Some(psp_id) = payload_uuid(event, "patient_service_package_id") {
                sqlx::query_scalar::<_, bool>(
                    r#"SELECT EXISTS(
                           SELECT 1
                           FROM patient_service_packages
                           WHERE id = $1
                             AND patient_id = $2
                             AND portal_visible = true
                       )"#,
                )
                .bind(psp_id)
                .bind(patient_id)
                .fetch_one(&state.db)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, patient_service_package_id = %psp_id, "check realtime portal service package visibility");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
                })
            } else if let Some(order_id) = payload_uuid(event, "order_id") {
                let package_id = payload_uuid(event, "package_id");
                sqlx::query_scalar::<_, bool>(
                    r#"SELECT EXISTS(
                           SELECT 1
                           FROM patient_service_packages
                           WHERE order_id = $1
                             AND patient_id = $2
                             AND ($3::uuid IS NULL OR package_id = $3)
                             AND portal_visible = true
                       )"#,
                )
                .bind(order_id)
                .bind(patient_id)
                .bind(package_id)
                .fetch_one(&state.db)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, order_id = %order_id, "check realtime portal order service package visibility");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
                })
            } else {
                Ok(false)
            }
        }
        PortalEventRule::Invoice => {
            let Some(patient_id) = super::me::resolve_linked_patient_id(state, auth).await? else {
                return Ok(false);
            };
            // As `GET /me/invoices`; an invoice whose amounts are hidden from
            // the patient is not announced (its events carry amounts).
            sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1
                       FROM invoices
                       WHERE id = $1
                         AND patient_id = $2
                         AND released_at IS NOT NULL
                         AND portal_visible = true
                         AND hide_amounts_from_patient = false
                   )"#,
            )
            .bind(event.entity_id)
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, invoice_id = %event.entity_id, "check realtime portal invoice access");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
            })
        }
        PortalEventRule::Document => {
            let Some(patient_id) = super::me::resolve_linked_patient_id(state, auth).await? else {
                return Ok(false);
            };
            // As `GET /me/documents`: released, current and shared to the
            // login.
            sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
                r#"SELECT EXISTS(
                       SELECT 1
                       FROM documents d
                       WHERE d.id = $1
                         AND d.patient_id = $2
                         AND (
                             ($4 AND d.uploaded_by = $3 AND d.ursprung = 'patient_portal')
                             OR EXISTS (
                                 SELECT 1
                                 FROM document_shares ds
                                 WHERE ds.document_id = d.id
                                   AND ds.shared_with_user_id = $3
                                   AND ($5 OR (ds.revoked_at IS NULL
                                               AND d.visibility = 'patient_visible'
                                               AND {current}))
                             )
                         )
                   )"#,
                current = super::me::PORTAL_CURRENT_DOCUMENT_SQL
            )))
            .bind(event.entity_id)
            .bind(patient_id)
            .bind(auth.user_id)
            .bind(is_portal_document_upload(&event.event_type))
            .bind(is_portal_document_withdrawal(&event.event_type))
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, document_id = %event.entity_id, "check realtime portal document access");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
            })
        }
    }
}

async fn can_receive_patient_event(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    match auth.role {
        Role::Ceo => Ok(true),
        Role::Patient => crate::routes::me::resolve_linked_patient_id(state, auth)
            .await
            .map(|linked_patient_id| linked_patient_id == Some(patient_id)),
        // As the patient API: the role's baseline (assignment, a concierge's
        // open task) and the per-user access rules, an explicit deny included.
        Role::CeoAssistant
        | Role::Billing
        | Role::PatientManager
        | Role::TeamleadInterpreter
        | Role::Interpreter
        | Role::Concierge => {
            crate::routes::patients::has_patient_access(state, auth, patient_id).await
        }
        _ => Ok(false),
    }
}

async fn can_receive_feedback_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    let row = sqlx::query(
        r#"SELECT patient_id, interpreter_score, concierge_score
           FROM patient_feedback_forms
           WHERE id = $1"#,
    )
    .bind(event.entity_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, feedback_id = %event.entity_id, "check realtime feedback access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate event access",
        )
    })?;

    let Some(row) = row else {
        return Ok(false);
    };
    if !crate::routes::feedback::role_can_see_feedback_row(auth, &row) {
        return Ok(false);
    }
    let patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate event access",
        )
    })?;
    can_receive_patient_event(state, auth, patient_id).await
}

async fn can_receive_task_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    // As in the task lists: the CEO sees every task; the CEO assistant sees
    // every task unless explicitly denied on the patient; only the patient
    // manager and the interpreter team lead see the tasks of their patients.
    // Executors (concierge, interpreter), billing and sales hear only about
    // their own tasks (owner decision 2026-09-28), still honoring explicit
    // patient DENY rules. Recommendation-derived tasks stay restricted to
    // CEO, CEO Assistant, and Patient Manager.
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    if auth.role == Role::CeoAssistant {
        return match event.patient_id {
            Some(patient_id) => can_receive_patient_event(state, auth, patient_id).await,
            None => Ok(true),
        };
    }
    let may_see_recommendation_tasks = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    if !may_see_recommendation_tasks {
        let non_recommendation = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM tasks
                   WHERE id = $1
                     AND source_recommendation_id IS NULL
               )"#,
        )
        .bind(event.entity_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, task_id = %event.entity_id, "check realtime task clinical scope");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate event access",
            )
        })?;
        if !non_recommendation {
            return Ok(false);
        }
    }
    if let Some(patient_id) = event.patient_id
        && matches!(auth.role, Role::PatientManager | Role::TeamleadInterpreter)
    {
        return can_receive_patient_event(state, auth, patient_id).await;
    }

    // Reassignment clears `assigned_to` in the DB before broadcast; still let
    // the former assignee receive the event (subject to explicit patient DENY)
    // so their open Work Center board removes the reassigned task live.
    let was_previous_assignee = payload_uuid(event, "previous_assigned_to") == Some(auth.user_id);

    let is_teamlead = auth.role == Role::TeamleadInterpreter;
    let is_assigned = was_previous_assignee
        || sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM tasks t
                   LEFT JOIN users assigner ON assigner.id = t.assigned_by
                   WHERE t.id = $1
                     AND ($3 OR t.source_recommendation_id IS NULL)
                     AND (
                         t.assigned_to = $2
                         OR t.assigned_by = $2
                         OR ($4 AND assigner.role = 'interpreter')
                         OR EXISTS (
                             SELECT 1
                             FROM crm_projects p
                             WHERE p.id = t.project_id
                               AND p.archived_at IS NULL
                               AND (
                                   p.owner_id = $2
                                   OR p.created_by = $2
                                   OR EXISTS (
                                       SELECT 1
                                       FROM crm_project_members m
                                       WHERE m.project_id = p.id
                                         AND m.user_id = $2
                                   )
                               )
                         )
                     )
               )"#,
        )
        .bind(event.entity_id)
        .bind(auth.user_id)
        .bind(may_see_recommendation_tasks)
        .bind(is_teamlead)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, task_id = %event.entity_id, "check realtime task access");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate event access",
            )
        })?;
    if !is_assigned {
        return Ok(false);
    }
    if let Some(patient_id) = event.patient_id
        && auth.role.can(Capability::PatientsView)
    {
        return can_receive_patient_event(state, auth, patient_id).await;
    }
    Ok(true)
}

/// The part of the appointment-event decision that depends on the role alone:
/// `Some` decides, `None` leaves it to the appointment row scope. Billing holds
/// no `appointments.view` and cannot open an appointment, so it hears nothing
/// about one either: neither its reminders nor its checklist (which reach this
/// check through the `patients.view` event gate).
fn appointment_event_role_decision(role: Role) -> Option<bool> {
    match role {
        Role::Ceo => Some(true),
        Role::CeoAssistant
        | Role::Patient
        | Role::PatientManager
        | Role::TeamleadInterpreter
        | Role::Interpreter
        | Role::Concierge => None,
        _ => Some(false),
    }
}

async fn can_receive_appointment_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    if event.event_type == "appointment.deleted" {
        return can_receive_deleted_appointment_event(state, auth, event).await;
    }
    can_receive_appointment_row_event(state, auth, event.entity_id).await
}

async fn can_receive_deleted_appointment_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    if let Some(decision) = appointment_event_role_decision(auth.role) {
        return Ok(decision);
    }
    let Some(patient_id) = event.patient_id else {
        return Ok(false);
    };
    if auth.role == Role::Patient {
        let portal_released = event
            .payload
            .get("portal_released")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        if !portal_released {
            return Ok(false);
        }
        return can_receive_patient_event(state, auth, patient_id).await;
    }
    if crate::routes::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, false)
        .await?
    {
        return Ok(false);
    }
    let scope = access::AppointmentScope::for_role(auth.role);
    let interpreter_id = payload_uuid(event, "interpreter_id");
    let owner_user_id = payload_uuid(event, "owner_user_id");
    match scope.admits_directly(auth.user_id, interpreter_id, owner_user_id) {
        Some(allowed) => Ok(allowed),
        None => can_receive_patient_event(state, auth, patient_id).await,
    }
}

async fn can_receive_appointment_row_event(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if let Some(decision) = appointment_event_role_decision(auth.role) {
        return Ok(decision);
    }

    let row =
        sqlx::query("SELECT patient_id, interpreter_id, owner_user_id, (portal_released_at IS NOT NULL) AS portal_released FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, appointment_id = %appointment_id, "check realtime appointment access");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
            })?;

    let Some(row) = row else {
        return Ok(false);
    };

    let interpreter_id: Option<Uuid> = row.try_get("interpreter_id").unwrap_or_default();
    let owner_user_id: Option<Uuid> = row.try_get("owner_user_id").unwrap_or_default();
    let patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate event access",
        )
    })?;

    if auth.role == Role::Patient {
        // The portal hears nothing about a planned appointment that is not
        // released to the patient yet (owner decision 2026-11-02).
        let portal_released: bool = row.try_get("portal_released").unwrap_or(false);
        if !portal_released {
            return Ok(false);
        }
        return can_receive_patient_event(state, auth, patient_id).await;
    }

    if crate::routes::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, false)
        .await?
    {
        return Ok(false);
    }

    // Same row scope as the appointment API: an interpreter hears only about
    // the visits it runs or owns, not about the patient's other appointments.
    access::can_view_appointment_row(
        &state.db,
        access::AppointmentRow {
            role: auth.role,
            user_id: auth.user_id,
            appointment_id,
            patient_id,
            interpreter_id,
            owner_user_id,
        },
        access::AppointmentAccess::Read,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "check realtime appointment assignment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
    })
}

async fn can_receive_concierge_service_event(
    state: &AppState,
    auth: &AuthUser,
    service_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let row = sqlx::query(
        "SELECT patient_id, assigned_concierge_id FROM concierge_services WHERE id = $1",
    )
    .bind(service_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, service_id = %service_id, "check realtime concierge service access");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate event access")
    })?;

    let Some(row) = row else {
        return Ok(false);
    };

    let patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate event access",
        )
    })?;

    // Always evaluate patient access (including explicit DENY rules), even for
    // Billing or an assigned concierge.
    can_receive_patient_event(state, auth, patient_id).await
}

async fn can_receive_order_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    // The concierge and the interpreter team lead read only a projection of
    // an order (`GET /orders`); order events can carry commercial payloads
    // and are not delivered to them.
    if matches!(auth.role, Role::Concierge | Role::TeamleadInterpreter) {
        return Ok(false);
    }
    if matches!(auth.role, Role::Billing | Role::CeoAssistant) {
        return match event.patient_id {
            Some(patient_id) => can_receive_patient_event(state, auth, patient_id).await,
            None => Ok(true),
        };
    }
    // A portal login gets its own copy (`can_receive_portal_event`).
    if !access::requires_patient_assignment(auth.role) {
        return Ok(false);
    }

    let Some(patient_id) = event.patient_id else {
        return Ok(false);
    };

    can_receive_patient_event(state, auth, patient_id).await
}

async fn can_receive_contract_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    if matches!(auth.role, Role::CeoAssistant | Role::Billing) {
        return match event.patient_id {
            Some(patient_id) => can_receive_patient_event(state, auth, patient_id).await,
            None => Ok(true),
        };
    }
    // The portal has no contract or quote view: nothing for a portal login.
    if auth.role != Role::PatientManager {
        return Ok(false);
    }

    let Some(patient_id) = event.patient_id else {
        return Ok(false);
    };

    can_receive_patient_event(state, auth, patient_id).await
}

async fn can_receive_case_event(
    state: &AppState,
    auth: &AuthUser,
    event: &RealtimeEvent,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    // The portal has no case view: nothing for a portal login.
    if auth.role != Role::PatientManager {
        return Ok(false);
    }

    let row = sqlx::query("SELECT patient_id FROM cases WHERE id = $1")
        .bind(event.entity_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, case_id = %event.entity_id, "check realtime case access");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate event access",
            )
        })?;

    let Some(row) = row else {
        return Ok(false);
    };

    let patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate event access",
        )
    })?;

    // Always route through patient access so explicit DENY rules cannot be
    // bypassed by a stale `cases.manager_id`.
    can_receive_patient_event(state, auth, patient_id).await
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({"error": status.canonical_reason().unwrap_or("error"), "message": message})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::{
        PortalEventRule, appointment_event_role_decision, is_order_checklist_event,
        is_portal_document_upload, is_portal_document_withdrawal, portal_event_rule,
        project_event_for_role, requires_current_entity_authorization,
    };
    use crate::realtime::RealtimeEvent;
    use gmed_domain::access::capabilities::Capability;
    use gmed_domain::role::Role;
    use uuid::Uuid;

    #[test]
    fn appointment_events_never_reach_a_role_without_appointments_view() {
        for role in [
            Role::Ceo,
            Role::CeoAssistant,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Concierge,
            Role::Billing,
            Role::Sales,
            Role::ItAdmin,
        ] {
            if !role.can(Capability::AppointmentsView) {
                assert_eq!(
                    appointment_event_role_decision(role),
                    Some(false),
                    "{role:?}"
                );
            }
        }
        assert_eq!(appointment_event_role_decision(Role::Billing), Some(false));
        assert_eq!(appointment_event_role_decision(Role::Ceo), Some(true));
        assert_eq!(appointment_event_role_decision(Role::CeoAssistant), None);
        assert_eq!(appointment_event_role_decision(Role::Concierge), None);
        assert_eq!(appointment_event_role_decision(Role::Patient), None);
    }

    #[test]
    fn patient_scoped_replay_never_trusts_historical_targets() {
        let user_id = Uuid::new_v4();
        let mut event = RealtimeEvent::new("patient.updated", "patient", Uuid::new_v4());
        event.target_user_ids.push(user_id);

        assert!(requires_current_entity_authorization(&event));
    }

    #[test]
    fn order_checklist_events_are_told_apart_from_patient_checklist_events() {
        let item_id = Uuid::new_v4();
        let mut event = RealtimeEvent::new(
            "workflow_checklist_item.completed",
            "workflow_checklist_item",
            item_id,
        );
        event.payload = serde_json::json!({ "scope_type": "order" });
        assert!(is_order_checklist_event(&event));
        event.payload = serde_json::json!({ "scope_type": "patient" });
        assert!(!is_order_checklist_event(&event));
    }

    fn portal_rule(event_type: &str, entity_type: &str) -> PortalEventRule {
        portal_event_rule(&RealtimeEvent::new(event_type, entity_type, Uuid::new_v4()))
    }

    #[test]
    fn a_portal_login_never_gets_the_staff_copy_of_an_order_event() {
        // Being the patient is not enough: the event must name the login,
        // which only the copy without the staff's notes does.
        assert_eq!(
            portal_rule("order.phase_changed", "order"),
            PortalEventRule::AddressedOwnPatient
        );
        // Staff-only order events have no portal view at all (F-029).
        for event_type in [
            "order.debt_management_updated",
            "order.external_invoice_created",
            "order.external_invoice_allocation_created",
            "order.leistung_planned_cost_updated",
            "order.termination_settlement_settled",
        ] {
            assert_eq!(
                portal_rule(event_type, "order"),
                PortalEventRule::Never,
                "{event_type}"
            );
        }
    }

    #[test]
    fn a_portal_login_reads_an_order_event_only_in_the_portal_view() {
        let mut event = RealtimeEvent::new("order.status_changed", "order", Uuid::new_v4());
        event.payload = serde_json::json!({
            "from_status": "active",
            "status": "cancelled",
            "note": "intern",
            "accrued_gross": "4711.00",
        });
        assert_eq!(
            project_event_for_role(&event, Role::Patient).payload,
            serde_json::json!({ "from_status": "active", "status": "cancelled" })
        );
        assert_eq!(
            project_event_for_role(&event, Role::PatientManager).payload["accrued_gross"],
            "4711.00"
        );
    }

    #[test]
    fn staff_only_entities_never_reach_a_portal_login() {
        for (event_type, entity_type) in [
            ("case.updated", "case"),
            ("quote.status_changed", "quote"),
            ("framework_contract.updated", "framework_contract"),
            ("task.created", "task"),
            ("concierge_operational_item.updated", "task"),
            (
                "workflow_checklist_item.completed",
                "workflow_checklist_item",
            ),
            ("appointment_checklist.updated", "appointment_checklist"),
            ("reminder.created", "reminder"),
            ("patient.clinical_updated", "patient"),
            ("patient.assigned", "patient"),
            ("patient.balance_adjustment_created", "patient"),
            ("consent.revoked", "patient"),
            ("concierge_expense.submitted", "concierge_service"),
            (
                "concierge_service.partner_interaction_recorded",
                "concierge_service",
            ),
        ] {
            assert_eq!(
                portal_rule(event_type, entity_type),
                PortalEventRule::Never,
                "{event_type}"
            );
        }
    }

    #[test]
    fn the_portal_keeps_the_events_its_pages_listen_to() {
        for (event_type, entity_type, rule) in [
            ("patient.updated", "patient", PortalEventRule::OwnPatient),
            (
                "recommendation.created",
                "patient",
                PortalEventRule::Recommendation,
            ),
            (
                "service_package.assigned",
                "patient",
                PortalEventRule::ServicePackage,
            ),
            (
                "concierge_service.updated",
                "concierge_service",
                PortalEventRule::OwnPatient,
            ),
            (
                "appointment_request.reviewed",
                "appointment_request",
                PortalEventRule::OwnPatient,
            ),
            (
                "privacy_request.executed",
                "privacy_request",
                PortalEventRule::OwnPatient,
            ),
            ("feedback.reviewed", "feedback", PortalEventRule::OwnPatient),
            (
                "appointment.updated",
                "appointment",
                PortalEventRule::Appointment,
            ),
            (
                "invoice.status_changed",
                "invoice",
                PortalEventRule::Invoice,
            ),
            (
                "document.portal_released",
                "document",
                PortalEventRule::Document,
            ),
            (
                "notification.created",
                "notification",
                PortalEventRule::Addressed,
            ),
            (
                "announcement.published",
                "announcement",
                PortalEventRule::Addressed,
            ),
        ] {
            assert_eq!(portal_rule(event_type, entity_type), rule, "{event_type}");
        }
    }

    #[test]
    fn portal_document_events_are_told_apart() {
        assert!(is_portal_document_withdrawal("document.portal_revoked"));
        assert!(is_portal_document_withdrawal("document.deleted"));
        assert!(!is_portal_document_withdrawal("document.updated"));
        assert!(is_portal_document_upload("document.payment_proof_uploaded"));
        assert!(!is_portal_document_upload("document.updated"));
    }

    #[test]
    fn operational_task_replay_requires_current_task_authorization() {
        let event =
            RealtimeEvent::new("concierge_operational_item.updated", "task", Uuid::new_v4());

        assert!(requires_current_entity_authorization(&event));
    }

    #[test]
    fn lead_events_require_current_entity_authorization() {
        let event = RealtimeEvent::new("lead.updated", "lead", Uuid::new_v4());
        assert!(requires_current_entity_authorization(&event));
    }
}
