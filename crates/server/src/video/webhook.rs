//! `POST /api/v1/public/livekit/webhook`: what LiveKit reports about the
//! media rooms (who connected, who left, which room finished).
//!
//! No sign-in: the signature over the raw body ([`super::VideoService::
//! verify_webhook`]) is the only credential and is checked before anything
//! is parsed. Only a failed signature is refused (401); a body that cannot
//! be read, a room that belongs to no open call, a person who is not a
//! participant or an event GMED does not use is answered 200 and changes
//! nothing. A leave never closes a call: when a person reconnects, LiveKit
//! may report the leave of the old connection after the join of the new one.
//! Neither the body, the header nor the room name is logged.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    Extension, Router,
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::calls::spawn_changed;
use super::lifecycle::{self, LeaveOutcome};
use super::reconcile::REMOVAL_REASON;
use super::{VideoService, access};
use crate::mail::coded;
use crate::rate_limit;
use crate::state::AppState;
use gmed_domain::role::Role;

const MAX_BODY_BYTES: usize = 64 * 1024;

fn webhook_source_is_internal(headers: &HeaderMap, peer: Option<SocketAddr>) -> bool {
    // LiveKit calls backend directly on the internal network without proxy headers.
    // Reject non-internal peer sockets AND any public client IP forwarded via
    // X-Forwarded-For / X-Real-IP regardless of TRUST_FORWARDED_HEADERS.
    if let Some(addr) = peer
        && !rate_limit::is_proxy_internal_ip(addr.ip())
    {
        return false;
    }
    if let Some(forwarded) = rate_limit::extract_forwarded_client_ip(headers)
        && !rate_limit::is_proxy_internal_ip(forwarded)
    {
        return false;
    }
    true
}

pub fn public_router() -> Router<AppState> {
    Router::new()
        .route("/public/livekit/webhook", post(receive))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// The fields GMED reads (LiveKit sends camelCase JSON). No `Debug`: the
/// room name must not reach a log.
#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    id: Option<String>,
    event: String,
    #[serde(default)]
    room: Option<EventRoom>,
    #[serde(default)]
    participant: Option<EventParticipant>,
    #[serde(default, rename = "createdAt")]
    created_at: Option<Value>,
}

#[derive(Deserialize)]
struct EventRoom {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct EventParticipant {
    #[serde(default)]
    sid: Option<String>,
    #[serde(default)]
    identity: Option<String>,
}

async fn receive(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    body: Bytes,
) -> Response {
    if !webhook_source_is_internal(&headers, peer.map(|Extension(addr)| addr.0)) {
        tracing::warn!("refused LiveKit webhook from non-internal client IP");
        return coded(StatusCode::NOT_FOUND, "not_found", "API route not found");
    }
    let Some(video) = state.video.clone() else {
        return coded(
            StatusCode::SERVICE_UNAVAILABLE,
            "video_not_configured",
            "Video calls are not configured",
        );
    };
    let now = Utc::now();
    let authorization = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if let Err(error) = video.verify_webhook(authorization, &body, now) {
        tracing::warn!(%error, "refused a LiveKit webhook");
        return coded(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Invalid webhook signature",
        );
    }
    let Ok(event) = serde_json::from_slice::<Event>(&body) else {
        return StatusCode::OK.into_response();
    };
    let mut remembered = None;
    if let Some(event_id) = event.id.clone() {
        if !video.remember_webhook_event(&event_id, now) {
            return StatusCode::OK.into_response();
        }
        remembered = Some(RememberedEvent {
            video: video.clone(),
            event_id,
            handled: false,
        });
    }
    match handle(&state, &video, event).await {
        Ok(()) => {
            if let Some(remembered) = remembered.as_mut() {
                remembered.handled = true;
            }
            StatusCode::OK.into_response()
        }
        Err(error) => {
            tracing::error!(%error, "handle a LiveKit webhook");
            coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
        }
    }
}

/// An event counts as seen only once it was handled: after a failure, or when
/// LiveKit gave up waiting and the request was dropped, its retry must run.
struct RememberedEvent {
    video: Arc<VideoService>,
    event_id: String,
    handled: bool,
}

impl Drop for RememberedEvent {
    fn drop(&mut self) {
        if !self.handled {
            self.video.forget_webhook_event(&self.event_id);
        }
    }
}

async fn handle(state: &AppState, video: &VideoService, event: Event) -> Result<(), sqlx::Error> {
    let Some(room) = event
        .room
        .and_then(|room| room.name)
        .filter(|name| !name.is_empty())
    else {
        return Ok(());
    };
    let Some(call_id) = open_call_of_room(state, &room).await? else {
        return Ok(());
    };
    let at = event_time(event.created_at.as_ref()).unwrap_or_else(Utc::now);
    match event.event.as_str() {
        "participant_joined" => {
            let Some((user_id, session_id)) = connection(event.participant) else {
                return Ok(());
            };
            // Nothing is written for somebody who is not a participant.
            if lifecycle::record_join(state, call_id, user_id, &session_id, at).await? {
                remove_if_refused(state, video, call_id, user_id).await?;
                spawn_changed(state, call_id);
            }
        }
        "participant_left" | "participant_connection_aborted" => {
            let Some((user_id, session_id)) = connection(event.participant) else {
                return Ok(());
            };
            if !is_participant(state, call_id, user_id).await? {
                return Ok(());
            }
            let outcome =
                lifecycle::record_leave(state, call_id, user_id, Some(&session_id), at).await?;
            if outcome == LeaveOutcome::StillOpen {
                spawn_changed(state, call_id);
            }
        }
        "room_finished" => {
            lifecycle::close_finished_call(state, call_id, Utc::now()).await?;
        }
        _ => {}
    }
    Ok(())
}

/// A browser that lost its connection comes back with LiveKit's own token,
/// without a new `/join`. Whoever may no longer take part (a patient was added
/// meanwhile, an access was revoked) is disconnected at once instead of at the
/// next reconcile tick. What fails here is left to that tick.
async fn remove_if_refused(
    state: &AppState,
    video: &VideoService,
    call_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(call) = lifecycle::load_call(&mut conn, call_id).await? else {
        return Ok(());
    };
    let role: Option<String> = sqlx::query_scalar("SELECT role FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
    drop(conn);
    let may_stay = match role.as_deref().and_then(Role::parse) {
        Some(role) => access::participant_may_stay(state, &call, user_id, role).await,
        None => Ok(false),
    };
    match may_stay {
        Ok(true) => {}
        Ok(false) => match video.remove_participant(&call.room_name, user_id).await {
            Ok(()) => {
                lifecycle::record_removal(state, call_id, user_id, REMOVAL_REASON, Utc::now())
                    .await?;
            }
            Err(error) => {
                tracing::warn!(%call_id, %error, "disconnect a refused video call participant");
            }
        },
        Err(_) => {
            tracing::warn!(%call_id, "video call access check failed after a join");
        }
    }
    Ok(())
}

/// The open call that owns `room`.
async fn open_call_of_room(state: &AppState, room: &str) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM video_calls WHERE room_name = $1 AND ended_at IS NULL")
        .bind(room)
        .fetch_optional(&state.db)
        .await
}

async fn is_participant(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_participants
                        WHERE call_id = $1 AND user_id = $2)",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_one(&state.db)
    .await
}

/// The GMED user and LiveKit's participant `sid` of a participant event;
/// `None` unless the identity is a user id and the `sid` is present.
fn connection(participant: Option<EventParticipant>) -> Option<(Uuid, String)> {
    let participant = participant?;
    let user_id = Uuid::parse_str(participant.identity.as_deref()?).ok()?;
    let session_id = participant.sid.filter(|sid| !sid.is_empty())?;
    Some((user_id, session_id))
}

/// `createdAt`: unix seconds, sent as a string (a number is read too).
fn event_time(value: Option<&Value>) -> Option<DateTime<Utc>> {
    let seconds = match value? {
        Value::String(text) => text.parse::<i64>().ok()?,
        Value::Number(number) => number.as_i64()?,
        _ => return None,
    };
    DateTime::from_timestamp(seconds, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_event_time_is_read_from_unix_seconds() {
        let expected = DateTime::from_timestamp(1_797_181_316, 0);
        assert_eq!(event_time(Some(&json!("1797181316"))), expected);
        assert_eq!(event_time(Some(&json!(1_797_181_316))), expected);
        assert_eq!(event_time(Some(&json!("soon"))), None);
        assert_eq!(event_time(Some(&json!({}))), None);
        assert_eq!(event_time(None), None);
    }

    #[test]
    fn a_connection_needs_a_user_id_and_a_sid() {
        let user = Uuid::new_v4();
        let participant = |identity: &str, sid: Option<&str>| EventParticipant {
            identity: Some(identity.to_string()),
            sid: sid.map(str::to_string),
        };
        assert_eq!(
            connection(Some(participant(&user.to_string(), Some("PA_one")))),
            Some((user, "PA_one".to_string()))
        );
        assert_eq!(
            connection(Some(participant(&user.to_string(), Some("")))),
            None
        );
        assert_eq!(connection(Some(participant(&user.to_string(), None))), None);
        assert_eq!(
            connection(Some(participant("someone", Some("PA_one")))),
            None
        );
        assert_eq!(connection(None), None);
    }
}
