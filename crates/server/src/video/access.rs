//! Who may be in a call (spec addendum of 14.12.2026, «Хто може бути в
//! розмові»): one rule for create, join and every reconcile tick.
//! Colleagues call any colleague who holds `video_calls.use` (owner's
//! decision of 14.12.2026: the chat's role pairs do not apply to calls);
//! everything involving a patient keeps the chat's own rule
//! ([`crate::routes::messages::ensure_message_peer_write_access`]) between
//! each staff participant and that patient, run again before every token,
//! so a call never outlives the right to it.

use axum::http::StatusCode;
use axum::response::Response;
use chrono::Utc;
use sqlx::Row;
use uuid::Uuid;

use super::lifecycle::CallRow;
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::routes::{messages, patient_portal_closure};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

/// People in one call, the caller included.
pub const MAX_PEOPLE_PER_CALL: usize = 6;

/// People one request may invite: everybody but the caller.
pub const MAX_INVITEES: usize = MAX_PEOPLE_PER_CALL - 1;

/// Every login that is not a portal login counts as staff (decision 12).
pub fn counts_as_staff(role: Role) -> bool {
    role != Role::Patient
}

/// Whether a staff account of `role` may be in a call at all: a non-portal
/// role holding `video_calls.use` (`can` answers the capability question;
/// production passes [`Role::can`]). Towards colleagues this is the whole
/// rule (owner's decision of 14.12.2026).
pub fn staff_role_may_take_part(role: Role, can: impl Fn(Role, Capability) -> bool) -> bool {
    counts_as_staff(role) && can(role, Capability::VideoCallsUse)
}

/// Whether one more person fits next to `present_others` people already in
/// the room.
pub fn room_has_space(present_others: usize) -> bool {
    present_others < MAX_PEOPLE_PER_CALL
}

/// The people of one call, as the access rule needs them. Built from the
/// participant rows ([`load_parties`]) or, before a call exists, from the
/// create request.
#[derive(Debug, Clone, Default)]
pub struct CallParties {
    /// The call's patient.
    pub patient_id: Option<Uuid>,
    /// The call's one portal login, if any.
    pub portal_user_id: Option<Uuid>,
    /// Who started the call.
    pub initiator: Option<Uuid>,
    /// Every staff participant, in invitation order.
    pub staff: Vec<Uuid>,
}

/// The parties of `call` from its participant rows. A participant whose
/// role cannot be read is neither staff nor the portal login.
pub async fn load_parties(state: &AppState, call: &CallRow) -> Result<CallParties, Response> {
    let (parties, _) = load_parties_and_inviter(state, call, None).await?;
    Ok(parties)
}

async fn load_parties_and_inviter(
    state: &AppState,
    call: &CallRow,
    inviter_for: Option<Uuid>,
) -> Result<(CallParties, Option<Uuid>), Response> {
    let rows = sqlx::query(
        r#"SELECT p.user_id, u.role, p.invited_by
           FROM video_call_participants p
           JOIN users u ON u.id = p.user_id
           WHERE p.call_id = $1
           ORDER BY p.invited_at, p.user_id"#,
    )
    .bind(call.id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load video call parties"))?;
    let mut parties = CallParties {
        patient_id: call.patient_id,
        initiator: call.created_by,
        ..CallParties::default()
    };
    let mut inviter = None;
    for row in &rows {
        let user_id: Uuid = row.get("user_id");
        if inviter_for == Some(user_id) {
            inviter = row.get("invited_by");
        }
        match Role::parse(row.get::<&str, _>("role")) {
            Some(Role::Patient) => {
                parties.portal_user_id.get_or_insert(user_id);
            }
            Some(_) => parties.staff.push(user_id),
            None => {}
        }
    }
    Ok((parties, inviter))
}

/// Whether the patient's cabinet lets `staff_user_id` talk with the portal
/// logins of `patient_id`: an open cabinet always does, a closed one only
/// when staff kept the chat with this person (decision 11).
pub async fn cabinet_allows_direct_call(
    state: &AppState,
    patient_id: Uuid,
    staff_user_id: Uuid,
) -> Result<bool, Response> {
    let gate = patient_portal_closure::gate_for(state, patient_id).await?;
    Ok(gate.allows_id("chat", staff_user_id))
}

/// The chat rule of `user_id` (as `role`) towards `peer_id` about
/// `patient_id`, without a request: a synthetic login whose selected patient
/// is the call's patient, never the one the person happens to have selected
/// in the portal. `true` only when the rule resolves exactly `patient_id`; a
/// refusal (4xx) is `false`, only a failure (5xx) an error.
async fn chat_rule_resolves(
    state: &AppState,
    user_id: Uuid,
    role: Role,
    peer_id: Uuid,
    patient_id: Uuid,
) -> Result<bool, Response> {
    let auth = AuthUser {
        user_id,
        role,
        selected_patient_id: Some(patient_id),
        family_id: Uuid::nil(),
        access_token_jti: Uuid::nil(),
        access_token_expires_at: Utc::now(),
    };
    match messages::ensure_message_peer_write_access(state, &auth, peer_id, Some(patient_id)).await
    {
        Ok(resolved) => Ok(resolved == Some(patient_id)),
        Err(response) if response.status().is_client_error() => Ok(false),
        Err(response) => Err(response),
    }
}

/// Whether `user_id` (as `role`) may be in a call with `parties`; the one
/// rule of create, join and the reconciler. Neither the live session nor
/// the account state of a participant is checked here beyond what the rule
/// needs ([`participant_may_stay`] adds the session check).
///
/// - Staff: an active non-portal account holding `video_calls.use`, nothing
///   towards the other staff (owner's decision of 14.12.2026). With a
///   patient in the call, the chat rule towards the call's portal login must
///   resolve exactly the call's patient and the patient's cabinet must keep
///   the chat with this person, so a role without patient chat (Billing,
///   Sales, CEO Assistant, IT admin) never sits in a call with a patient.
/// - Portal login: the chat rule towards at least one staff participant
///   (`inviter` first) resolves the call's patient; that rule includes the
///   closed cabinet.
pub async fn person_may_take_part(
    state: &AppState,
    parties: &CallParties,
    user_id: Uuid,
    role: Role,
    inviter: Option<Uuid>,
) -> Result<bool, Response> {
    if messages::load_active_peer(state, user_id).await?.is_none() {
        return Ok(false);
    }
    person_may_take_part_active(state, parties, user_id, role, inviter).await
}

/// Same rule as [`person_may_take_part`], assuming `user_id` has already been
/// confirmed active.
async fn person_may_take_part_active(
    state: &AppState,
    parties: &CallParties,
    user_id: Uuid,
    role: Role,
    inviter: Option<Uuid>,
) -> Result<bool, Response> {
    if counts_as_staff(role) {
        if !staff_role_may_take_part(role, Role::can) {
            return Ok(false);
        }
        let Some(patient_id) = parties.patient_id else {
            return Ok(true);
        };
        // A call about a patient without the patient's login is not one this
        // rule can vouch for.
        let Some(portal_user_id) = parties.portal_user_id else {
            return Ok(false);
        };
        if !chat_rule_resolves(state, user_id, role, portal_user_id, patient_id).await? {
            return Ok(false);
        }
        return cabinet_allows_direct_call(state, patient_id, user_id).await;
    }

    let Some(patient_id) = parties.patient_id else {
        return Ok(false);
    };
    let mut staff: Vec<Uuid> = inviter
        .filter(|id| parties.staff.contains(id))
        .into_iter()
        .collect();
    staff.extend(
        parties
            .staff
            .iter()
            .copied()
            .filter(|id| Some(*id) != inviter),
    );
    for staff_id in staff {
        if chat_rule_resolves(state, user_id, role, staff_id, patient_id).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `user_id` is an active account with a live session (an unrevoked
/// token family holding an unused, unexpired refresh token, as the
/// `active_sessions` view of migration `20260407000002_auth_tokens` defines
/// it; a family has no expiry of its own).
pub async fn user_has_live_session(state: &AppState, user_id: Uuid) -> Result<bool, Response> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM users u
               WHERE u.id = $1
                 AND u.is_active
                 AND EXISTS (
                     SELECT 1 FROM token_families tf
                     WHERE tf.user_id = u.id
                       AND NOT tf.is_revoked
                       AND EXISTS (
                           SELECT 1 FROM refresh_tokens rt
                           WHERE rt.family_id = tf.id
                             AND NOT rt.is_used
                             AND rt.expires_at > now()
                       )
                 )
           )"#,
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "check video call participant account"))
}

/// Same rule as [`participant_may_stay`], using a preloaded result of
/// [`user_has_live_session`] so multi-call endpoints (`/active`, `/recent`)
/// check caller liveness once per request and skip party/chat/cabinet queries
/// on staff-only open calls (`patient_id.is_none()`).
pub async fn participant_may_stay_with_live_session(
    state: &AppState,
    call: &CallRow,
    user_id: Uuid,
    role: Role,
    has_live_session: bool,
) -> Result<bool, Response> {
    if !has_live_session {
        return Ok(false);
    }
    if counts_as_staff(role) {
        if !staff_role_may_take_part(role, Role::can) {
            return Ok(false);
        }
        if call.patient_id.is_none() {
            return Ok(true);
        }
        let parties = load_parties(state, call).await?;
        return person_may_take_part_active(state, &parties, user_id, role, None).await;
    }

    if call.patient_id.is_none() {
        return Ok(false);
    }
    let (parties, inviter) = load_parties_and_inviter(state, call, Some(user_id)).await?;
    person_may_take_part_active(state, &parties, user_id, role, inviter).await
}

/// Whether `family_id` of `user_id` is still an active, unrevoked session with
/// an unused, unexpired refresh token.
pub async fn session_family_is_live(
    state: &AppState,
    user_id: Uuid,
    family_id: Uuid,
) -> Result<bool, Response> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM users u
               JOIN token_families tf ON tf.user_id = u.id
               WHERE u.id = $1
                 AND u.is_active
                 AND tf.id = $2
                 AND NOT tf.is_revoked
                 AND EXISTS (
                     SELECT 1 FROM refresh_tokens rt
                     WHERE rt.family_id = tf.id
                       AND NOT rt.is_used
                       AND rt.expires_at > now()
                 )
           )"#,
    )
    .bind(user_id)
    .bind(family_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "check video call participant session family"))
}

/// Whether `user_id` may stay in `call`: verifies the bound `session_family_id`
/// when present (so revoking a single device session kicks that connection even
/// when the user has another device logged in), falling back to any live
/// session before a join bound a family.
pub async fn participant_session_is_live(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
) -> Result<bool, Response> {
    let bound_family: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT session_family_id FROM video_call_participants
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "load video call participant session family"))?;
    match bound_family.flatten() {
        Some(family_id) => session_family_is_live(state, user_id, family_id).await,
        None => user_has_live_session(state, user_id).await,
    }
}

/// Whether `auth` may read an ended call's history, notes, and recordings.
/// CEO can read every call; staff participants must still hold `VideoCallsUse`
/// and still have access to `call.patient_id` (no revocation or explicit DENY);
/// portal logins must still hold an active, non-adult guardian link to the
/// call's patient.
pub async fn user_can_read_ended_call(
    state: &AppState,
    call: &CallRow,
    auth: &AuthUser,
) -> Result<bool, Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    if counts_as_staff(auth.role) {
        if !staff_role_may_take_part(auth.role, Role::can) {
            return Ok(false);
        }
        let Some(patient_id) = call.patient_id else {
            return Ok(true);
        };
        return crate::routes::patients::has_patient_access(state, auth, patient_id).await;
    }
    let Some(patient_id) = call.patient_id else {
        return Ok(false);
    };
    let today = crate::app_time::today();
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM patient_assignments pa
               JOIN patients p ON p.id = pa.patient_id
               WHERE pa.user_id = $1
                 AND pa.patient_id = $2
                 AND pa.revoked_at IS NULL
                 AND p.is_active = true
                 AND NOT (
                     pa.source = 'lead_guardian'
                     AND p.birth_date IS NOT NULL
                     AND (p.birth_date + INTERVAL '18 years')::date <= $3
                 )
           )"#,
    )
    .bind(auth.user_id)
    .bind(patient_id)
    .bind(today)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "check ended video call portal access"))
}

/// Whether `user_id` may (still) take part in `call`: an active account with
/// a live bound session, then [`person_may_take_part`] with the person's own
/// `invited_by`. Runs without a request (the reconciler calls it).
pub async fn participant_may_stay(
    state: &AppState,
    call: &CallRow,
    user_id: Uuid,
    role: Role,
) -> Result<bool, Response> {
    let has_live_session = participant_session_is_live(state, call.id, user_id).await?;
    participant_may_stay_with_live_session(state, call, user_id, role, has_live_session).await
}

fn failed(error: sqlx::Error, step: &'static str) -> Response {
    tracing::error!(%error, step, "video call access");
    coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seventh_person_finds_the_room_full() {
        for present_others in 0..MAX_PEOPLE_PER_CALL {
            assert!(room_has_space(present_others), "{present_others}");
        }
        assert!(!room_has_space(6));
        assert!(!room_has_space(7));
    }

    #[test]
    fn a_staff_role_without_video_calls_use_may_not_take_part() {
        let without_video =
            |_: Role, capability: Capability| capability != Capability::VideoCallsUse;
        for role in gmed_domain::access::capabilities::STAFF_ROLES {
            // Today every staff role holds the capability (snapshot) ...
            assert!(staff_role_may_take_part(*role, Role::can), "{role:?}");
            // ... and the capability is the gate.
            assert!(!staff_role_may_take_part(*role, without_video), "{role:?}");
        }
        // A portal login is never staff, whatever its capabilities.
        assert!(!staff_role_may_take_part(Role::Patient, |_, _| true));
        assert!(!staff_role_may_take_part(Role::Patient, Role::can));
    }

    #[test]
    fn only_portal_logins_are_not_staff() {
        assert!(!counts_as_staff(Role::Patient));
        for role in gmed_domain::access::capabilities::STAFF_ROLES {
            assert!(counts_as_staff(*role), "{role:?}");
        }
    }
}
