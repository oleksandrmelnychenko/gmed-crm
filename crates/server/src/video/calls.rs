//! `/api/v1/video-calls`: direct calls and conferences of up to six people
//! (`group`). Only staff start or end a call; every token is issued only
//! after the access rule was checked again ([`access::caller_may_stay`]).
//! A person who is not a participant gets the same 404 as for an unknown
//! call. The room name never leaves the server except inside the token.

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use uuid::Uuid;

use super::VideoService;
use super::access::{self, counts_as_staff};
use super::lifecycle::{
    self, CALL_COLUMNS, CallRow, EndReason, LeaveOutcome, call_from_row, close_call_in_tx,
    lock_call,
};
use super::notify;
use super::recordings;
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
        .route(
            "/video-calls/appointments/{appointment_id}",
            post(open_appointment_call),
        )
        .route("/video-calls/active", get(active_calls))
        .route("/video-calls/recent", get(recent_calls))
        .route("/video-calls/callable", get(callable_people))
        .route("/video-calls/{call_id}", get(get_call))
        .route("/video-calls/{call_id}/join", post(join_call))
        .route("/video-calls/{call_id}/participants", post(add_participant))
        .route(
            "/video-calls/{call_id}/participants/{user_id}/ring",
            post(ring_again),
        )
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
    /// `invited` | `present` | `declined` | `left` | `busy`.
    pub state: &'static str,
    /// Who invited this person: the initiator, or whoever added them to the
    /// running call (the initiator's own row names the initiator).
    pub invited_by: Option<Uuid>,
    /// When this person was last invited: with the create, by «Добавить
    /// участника» or by «Позвонить ещё раз». The browser's ring window and
    /// «Вызов…» count from it (or from the first staff join, if later).
    pub invited_at: DateTime<Utc>,
    /// Explicit § 201 StGB recording consent for the current recording request:
    /// `granted` | `declined` | `null`.
    pub recording_consent: Option<&'static str>,
}

/// Active recording consent request state on an open call.
#[derive(Debug, Clone, Serialize)]
pub struct RecordingStateView {
    pub requested_by: Option<Uuid>,
    pub requested_at: Option<DateTime<Utc>>,
    pub all_present_consented: bool,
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
    pub appointment_id: Option<Uuid>,
    pub patient_id: Option<Uuid>,
    pub lead_id: Option<Uuid>,
    pub initiator_user_id: Option<Uuid>,
    pub participants: Vec<ParticipantView>,
    /// Whether the viewer may end the call for everyone.
    pub can_end: bool,
    pub recording: RecordingStateView,
}

/// `POST /video-calls` body: `user_ids` (new), `peer_user_id` (the chat
/// button of plan 1, read as a list of one), or `lead_id` (plan 4 lead video
/// call). Ids are read as text so an unreadable one gets
/// `video_call_invalid_invitees`, not a bare rejection.
#[derive(Debug, Deserialize)]
struct CreateCall {
    #[serde(default)]
    user_ids: Option<Vec<String>>,
    #[serde(default)]
    peer_user_id: Option<String>,
    #[serde(default)]
    patient_id: Option<Uuid>,
    #[serde(default)]
    lead_id: Option<Uuid>,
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
        r#"SELECT p.user_id, p.invited_by, p.invited_at, u.name, u.role,
                  p.declined_at IS NOT NULL AS declined, p.return_invited, p.busy,
                  p.recording_consent,
                  c.recording_requested_by,
                  c.recording_requested_at,
                  EXISTS (SELECT 1 FROM video_call_presence pr
                          WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id
                            AND pr.left_at IS NULL) AS present,
                  EXISTS (SELECT 1 FROM video_call_presence pr
                          WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id) AS entered
           FROM video_call_participants p
           JOIN video_calls c ON c.id = p.call_id
           JOIN users u ON u.id = p.user_id
           WHERE p.call_id = $1
           ORDER BY p.invited_at, p.user_id"#,
    )
    .bind(call.id)
    .fetch_all(executor)
    .await?;

    let mut entered_count = 0;
    let mut viewer_takes_part = false;
    let mut recording_requested_by: Option<Uuid> = None;
    let mut recording_requested_at: Option<DateTime<Utc>> = None;
    let mut present_count = 0usize;
    let mut present_consented = 0usize;
    let participants = rows
        .iter()
        .map(|row| {
            let user_id: Uuid = row.get("user_id");
            let role: String = row.get("role");
            let present: bool = row.get("present");
            let entered: bool = row.get("entered");
            let declined: bool = row.get("declined");
            if recording_requested_by.is_none() {
                recording_requested_by = row.get("recording_requested_by");
                recording_requested_at = row.get("recording_requested_at");
            }
            let raw_consent: Option<String> = row.get("recording_consent");
            let recording_consent = match raw_consent.as_deref() {
                Some("granted") => Some("granted"),
                Some("declined") => Some("declined"),
                _ => None,
            };
            if present {
                present_count += 1;
                if recording_consent == Some("granted") {
                    present_consented += 1;
                }
            }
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
                } else if row.get::<bool, _>("busy") {
                    "busy"
                } else if declined {
                    "declined"
                } else if entered && !row.get::<bool, _>("return_invited") {
                    "left"
                } else {
                    "invited"
                },
                invited_by: row.get("invited_by"),
                invited_at: row.get("invited_at"),
                recording_consent,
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
    let all_present_consented = call.is_open()
        && recording_requested_by.is_some()
        && present_count > 0
        && present_count == present_consented;
    Ok(CallView {
        id: call.id,
        kind: call.kind.clone(),
        state,
        end_reason: call.end_reason.map(EndReason::as_str),
        created_at: call.created_at,
        staff_joined_at: call.staff_joined_at,
        ended_at: call.ended_at,
        appointment_id: call.appointment_id,
        patient_id: call.patient_id,
        lead_id: call.lead_id,
        initiator_user_id: call.created_by,
        participants,
        can_end: call.is_open() && viewer_takes_part && counts_as_staff(viewer_role),
        recording: RecordingStateView {
            requested_by: recording_requested_by,
            requested_at: recording_requested_at,
            all_present_consented,
        },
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

/// Parses optional `user_ids` / `peer_user_id` fields without requiring them
/// to be non-empty (used for lead calls where omitting both invites all active
/// portal logins of the lead).
#[allow(clippy::result_large_err)]
fn parse_optional_invitees(
    raw_user_ids: Option<&[String]>,
    raw_peer_user_id: Option<&str>,
    caller: Uuid,
) -> Result<Option<Vec<Uuid>>, Response> {
    let parse = |raw: &str| Uuid::parse_str(raw).map_err(|_| invalid(INVALID_INVITEES));
    let user_ids = raw_user_ids
        .unwrap_or_default()
        .iter()
        .map(|raw| parse(raw.as_str()))
        .collect::<Result<Vec<_>, _>>()?;
    let peer_user_id = raw_peer_user_id.map(parse).transpose()?;
    if user_ids.is_empty() && peer_user_id.is_none() {
        return Ok(None);
    }
    let invitees = invitees_of(&user_ids, peer_user_id, caller).map_err(invalid)?;
    Ok(Some(invitees))
}

/// The invitee list and requested patient of a non-lead create body, or the
/// answer refusing its shape.
#[allow(clippy::result_large_err)]
fn read_non_lead_invitees(
    body: CreateCall,
    caller: Uuid,
) -> Result<(Vec<Uuid>, Option<Uuid>), Response> {
    let invitees = parse_optional_invitees(
        body.user_ids.as_deref(),
        body.peer_user_id.as_deref(),
        caller,
    )?
    .ok_or_else(|| invalid(INVALID_INVITEES))?;
    Ok((invitees, body.patient_id))
}

/// What the chat rule of the caller (`auth`) says about calling the portal
/// login `portal`.
enum PortalCheck {
    /// The caller may call this login about this patient.
    Callable(Uuid),
    /// The chat answered about the patient, not the person (422
    /// `patient_context_required`, 423 restricted record): the login is one
    /// the caller may know, and the answer passes through unchanged.
    AboutThePatient(Response),
    /// Not the caller's to call (the chat's 403 or 404, no patient, or the
    /// closed cabinet keeps no chat with the caller): listed as refused,
    /// exactly like an unknown id, so nothing tells the caller it is a portal
    /// login.
    Refused,
}

/// [`PortalCheck`] of `portal` for the caller; only a server failure is an
/// error.
async fn check_portal(
    state: &AppState,
    auth: &AuthUser,
    portal: Uuid,
    requested_patient: Option<Uuid>,
) -> Result<PortalCheck, Response> {
    match messages::ensure_message_peer_write_access(state, auth, portal, requested_patient).await {
        Ok(Some(resolved)) => {
            if access::cabinet_allows_direct_call(state, resolved, auth.user_id).await? {
                Ok(PortalCheck::Callable(resolved))
            } else {
                Ok(PortalCheck::Refused)
            }
        }
        Ok(None) => Ok(PortalCheck::Refused),
        Err(response)
            if matches!(
                response.status(),
                StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
            ) =>
        {
            Ok(PortalCheck::Refused)
        }
        Err(response) if response.status().is_server_error() => Err(response),
        Err(response) => Ok(PortalCheck::AboutThePatient(response)),
    }
}

/// Checks every invitee of a create request against the access rule
/// ([`access::person_may_take_part`]); on success the call's patient,
/// resolved by the caller's chat rule towards the portal invitee. Each
/// portal login is first checked by the caller's chat rule, and a login the
/// caller may not call is refused like an unknown id; then, in the order of
/// the spec addendum: two or more portal logins the caller may call (422),
/// the chat's own 422 `patient_context_required` / 423 for the portal
/// invitee, then one 403 listing every refused person (unknown or inactive
/// ids included).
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
    let mut refused = Vec::new();
    let mut callable_portals = Vec::new();
    for (id, role) in invitees.iter().zip(&roles) {
        if *role != Some(Role::Patient) {
            continue;
        }
        match check_portal(state, auth, *id, requested_patient).await? {
            PortalCheck::Refused => refused.push(*id),
            check => callable_portals.push((*id, check)),
        }
    }
    if callable_portals.len() > 1 {
        return Err(invalid("video_call_one_patient_only"));
    }

    let mut portal = None;
    let mut patient_id = None;
    if let Some((id, check)) = callable_portals.pop() {
        portal = Some(id);
        match check {
            PortalCheck::Callable(resolved) => patient_id = Some(resolved),
            PortalCheck::AboutThePatient(response) => return Err(response),
            PortalCheck::Refused => refused.push(id),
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
        appointment_id: None,
        patient_id,
        lead_id: None,
        portal_user_id: portal,
        portal_users: portal.into_iter().collect(),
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

/// `POST /video-calls`: a staff member calls one to five people, or starts a
/// lead video call (`lead_id`). One invitee makes a `direct` call, and the
/// open direct call of the same two people about the same patient/lead is
/// returned (200) instead of a second one; several make a new `group` call
/// every time. A request with one person who may not take part creates nothing.
async fn create_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Result<Json<CreateCall>, JsonRejection>,
) -> Result<Response, Response> {
    configured(&state)?;
    auth.require_capability(Capability::VideoCallsUse)?;
    let Ok(Json(body)) = body else {
        return Err(invalid(INVALID_INVITEES));
    };
    let (invitees, patient_id, lead_id) = if let Some(lead_id) = body.lead_id {
        let invitees = resolve_lead_call_invitees(&state, &auth, lead_id, &body).await?;
        (invitees, None, Some(lead_id))
    } else {
        let (invitees, requested_patient) = read_non_lead_invitees(body, auth.user_id)?;
        let patient_id = check_invitees(&state, &auth, &invitees, requested_patient).await?;
        (invitees, patient_id, None)
    };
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
        && let Some(row) =
            open_direct_call(&mut tx, auth.user_id, peer, patient_id, lead_id).await?
    {
        tx.commit()
            .await
            .map_err(|error| failed(error, "commit video call lookup"))?;
        let call = call_from_row(&row);
        let view = view_for(&state, &call, &auth).await?;
        return Ok((StatusCode::OK, Json(view)).into_response());
    }

    const MAX_OPEN_CALLS_PER_USER: i64 = 10;
    let open_by_caller: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM video_calls
         WHERE created_by = $1 AND ended_at IS NULL",
    )
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "count open video calls for creator"))?;
    if open_by_caller >= MAX_OPEN_CALLS_PER_USER {
        return Err(coded(
            StatusCode::TOO_MANY_REQUESTS,
            "video_call_too_many_open_calls",
            "Too many open video calls at once",
        ));
    }

    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO video_calls (room_name, kind, patient_id, lead_id, created_by)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING {CALL_COLUMNS}"
    )))
    .bind(lifecycle::new_room_name())
    .bind(if peer.is_some() { "direct" } else { "group" })
    .bind(patient_id)
    .bind(lead_id)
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
        "lead_id": lead_id,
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

/// Validates a lead video call creation request (`lead_id` set) and resolves
/// its invitees: active portal logins of `lead_id` (all of them when omitted)
/// plus optional active staff with `LeadsView` + `VideoCallsUse`.
async fn resolve_lead_call_invitees(
    state: &AppState,
    auth: &AuthUser,
    lead_id: Uuid,
    body: &CreateCall,
) -> Result<Vec<Uuid>, Response> {
    auth.require_capability(Capability::LeadsEdit)?;
    if body.patient_id.is_some() {
        return Err(invalid(INVALID_INVITEES));
    }
    let explicit_invitees = parse_optional_invitees(
        body.user_ids.as_deref(),
        body.peer_user_id.as_deref(),
        auth.user_id,
    )?;
    let lead_exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM leads WHERE id = $1)")
        .bind(lead_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| failed(error, "check lead exists for video call"))?;
    if !lead_exists {
        return Err(coded(StatusCode::NOT_FOUND, "not_found", "Lead not found"));
    }
    let targets = crate::routes::lead_portal_intake::active_lead_portal_targets(&state.db, lead_id)
        .await
        .map_err(|error| failed(error, "load active lead portal targets"))?;
    if targets.is_empty() {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "video_call_lead_no_portal_access",
            "This lead has no active cabinet login to call",
        ));
    }
    let lead_portal_ids: HashSet<Uuid> = targets.iter().map(|target| target.user_id).collect();
    let Some(requested) = explicit_invitees else {
        let mut seen = HashSet::new();
        let invitees: Vec<Uuid> = targets
            .into_iter()
            .map(|target| target.user_id)
            .filter(|id| *id != auth.user_id && seen.insert(*id))
            .take(access::MAX_INVITEES)
            .collect();
        if invitees.is_empty() {
            return Err(coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "video_call_lead_no_portal_access",
                "This lead has no active cabinet login to call",
            ));
        }
        return Ok(invitees);
    };

    let mut refused = Vec::new();
    for &id in &requested {
        let allowed = match messages::load_active_peer(state, id).await? {
            Some((_, Role::Patient)) => lead_portal_ids.contains(&id),
            Some((_, role)) => {
                access::staff_role_may_take_part(role, Role::can) && role.can(Capability::LeadsView)
            }
            None => false,
        };
        if !allowed {
            refused.push(id);
        }
    }
    if !refused.is_empty() {
        return Err(invitees_not_allowed(&refused));
    }
    Ok(requested)
}

fn appointment_not_found() -> Response {
    coded(StatusCode::NOT_FOUND, "not_found", "Appointment not found")
}

/// Whether `user_id` is an active staff member who may take part in the call of
/// `appt`.
async fn staff_may_take_appointment(
    state: &AppState,
    appt: &access::OnlineAppointment,
    user_id: Uuid,
) -> Result<bool, Response> {
    match messages::load_active_peer(state, user_id).await? {
        Some((_, role)) if counts_as_staff(role) => {
            access::person_may_take_part_in_appointment_active(state, appt, user_id, role).await
        }
        _ => Ok(false),
    }
}

/// Who is told that the patient waits when neither the owner nor the
/// interpreter can be: the person who made the appointment, otherwise the
/// patient's assigned managers, at most `places` of them. Appointments booked
/// as a series have no owner.
async fn stand_in_staff(
    state: &AppState,
    appt: &access::OnlineAppointment,
    places: usize,
) -> Result<Vec<Uuid>, Response> {
    if let Some(author) = appt.created_by
        && staff_may_take_appointment(state, appt, author).await?
    {
        return Ok(vec![author]);
    }
    let managers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT pa.user_id FROM patient_assignments pa
         JOIN users u ON u.id = pa.user_id
         WHERE pa.patient_id = $1 AND pa.revoked_at IS NULL
           AND u.is_active AND u.role = $2
         ORDER BY pa.assigned_at, pa.user_id",
    )
    .bind(appt.patient_id)
    .bind(Role::PatientManager.as_str())
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load the managers of a waiting patient"))?;
    let mut allowed = Vec::new();
    for manager in managers {
        if allowed.len() < places && staff_may_take_appointment(state, appt, manager).await? {
            allowed.push(manager);
        }
    }
    Ok(allowed)
}

/// Invites the staff who are told about a waiting patient into the call that is
/// already open (the owner may have changed since), as far as there is room.
/// The people of `targets` who are in the call's list afterwards.
async fn invite_waiting_staff(
    tx: &mut sqlx::PgConnection,
    call: &CallRow,
    appointment_id: Uuid,
    actor: Uuid,
    targets: &[Uuid],
) -> Result<Vec<Uuid>, Response> {
    let added: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO video_call_participants (call_id, user_id, invited_by)
         SELECT $1, person.id, $2
         FROM unnest($3::uuid[]) WITH ORDINALITY AS person(id, position)
         WHERE NOT EXISTS (SELECT 1 FROM video_call_participants
                           WHERE call_id = $1 AND user_id = person.id)
         ORDER BY person.position
         LIMIT GREATEST(0, $4 - (SELECT count(*) FROM video_call_participants
                                 WHERE call_id = $1 AND declined_at IS NULL))
         ON CONFLICT (call_id, user_id) DO NOTHING
         RETURNING user_id",
    )
    .bind(call.id)
    .bind(actor)
    .bind(targets)
    .bind(access::MAX_PEOPLE_PER_CALL as i64)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| failed(error, "invite staff to a waiting patient"))?;
    for user_id in &added {
        audit::write_in_transaction(
            &mut *tx,
            &audit::domain_event(
                "video_call_participant_added",
                Some(actor),
                "video_call",
                Some(call.id),
                json!({
                    "call_id": call.id,
                    "user_id": user_id,
                    "patient_id": call.patient_id,
                    "appointment_id": appointment_id,
                }),
            ),
        )
        .await
        .map_err(|error| failed(error, "audit staff invited to a waiting patient"))?;
    }
    sqlx::query_scalar(
        "SELECT user_id FROM video_call_participants
         WHERE call_id = $1 AND user_id = ANY($2) AND declined_at IS NULL",
    )
    .bind(call.id)
    .bind(targets)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| failed(error, "load staff told about a waiting patient"))
}

/// `POST /video-calls/appointments/{appointment_id}`: gets or creates the one
/// open online-appointment video call for `appointment_id` (accessible to both
/// eligible staff and eligible portal logins inside the Berlin `[-15m, +60m]`
/// join window). When a patient opens the call before staff joins, a one-time
/// `video_call_patient_waiting` bell notification is sent to the appointment's
/// owner and non-declined interpreter, or, when neither may take part, to
/// whoever stands in for them ([`stand_in_staff`]).
async fn open_appointment_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(appointment_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let Some(appt) = access::load_online_appointment(&state.db, appointment_id)
        .await
        .map_err(|error| failed(error, "load online appointment"))?
    else {
        return Err(appointment_not_found());
    };
    if !access::person_may_take_part_in_appointment(&state, &appt, auth.user_id, auth.role).await? {
        return Err(appointment_not_found());
    }
    if !appt.is_callable_online() {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "appointment_not_online",
            "This appointment is not an active online appointment",
        ));
    }
    if !appt.is_within_join_window(Utc::now()) {
        return Err(coded(
            StatusCode::CONFLICT,
            "appointment_outside_window",
            "This online appointment is outside its joinable time window",
        ));
    }

    let mut staff_targets = Vec::new();
    for candidate in [appt.owner_user_id, appt.non_declined_interpreter_id()]
        .into_iter()
        .flatten()
    {
        if !staff_targets.contains(&candidate)
            && staff_may_take_appointment(&state, &appt, candidate).await?
        {
            staff_targets.push(candidate);
        }
    }
    let portal_targets = if appt.portal_released_at.is_some() {
        access::eligible_appointment_portal_users(&state.db, appt.patient_id)
            .await
            .map_err(|error| failed(error, "load eligible appointment portal users"))?
    } else {
        Vec::new()
    };

    if staff_targets.is_empty() && !counts_as_staff(auth.role) {
        let others = portal_targets
            .iter()
            .filter(|id| **id != auth.user_id)
            .count();
        let places = access::MAX_INVITEES.saturating_sub(others).max(1);
        staff_targets = stand_in_staff(&state, &appt, places).await?;
    }

    let mut initial_participants = Vec::with_capacity(access::MAX_PEOPLE_PER_CALL);
    let mut seen = HashSet::new();
    for user_id in std::iter::once(auth.user_id)
        .chain(staff_targets.iter().copied())
        .chain(portal_targets.iter().copied())
    {
        if seen.insert(user_id) {
            initial_participants.push(user_id);
            if initial_participants.len() >= access::MAX_PEOPLE_PER_CALL {
                break;
            }
        }
    }
    let waiting_targets: Vec<Uuid> = staff_targets
        .into_iter()
        .filter(|id| *id != auth.user_id)
        .collect();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin appointment video call"))?;
    let lock_key = format!("video_call:appointment:{appointment_id}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "lock appointment video call"))?;

    let existing = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls
         WHERE appointment_id = $1 AND ended_at IS NULL
         ORDER BY created_at DESC
         LIMIT 1
         FOR UPDATE"
    )))
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| failed(error, "find open appointment video call"))?;

    if let Some(row) = existing {
        let call = call_from_row(&row);
        let already_participant: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM video_call_participants
                            WHERE call_id = $1 AND user_id = $2)",
        )
        .bind(call.id)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| failed(error, "check appointment call participant"))?;
        let mut added_self = false;
        if !already_participant {
            let taken: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM video_call_participants
                 WHERE call_id = $1 AND declined_at IS NULL",
            )
            .bind(call.id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| failed(error, "count appointment call participants"))?;
            if usize::try_from(taken).unwrap_or(usize::MAX) >= access::MAX_PEOPLE_PER_CALL {
                return Err(coded(
                    StatusCode::CONFLICT,
                    "video_call_full",
                    "The video call is full",
                ));
            }
            sqlx::query(
                "INSERT INTO video_call_participants (call_id, user_id, invited_by)
                 VALUES ($1, $2, $2)
                 ON CONFLICT (call_id, user_id) DO NOTHING",
            )
            .bind(call.id)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| failed(error, "add caller to appointment video call"))?;
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "video_call_participant_added",
                    Some(auth.user_id),
                    "video_call",
                    Some(call.id),
                    json!({
                        "call_id": call.id,
                        "user_id": auth.user_id,
                        "patient_id": call.patient_id,
                        "appointment_id": appointment_id,
                    }),
                ),
            )
            .await
            .map_err(|error| failed(error, "audit appointment video call participant added"))?;
            added_self = true;
        }
        let patient_waits = !counts_as_staff(auth.role) && call.staff_joined_at.is_none();
        let waiting_targets = if patient_waits {
            invite_waiting_staff(
                &mut tx,
                &call,
                appointment_id,
                auth.user_id,
                &waiting_targets,
            )
            .await?
        } else {
            Vec::new()
        };
        tx.commit()
            .await
            .map_err(|error| failed(error, "commit appointment video call lookup"))?;
        if added_self {
            spawn_changed(&state, call.id);
        }
        if !waiting_targets.is_empty() {
            notify::notify_patient_waiting(
                &state,
                &call,
                appointment_id,
                &waiting_targets,
                appt.patient_name.as_deref(),
            )
            .await;
        }
        let view = view_for(&state, &call, &auth).await?;
        return Ok((StatusCode::OK, Json(view)).into_response());
    }

    const MAX_OPEN_CALLS_PER_USER: i64 = 10;
    let open_by_caller: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM video_calls
         WHERE created_by = $1 AND ended_at IS NULL",
    )
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "count open video calls for creator"))?;
    if open_by_caller >= MAX_OPEN_CALLS_PER_USER {
        return Err(coded(
            StatusCode::TOO_MANY_REQUESTS,
            "video_call_too_many_open_calls",
            "Too many open video calls at once",
        ));
    }

    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO video_calls (room_name, kind, appointment_id, patient_id, created_by)
         VALUES ($1, 'appointment', $2, $3, $4)
         RETURNING {CALL_COLUMNS}"
    )))
    .bind(lifecycle::new_room_name())
    .bind(appointment_id)
    .bind(appt.patient_id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "create appointment video call"))?;
    let call = call_from_row(&row);
    sqlx::query(
        r#"INSERT INTO video_call_participants (call_id, user_id, invited_by)
           SELECT $1, person, $2 FROM UNNEST($3::uuid[]) AS person
           ON CONFLICT (call_id, user_id) DO NOTHING"#,
    )
    .bind(call.id)
    .bind(auth.user_id)
    .bind(&initial_participants)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "invite appointment video call participants"))?;
    let invitees_without_caller: Vec<Uuid> = initial_participants
        .iter()
        .copied()
        .filter(|id| *id != auth.user_id)
        .collect();
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_created",
            Some(auth.user_id),
            "video_call",
            Some(call.id),
            json!({
                "call_id": call.id,
                "kind": "appointment",
                "appointment_id": appointment_id,
                "patient_id": appt.patient_id,
                "invitee_user_ids": invitees_without_caller,
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit appointment video call created"))?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit appointment video call"))?;

    if !counts_as_staff(auth.role) && !waiting_targets.is_empty() {
        notify::notify_patient_waiting(
            &state,
            &call,
            appointment_id,
            &waiting_targets,
            appt.patient_name.as_deref(),
        )
        .await;
    }

    let view = view_for(&state, &call, &auth).await?;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

/// The open direct call of `caller` and `peer` about `patient_id` / `lead_id`,
/// under a transaction lock on the pair, so a double click still makes one call.
async fn open_direct_call(
    tx: &mut sqlx::PgConnection,
    caller: Uuid,
    peer: Uuid,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
) -> Result<Option<sqlx::postgres::PgRow>, Response> {
    let (low, high) = if caller < peer {
        (caller, peer)
    } else {
        (peer, caller)
    };
    let lock_key = format!(
        "video_call:{low}:{high}:{}:{}",
        patient_id.map(|id| id.to_string()).unwrap_or_default(),
        lead_id.map(|id| id.to_string()).unwrap_or_default(),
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
           AND c.lead_id IS NOT DISTINCT FROM $4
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
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| failed(error, "find open video call"))
}

/// `GET /video-calls/active`: the open calls I take part in. A portal login
/// sees a call once a staff member has joined it, or an online-appointment
/// waiting room they opened themselves.
async fn active_calls(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls c
         WHERE c.ended_at IS NULL
           AND ($2 OR c.staff_joined_at IS NOT NULL OR (c.kind = 'appointment' AND c.created_by = $1))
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
    if !rows.is_empty()
        && access::session_family_is_live(&state, auth.user_id, auth.family_id).await?
    {
        for row in &rows {
            let call = call_from_row(row);
            if access::participant_may_stay_with_live_session(
                &state,
                &call,
                auth.user_id,
                auth.role,
                true,
            )
            .await?
            {
                calls.push(view_for(&state, &call, &auth).await?);
            }
        }
    }
    Ok(Json(json!({ "calls": calls })).into_response())
}

/// The facts one row of my recent calls is worded from, for me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecentFacts {
    pub open: bool,
    pub i_created: bool,
    /// A staff member joined, so the invitees were rung.
    pub rang: bool,
    /// I had a presence row.
    pub i_entered: bool,
    pub i_declined: bool,
    pub end_reason: Option<EndReason>,
    /// Distinct people who were ever in the call.
    pub people_ever: i64,
}

/// `outcome` of a recent call for me (spec addendum, «Мої останні
/// дзвінки»), by the facts rather than the close reason; the first match
/// wins.
pub fn recent_outcome(facts: &RecentFacts) -> &'static str {
    if facts.open {
        "open"
    } else if (facts.i_declined && !facts.i_entered)
        || (facts.i_created && facts.end_reason == Some(EndReason::Declined))
    {
        "declined"
    } else if !facts.i_created && facts.rang && !facts.i_entered && !facts.i_declined {
        "missed"
    } else if facts.i_created && facts.people_ever < 2 {
        "unanswered"
    } else {
        "answered"
    }
}

/// Default and maximum rows `GET /video-calls/recent` returns.
const RECENT_CALLS: i64 = 30;
const RECENT_CALLS_MAX: i64 = 100;
/// How many rows one request looks through for the filters.
const RECENT_SCAN_MAX: i64 = 2_000;

#[derive(Debug, Default, Deserialize)]
struct RecentCallsQuery {
    #[serde(default)]
    search: Option<String>,
    /// `mine` (default) or `all` (CEO only).
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    outcome: Option<String>,
    #[serde(default)]
    has_recording: Option<bool>,
    #[serde(default)]
    limit: Option<i64>,
    /// The `next` of the previous page: continue after this call.
    #[serde(default)]
    before: Option<DateTime<Utc>>,
    #[serde(default)]
    before_id: Option<Uuid>,
}

/// [`CALL_COLUMNS`] qualified with the table alias `alias` (for a join).
fn qualified_call_columns(alias: &str) -> String {
    CALL_COLUMNS
        .split(',')
        .map(|column| format!("{alias}.{}", column.trim()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One other participant of a recent call.
#[derive(Debug, Clone, Serialize)]
struct RecentPerson {
    user_id: Uuid,
    name: String,
    role: String,
    is_staff: bool,
}

/// One row of `GET /video-calls/recent`, worded for the reader.
#[derive(Debug, Clone, Serialize)]
struct RecentCall {
    id: Uuid,
    kind: String,
    created_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    outgoing: bool,
    outcome: &'static str,
    duration_seconds: Option<i64>,
    people: Vec<RecentPerson>,
    title: Option<String>,
    has_notes: bool,
    recording_count: i64,
    appointment_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    can_edit: bool,
    can_delete: bool,
}

/// `GET /video-calls/recent`: my recent calls (or all calls when CEO passes
/// `scope=all`), newest first, with optional filtering by search/outcome/
/// recording presence. Open calls the caller no longer reads and ended calls
/// whose patient access was revoked are excluded.
///
/// The page is filled after those checks and filters; `next` continues it and
/// is `null` at the end. A page may be short with a `next` when a rare filter
/// match would need more than [`RECENT_SCAN_MAX`] rows in one request.
async fn recent_calls(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<RecentCallsQuery>,
) -> Result<Response, Response> {
    configured(&state)?;
    auth.require_capability(Capability::VideoCallsUse)?;

    let scope_all = match query.scope.as_deref().map(str::trim) {
        None | Some("") | Some("mine") => false,
        Some("all") => {
            if auth.role != Role::Ceo {
                return Err(coded(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Only CEO can list all company video calls",
                ));
            }
            true
        }
        Some(_) => {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "invalid_scope",
                "Scope must be 'mine' or 'all'",
            ));
        }
    };
    let limit = query
        .limit
        .unwrap_or(RECENT_CALLS)
        .clamp(1, RECENT_CALLS_MAX);
    let search_filter = callable_search(query.search.as_deref()).to_lowercase();
    let outcome_filter = query
        .outcome
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let has_recording_filter = query.has_recording.unwrap_or(false);
    let page = usize::try_from(limit).unwrap_or(RECENT_CALLS as usize);
    // One more than the page, to know whether anything follows it.
    let fetch_limit = if !search_filter.is_empty() || outcome_filter.is_some() {
        200
    } else {
        limit + 1
    };
    let mut cursor = match (query.before, query.before_id) {
        (Some(at), Some(id)) => Some((at, id)),
        (None, None) => None,
        _ => {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "invalid_cursor",
                "before and before_id belong together",
            ));
        }
    };

    let columns = qualified_call_columns("c");
    let mut live_session: Option<bool> = None;
    let mut scanned = 0_i64;
    let mut calls: Vec<RecentCall> = Vec::new();
    let next = loop {
        let rows = if scope_all {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "SELECT {columns},
                    COALESCE(me.declined_at IS NOT NULL, false) AS i_declined,
                    EXISTS (SELECT 1 FROM video_call_presence pr
                            WHERE pr.call_id = c.id AND pr.user_id = $1) AS i_entered,
                    (SELECT count(DISTINCT pr.user_id) FROM video_call_presence pr
                     WHERE pr.call_id = c.id) AS people_ever,
                    (SELECT floor(EXTRACT(EPOCH FROM (
                                (SELECT max(pr.left_at) FROM video_call_presence pr
                                 WHERE pr.call_id = c.id)
                              - (SELECT firsts.first_join FROM (
                                     SELECT min(pr.joined_at) AS first_join
                                     FROM video_call_presence pr
                                     WHERE pr.call_id = c.id
                                     GROUP BY pr.user_id
                                     ORDER BY first_join
                                     OFFSET 1 LIMIT 1) firsts))))::bigint) AS talk_seconds,
                    c.title_ciphertext,
                    c.title_nonce,
                    c.title_key_id,
                    EXISTS (SELECT 1 FROM video_call_personal_notes n
                            WHERE n.call_id = c.id AND n.user_id = $1) AS has_notes,
                    (SELECT count(*) FROM video_call_recordings r
                     WHERE r.call_id = c.id) AS recording_count
             FROM video_calls c
             LEFT JOIN video_call_participants me ON me.call_id = c.id AND me.user_id = $1
             WHERE (c.staff_joined_at IS NOT NULL
                    OR c.ended_at IS NULL
                    OR EXISTS (SELECT 1 FROM video_call_presence pr WHERE pr.call_id = c.id))
               AND (NOT $3 OR EXISTS (SELECT 1 FROM video_call_recordings r WHERE r.call_id = c.id))
               AND ($4::timestamptz IS NULL OR c.created_at < $4
                    OR (c.created_at = $4 AND c.id > $5::uuid))
             ORDER BY c.created_at DESC, c.id
             LIMIT $2"
            )))
            .bind(auth.user_id)
            .bind(fetch_limit)
            .bind(has_recording_filter)
            .bind(cursor.map(|(at, _)| at))
            .bind(cursor.map(|(_, id)| id))
            .fetch_all(&state.db)
            .await
            .map_err(|error| failed(error, "load all recent video calls"))?
        } else {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "SELECT {columns},
                    me.declined_at IS NOT NULL AS i_declined,
                    EXISTS (SELECT 1 FROM video_call_presence pr
                            WHERE pr.call_id = c.id AND pr.user_id = $1) AS i_entered,
                    (SELECT count(DISTINCT pr.user_id) FROM video_call_presence pr
                     WHERE pr.call_id = c.id) AS people_ever,
                    (SELECT floor(EXTRACT(EPOCH FROM (
                                (SELECT max(pr.left_at) FROM video_call_presence pr
                                 WHERE pr.call_id = c.id)
                              - (SELECT firsts.first_join FROM (
                                     SELECT min(pr.joined_at) AS first_join
                                     FROM video_call_presence pr
                                     WHERE pr.call_id = c.id
                                     GROUP BY pr.user_id
                                     ORDER BY first_join
                                     OFFSET 1 LIMIT 1) firsts))))::bigint) AS talk_seconds,
                    c.title_ciphertext,
                    c.title_nonce,
                    c.title_key_id,
                    EXISTS (SELECT 1 FROM video_call_personal_notes n
                            WHERE n.call_id = c.id AND n.user_id = $1) AS has_notes,
                    (SELECT count(*) FROM video_call_recordings r
                     WHERE r.call_id = c.id) AS recording_count
             FROM video_calls c
             JOIN video_call_participants me ON me.call_id = c.id AND me.user_id = $1
             WHERE (c.staff_joined_at IS NOT NULL
                    OR (c.created_by = $1 AND c.ended_at IS NULL)
                    OR EXISTS (SELECT 1 FROM video_call_presence pr
                               WHERE pr.call_id = c.id AND pr.user_id = $1))
               AND (NOT $3 OR EXISTS (SELECT 1 FROM video_call_recordings r WHERE r.call_id = c.id))
               AND ($4::timestamptz IS NULL OR c.created_at < $4
                    OR (c.created_at = $4 AND c.id > $5::uuid))
             ORDER BY c.created_at DESC, c.id
             LIMIT $2"
            )))
            .bind(auth.user_id)
            .bind(fetch_limit)
            .bind(has_recording_filter)
            .bind(cursor.map(|(at, _)| at))
            .bind(cursor.map(|(_, id)| id))
            .fetch_all(&state.db)
            .await
            .map_err(|error| failed(error, "load recent video calls"))?
        };

        let mut listed = Vec::with_capacity(rows.len());
        for row in &rows {
            let call = call_from_row(row);
            if scope_all {
                listed.push((call, row));
                continue;
            }
            if !call.is_open() {
                if access::user_can_read_ended_call(&state, &call, &auth).await? {
                    listed.push((call, row));
                }
                continue;
            }
            let has_live_session = match live_session {
                Some(live) => live,
                None => {
                    let live = access::session_family_is_live(&state, auth.user_id, auth.family_id)
                        .await?;
                    live_session = Some(live);
                    live
                }
            };
            if access::participant_may_stay_with_live_session(
                &state,
                &call,
                auth.user_id,
                auth.role,
                has_live_session,
            )
            .await?
            {
                listed.push((call, row));
            }
        }
        let call_ids: Vec<Uuid> = listed.iter().map(|(call, _)| call.id).collect();
        let people_rows = if scope_all {
            sqlx::query(
                r#"SELECT p.call_id, p.user_id, u.name, u.role
               FROM video_call_participants p
               JOIN users u ON u.id = p.user_id
               WHERE p.call_id = ANY($1)
               ORDER BY p.call_id, p.invited_at, p.user_id"#,
            )
            .bind(&call_ids)
            .fetch_all(&state.db)
            .await
            .map_err(|error| failed(error, "load all recent video call people"))?
        } else {
            sqlx::query(
                r#"SELECT p.call_id, p.user_id, u.name, u.role
               FROM video_call_participants p
               JOIN users u ON u.id = p.user_id
               WHERE p.call_id = ANY($1) AND p.user_id <> $2
               ORDER BY p.call_id, p.invited_at, p.user_id"#,
            )
            .bind(&call_ids)
            .bind(auth.user_id)
            .fetch_all(&state.db)
            .await
            .map_err(|error| failed(error, "load recent video call people"))?
        };
        let mut people: HashMap<Uuid, Vec<RecentPerson>> = HashMap::new();
        for row in &people_rows {
            let role: String = row.get("role");
            people
                .entry(row.get("call_id"))
                .or_default()
                .push(RecentPerson {
                    user_id: row.get("user_id"),
                    name: row.get("name"),
                    is_staff: Role::parse(&role).is_some_and(counts_as_staff),
                    role,
                });
        }

        calls.extend(listed.into_iter().filter_map(|(call, row)| {
            let facts = RecentFacts {
                open: call.is_open(),
                i_created: call.created_by == Some(auth.user_id),
                rang: call.staff_joined_at.is_some(),
                i_entered: row.get("i_entered"),
                i_declined: row.get("i_declined"),
                end_reason: call.end_reason,
                people_ever: row.get("people_ever"),
            };
            let outcome = if scope_all && !facts.open && !facts.i_created && !facts.i_entered {
                if call.end_reason == Some(EndReason::Declined) {
                    "declined"
                } else if facts.people_ever >= 2 {
                    "answered"
                } else {
                    "missed"
                }
            } else {
                recent_outcome(&facts)
            };
            if let Some(expected) = &outcome_filter
                && outcome != expected
            {
                return None;
            }
            let title = recordings::decrypt_call_title(
                &state.message_keys,
                call.id,
                row.get("title_ciphertext"),
                row.get("title_nonce"),
                row.get("title_key_id"),
            );
            let call_people = people.remove(&call.id).unwrap_or_default();
            if !search_filter.is_empty() {
                let title_matches = title
                    .as_deref()
                    .is_some_and(|t| t.to_lowercase().contains(&search_filter));
                let person_matches = call_people
                    .iter()
                    .any(|p| p.name.to_lowercase().contains(&search_filter));
                if !title_matches && !person_matches {
                    return None;
                }
            }
            let recording_count: i64 = row.get("recording_count");
            Some(RecentCall {
                id: call.id,
                kind: call.kind,
                created_at: call.created_at,
                ended_at: call.ended_at,
                outgoing: facts.i_created,
                outcome,
                duration_seconds: if outcome == "answered" {
                    row.get::<Option<i64>, _>("talk_seconds")
                        .map(|seconds| seconds.max(0))
                } else {
                    None
                },
                people: call_people,
                title,
                has_notes: row.get("has_notes"),
                recording_count,
                appointment_id: call.appointment_id,
                patient_id: call.patient_id,
                lead_id: call.lead_id,
                can_edit: true,
                can_delete: !facts.open
                    && recordings::may_delete_call(
                        auth.role,
                        facts.i_entered,
                        facts.i_created,
                        recording_count > 0,
                    ),
            })
        }));
        if calls.len() > page {
            calls.truncate(page);
            break calls.last().map(|call| (call.created_at, call.id));
        }
        let fetched = i64::try_from(rows.len()).unwrap_or(fetch_limit);
        if fetched < fetch_limit {
            break None;
        }
        cursor = rows
            .last()
            .map(|row| (row.get("created_at"), row.get("id")));
        scanned += fetched;
        if scanned >= RECENT_SCAN_MAX {
            break cursor;
        }
    };
    let next = next.map(|(before, before_id)| json!({ "before": before, "before_id": before_id }));
    Ok(Json(json!({ "calls": calls, "next": next })).into_response())
}

/// How many people `GET /video-calls/callable` returns at most.
const CALLABLE_LIMIT: usize = 50;
/// The longest search the picker sends, in characters.
const CALLABLE_SEARCH_CHARS: usize = 100;

#[derive(Debug, Deserialize)]
struct CallableQuery {
    #[serde(default)]
    search: Option<String>,
}

/// One person of the call picker; no e-mail.
#[derive(Debug, Clone, Serialize)]
struct CallablePerson {
    id: Uuid,
    name: String,
    role: String,
    is_staff: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    shared_patients: Option<Vec<serde_json::Value>>,
}

/// The search of the picker: trimmed, at most 100 characters.
fn callable_search(raw: Option<&str>) -> String {
    raw.unwrap_or_default()
        .trim()
        .chars()
        .take(CALLABLE_SEARCH_CHARS)
        .collect()
}

/// An ILIKE pattern matching `search` as plain text anywhere in the value.
fn contains_pattern(search: &str) -> String {
    let mut pattern = String::with_capacity(search.len() + 2);
    pattern.push('%');
    for character in search.chars() {
        if matches!(character, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('%');
    pattern
}

/// `GET /video-calls/callable?search=` (spec addendum, «Список людей для
/// вибору»): every active colleague whose role holds `video_calls.use`
/// (colleagues call any colleague, owner 14.12.2026), and exactly the portal
/// logins the chat gives me, with the patients we share. Search by name
/// only; at most 50 rows by name. A closed cabinet or a restricted record is
/// not known here: the create or add request refuses such a person.
async fn callable_people(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<CallableQuery>,
) -> Result<Response, Response> {
    configured(&state)?;
    auth.require_capability(Capability::VideoCallsUse)?;
    let search = callable_search(query.search.as_deref());
    let search_pattern = contains_pattern(&search);

    let video_roles: Vec<String> = gmed_domain::access::capabilities::STAFF_ROLES
        .iter()
        .copied()
        .filter(|role| role.can(Capability::VideoCallsUse))
        .filter_map(crate::access::role_db_name)
        .map(str::to_string)
        .collect();
    let staff_rows = sqlx::query(
        r#"SELECT id, name, role
           FROM users
           WHERE is_active
             AND id <> $1
             AND role <> 'patient'
             AND role = ANY($2)
             AND ($3 = '' OR name ILIKE $4 ESCAPE '\')
           ORDER BY lower(name), id
           LIMIT $5"#,
    )
    .bind(auth.user_id)
    .bind(&video_roles)
    .bind(&search)
    .bind(&search_pattern)
    .bind(i64::try_from(CALLABLE_LIMIT).unwrap_or(i64::MAX))
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load callable staff"))?;
    let mut people: Vec<CallablePerson> = staff_rows
        .iter()
        .map(|row| CallablePerson {
            id: row.get("id"),
            name: row.get("name"),
            role: row.get("role"),
            is_staff: true,
            shared_patients: None,
        })
        .collect();

    // Portal peers and their accessible shared patients come back from one
    // name-only SQL query ordered by lower(name), id, patient_id with
    // patient_view_rules applied once.
    let mut portal_count = 0usize;
    let mut current_portal: Option<CallablePerson> = None;
    for row in messages::load_callable_portal_rows(&state, &auth, &search_pattern).await? {
        let Ok(id) = row.try_get::<Uuid, _>("id") else {
            continue;
        };
        let Ok(patient_uuid) = row.try_get::<Uuid, _>("patient_id") else {
            continue;
        };
        let patient_entry = json!({
            "id": patient_uuid,
            "name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
            "patient_id": row
                .try_get::<Option<String>, _>("patient_code")
                .ok()
                .flatten(),
        });
        if let Some(person) = current_portal.as_mut()
            && person.id == id
        {
            if let Some(shared) = person.shared_patients.as_mut() {
                shared.push(patient_entry);
            }
            continue;
        }
        if let Some(finished) = current_portal.take() {
            people.push(finished);
            portal_count += 1;
            if portal_count >= CALLABLE_LIMIT {
                break;
            }
        }
        current_portal = Some(CallablePerson {
            id,
            name: row.try_get::<String, _>("name").unwrap_or_default(),
            role: row.try_get::<String, _>("role").unwrap_or_default(),
            is_staff: false,
            shared_patients: Some(vec![patient_entry]),
        });
    }
    if portal_count < CALLABLE_LIMIT
        && let Some(person) = current_portal
    {
        people.push(person);
    }
    people.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    people.truncate(CALLABLE_LIMIT);
    Ok(Json(json!({ "people": people })).into_response())
}

/// Whether `auth` still reads `call`: an open call requires the live access
/// rule (`caller_may_stay`); an ended call requires `user_can_read_ended_call`
/// so revoked patient access / explicit DENY cannot still leak patient metadata.
async fn reads_open_call(
    state: &AppState,
    call: &CallRow,
    auth: &AuthUser,
) -> Result<bool, Response> {
    if !call.is_open() {
        return access::user_can_read_ended_call(state, call, auth).await;
    }
    access::caller_may_stay(state, call, auth).await
}

/// `GET /video-calls/{id}`.
async fn get_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let call = participant_call(&state, &auth, call_id).await?;
    if !reads_open_call(&state, &call, &auth).await? {
        return Err(not_found());
    }
    Ok(Json(view_for(&state, &call, &auth).await?).into_response())
}

/// Serialize simultaneous joins, including the gap between issuing a token
/// and LiveKit confirming attendance. Always lock in user order.
async fn busy_elsewhere(
    tx: &mut sqlx::PgConnection,
    id: Uuid,
    users: &[Uuid],
) -> Result<Vec<Uuid>, Response> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('video-join:' || u::text, 0))
         FROM unnest($1::uuid[]) AS u ORDER BY u",
    )
    .bind(users)
    .execute(&mut *tx)
    .await
    .map_err(|e| failed(e, "lock video join slots"))?;
    sqlx::query_scalar(
        "SELECT DISTINCT p.user_id FROM video_call_participants p
         JOIN video_calls c ON c.id=p.call_id
         WHERE p.user_id = ANY($2) AND p.call_id<>$1 AND c.ended_at IS NULL
           AND (p.joining_until > clock_timestamp() OR EXISTS (
             SELECT 1 FROM video_call_presence pr WHERE pr.call_id=p.call_id
             AND pr.user_id=p.user_id AND pr.left_at IS NULL))",
    )
    .bind(id)
    .bind(users)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| failed(e, "check other live calls"))
}

async fn mark_busy(tx: &mut sqlx::PgConnection, id: Uuid, busy: &[Uuid]) -> Result<(), Response> {
    if !busy.is_empty() {
        sqlx::query(
            "UPDATE video_call_participants SET busy=true WHERE call_id=$1 AND user_id=ANY($2)",
        )
        .bind(id)
        .bind(busy)
        .execute(tx)
        .await
        .map_err(|e| failed(e, "mark busy video invitees"))?;
    }
    Ok(())
}

/// Whether the caller is (or is just getting) in the call from a browser with
/// another session than this request's.
async fn holds_connection_of_another_session(
    state: &AppState,
    call_id: Uuid,
    auth: &AuthUser,
) -> Result<bool, Response> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_participants p
            WHERE p.call_id = $1 AND p.user_id = $2 AND p.session_family_id <> $3
              AND (p.joining_until > clock_timestamp() OR EXISTS (
                SELECT 1 FROM video_call_presence pr WHERE pr.call_id = p.call_id
                AND pr.user_id = p.user_id AND pr.left_at IS NULL)))",
    )
    .bind(call_id)
    .bind(auth.user_id)
    .bind(auth.family_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "check the session holding the video call"))
}

/// Locks the open call for a join whose access rule was checked against
/// `call`. When a patient was added or the lead was converted since, the rule
/// is checked again: who left a call of colleagues does not come back into one
/// with a patient they may not talk to.
async fn lock_call_still_allowed(
    state: &AppState,
    mut call: CallRow,
    auth: &AuthUser,
) -> Result<(sqlx::Transaction<'static, sqlx::Postgres>, CallRow), Response> {
    for _ in 0..MAX_CALL_MUTATION_RETRIES {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| failed(error, "begin video call join"))?;
        let locked = lock_call(&mut tx, call.id)
            .await
            .map_err(|error| failed(error, "lock video call"))?;
        let Some(locked) = locked.filter(CallRow::is_open) else {
            return Err(call_ended());
        };
        if locked.patient_id == call.patient_id
            && locked.lead_id == call.lead_id
            && locked.appointment_id == call.appointment_id
        {
            return Ok((tx, locked));
        }
        let _ = tx.rollback().await;
        if !access::caller_may_stay(state, &locked, auth).await? {
            return Err(not_allowed());
        }
        call = locked;
    }
    Err(coded(
        StatusCode::CONFLICT,
        "video_call_changed",
        "The video call changed while joining",
    ))
}

/// `POST /video-calls/{id}/join`: creates the LiveKit room explicitly (for
/// `room.auto_create: false`), binds the participant's `session_family_id`,
/// ensures the per-call E2EE media key, and returns a short-lived 45s join
/// token + E2EE key only after re-checking access and capacity.
async fn join_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    let video = configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let call = participant_call(&state, &auth, call_id).await?;
    if !call.is_open() {
        return Err(call_ended());
    }
    if !access::caller_may_stay(&state, &call, &auth).await? {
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

    // Explicitly create (or confirm) the room on LiveKit before opening the DB
    // lock so LiveKit can run with `room.auto_create: false`.
    if let Err(error) = video
        .create_room(&call.room_name, access::MAX_PEOPLE_PER_CALL as u32, 300, 60)
        .await
    {
        tracing::warn!(call_id = %call.id, %error, "create LiveKit room before join");
        return Err(coded(
            StatusCode::SERVICE_UNAVAILABLE,
            "video_unavailable",
            "Video server is temporarily unavailable",
        ));
    }

    // From here on the call is bound to this browser's session. A connection
    // another browser still holds would then outlive its own logout.
    if holds_connection_of_another_session(&state, call.id, &auth).await?
        && let Err(error) = video
            .remove_participant(&call.room_name, auth.user_id)
            .await
    {
        tracing::warn!(call_id = %call.id, %error, "disconnect the other browser before join");
        return Err(coded(
            StatusCode::SERVICE_UNAVAILABLE,
            "video_unavailable",
            "Video server is temporarily unavailable",
        ));
    }

    let (mut tx, call) = lock_call_still_allowed(&state, call, &auth).await?;
    let (present_others_locked, was_declined, active_slots): (i64, bool, i64) = sqlx::query_as(
        r#"SELECT
               (SELECT count(DISTINCT user_id) FROM video_call_presence
                WHERE call_id = $1 AND user_id <> $2 AND left_at IS NULL),
               COALESCE((SELECT declined_at IS NOT NULL FROM video_call_participants
                         WHERE call_id = $1 AND user_id = $2), false),
               (SELECT count(*) FROM video_call_participants
                WHERE call_id = $1 AND declined_at IS NULL)"#,
    )
    .bind(call.id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "recheck video call capacity under lock"))?;
    if !access::room_has_space(usize::try_from(present_others_locked).unwrap_or(usize::MAX))
        || (was_declined
            && usize::try_from(active_slots).unwrap_or(usize::MAX) >= access::MAX_PEOPLE_PER_CALL)
    {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_full",
            "The video call is full",
        ));
    }
    let first_ring = is_staff && call.staff_joined_at.is_none();
    let targets =
        if first_ring {
            sqlx::query_scalar::<_, Uuid>(
            "SELECT user_id FROM video_call_participants WHERE call_id=$1 AND declined_at IS NULL"
        ).bind(call.id).fetch_all(&mut *tx).await.map_err(|e| failed(e, "load video join slots"))?
        } else {
            vec![auth.user_id]
        };
    let busy = busy_elsewhere(&mut tx, call.id, &targets).await?;
    if busy.contains(&auth.user_id) {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_already_connected",
            "Leave the current call first",
        ));
    }
    mark_busy(&mut tx, call.id, &busy).await?;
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
    if rings && call.kind != "appointment" && !busy.is_empty() && busy.len() + 1 == targets.len() {
        let closed = close_call_in_tx(&mut tx, call.id, EndReason::Missed, Some(auth.user_id))
            .await
            .map_err(|e| failed(e, "close busy video call"))?
            .ok_or_else(call_ended)?;
        tx.commit()
            .await
            .map_err(|e| failed(e, "commit busy video call"))?;
        tokio::spawn(async move {
            notify::busy(&state, &closed, auth.user_id, &busy).await;
            lifecycle::after_close(&state, &closed).await;
        });
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_busy",
            "The other participants are busy",
        ));
    }
    sqlx::query(
        "UPDATE video_call_participants
         SET declined_at = NULL, session_family_id = $3, busy = false,
             joining_until = clock_timestamp() + make_interval(secs => $4)
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call.id)
    .bind(auth.user_id)
    .bind(auth.family_id)
    .bind(super::token::JOIN_TOKEN_SECONDS as f64)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "bind session family on video call join"))?;
    let e2ee_key = recordings::ensure_call_e2ee_key(&state.message_keys, &mut tx, call.id).await?;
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
    let call_for_notices = call.clone();
    tokio::spawn(async move {
        if rings {
            notify::busy(&notices_state, &call_for_notices, joiner, &busy).await;
            notify::ring(&notices_state, call_id, joiner).await;
        }
        notify::changed(&notices_state, call_id).await;
    });

    let token = video.join_token(&call.room_name, auth.user_id, Utc::now());
    let view = view_for(&state, &call, &auth).await?;
    Ok(Json(json!({ "token": token, "e2ee_key": e2ee_key, "call": view })).into_response())
}

/// `POST /video-calls/{id}/participants` body.
#[derive(Debug, Deserialize)]
struct AddParticipant {
    user_id: Uuid,
    #[serde(default)]
    patient_id: Option<Uuid>,
}

/// The active staff members who are in the call, just joining or still invited,
/// with their roles, in invitation order. Who declined or left is not among
/// them: coming back passes the access rule again (join, ring again), and so
/// does a disabled account.
async fn staff_in_or_invited(
    executor: impl sqlx::PgExecutor<'_>,
    call_id: Uuid,
) -> Result<Vec<(Uuid, Role)>, Response> {
    let rows = sqlx::query(
        r#"SELECT p.user_id, u.role
           FROM video_call_participants p
           JOIN users u ON u.id = p.user_id
           WHERE p.call_id = $1 AND u.is_active
             AND (p.joining_until > clock_timestamp()
                  OR EXISTS (SELECT 1 FROM video_call_presence pr
                             WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id
                               AND pr.left_at IS NULL)
                  OR (p.declined_at IS NULL
                      AND (p.return_invited
                           OR NOT EXISTS (SELECT 1 FROM video_call_presence pr
                                          WHERE pr.call_id = p.call_id
                                            AND pr.user_id = p.user_id))))
           ORDER BY p.invited_at, p.user_id"#,
    )
    .bind(call_id)
    .fetch_all(executor)
    .await
    .map_err(|error| failed(error, "load video call staff"))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let role = Role::parse(row.get::<&str, _>("role"))?;
            counts_as_staff(role).then(|| (row.get("user_id"), role))
        })
        .collect())
}

/// Checks the person `user_id` that `auth` adds to the open `call`; on
/// success the call's patient after the add. A colleague passes the access
/// rule with the call's parties as they are. A portal login is first checked
/// by the adder's chat rule (refused like an unknown id when it is not the
/// adder's to call); a second one the adder may call is 422
/// `video_call_one_patient_only`; otherwise the chat's 422/423 pass through,
/// the resolved patient becomes the call's, and the new login plus every
/// member of `staff` ([`staff_in_or_invited`]) must pass the rule against it.
/// One 403 lists the added person and the staff members who fail.
async fn check_added(
    state: &AppState,
    auth: &AuthUser,
    call: &CallRow,
    user_id: Uuid,
    requested_patient: Option<Uuid>,
    staff: &[(Uuid, Role)],
) -> Result<Option<Uuid>, Response> {
    let mut parties = access::load_parties(state, call).await?;
    let Some((_, role)) = messages::load_active_peer(state, user_id).await? else {
        return Err(invitees_not_allowed(&[user_id]));
    };
    if call.appointment_id.is_some() || call.lead_id.is_some() {
        return if access::person_may_take_part(state, &parties, user_id, role, Some(auth.user_id))
            .await?
        {
            Ok(call.patient_id)
        } else {
            Err(invitees_not_allowed(&[user_id]))
        };
    }
    if counts_as_staff(role) {
        return if access::person_may_take_part(state, &parties, user_id, role, Some(auth.user_id))
            .await?
        {
            Ok(call.patient_id)
        } else {
            Err(invitees_not_allowed(&[user_id]))
        };
    }

    let has_portal = parties.portal_user_id.is_some();
    let requested = if has_portal {
        requested_patient
    } else {
        requested_patient.or(call.patient_id)
    };
    let resolved = match check_portal(state, auth, user_id, requested).await? {
        PortalCheck::Refused => return Err(invitees_not_allowed(&[user_id])),
        _ if has_portal => return Err(invalid("video_call_one_patient_only")),
        PortalCheck::AboutThePatient(response) => return Err(response),
        PortalCheck::Callable(resolved) => resolved,
    };
    if call.patient_id.is_some_and(|patient| patient != resolved) {
        return Err(invitees_not_allowed(&[user_id]));
    }
    parties.patient_id = Some(resolved);
    parties.portal_user_id = Some(user_id);
    if !parties.portal_users.contains(&user_id) {
        parties.portal_users.push(user_id);
    }

    let mut refused = Vec::new();
    if !access::person_may_take_part(state, &parties, user_id, role, Some(auth.user_id)).await? {
        refused.push(user_id);
    }
    for &(staff_id, staff_role) in staff {
        if !access::person_may_take_part(state, &parties, staff_id, staff_role, None).await? {
            refused.push(staff_id);
        }
    }
    if !refused.is_empty() {
        return Err(invitees_not_allowed(&refused));
    }
    Ok(Some(resolved))
}

/// Maximum attempts when a concurrent mutation changes the call's patient or
/// participant set between the read-only access check and the `FOR UPDATE`
/// lock.
const MAX_CALL_MUTATION_RETRIES: usize = 3;

async fn check_add_participant_invariants<'e, E>(
    executor: E,
    call_id: Uuid,
    caller_id: Uuid,
    target_id: Uuid,
) -> Result<Vec<Uuid>, Response>
where
    E: sqlx::PgExecutor<'e>,
{
    let (is_open, present, already, taken, participant_ids): (bool, bool, bool, i64, Vec<Uuid>) =
        sqlx::query_as(
            r#"SELECT
                   COALESCE((SELECT ended_at IS NULL FROM video_calls WHERE id = $1), false),
                   EXISTS (SELECT 1 FROM video_call_presence
                           WHERE call_id = $1 AND user_id = $2 AND left_at IS NULL),
                   EXISTS (SELECT 1 FROM video_call_participants
                           WHERE call_id = $1 AND user_id = $3),
                   (SELECT count(*) FROM video_call_participants
                    WHERE call_id = $1 AND declined_at IS NULL),
                   ARRAY(SELECT user_id FROM video_call_participants
                         WHERE call_id = $1 ORDER BY user_id)"#,
        )
        .bind(call_id)
        .bind(caller_id)
        .bind(target_id)
        .fetch_one(executor)
        .await
        .map_err(|error| failed(error, "check video call add"))?;
    if !is_open {
        return Err(call_ended());
    }
    if !present {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "video_call_not_present",
            "Only a person in the call can add a participant",
        ));
    }
    if already {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_already_invited",
            "This person is already in the call",
        ));
    }
    if usize::try_from(taken).unwrap_or(usize::MAX) >= access::MAX_PEOPLE_PER_CALL {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_full",
            "The video call is full",
        ));
    }
    Ok(participant_ids)
}

/// `POST /video-calls/{id}/participants` («Добавить участника»): a staff
/// member who is in the call right now adds one more person under the same
/// access rule. Read-only access checks run before taking the call row's
/// `FOR UPDATE` lock so no second pool connection is checked out under the
/// transaction; under the lock all cheap invariants and the participant
/// snapshot are re-verified so an add racing «Завершить для всех» or another
/// add stays consistent. A direct call becomes a conference; a portal login
/// added to a call without a patient sets the call's patient. The added
/// person alone is rung after the commit.
async fn add_participant(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
    body: Result<Json<AddParticipant>, JsonRejection>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let mut call = participant_call(&state, &auth, call_id).await?;
    if !counts_as_staff(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only GMED staff can add a participant",
        ));
    }
    auth.require_capability(Capability::VideoCallsUse)?;
    // Whoever lost the right to the call no longer reads it, nor adds to it.
    if !reads_open_call(&state, &call, &auth).await? {
        return Err(not_found());
    }
    let Ok(Json(body)) = body else {
        return Err(invalid(INVALID_INVITEES));
    };

    let mut committed_call = None;
    for attempt in 0..MAX_CALL_MUTATION_RETRIES {
        if attempt > 0 && !reads_open_call(&state, &call, &auth).await? {
            return Err(not_found());
        }
        if !call.is_open() {
            return Err(call_ended());
        }
        let snapshot_participants =
            check_add_participant_invariants(&state.db, call.id, auth.user_id, body.user_id)
                .await?;
        let staff = staff_in_or_invited(&state.db, call.id).await?;
        let patient_id =
            check_added(&state, &auth, &call, body.user_id, body.patient_id, &staff).await?;

        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| failed(error, "begin video call add"))?;
        let locked = lock_call(&mut tx, call.id)
            .await
            .map_err(|error| failed(error, "lock video call"))?;
        let Some(locked_call) = locked.filter(CallRow::is_open) else {
            return Err(call_ended());
        };
        let current_participants =
            check_add_participant_invariants(&mut *tx, locked_call.id, auth.user_id, body.user_id)
                .await?;
        // Somebody who left may have come back since the check.
        let brings_patient = call.patient_id.is_none() && patient_id.is_some();
        if locked_call.patient_id != call.patient_id
            || locked_call.lead_id != call.lead_id
            || locked_call.appointment_id != call.appointment_id
            || current_participants != snapshot_participants
            || (brings_patient && staff_in_or_invited(&mut *tx, call.id).await? != staff)
        {
            let _ = tx.rollback().await;
            call = locked_call;
            continue;
        }

        sqlx::query(
            "INSERT INTO video_call_participants (call_id, user_id, invited_by) VALUES ($1, $2, $3)",
        )
        .bind(locked_call.id)
        .bind(body.user_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "add video call participant"))?;
        sqlx::query(
            r#"UPDATE video_calls
               SET kind = CASE WHEN kind = 'direct' THEN 'group' ELSE kind END,
                   patient_id = COALESCE(patient_id, $2)
               WHERE id = $1"#,
        )
        .bind(locked_call.id)
        .bind(patient_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "update video call for the added participant"))?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "video_call_participant_added",
                Some(auth.user_id),
                "video_call",
                Some(locked_call.id),
                json!({
                    "call_id": locked_call.id,
                    "user_id": body.user_id,
                    "patient_id": patient_id
                }),
            ),
        )
        .await
        .map_err(|error| failed(error, "audit video call participant added"))?;
        let busy = busy_elsewhere(&mut tx, locked_call.id, &[body.user_id]).await?;
        mark_busy(&mut tx, locked_call.id, &busy).await?;
        let reloaded = lifecycle::load_call(&mut tx, locked_call.id)
            .await
            .map_err(|error| failed(error, "reload video call"))?
            .ok_or_else(not_found)?;
        tx.commit()
            .await
            .map_err(|error| failed(error, "commit video call add"))?;
        committed_call = Some((reloaded, busy));
        break;
    }
    let Some((call, busy)) = committed_call else {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_changed",
            "The video call changed while adding a participant",
        ));
    };
    // Detached, like the first ring: a dropped request must not lose it.
    let notices_state = state.clone();
    let (adder, invitee) = (auth.user_id, body.user_id);
    let call_for_notices = call.clone();
    tokio::spawn(async move {
        if busy.is_empty() {
            notify::ring_added(&notices_state, call_id, adder, invitee).await;
        } else {
            notify::busy(&notices_state, &call_for_notices, adder, &busy).await;
        }
        notify::changed(&notices_state, call_id).await;
    });

    let view = view_for(&state, &call, &auth).await?;
    Ok(Json(view).into_response())
}

/// How soon the same person may be rung again after their last invitation.
const RING_AGAIN_AFTER_SECONDS: i64 = 30;

async fn check_ring_again_invariants<'e, E>(
    executor: E,
    call: &CallRow,
    caller_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<Uuid>, Response>
where
    E: sqlx::PgExecutor<'e>,
{
    let row = sqlx::query(
        r#"SELECT
               COALESCE((SELECT ended_at IS NULL FROM video_calls WHERE id = $1), false) AS is_open,
               EXISTS (SELECT 1 FROM video_call_presence
                       WHERE call_id = $1 AND user_id = $2 AND left_at IS NULL) AS caller_present,
               p.user_id IS NOT NULL AS listed,
               p.declined_at IS NOT NULL AS declined,
               COALESCE(
                   p.invited_at IS NOT NULL
                       AND GREATEST(p.invited_at, COALESCE($5::timestamptz, p.invited_at))
                           > now() - make_interval(secs => $4),
                   false
               ) AS recent,
               EXISTS (SELECT 1 FROM video_call_presence
                       WHERE call_id = $1 AND user_id = $3) AS target_entered,
               EXISTS (SELECT 1 FROM video_call_presence
                       WHERE call_id = $1 AND user_id = $3 AND left_at IS NULL)
                 OR COALESCE(p.joining_until > clock_timestamp(),false) AS target_present,
               COALESCE(p.return_invited OR p.busy OR p.declined_at IS NOT NULL, false) AS retried,
               (SELECT count(*) FROM video_call_participants
                WHERE call_id = $1 AND declined_at IS NULL) AS taken,
               ARRAY(SELECT user_id FROM video_call_participants
                     WHERE call_id = $1 ORDER BY user_id) AS participant_ids
           FROM (SELECT 1) AS one
           LEFT JOIN video_call_participants p ON p.call_id = $1 AND p.user_id = $3"#,
    )
    .bind(call.id)
    .bind(caller_id)
    .bind(user_id)
    .bind(RING_AGAIN_AFTER_SECONDS as f64)
    .bind(call.staff_joined_at)
    .fetch_one(executor)
    .await
    .map_err(|error| failed(error, "check video call ring again"))?;
    if !row.get::<bool, _>("is_open") {
        return Err(call_ended());
    }
    if !row.get::<bool, _>("caller_present") {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "video_call_not_present",
            "Only a person in the call can ring a participant again",
        ));
    }
    if !row.get::<bool, _>("listed")
        || user_id == caller_id
        || (call.kind != "appointment"
            && call.created_by == Some(user_id)
            && !row.get::<bool, _>("target_entered"))
        || row.get::<bool, _>("target_present")
    {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_not_ringable",
            "Only an absent participant can be rung again",
        ));
    }
    if row.get::<bool, _>("recent")
        && (!row.get::<bool, _>("target_entered") || row.get::<bool, _>("retried"))
    {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_rung_recently",
            "This person was rung less than 30 seconds ago",
        ));
    }
    let taken: i64 = row.get("taken");
    if row.get::<bool, _>("declined")
        && usize::try_from(taken).unwrap_or(usize::MAX) >= access::MAX_PEOPLE_PER_CALL
    {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_full",
            "The video call is full",
        ));
    }
    Ok(row.get("participant_ids"))
}

/// `POST /video-calls/{id}/participants/{user_id}/ring` («Позвонить ещё
/// раз»): a staff member who is in the call rings a participant again who
/// declined, left or did not answer. An actual departure, including the
/// initiator's, permits an immediate invitation. Retries wait 30 seconds from
/// the later of `invited_at` and `staff_joined_at`) and must still pass the
/// access rule against the call's parties with the caller as the inviter.
/// The decline is cleared, the caller becomes the inviter and the invitation
/// time is now; only that person is rung after the commit (replacing any old
/// invite notice atomically under the call row's share lock; the per-call
/// e-mail rule unchanged: a portal login gets one e-mail per call).
async fn ring_again(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((call_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let mut call = participant_call(&state, &auth, call_id).await?;
    if !counts_as_staff(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only GMED staff can ring a participant again",
        ));
    }
    auth.require_capability(Capability::VideoCallsUse)?;
    if !reads_open_call(&state, &call, &auth).await? {
        return Err(not_found());
    }

    let mut committed_call = None;
    for attempt in 0..MAX_CALL_MUTATION_RETRIES {
        if attempt > 0 && !reads_open_call(&state, &call, &auth).await? {
            return Err(not_found());
        }
        if !call.is_open() {
            return Err(call_ended());
        }
        // Read-only invariant and access checks run before taking the call row
        // lock so no second pool connection is checked out under the tx.
        let snapshot_participants =
            check_ring_again_invariants(&state.db, &call, auth.user_id, user_id).await?;
        let parties = access::load_parties(&state, &call).await?;
        let allowed = match messages::load_active_peer(&state, user_id).await? {
            Some((_, role)) => {
                access::person_may_take_part(&state, &parties, user_id, role, Some(auth.user_id))
                    .await?
            }
            None => false,
        };
        if !allowed {
            return Err(invitees_not_allowed(&[user_id]));
        }

        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| failed(error, "begin video call ring again"))?;
        let locked = lock_call(&mut tx, call.id)
            .await
            .map_err(|error| failed(error, "lock video call"))?;
        let Some(locked_call) = locked.filter(CallRow::is_open) else {
            return Err(call_ended());
        };
        let current_participants =
            check_ring_again_invariants(&mut *tx, &locked_call, auth.user_id, user_id).await?;
        if locked_call.patient_id != call.patient_id
            || locked_call.lead_id != call.lead_id
            || locked_call.appointment_id != call.appointment_id
            || current_participants != snapshot_participants
        {
            let _ = tx.rollback().await;
            call = locked_call;
            continue;
        }

        sqlx::query(
            r#"UPDATE video_call_participants
               SET declined_at = NULL, invited_by = $3, invited_at = clock_timestamp(), busy=false,
                   return_invited = EXISTS (SELECT 1 FROM video_call_presence WHERE call_id=$1 AND user_id=$2)
               WHERE call_id = $1 AND user_id = $2"#,
        )
        .bind(locked_call.id)
        .bind(user_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "ring a video call participant again"))?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "video_call_participant_rung",
                Some(auth.user_id),
                "video_call",
                Some(locked_call.id),
                json!({ "call_id": locked_call.id, "user_id": user_id }),
            ),
        )
        .await
        .map_err(|error| failed(error, "audit video call participant rung"))?;
        let busy = busy_elsewhere(&mut tx, locked_call.id, &[user_id]).await?;
        mark_busy(&mut tx, locked_call.id, &busy).await?;
        let reloaded = lifecycle::load_call(&mut tx, locked_call.id)
            .await
            .map_err(|error| failed(error, "reload video call"))?
            .ok_or_else(not_found)?;
        tx.commit()
            .await
            .map_err(|error| failed(error, "commit video call ring again"))?;
        committed_call = Some((reloaded, busy));
        break;
    }
    let Some((call, busy)) = committed_call else {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_changed",
            "The video call changed while ringing a participant",
        ));
    };
    // Detached, like an add. The old invitation notice (if any) is replaced
    // atomically under the call row's share lock inside `notify::ring_again`.
    let notices_state = state.clone();
    let caller = auth.user_id;
    let call_for_notices = call.clone();
    tokio::spawn(async move {
        if busy.is_empty() {
            notify::ring_again(&notices_state, call_id, caller, user_id).await;
        } else {
            notify::busy(&notices_state, &call_for_notices, caller, &busy).await;
        }
        notify::changed(&notices_state, call_id).await;
    });

    let view = view_for(&state, &call, &auth).await?;
    Ok(Json(view).into_response())
}

/// Whether the call moved on to another live session of the caller: the
/// browser that was disconnected for it must not end the new connection.
async fn left_from_replaced_browser(
    state: &AppState,
    call_id: Uuid,
    auth: &AuthUser,
) -> Result<bool, Response> {
    let bound: Option<Uuid> = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT session_family_id FROM video_call_participants
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "load the session holding the video call"))?
    .flatten();
    match bound {
        Some(family) if family != auth.family_id => {
            access::session_family_is_live(state, auth.user_id, family).await
        }
        _ => Ok(false),
    }
}

/// `POST /video-calls/{id}/leave`: closes my connections. When I was in the
/// call (direct or conference), nobody is connected any more and LiveKit
/// lists nobody else in the room, it closes at once; the initiator of a call
/// that never rang closes it at once; a leave of somebody who was never in
/// the call closes nothing ([`lifecycle::record_leave`]). Leaving an ended
/// call is a no-op.
async fn leave_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let call = participant_call(&state, &auth, call_id).await?;
    if call.is_open() && !left_from_replaced_browser(&state, call.id, &auth).await? {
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
/// says no. In a conference the others talk on and the decliner's invitation
/// notice goes; the last «no» (everybody but the initiator declined, none of
/// them ever entered) closes the call as `declined`, which in a direct call
/// is the first one. Declining an ended call is a no-op.
async fn decline_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let call = participant_call(&state, &auth, call_id).await?;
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
    // A fresh invitation after a departure can be declined, even by
    // the original host. It must not close the call for those still there.
    let may_decline: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_participants p
            WHERE call_id=$1 AND user_id=$2 AND (return_invited OR
                ($3 AND NOT EXISTS (SELECT 1 FROM video_call_presence WHERE call_id=$1 AND user_id=$2)))
            AND NOT EXISTS (SELECT 1 FROM video_call_presence WHERE call_id=$1 AND user_id=$2 AND left_at IS NULL))",
    )
    .bind(call.id)
    .bind(auth.user_id)
    .bind(call.kind == "appointment" || call.created_by != Some(auth.user_id))
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "check video call presence"))?;
    if !may_decline {
        return Err(not_declinable());
    }
    sqlx::query(
        "UPDATE video_call_participants SET declined_at = now(), return_invited=false, busy=false
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call.id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "record video call decline"))?;
    // The call ends as `declined` once everybody but the initiator declined
    // and none of them was ever in it (in a direct call: this decline).
    let exclude_initiator = (call.kind != "appointment")
        .then_some(call.created_by)
        .flatten();
    let everybody_declined: bool = sqlx::query_scalar(
        r#"SELECT NOT EXISTS (
               SELECT 1 FROM video_call_participants p
               WHERE p.call_id = $1
                 AND p.user_id IS DISTINCT FROM $2
                 AND (p.declined_at IS NULL
                      OR EXISTS (SELECT 1 FROM video_call_presence pr
                                 WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id))
           )"#,
    )
    .bind(call.id)
    .bind(exclude_initiator)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "check video call declines"))?;
    // One audit row per request: the last decline is the close
    // (`video_call_ended`, reason `declined`, the decliner as actor).
    let closed = if everybody_declined {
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
        // The close takes every invitation back (`settle_notices`).
        Some(closed) => lifecycle::after_close(&state, &closed).await,
        None => {
            notify::withdraw_invitation(&state, call.id, auth.user_id).await;
            spawn_changed(&state, call.id);
        }
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /video-calls/{id}/end` («Завершить для всех»): a staff participant
/// who still reads the call ends it for everyone, whether or not they are
/// connected, as `ended_by_staff`; a portal login gets 403, one who lost the
/// right to the call 404. Ending an ended call is a no-op.
async fn end_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    configured(&state)?;
    ensure_role_may_take_part(&auth)?;
    let call = participant_call(&state, &auth, call_id).await?;
    if !counts_as_staff(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only GMED staff can end a video call",
        ));
    }
    // Whoever lost the right to the call no longer reads it, nor ends it.
    if !reads_open_call(&state, &call, &auth).await? {
        return Err(not_found());
    }
    lifecycle::close_call(&state, call.id, EndReason::EndedByStaff, Some(auth.user_id))
        .await
        .map_err(|error| failed(error, "end video call"))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_columns_are_qualified_with_the_alias() {
        assert_eq!(
            qualified_call_columns("c"),
            "c.id, c.room_name, c.kind, c.appointment_id, c.patient_id, c.lead_id, \
             c.created_by, c.created_at, c.staff_joined_at, c.ended_at, c.end_reason"
        );
    }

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

    #[test]
    fn recent_outcome_follows_the_facts() {
        let ended = RecentFacts {
            open: false,
            i_created: false,
            rang: true,
            i_entered: true,
            i_declined: false,
            end_reason: Some(EndReason::Completed),
            people_ever: 2,
        };
        let case = |change: fn(&mut RecentFacts)| {
            let mut facts = ended;
            change(&mut facts);
            recent_outcome(&facts)
        };

        // 1. Open wins over everything.
        assert_eq!(
            case(|f| {
                f.open = true;
                f.end_reason = None;
                f.i_declined = true;
                f.i_entered = false;
            }),
            "open"
        );
        // 2. I declined and never entered.
        assert_eq!(
            case(|f| {
                f.i_declined = true;
                f.i_entered = false;
                f.people_ever = 0;
            }),
            "declined"
        );
        // 2. Mine and it ended declined.
        assert_eq!(
            case(|f| {
                f.i_created = true;
                f.end_reason = Some(EndReason::Declined);
                f.people_ever = 1;
            }),
            "declined"
        );
        // 3. Not mine, it rang, I never entered nor declined.
        assert_eq!(
            case(|f| {
                f.i_entered = false;
                f.end_reason = Some(EndReason::Missed);
                f.people_ever = 1;
            }),
            "missed"
        );
        // ...even when two others talked.
        assert_eq!(case(|f| f.i_entered = false), "missed");
        // 4. Mine and never two people in it.
        assert_eq!(
            case(|f| {
                f.i_created = true;
                f.end_reason = Some(EndReason::Missed);
                f.people_ever = 1;
            }),
            "unanswered"
        );
        assert_eq!(
            case(|f| {
                f.i_created = true;
                f.rang = false;
                f.i_entered = false;
                f.people_ever = 0;
            }),
            "unanswered"
        );
        // 5. Otherwise answered, for the caller and for an invitee.
        assert_eq!(case(|f| f.i_created = true), "answered");
        assert_eq!(case(|_| {}), "answered");
    }

    #[test]
    fn contains_pattern_escapes_ilike_wildcards_and_backslashes() {
        assert_eq!(contains_pattern(""), "%%");
        assert_eq!(contains_pattern("anna"), "%anna%");
        assert_eq!(contains_pattern("a_b"), r"%a\_b%");
        assert_eq!(contains_pattern("50%"), r"%50\%%");
        assert_eq!(contains_pattern(r"a\b"), r"%a\\b%");
        assert_eq!(contains_pattern(r"\%_"), r"%\\\%\_%");
    }
}
