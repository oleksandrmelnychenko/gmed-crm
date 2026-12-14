//! `/api/v1/video-calls`: direct calls and conferences of up to six people
//! (`group`). Only staff start or end a call; every token is issued only
//! after the access rule was checked again ([`access::participant_may_stay`]).
//! A person who is not a participant gets the same 404 as for an unknown
//! call. The room name never leaves the server except inside the token.

use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

use super::VideoService;
use super::access::{self, counts_as_staff};
use super::lifecycle::{
    self, CALL_COLUMNS, CallRow, EndReason, LeaveOutcome, call_from_row, close_call_in_tx,
    lock_call,
};
use super::notify;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::routes::messages;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/video-calls", post(create_call))
        .route("/video-calls/active", get(active_calls))
        .route("/video-calls/{call_id}", get(get_call))
        .route("/video-calls/{call_id}/join", post(join_call))
        .route("/video-calls/{call_id}/leave", post(leave_call))
        .route("/video-calls/{call_id}/decline", post(decline_call))
        .route("/video-calls/{call_id}/end", post(end_call))
}

/// One participant as the browser shows it; name and role come from
/// `users`, never from LiveKit.
#[derive(Debug, Clone, Serialize)]
pub struct ParticipantView {
    pub user_id: Uuid,
    pub name: String,
    pub role: String,
    pub is_staff: bool,
    /// `invited` | `present` | `declined` | `left`.
    pub state: &'static str,
}

/// A call as the browser reads it.
#[derive(Debug, Clone, Serialize)]
pub struct CallView {
    pub id: Uuid,
    pub kind: String,
    /// `ringing` | `active` | `ended`.
    pub state: &'static str,
    pub end_reason: Option<&'static str>,
    pub created_at: DateTime<Utc>,
    pub staff_joined_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub patient_id: Option<Uuid>,
    pub initiator_user_id: Option<Uuid>,
    pub participants: Vec<ParticipantView>,
    /// Whether the viewer may end the call for everyone.
    pub can_end: bool,
}

/// `POST /video-calls` body: `user_ids` (new) or `peer_user_id` (the chat
/// button of plan 1, read as a list of one). Ids are read as text so an
/// unreadable one gets `video_call_invalid_invitees`, not a bare rejection.
#[derive(Debug, Deserialize)]
struct CreateCall {
    #[serde(default)]
    user_ids: Option<Vec<String>>,
    #[serde(default)]
    peer_user_id: Option<String>,
    #[serde(default)]
    patient_id: Option<Uuid>,
}

const INVALID_INVITEES: &str = "video_call_invalid_invitees";

/// The people a create request invites, checked for shape only: not empty,
/// not the caller, no one twice, at most [`access::MAX_INVITEES`]. The old
/// body (`peer_user_id`) is a list of one; both bodies at once are refused.
/// The error is the answer's code.
pub fn invitees_of(
    user_ids: &[Uuid],
    peer_user_id: Option<Uuid>,
    caller: Uuid,
) -> Result<Vec<Uuid>, &'static str> {
    let invitees = match (user_ids, peer_user_id) {
        ([], Some(peer)) => vec![peer],
        (list, None) => list.to_vec(),
        (_, Some(_)) => return Err(INVALID_INVITEES),
    };
    let mut seen = HashSet::with_capacity(invitees.len());
    if invitees.is_empty() || invitees.iter().any(|id| *id == caller || !seen.insert(*id)) {
        return Err(INVALID_INVITEES);
    }
    if invitees.len() > access::MAX_INVITEES {
        return Err("video_call_too_many_people");
    }
    Ok(invitees)
}

fn failed(error: sqlx::Error, step: &'static str) -> Response {
    tracing::error!(%error, step, "video call");
    coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
}

fn not_found() -> Response {
    coded(StatusCode::NOT_FOUND, "not_found", "Video call not found")
}

fn not_allowed() -> Response {
    coded(
        StatusCode::FORBIDDEN,
        "video_call_not_allowed",
        "You cannot call this person",
    )
}

fn call_ended() -> Response {
    coded(
        StatusCode::CONFLICT,
        "video_call_ended",
        "The video call has ended",
    )
}

#[allow(clippy::result_large_err)]
fn configured(state: &AppState) -> Result<Arc<VideoService>, Response> {
    state.video.clone().ok_or_else(|| {
        coded(
            StatusCode::SERVICE_UNAVAILABLE,
            "video_not_configured",
            "Video calls are not configured",
        )
    })
}

/// Staff need `video_calls.use`; a portal login takes part in the calls it
/// was invited to.
#[allow(clippy::result_large_err)]
fn ensure_role_may_take_part(auth: &AuthUser) -> Result<(), Response> {
    if counts_as_staff(auth.role) {
        auth.require_capability(Capability::VideoCallsUse)?;
    }
    Ok(())
}

/// `video_call.updated` after a committed change, independent of the request
/// (a dropped request does not lose it).
pub(super) fn spawn_changed(state: &AppState, call_id: Uuid) {
    let state = state.clone();
    tokio::spawn(async move { notify::changed(&state, call_id).await });
}

/// The call, if `auth` takes part in it; otherwise the 404 of an unknown call.
async fn participant_call(
    state: &AppState,
    auth: &AuthUser,
    call_id: Uuid,
) -> Result<CallRow, Response> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls c
         WHERE c.id = $1
           AND EXISTS (
               SELECT 1 FROM video_call_participants p
               WHERE p.call_id = c.id AND p.user_id = $2
           )"
    )))
    .bind(call_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "load video call"))?;
    row.as_ref().map(call_from_row).ok_or_else(not_found)
}

/// The view of `call` for the person `viewer_id` with `viewer_role`.
pub async fn call_view<'e, E>(
    executor: E,
    call: &CallRow,
    viewer_id: Uuid,
    viewer_role: Role,
) -> Result<CallView, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query(
        r#"SELECT p.user_id, u.name, u.role, p.declined_at IS NOT NULL AS declined,
                  EXISTS (SELECT 1 FROM video_call_presence pr
                          WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id
                            AND pr.left_at IS NULL) AS present,
                  EXISTS (SELECT 1 FROM video_call_presence pr
                          WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id) AS entered
           FROM video_call_participants p
           JOIN users u ON u.id = p.user_id
           WHERE p.call_id = $1
           ORDER BY p.invited_at, p.user_id"#,
    )
    .bind(call.id)
    .fetch_all(executor)
    .await?;

    let mut entered_count = 0;
    let mut viewer_takes_part = false;
    let participants = rows
        .iter()
        .map(|row| {
            let user_id: Uuid = row.get("user_id");
            let role: String = row.get("role");
            let present: bool = row.get("present");
            let entered: bool = row.get("entered");
            let declined: bool = row.get("declined");
            if entered {
                entered_count += 1;
            }
            viewer_takes_part |= user_id == viewer_id;
            ParticipantView {
                user_id,
                name: row.get("name"),
                is_staff: Role::parse(&role).is_some_and(counts_as_staff),
                role,
                state: if present {
                    "present"
                } else if entered {
                    "left"
                } else if declined {
                    "declined"
                } else {
                    "invited"
                },
            }
        })
        .collect();

    // Answered once stays answered: a reconnect gap does not ring again.
    let state = if !call.is_open() {
        "ended"
    } else if entered_count >= 2 {
        "active"
    } else {
        "ringing"
    };
    Ok(CallView {
        id: call.id,
        kind: call.kind.clone(),
        state,
        end_reason: call.end_reason.map(EndReason::as_str),
        created_at: call.created_at,
        staff_joined_at: call.staff_joined_at,
        ended_at: call.ended_at,
        patient_id: call.patient_id,
        initiator_user_id: call.created_by,
        participants,
        can_end: call.is_open() && viewer_takes_part && counts_as_staff(viewer_role),
    })
}

async fn view_for(state: &AppState, call: &CallRow, auth: &AuthUser) -> Result<CallView, Response> {
    call_view(&state.db, call, auth.user_id, auth.role)
        .await
        .map_err(|error| failed(error, "load video call view"))
}

fn invalid(code: &'static str) -> Response {
    let message = match code {
        "video_call_too_many_people" => "A call has at most six people",
        "video_call_one_patient_only" => "A call has at most one patient login",
        _ => "Choose up to five other people, each once",
    };
    coded(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// 403 for a create request with people who may not take part: nothing was
/// created, and `refused_user_ids` lists each of them in request order.
fn invitees_not_allowed(refused: &[Uuid]) -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({
            "error": "Forbidden",
            "code": "video_call_invitees_not_allowed",
            "message": "You cannot call these people",
            "refused_user_ids": refused,
        })),
    )
        .into_response()
}

/// The invitee list and requested patient of a create body, or the answer
/// refusing its shape.
#[allow(clippy::result_large_err)]
fn read_invitees(
    body: Result<Json<CreateCall>, JsonRejection>,
    caller: Uuid,
) -> Result<(Vec<Uuid>, Option<Uuid>), Response> {
    let Ok(Json(body)) = body else {
        return Err(invalid(INVALID_INVITEES));
    };
    let parse = |raw: &str| Uuid::parse_str(raw).map_err(|_| invalid(INVALID_INVITEES));
    let user_ids = body
        .user_ids
        .unwrap_or_default()
        .iter()
        .map(|raw| parse(raw.as_str()))
        .collect::<Result<Vec<_>, _>>()?;
    let peer_user_id = body.peer_user_id.as_deref().map(parse).transpose()?;
    let invitees = invitees_of(&user_ids, peer_user_id, caller).map_err(invalid)?;
    Ok((invitees, body.patient_id))
}

/// Checks every invitee of a create request against the access rule
/// ([`access::person_may_take_part`]); on success the call's patient,
/// resolved by the caller's chat rule towards the portal invitee. Answers in
/// the order of the spec addendum: two portal logins (422), the chat's own
/// 422 `patient_context_required` / 423 for the portal invitee, then one 403
/// listing every refused person (unknown or inactive ids included).
async fn check_invitees(
    state: &AppState,
    auth: &AuthUser,
    invitees: &[Uuid],
    requested_patient: Option<Uuid>,
) -> Result<Option<Uuid>, Response> {
    let mut roles = Vec::with_capacity(invitees.len());
    for id in invitees {
        roles.push(
            messages::load_active_peer(state, *id)
                .await?
                .map(|(_, role)| role),
        );
    }
    let portals: Vec<Uuid> = invitees
        .iter()
        .zip(&roles)
        .filter(|(_, role)| **role == Some(Role::Patient))
        .map(|(id, _)| *id)
        .collect();
    if portals.len() > 1 {
        return Err(invalid("video_call_one_patient_only"));
    }
    let portal = portals.first().copied();

    let mut refused = Vec::new();
    let mut patient_id = None;
    if let Some(portal) = portal {
        // The chat's own rule of the caller; its answers about the patient
        // (422 `patient_context_required`, 423 restricted record) pass
        // through, a refusal of the person lists the portal login.
        match messages::ensure_message_peer_write_access(state, auth, portal, requested_patient)
            .await
        {
            Ok(Some(resolved)) => {
                if access::cabinet_allows_direct_call(state, resolved, auth.user_id).await? {
                    patient_id = Some(resolved);
                } else {
                    refused.push(portal);
                }
            }
            Ok(None) => refused.push(portal),
            Err(response)
                if matches!(
                    response.status(),
                    StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
                ) =>
            {
                refused.push(portal);
            }
            Err(response) => return Err(response),
        }
    }

    let mut staff = vec![auth.user_id];
    staff.extend(
        invitees
            .iter()
            .zip(&roles)
            .filter(|(_, role)| role.is_some_and(counts_as_staff))
            .map(|(id, _)| *id),
    );
    let parties = access::CallParties {
        patient_id,
        portal_user_id: portal,
        initiator: Some(auth.user_id),
        staff,
    };
    for (id, role) in invitees.iter().zip(&roles) {
        if refused.contains(id) {
            continue;
        }
        let allowed = match role {
            Some(role) => {
                access::person_may_take_part(state, &parties, *id, *role, Some(auth.user_id))
                    .await?
            }
            // Unknown or inactive.
            None => false,
        };
        if !allowed {
            refused.push(*id);
        }
    }
    if !refused.is_empty() {
        refused.sort_by_key(|id| invitees.iter().position(|invitee| invitee == id));
        return Err(invitees_not_allowed(&refused));
    }
    Ok(patient_id)
}

/// `POST /video-calls`: a staff member calls one to five people. One
/// invitee makes a `direct` call, and the open direct call of the same two
/// people about the same patient is returned (200) instead of a second one;
/// several make a new `group` call every time. A request with one person
/// who may not take part creates nothing.
async fn create_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Result<Json<CreateCall>, JsonRejection>,
) -> Result<Response, Response> {
    configured(&state)?;
    auth.require_capability(Capability::VideoCallsUse)?;
    let (invitees, requested_patient) = read_invitees(body, auth.user_id)?;
    let patient_id = check_invitees(&state, &auth, &invitees, requested_patient).await?;
    let peer = match invitees.as_slice() {
        [peer] => Some(*peer),
        _ => None,
    };

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin video call"))?;
    if let Some(peer) = peer
        && let Some(row) = open_direct_call(&mut tx, auth.user_id, peer, patient_id).await?
    {
        tx.commit()
            .await
            .map_err(|error| failed(error, "commit video call lookup"))?;
        let call = call_from_row(&row);
        let view = view_for(&state, &call, &auth).await?;
        return Ok((StatusCode::OK, Json(view)).into_response());
    }

    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO video_calls (room_name, kind, patient_id, created_by)
         VALUES ($1, $2, $3, $4)
         RETURNING {CALL_COLUMNS}"
    )))
    .bind(lifecycle::new_room_name())
    .bind(if peer.is_some() { "direct" } else { "group" })
    .bind(patient_id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "create video call"))?;
    let call = call_from_row(&row);
    let mut people = vec![auth.user_id];
    people.extend(&invitees);
    sqlx::query(
        r#"INSERT INTO video_call_participants (call_id, user_id, invited_by)
           SELECT $1, person, $2 FROM UNNEST($3::uuid[]) AS person"#,
    )
    .bind(call.id)
    .bind(auth.user_id)
    .bind(&people)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "invite video call participants"))?;
    let mut context = json!({
        "call_id": call.id,
        "invitee_user_ids": invitees,
        "patient_id": patient_id,
    });
    if let Some(peer) = peer {
        // For readers of plan 1's audit rows.
        context["peer_user_id"] = json!(peer);
    }
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_created",
            Some(auth.user_id),
            "video_call",
            Some(call.id),
            context,
        ),
    )
    .await
    .map_err(|error| failed(error, "audit video call created"))?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit video call"))?;

    let view = view_for(&state, &call, &auth).await?;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

/// The open direct call of `caller` and `peer` about `patient_id`, under a
/// transaction lock on the pair, so a double click still makes one call.
async fn open_direct_call(
    tx: &mut sqlx::PgConnection,
    caller: Uuid,
    peer: Uuid,
    patient_id: Option<Uuid>,
) -> Result<Option<sqlx::postgres::PgRow>, Response> {
    let (low, high) = if caller < peer {
        (caller, peer)
    } else {
        (peer, caller)
    };
    let lock_key = format!(
        "video_call:{low}:{high}:{}",
        patient_id.map(|id| id.to_string()).unwrap_or_default()
    );
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "lock video call pair"))?;

    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls c
         WHERE c.kind = 'direct'
           AND c.ended_at IS NULL
           AND c.patient_id IS NOT DISTINCT FROM $3
           AND EXISTS (SELECT 1 FROM video_call_participants p
                       WHERE p.call_id = c.id AND p.user_id = $1)
           AND EXISTS (SELECT 1 FROM video_call_participants p
                       WHERE p.call_id = c.id AND p.user_id = $2)
         ORDER BY c.created_at DESC
         LIMIT 1"
    )))
    .bind(caller)
    .bind(peer)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| failed(error, "find open video call"))
}

/// `GET /video-calls/active`: the open calls I take part in. A portal login
/// sees a call only once a staff member has joined it.
async fn active_calls(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls c
         WHERE c.ended_at IS NULL
           AND ($2 OR c.staff_joined_at IS NOT NULL)
           AND EXISTS (SELECT 1 FROM video_call_participants p
                       WHERE p.call_id = c.id AND p.user_id = $1)
         ORDER BY c.created_at DESC, c.id"
    )))
    .bind(auth.user_id)
    .bind(counts_as_staff(auth.role))
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load active video calls"))?;
    let mut calls = Vec::with_capacity(rows.len());
    for row in &rows {
        calls.push(view_for(&state, &call_from_row(row), &auth).await?);
    }
    Ok(Json(json!({ "calls": calls })).into_response())
}

/// `GET /video-calls/{id}`.
async fn get_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    let call = participant_call(&state, &auth, call_id).await?;
    ensure_role_may_take_part(&auth)?;
    Ok(Json(view_for(&state, &call, &auth).await?).into_response())
}

/// `POST /video-calls/{id}/join`: the 2-minute token of this person for this
/// call, issued only after the access rule passed again.
async fn join_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    let video = configured(&state)?;
    let call = participant_call(&state, &auth, call_id).await?;
    ensure_role_may_take_part(&auth)?;
    if !call.is_open() {
        return Err(call_ended());
    }
    if !access::participant_may_stay(&state, &call, auth.user_id, auth.role).await? {
        return Err(not_allowed());
    }
    let is_staff = counts_as_staff(auth.role);
    if !is_staff && call.staff_joined_at.is_none() {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_waiting_for_staff",
            "Waiting for a GMED staff member",
        ));
    }
    let present_others: i64 = sqlx::query_scalar(
        r#"SELECT count(DISTINCT user_id) FROM video_call_presence
           WHERE call_id = $1 AND user_id <> $2 AND left_at IS NULL"#,
    )
    .bind(call.id)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "count video call presence"))?;
    if !access::room_has_space(usize::try_from(present_others).unwrap_or(usize::MAX)) {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_full",
            "The video call is full",
        ));
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin video call join"))?;
    let locked = lock_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "lock video call"))?;
    let Some(call) = locked.filter(CallRow::is_open) else {
        return Err(call_ended());
    };
    // The first staff join is what rings the others.
    let rings = is_staff
        && sqlx::query(
            "UPDATE video_calls SET staff_joined_at = now()
             WHERE id = $1 AND staff_joined_at IS NULL",
        )
        .bind(call.id)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "record first staff join"))?
        .rows_affected()
            > 0;
    sqlx::query(
        "UPDATE video_call_participants SET declined_at = NULL
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call.id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "clear video call decline"))?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_joined",
            Some(auth.user_id),
            "video_call",
            Some(call.id),
            json!({ "call_id": call.id }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit video call joined"))?;
    let call = lifecycle::load_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "reload video call"))?
        .ok_or_else(not_found)?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit video call join"))?;
    // Detached: a client that drops the request must not lose the ring, which
    // would never come again once `staff_joined_at` is set.
    let notices_state = state.clone();
    let (call_id, joiner) = (call.id, auth.user_id);
    tokio::spawn(async move {
        if rings {
            notify::ring(&notices_state, call_id, joiner).await;
        }
        notify::changed(&notices_state, call_id).await;
    });

    let token = video.join_token(&call.room_name, auth.user_id, Utc::now());
    let view = view_for(&state, &call, &auth).await?;
    Ok(Json(json!({ "token": token, "call": view })).into_response())
}

/// `POST /video-calls/{id}/leave`: closes my connections; a direct call that
/// nobody is in any more closes at once. Leaving an ended call is a no-op.
async fn leave_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    let call = participant_call(&state, &auth, call_id).await?;
    ensure_role_may_take_part(&auth)?;
    if call.is_open() {
        let outcome = lifecycle::record_leave(&state, call.id, auth.user_id, None, Utc::now())
            .await
            .map_err(|error| failed(error, "leave video call"))?;
        // A close has told everybody already (`after_close`).
        if outcome == LeaveOutcome::StillOpen {
            spawn_changed(&state, call.id);
        }
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /video-calls/{id}/decline`: an invitee who was never in the call
/// says no; in a direct call that closes it as `declined`. Declining an
/// ended call is a no-op.
async fn decline_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    let call = participant_call(&state, &auth, call_id).await?;
    ensure_role_may_take_part(&auth)?;
    if !call.is_open() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let not_declinable = || {
        coded(
            StatusCode::CONFLICT,
            "video_call_not_declinable",
            "Only an invited person who is not in the call can decline it",
        )
    };
    if call.created_by == Some(auth.user_id) {
        return Err(not_declinable());
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin video call decline"))?;
    let locked = lock_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "lock video call"))?;
    let Some(call) = locked.filter(CallRow::is_open) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    // Anyone who was ever in the call (an open or a closed presence row)
    // cannot close it as `declined`: leaving is not a «no».
    let was_in: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_presence
                        WHERE call_id = $1 AND user_id = $2)",
    )
    .bind(call.id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "check video call presence"))?;
    if was_in {
        return Err(not_declinable());
    }
    sqlx::query(
        "UPDATE video_call_participants SET declined_at = now()
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call.id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "record video call decline"))?;
    // One audit row per request: in a direct call the decline is the close
    // (`video_call_ended`, reason `declined`, the decliner as actor).
    let closed = if call.is_direct() {
        close_call_in_tx(&mut tx, call.id, EndReason::Declined, Some(auth.user_id))
            .await
            .map_err(|error| failed(error, "close declined video call"))?
    } else {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "video_call_declined",
                Some(auth.user_id),
                "video_call",
                Some(call.id),
                json!({ "call_id": call.id }),
            ),
        )
        .await
        .map_err(|error| failed(error, "audit video call declined"))?;
        None
    };
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit video call decline"))?;
    match closed {
        Some(closed) => lifecycle::after_close(&state, &closed).await,
        None => spawn_changed(&state, call.id),
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /video-calls/{id}/end`: a staff participant ends the call for
/// everyone. Ending an ended call is a no-op.
async fn end_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    let call = participant_call(&state, &auth, call_id).await?;
    if !counts_as_staff(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only GMED staff can end a video call",
        ));
    }
    ensure_role_may_take_part(&auth)?;
    lifecycle::close_call(&state, call.id, EndReason::EndedByStaff, Some(auth.user_id))
        .await
        .map_err(|error| failed(error, "end video call"))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invitee_lists_are_validated() {
        let caller = Uuid::new_v4();
        let people: Vec<Uuid> = (0..6).map(|_| Uuid::new_v4()).collect();
        let (a, b) = (people[0], people[1]);

        // One or several invitees, in the order given.
        assert_eq!(invitees_of(&[a], None, caller), Ok(vec![a]));
        assert_eq!(invitees_of(&[b, a], None, caller), Ok(vec![b, a]));
        assert_eq!(
            invitees_of(&people[..access::MAX_INVITEES], None, caller),
            Ok(people[..5].to_vec())
        );
        // The old body is a list of one.
        assert_eq!(invitees_of(&[], Some(a), caller), Ok(vec![a]));

        for (list, peer) in [
            (vec![], None),
            (vec![caller], None),
            (vec![], Some(caller)),
            (vec![a, a], None),
            (vec![a, b, a], None),
            (vec![a], Some(b)),
            (vec![a], Some(a)),
        ] {
            assert_eq!(
                invitees_of(&list, peer, caller),
                Err("video_call_invalid_invitees"),
                "{list:?} {peer:?}"
            );
        }
        assert_eq!(
            invitees_of(&people, None, caller),
            Err("video_call_too_many_people")
        );
        // A broken list is refused as broken before it is counted.
        let mut long_with_caller = people.clone();
        long_with_caller.push(caller);
        assert_eq!(
            invitees_of(&long_with_caller, None, caller),
            Err("video_call_invalid_invitees")
        );
    }
}
