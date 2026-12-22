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
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use super::lifecycle::CallRow;
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::routes::{lead_portal_intake, messages, patient_portal_closure, patients};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

/// People in one call, the caller included.
pub const MAX_PEOPLE_PER_CALL: usize = 6;

/// People one request may invite: everybody but the caller.
pub const MAX_INVITEES: usize = MAX_PEOPLE_PER_CALL - 1;

/// Minutes before an online appointment's Berlin start time when joining opens.
pub const APPOINTMENT_JOIN_BEFORE_MINUTES: i64 = 15;

/// Minutes after an online appointment's Berlin end time when joining closes.
pub const APPOINTMENT_JOIN_AFTER_MINUTES: i64 = 60;

/// Every login that is not a portal login counts as staff (decision 12).
pub fn counts_as_staff(role: Role) -> bool {
    role != Role::Patient
}

/// Staff roles allowed to chat with patients (mirrors `messages::can_have_patient_chat`).
/// CEO Assistant, Billing, Sales and IT Admin are excluded from patient/appointment calls.
pub fn role_can_chat_with_patients(role: Role) -> bool {
    matches!(
        role,
        Role::Ceo
            | Role::PatientManager
            | Role::TeamleadInterpreter
            | Role::Interpreter
            | Role::Concierge
    )
}

/// Appointment fields needed for online-appointment video call checks.
#[derive(Debug, Clone)]
pub struct OnlineAppointment {
    pub id: Uuid,
    pub patient_id: Uuid,
    pub appointment_type: String,
    pub date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub time_start: Option<NaiveTime>,
    pub time_end: Option<NaiveTime>,
    pub all_day: bool,
    pub is_online: bool,
    pub status: String,
    pub owner_user_id: Option<Uuid>,
    pub created_by: Option<Uuid>,
    pub interpreter_id: Option<Uuid>,
    pub interpreter_response: Option<String>,
    pub portal_released_at: Option<DateTime<Utc>>,
    pub patient_is_active: bool,
    pub patient_lifecycle_status: String,
    pub patient_name: Option<String>,
}

impl OnlineAppointment {
    /// Whether this appointment is an active, timed, non-internal online appointment.
    pub fn is_callable_online(&self) -> bool {
        self.is_online
            && self.status != "cancelled"
            && matches!(self.appointment_type.as_str(), "medical" | "non_medical")
            && !self.all_day
            && self.time_start.is_some()
            && self.time_end.is_some()
    }

    /// `(start_utc, end_utc)` interpreted in `Europe/Berlin`.
    pub fn window_utc(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        let start_time = self.time_start?;
        let end_time = self.time_end?;
        let start_utc = crate::app_time::from_local(self.date.and_time(start_time));
        let end_utc =
            crate::app_time::from_local(self.end_date.unwrap_or(self.date).and_time(end_time));
        Some((start_utc, end_utc))
    }

    /// Whether `now` is within `[start_utc - 15 min, end_utc + 60 min]`.
    pub fn is_within_join_window(&self, now: DateTime<Utc>) -> bool {
        let Some((start_utc, end_utc)) = self.window_utc() else {
            return false;
        };
        let opens_at = start_utc - chrono::Duration::minutes(APPOINTMENT_JOIN_BEFORE_MINUTES);
        let closes_at = end_utc + chrono::Duration::minutes(APPOINTMENT_JOIN_AFTER_MINUTES);
        now >= opens_at && now <= closes_at
    }

    /// The assigned interpreter if they have not declined.
    pub fn non_declined_interpreter_id(&self) -> Option<Uuid> {
        if self.interpreter_response.as_deref() == Some("declined") {
            None
        } else {
            self.interpreter_id
        }
    }

    /// Whether `user_id` is the assigned interpreter and has not declined.
    pub fn has_non_declined_interpreter(&self, user_id: Uuid) -> bool {
        self.non_declined_interpreter_id() == Some(user_id)
    }

    /// Whether `user_id` is the assigned interpreter who explicitly declined.
    pub fn is_declined_interpreter(&self, user_id: Uuid) -> bool {
        self.interpreter_id == Some(user_id)
            && self.interpreter_response.as_deref() == Some("declined")
    }
}

/// Loads `appointment_id` with patient status/name for online video call checks.
pub async fn load_online_appointment(
    db: impl sqlx::PgExecutor<'_>,
    appointment_id: Uuid,
) -> Result<Option<OnlineAppointment>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT a.id, a.patient_id, a.appointment_type, a.date, a.end_date,
                  a.time_start, a.time_end, a.all_day, a.is_online, a.status,
                  a.owner_user_id, a.created_by, a.interpreter_id, a.interpreter_response,
                  a.portal_released_at,
                  p.is_active AS patient_is_active,
                  p.lifecycle_status AS patient_lifecycle_status,
                  NULLIF(btrim(concat_ws(' ', p.first_name, p.last_name)), '') AS patient_name
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           WHERE a.id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(db)
    .await?;

    Ok(row.map(|row| OnlineAppointment {
        id: row.get("id"),
        patient_id: row.get("patient_id"),
        appointment_type: row.get("appointment_type"),
        date: row.get("date"),
        end_date: row.get("end_date"),
        time_start: row.get("time_start"),
        time_end: row.get("time_end"),
        all_day: row.get("all_day"),
        is_online: row.get("is_online"),
        status: row.get("status"),
        owner_user_id: row.get("owner_user_id"),
        created_by: row.get("created_by"),
        interpreter_id: row.get("interpreter_id"),
        interpreter_response: row.get("interpreter_response"),
        portal_released_at: row.get("portal_released_at"),
        patient_is_active: row.get("patient_is_active"),
        patient_lifecycle_status: row.get("patient_lifecycle_status"),
        patient_name: row.get("patient_name"),
    }))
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
    /// The call's online appointment, if any.
    pub appointment_id: Option<Uuid>,
    /// The call's patient.
    pub patient_id: Option<Uuid>,
    /// The call's lead, if any.
    pub lead_id: Option<Uuid>,
    /// The call's first portal login, if any (direct/group compatibility).
    pub portal_user_id: Option<Uuid>,
    /// Every portal login in the call (appointment & lead calls may have multiple guardians).
    pub portal_users: Vec<Uuid>,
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
        appointment_id: call.appointment_id,
        patient_id: call.patient_id,
        lead_id: call.lead_id,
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
                parties.portal_users.push(user_id);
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

/// Whether the patient's cabinet allows an online video call for `appointment_id`:
/// an open cabinet always does, a closed one only when this appointment is kept
/// (decision 11).
pub async fn cabinet_allows_appointment_call(
    state: &AppState,
    patient_id: Uuid,
    appointment_id: Uuid,
) -> Result<bool, Response> {
    let gate = patient_portal_closure::gate_for(state, patient_id).await?;
    Ok(gate.allows_id("appointment", appointment_id))
}

async fn patient_processing_allows(state: &AppState, patient_id: Uuid) -> Result<bool, Response> {
    match patients::ensure_patient_processing_not_restricted(state, patient_id).await {
        Ok(()) => Ok(true),
        Err(response) if response.status().is_client_error() => Ok(false),
        Err(response) => Err(response),
    }
}

fn synthetic_auth(user_id: Uuid, role: Role, selected_patient_id: Option<Uuid>) -> AuthUser {
    AuthUser {
        user_id,
        role,
        selected_patient_id,
        family_id: Uuid::nil(),
        access_token_jti: Uuid::nil(),
        access_token_expires_at: Utc::now(),
    }
}

/// Active, non-revoked, non-adult-expired portal assignment linking `user_id`
/// to active patient `patient_id`.
pub async fn portal_has_active_patient_access(
    db: &sqlx::PgPool,
    user_id: Uuid,
    patient_id: Uuid,
) -> Result<bool, sqlx::Error> {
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
                 AND p.lifecycle_status = 'active'
                 AND NOT (
                     pa.source = 'lead_guardian'
                     AND p.birth_date IS NOT NULL
                     AND (p.birth_date + INTERVAL '18 years')::date <= $3
                 )
           )"#,
    )
    .bind(user_id)
    .bind(patient_id)
    .bind(today)
    .fetch_one(db)
    .await
}

/// All eligible active portal logins (adult self or unrevoked minor guardians)
/// for active patient `patient_id`.
pub async fn eligible_appointment_portal_users(
    db: &sqlx::PgPool,
    patient_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let today = crate::app_time::today();
    sqlx::query_scalar(
        r#"SELECT DISTINCT pa.user_id
           FROM patient_assignments pa
           JOIN patients p ON p.id = pa.patient_id
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND p.is_active = true
             AND p.lifecycle_status = 'active'
             AND u.is_active = true
             AND u.role = 'patient'
             AND NOT (
                 pa.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND (p.birth_date + INTERVAL '18 years')::date <= $2
             )
           ORDER BY pa.user_id"#,
    )
    .bind(patient_id)
    .bind(today)
    .fetch_all(db)
    .await
}

/// Whether `lead_id` is in an active portal-callable lead state (`PORTAL_LEAD_SQL`).
pub async fn lead_is_active_for_portal(
    db: &sqlx::PgPool,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM leads l WHERE l.id = $1 AND {})",
        lead_portal_intake::PORTAL_LEAD_SQL
    )))
    .bind(lead_id)
    .fetch_one(db)
    .await
}

/// Whether portal user `user_id` currently has active cabinet access to `lead_id`
/// (adult own login or unrevoked minor guardian).
pub async fn portal_has_active_lead_access(
    db: &sqlx::PgPool,
    user_id: Uuid,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let targets = lead_portal_intake::active_lead_portal_targets(db, lead_id).await?;
    Ok(targets.iter().any(|target| target.user_id == user_id))
}

/// Whether active user `user_id` (with `role`) satisfies online-appointment call
/// access for `appt` (excluding the online/window flags, which callers check
/// separately when distinguishing 404 vs 422 vs 409).
pub async fn person_may_take_part_in_appointment_active(
    state: &AppState,
    appt: &OnlineAppointment,
    user_id: Uuid,
    role: Role,
) -> Result<bool, Response> {
    if !appt.patient_is_active || appt.patient_lifecycle_status != "active" {
        return Ok(false);
    }
    if !patient_processing_allows(state, appt.patient_id).await? {
        return Ok(false);
    }
    if !cabinet_allows_appointment_call(state, appt.patient_id, appt.id).await? {
        return Ok(false);
    }
    if role == Role::Patient {
        if appt.portal_released_at.is_none() {
            return Ok(false);
        }
        return portal_has_active_patient_access(&state.db, user_id, appt.patient_id)
            .await
            .map_err(|error| failed(error, "check appointment portal access"));
    }

    if !staff_role_may_take_part(role, Role::can) || !role_can_chat_with_patients(role) {
        return Ok(false);
    }
    if role != Role::Ceo
        && crate::access::staff_user_denied_patient_view(&state.db, user_id, role, appt.patient_id)
            .await
            .map_err(|error| failed(error, "check explicit deny for appointment call"))?
    {
        return Ok(false);
    }
    if appt.owner_user_id == Some(user_id) || appt.has_non_declined_interpreter(user_id) {
        return Ok(true);
    }
    if appt.is_declined_interpreter(user_id) {
        return Ok(false);
    }
    let auth = synthetic_auth(user_id, role, Some(appt.patient_id));
    patients::has_patient_access(state, &auth, appt.patient_id).await
}

/// Same as [`person_may_take_part_in_appointment_active`], also confirming `user_id`
/// is an active account.
pub async fn person_may_take_part_in_appointment(
    state: &AppState,
    appt: &OnlineAppointment,
    user_id: Uuid,
    role: Role,
) -> Result<bool, Response> {
    if messages::load_active_peer(state, user_id).await?.is_none() {
        return Ok(false);
    }
    person_may_take_part_in_appointment_active(state, appt, user_id, role).await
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

/// A concierge sits in a call with a patient he works for without being the
/// patient's curator (owner's decision of 2026-12-22: «консєрж має право бути
/// на дзвінках з пацієнтом»). The chat stays by assignment, so he cannot
/// start such a call alone: somebody with the patient's chat brings him in.
/// The call's login must still belong to the patient, the patient's
/// processing must not be restricted, and he needs his own access to the
/// patient (assignment, an open task, or the patient's active order) that no
/// explicit deny takes away.
async fn concierge_may_sit_in(
    state: &AppState,
    user_id: Uuid,
    role: Role,
    portal_user_id: Uuid,
    patient_id: Uuid,
) -> Result<bool, Response> {
    if role != Role::Concierge {
        return Ok(false);
    }
    if !portal_has_active_patient_access(&state.db, portal_user_id, patient_id)
        .await
        .map_err(|error| failed(error, "check portal login for a concierge in the call"))?
        || !patient_processing_allows(state, patient_id).await?
    {
        return Ok(false);
    }
    if crate::access::staff_user_denied_patient_view(&state.db, user_id, role, patient_id)
        .await
        .map_err(|error| failed(error, "check explicit deny for a concierge in the call"))?
    {
        return Ok(false);
    }
    let auth = synthetic_auth(user_id, role, Some(patient_id));
    patients::has_patient_access(state, &auth, patient_id).await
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
    if let Some(appointment_id) = parties.appointment_id {
        let Some(appt) = load_online_appointment(&state.db, appointment_id)
            .await
            .map_err(|error| failed(error, "load appointment for video call access"))?
        else {
            return Ok(false);
        };
        if !appt.is_callable_online() || !appt.is_within_join_window(Utc::now()) {
            return Ok(false);
        }
        return person_may_take_part_in_appointment_active(state, &appt, user_id, role).await;
    }

    if let Some(lead_id) = parties.lead_id {
        if let Some(patient_id) = parties.patient_id {
            return person_may_take_part_after_conversion(
                state, parties, patient_id, user_id, role,
            )
            .await;
        }
        if counts_as_staff(role) {
            if !staff_role_may_take_part(role, Role::can) || !role.can(Capability::LeadsView) {
                return Ok(false);
            }
            return lead_is_active_for_portal(&state.db, lead_id)
                .await
                .map_err(|error| failed(error, "check active lead for video call"));
        }
        return portal_has_active_lead_access(&state.db, user_id, lead_id)
            .await
            .map_err(|error| failed(error, "check portal lead access for video call"));
    }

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
        if !chat_rule_resolves(state, user_id, role, portal_user_id, patient_id).await?
            && !concierge_may_sit_in(state, user_id, role, portal_user_id, patient_id).await?
        {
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

/// The rule of a lead call whose lead became `patient_id` while people were
/// talking: the lead's own checks no longer apply, the patient's do. A portal
/// login needs its active link to the patient (several guardians may stay); a
/// staff member needs the lead right they came with, a role with patient chat
/// and access to the patient. The restriction of processing and the closed
/// cabinet apply to both sides.
async fn person_may_take_part_after_conversion(
    state: &AppState,
    parties: &CallParties,
    patient_id: Uuid,
    user_id: Uuid,
    role: Role,
) -> Result<bool, Response> {
    if !patient_processing_allows(state, patient_id).await? {
        return Ok(false);
    }
    if !counts_as_staff(role) {
        if !portal_has_active_patient_access(&state.db, user_id, patient_id)
            .await
            .map_err(|error| failed(error, "check portal access after lead conversion"))?
        {
            return Ok(false);
        }
        let gate = patient_portal_closure::gate_for(state, patient_id).await?;
        return Ok(!gate.is_closed()
            || parties
                .staff
                .iter()
                .any(|staff_id| gate.allows_id("chat", *staff_id)));
    }
    if !staff_role_may_take_part(role, Role::can)
        || !role.can(Capability::LeadsView)
        || !role_can_chat_with_patients(role)
        || !cabinet_allows_direct_call(state, patient_id, user_id).await?
    {
        return Ok(false);
    }
    let auth = synthetic_auth(user_id, role, Some(patient_id));
    patients::has_patient_access(state, &auth, patient_id).await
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

/// Same rule as [`participant_may_stay`], using a preloaded answer whether the
/// session is live so multi-call endpoints (`/active`, `/recent`)
/// check caller liveness once per request and skip party/chat/cabinet queries
/// on staff-only open calls (`patient_id.is_none()`).
pub async fn participant_may_stay_with_live_session(
    state: &AppState,
    call: &CallRow,
    user_id: Uuid,
    role: Role,
    has_live_session: bool,
) -> Result<bool, Response> {
    participant_may_stay_with_live_session_at(
        state,
        call,
        user_id,
        role,
        has_live_session,
        Utc::now(),
    )
    .await
}

async fn participant_may_stay_with_live_session_at(
    state: &AppState,
    call: &CallRow,
    user_id: Uuid,
    role: Role,
    has_live_session: bool,
    now: DateTime<Utc>,
) -> Result<bool, Response> {
    if !has_live_session {
        return Ok(false);
    }
    if call.kind == "appointment" || call.appointment_id.is_some() {
        let Some(appointment_id) = call.appointment_id else {
            return Ok(false);
        };
        let Some(appt) = load_online_appointment(&state.db, appointment_id)
            .await
            .map_err(|error| failed(error, "load appointment for live video call access"))?
        else {
            return Ok(false);
        };
        if !appt.is_callable_online() || !appt.is_within_join_window(now) {
            return Ok(false);
        }
        return person_may_take_part_in_appointment_active(state, &appt, user_id, role).await;
    }
    if let Some(lead_id) = call.lead_id {
        if call.patient_id.is_some() {
            let parties = load_parties(state, call).await?;
            return person_may_take_part_active(state, &parties, user_id, role, None).await;
        }
        if counts_as_staff(role) {
            if !staff_role_may_take_part(role, Role::can) || !role.can(Capability::LeadsView) {
                return Ok(false);
            }
            return lead_is_active_for_portal(&state.db, lead_id)
                .await
                .map_err(|error| failed(error, "check active lead for live video call"));
        }
        return portal_has_active_lead_access(&state.db, user_id, lead_id)
            .await
            .map_err(|error| failed(error, "check portal lead access for live video call"));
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

/// Whether the caller of a request may take part in `call`: their own session
/// must be live, then the access rule. The session that joined earlier may
/// have expired or been signed out in another browser; that decides about the
/// connection it holds ([`participant_may_stay`]), not about this request.
pub async fn caller_may_stay(
    state: &AppState,
    call: &CallRow,
    auth: &AuthUser,
) -> Result<bool, Response> {
    let live = session_family_is_live(state, auth.user_id, auth.family_id).await?;
    participant_may_stay_with_live_session(state, call, auth.user_id, auth.role, live).await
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
/// and still have access to `call.patient_id` (no revocation or explicit DENY),
/// or `LeadsView` for an unconverted lead call; portal logins must still hold
/// an active, non-adult guardian link to the call's patient (or active lead
/// access when not yet converted).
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
        if call.kind == "appointment"
            && let Some(patient_id) = call.patient_id
        {
            if !role_can_chat_with_patients(auth.role) {
                return Ok(false);
            }
            if crate::access::staff_user_denied_patient_view(
                &state.db,
                auth.user_id,
                auth.role,
                patient_id,
            )
            .await
            .map_err(|error| failed(error, "check explicit deny for ended appointment call"))?
            {
                return Ok(false);
            }
            if patients::has_patient_access(state, auth, patient_id).await? {
                return Ok(true);
            }
            if let Some(appointment_id) = call.appointment_id
                && let Some(appt) = load_online_appointment(&state.db, appointment_id)
                    .await
                    .map_err(|error| failed(error, "load ended appointment call"))?
            {
                return Ok(appt.owner_user_id == Some(auth.user_id)
                    || appt.has_non_declined_interpreter(auth.user_id));
            }
            return Ok(false);
        }
        if let Some(patient_id) = call.patient_id {
            return patients::has_patient_access(state, auth, patient_id).await;
        }
        if call.lead_id.is_some() {
            return Ok(auth.role.can(Capability::LeadsView));
        }
        return Ok(true);
    }
    if let Some(patient_id) = call.patient_id {
        let today = crate::app_time::today();
        return sqlx::query_scalar(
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
        .map_err(|error| failed(error, "check ended video call portal access"));
    }
    if let Some(lead_id) = call.lead_id {
        return portal_has_active_lead_access(&state.db, auth.user_id, lead_id)
            .await
            .map_err(|error| failed(error, "check ended lead video call portal access"));
    }
    Ok(false)
}

/// Whether `user_id` may (still) take part in `call`: an active account with
/// a live bound session, then [`person_may_take_part`] with the person's own
/// `invited_by`. Judges the connection a join bound, without a request (the
/// reconciler and the webhook); requests use [`caller_may_stay`].
pub async fn participant_may_stay(
    state: &AppState,
    call: &CallRow,
    user_id: Uuid,
    role: Role,
) -> Result<bool, Response> {
    participant_may_stay_at(state, call, user_id, role, Utc::now()).await
}

/// Same as [`participant_may_stay`], evaluating appointment time windows at `now`
/// (used by the reconciler so simulated clock ticks stay consistent).
pub async fn participant_may_stay_at(
    state: &AppState,
    call: &CallRow,
    user_id: Uuid,
    role: Role,
    now: DateTime<Utc>,
) -> Result<bool, Response> {
    let has_live_session = participant_session_is_live(state, call.id, user_id).await?;
    participant_may_stay_with_live_session_at(state, call, user_id, role, has_live_session, now)
        .await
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

    #[test]
    fn online_appointment_chat_roles_exclude_assistant_billing_sales_and_it_admin() {
        for allowed in [
            Role::Ceo,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Concierge,
        ] {
            assert!(role_can_chat_with_patients(allowed), "{allowed:?}");
        }
        for denied in [
            Role::CeoAssistant,
            Role::Billing,
            Role::Sales,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(!role_can_chat_with_patients(denied), "{denied:?}");
        }
    }

    #[test]
    fn online_appointment_window_uses_berlin_time_and_eligibility_flags() {
        use chrono::TimeZone;

        let mut appt = OnlineAppointment {
            id: Uuid::nil(),
            patient_id: Uuid::nil(),
            appointment_type: "medical".into(),
            date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
            end_date: None,
            time_start: Some(NaiveTime::from_hms_opt(10, 0, 0).unwrap()),
            time_end: Some(NaiveTime::from_hms_opt(11, 0, 0).unwrap()),
            all_day: false,
            is_online: true,
            status: "confirmed".into(),
            owner_user_id: None,
            created_by: None,
            interpreter_id: None,
            interpreter_response: None,
            portal_released_at: Some(Utc::now()),
            patient_is_active: true,
            patient_lifecycle_status: "active".into(),
            patient_name: None,
        };
        assert!(appt.is_callable_online());

        // 2026-12-15 is CET (UTC+1): 10:00..11:00 Berlin = 09:00..10:00 UTC.
        // Join window: 08:45..11:00 UTC.
        assert!(
            !appt.is_within_join_window(Utc.with_ymd_and_hms(2026, 12, 15, 8, 44, 59).unwrap())
        );
        assert!(appt.is_within_join_window(Utc.with_ymd_and_hms(2026, 12, 15, 8, 45, 0).unwrap()));
        assert!(appt.is_within_join_window(Utc.with_ymd_and_hms(2026, 12, 15, 11, 0, 0).unwrap()));
        assert!(!appt.is_within_join_window(Utc.with_ymd_and_hms(2026, 12, 15, 11, 0, 1).unwrap()));

        appt.status = "cancelled".into();
        assert!(!appt.is_callable_online());
        appt.status = "confirmed".into();
        appt.appointment_type = "internal".into();
        assert!(!appt.is_callable_online());
        appt.appointment_type = "non_medical".into();
        assert!(appt.is_callable_online());
        appt.all_day = true;
        assert!(!appt.is_callable_online());
        appt.all_day = false;
        appt.is_online = false;
        assert!(!appt.is_callable_online());

        let interpreter = Uuid::new_v4();
        appt.interpreter_id = Some(interpreter);
        appt.interpreter_response = Some("accepted".into());
        assert!(appt.has_non_declined_interpreter(interpreter));
        assert!(!appt.is_declined_interpreter(interpreter));
        appt.interpreter_response = Some("declined".into());
        assert!(!appt.has_non_declined_interpreter(interpreter));
        assert!(appt.is_declined_interpreter(interpreter));
    }
}
