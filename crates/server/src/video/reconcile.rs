//! The once-a-minute reconciler: makes GMED's picture of every open call
//! follow the media rooms and cleans up what a lost webhook, a restart or a
//! revoked permission leaves behind. A person who lost the right to a call
//! is out of the room within about a minute.
//!
//! One tick lists LiveKit's rooms once; when that fails, only the age rules
//! (1) and (2) run for each call and nothing is asked of LiveKit per call; a
//! close still goes through `after_close`, whose failed room deletion is
//! only logged. A call whose participant list LiveKit could not give meets
//! the same two rules only. The presence rules (4a) and (4b) run only in a
//! tick that listed the call's participants: unrepaired presence rows may
//! miss a person who is talking. Otherwise, per open call, in this order:
//! 1. older than 4 h → closed as `timeout`;
//! 2. never started (no staff join) and older than 5 min → `missed` (it
//!    never rang, so nobody gets a missed notice);
//! 3. started more than 2 min ago and its room is gone → `completed` when two
//!    people were ever in it, otherwise `missed`;
//! 4. presence rows made equal to LiveKit's participants, by session (a
//!    closed row of a session LiveKit still lists is reopened); a connected
//!    identity that is not a participant is disconnected; then (4a) a call
//!    started 2 min ago or more in which no staff member was ever connected
//!    (took a token, never entered) → `missed`, and deleting the room
//!    disconnects whoever waits there; (4b) a call that has rung 2 min or
//!    more (from the first staff join or a later invitation that was not
//!    declined, 10 min in all) in which fewer than two different
//!    people ever had a presence row, and LiveKit lists fewer than two
//!    participants now → `missed`: nobody answered;
//! 5. a connected participant who may no longer take part is disconnected,
//!    their presence closed and `video_call_participant_removed` written;
//! 6. started, no staff member connected and the last one left 60 s ago or
//!    more → `staff_left`.
//!
//! Every close but the 4 h limit is decided again under the call row's lock,
//! from the presence rows as they are then: somebody may have connected since
//! the tick read them. While a person holds a fresh join token the close waits
//! ([`lifecycle::close_waits_for_joining`]), 3 min at most.
//!
//! A call that was closed skips the later steps; a failure in one call is
//! logged with its id and the other calls go on. Last, every `gmed-` room
//! that belongs to no open call is deleted. Two backend instances never run
//! a tick at the same time (a Postgres session advisory lock). Logs carry
//! call ids only: no room name, token or name.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::{Connection as _, PgConnection, Row};
use uuid::Uuid;

use super::access::{self, counts_as_staff};
use super::lifecycle::{self, CALL_COLUMNS, CallRow, EndReason, LeaveOutcome, call_from_row};
use super::{LiveKitError, VideoService, notify};
use crate::state::AppState;
use gmed_domain::role::Role;

/// Key of the session advisory lock one tick holds.
pub const TICK_LOCK_KEY: i64 = 0x4756_4944_454f_5243;

const FIRST_TICK_AFTER: Duration = Duration::from_secs(30);
const TICK_EVERY: Duration = Duration::from_secs(60);
const ROOM_PREFIX: &str = "gmed-";
/// Audit reason of a participant the reconciler disconnected.
pub(super) const REMOVAL_REASON: &str = "access_lost";

fn max_call_age() -> chrono::Duration {
    chrono::Duration::hours(4)
}

fn unentered_limit() -> chrono::Duration {
    chrono::Duration::minutes(5)
}

/// How long after the first staff join a missing room is still expected to
/// appear (the join token lives 2 minutes).
fn room_grace() -> chrono::Duration {
    chrono::Duration::minutes(2)
}

fn staff_grace() -> chrono::Duration {
    chrono::Duration::seconds(60)
}

/// How long a call rings, from the first staff join or the newest invitation,
/// before nobody answering closes it as `missed`.
fn no_answer_limit() -> chrono::Duration {
    chrono::Duration::minutes(2)
}

/// How long a call may ring in all, however often people are invited again.
fn total_ring_limit() -> chrono::Duration {
    chrono::Duration::minutes(10)
}

/// What one tick did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileOutcome {
    /// Nothing was looked at: video is off, another instance holds the
    /// tick or the call list could not be read.
    pub skipped: bool,
    /// LiveKit's rooms could not be listed: only the rules that need the
    /// database alone ran.
    pub livekit_unreachable: bool,
    pub closed_timeout: usize,
    pub closed_missed: usize,
    pub closed_completed: usize,
    pub closed_staff_left: usize,
    pub closed_appointment_changed: usize,
    pub presence_added: usize,
    /// Closed rows of sessions LiveKit still listed, reopened.
    pub presence_reopened: usize,
    pub presence_closed: usize,
    /// Participants disconnected because they may no longer take part.
    pub participants_removed: usize,
    /// Connected identities that are not participants of the call.
    pub strangers_removed: usize,
    pub rooms_deleted: usize,
    /// Calls whose handling failed this tick (logged with the call id).
    pub failed_calls: usize,
}

impl ReconcileOutcome {
    /// Whether the tick changed anything.
    pub fn changed(&self) -> bool {
        self.closed_timeout
            + self.closed_missed
            + self.closed_completed
            + self.closed_staff_left
            + self.closed_appointment_changed
            + self.presence_added
            + self.presence_reopened
            + self.presence_closed
            + self.participants_removed
            + self.strangers_removed
            + self.rooms_deleted
            > 0
    }

    fn count_close(&mut self, reason: EndReason) {
        match reason {
            EndReason::Timeout => self.closed_timeout += 1,
            EndReason::Missed => self.closed_missed += 1,
            EndReason::Completed => self.closed_completed += 1,
            EndReason::StaffLeft => self.closed_staff_left += 1,
            EndReason::AppointmentChanged => self.closed_appointment_changed += 1,
            _ => {}
        }
    }
}

/// Starts the reconciler: first tick after 30 s, then every 60 s. Does
/// nothing while video is off (the setting is fixed at startup).
pub fn spawn(state: AppState) {
    if state.video.is_none() {
        return;
    }
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_TICK_AFTER).await;
        let mut ticker = tokio::time::interval(TICK_EVERY);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let outcome = reconcile_open_calls(&state, Utc::now()).await;
            if outcome.changed() {
                tracing::debug!(?outcome, "reconciled video calls");
            }
        }
    });
}

/// One tick at `now` (tests pass a later `now` instead of waiting).
pub async fn reconcile_open_calls(state: &AppState, now: DateTime<Utc>) -> ReconcileOutcome {
    let mut outcome = ReconcileOutcome::default();
    let Some(video) = state.video.clone() else {
        outcome.skipped = true;
        return outcome;
    };
    let lock = match TickLock::try_acquire(&state.db).await {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            outcome.skipped = true;
            return outcome;
        }
        Err(error) => {
            tracing::warn!(%error, "take the video call reconcile lock");
            outcome.skipped = true;
            return outcome;
        }
    };
    run_tick(state, &video, now, &mut outcome).await;
    lock.release().await;
    outcome
}

async fn run_tick(
    state: &AppState,
    video: &Arc<VideoService>,
    now: DateTime<Utc>,
    outcome: &mut ReconcileOutcome,
) {
    // Rooms first, calls second: a call created during the tick is never
    // taken for the owner-less room of an older list. Without the list only
    // the age rules run: nothing is asked of LiveKit per call and no
    // room is taken for an orphan.
    let rooms = match video.list_rooms().await {
        Ok(rooms) => Some(rooms),
        Err(error) => {
            tracing::warn!(%error, "list LiveKit rooms; only the age rules run this tick");
            outcome.livekit_unreachable = true;
            None
        }
    };
    let calls = match open_calls(state).await {
        Ok(calls) => calls,
        Err(error) => {
            tracing::error!(%error, "load open video calls; reconcile tick skipped");
            outcome.skipped = true;
            return;
        }
    };
    let listed: Option<HashSet<&str>> = rooms
        .as_ref()
        .map(|rooms| rooms.iter().map(String::as_str).collect());
    let mut closed_rooms = HashSet::new();
    for call in &calls {
        let result = match &listed {
            Some(listed) => {
                let room_listed = listed.contains(call.room_name.as_str());
                reconcile_call(state, video, call, room_listed, now, outcome).await
            }
            None => database_rules(state, call, now).await,
        };
        match result {
            Ok(Some(reason)) => {
                outcome.count_close(reason);
                closed_rooms.insert(call.room_name.as_str());
            }
            Ok(None) => {}
            Err(error) => {
                outcome.failed_calls += 1;
                tracing::warn!(call_id = %call.id, %error, "reconcile a video call");
            }
        }
    }
    let Some(rooms) = &rooms else {
        return;
    };
    let orphans: Vec<String> = rooms
        .iter()
        .filter(|room| room.starts_with(ROOM_PREFIX) && !closed_rooms.contains(room.as_str()))
        .cloned()
        .collect();
    delete_orphan_rooms(state, video, orphans, outcome).await;
}

/// Why one call could not be reconciled. Carries no room name.
enum CallError {
    Database(sqlx::Error),
    LiveKit(LiveKitError),
}

impl fmt::Display for CallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(formatter, "database: {error}"),
            Self::LiveKit(error) => write!(formatter, "livekit: {error}"),
        }
    }
}

impl From<sqlx::Error> for CallError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<LiveKitError> for CallError {
    fn from(error: LiveKitError) -> Self {
        Self::LiveKit(error)
    }
}

enum AppointmentValidity {
    NotAppointment,
    Valid { start_utc: DateTime<Utc> },
    Invalid,
}

async fn check_appointment_call(
    db: impl sqlx::PgExecutor<'_>,
    call: &CallRow,
    now: DateTime<Utc>,
) -> Result<AppointmentValidity, CallError> {
    if call.kind != "appointment" {
        return Ok(AppointmentValidity::NotAppointment);
    }
    let Some(appointment_id) = call.appointment_id else {
        return Ok(AppointmentValidity::Invalid);
    };
    let Some(appt) = access::load_online_appointment(db, appointment_id).await? else {
        return Ok(AppointmentValidity::Invalid);
    };
    if !appt.is_callable_online() || !appt.is_within_join_window(now) {
        return Ok(AppointmentValidity::Invalid);
    }
    let Some((start_utc, _)) = appt.window_utc() else {
        return Ok(AppointmentValidity::Invalid);
    };
    Ok(AppointmentValidity::Valid { start_utc })
}

/// Rules (1) and (2), which need the call row alone.
fn age_rule(call: &CallRow, now: DateTime<Utc>) -> Option<EndReason> {
    // (1) Too long.
    if now - call.created_at > max_call_age() {
        return Some(EndReason::Timeout);
    }
    // (2) Nobody entered: no token was ever issued, so no room to ask.
    // Online-appointment calls allow a patient to wait up to 15 min before
    // start (and stay open while within the appointment join window).
    if call.kind != "appointment"
        && call.staff_joined_at.is_none()
        && now - call.created_at > unentered_limit()
    {
        return Some(EndReason::Missed);
    }
    None
}

/// The rules a tick runs without LiveKit (its rooms could not be listed):
/// appointment validity and the age rules (1) and (2) only. The presence rows
/// nobody could repair may miss a person who is talking (the join token is
/// signed locally), so (4a) and (4b) wait for a tick that lists the call's
/// participants.
async fn database_rules(
    state: &AppState,
    call: &CallRow,
    now: DateTime<Utc>,
) -> Result<Option<EndReason>, CallError> {
    if matches!(
        check_appointment_call(&state.db, call, now).await?,
        AppointmentValidity::Invalid
    ) {
        return close_changed_appointment(state, call.id, now).await;
    }
    match age_rule(call, now) {
        Some(reason) => close_by_age(state, call, reason, now).await,
        None => Ok(None),
    }
}

/// Rules (1)–(6) for one open call. `Some(reason)` when this tick closed it.
async fn reconcile_call(
    state: &AppState,
    video: &VideoService,
    call: &CallRow,
    room_listed: bool,
    now: DateTime<Utc>,
    outcome: &mut ReconcileOutcome,
) -> Result<Option<EndReason>, CallError> {
    let appointment_start_utc = match check_appointment_call(&state.db, call, now).await? {
        AppointmentValidity::Invalid => {
            return close_changed_appointment(state, call.id, now).await;
        }
        AppointmentValidity::Valid { start_utc } => Some(start_utc),
        AppointmentValidity::NotAppointment => None,
    };
    if let Some(reason) = age_rule(call, now) {
        return close_by_age(state, call, reason, now).await;
    }
    // (3) The room is gone and the `room_finished` webhook did not come.
    if let Some(staff_joined_at) = call.staff_joined_at
        && !room_listed
        && now - staff_joined_at > room_grace()
    {
        let closed = lifecycle::close_finished_call(state, call.id, now).await?;
        return Ok(closed.and_then(|closed| closed.end_reason));
    }

    // (4)–(6). A change already made is announced even when a later step
    // fails: the next tick would find nothing left to change and never tell.
    let mut progress = Progress::default();
    let result = sync_call(
        state,
        video,
        call,
        appointment_start_utc,
        now,
        outcome,
        &mut progress,
    )
    .await;
    if progress.changed && !matches!(result, Ok(Some(_))) {
        notify::changed(state, call.id).await;
    }
    if progress.failed && result.is_ok() {
        outcome.failed_calls += 1;
    }
    // A failed participant list ends the call's turn here: the age rules
    // above already ran, and (4a)/(4b) wait for a tick that lists them.
    result
}

/// What rules (4)–(6) did to one call so far.
#[derive(Default)]
struct Progress {
    /// Presence changed or somebody was removed.
    changed: bool,
    /// A step for one person failed (logged); the others went on.
    failed: bool,
    /// A step of the presence sync (rule 4) failed: the presence rows may
    /// not show who is connected, so rules (4a) and (6) wait a tick.
    sync_failed: bool,
}

impl Progress {
    fn failed(&mut self, call_id: Uuid, step: &'static str, error: &CallError) {
        self.failed = true;
        tracing::warn!(%call_id, step, %error, "reconcile a video call");
    }

    fn sync_failed(&mut self, call_id: Uuid, step: &'static str, error: &CallError) {
        self.sync_failed = true;
        self.failed(call_id, step, error);
    }
}

/// Whether rules (4a) and (6) may judge the staff side from the presence
/// rows this tick: not when LiveKit listed a staff participant right now
/// (whatever the presence write did), nor after a failed presence sync.
fn staff_rows_are_trusted(listed_staff: bool, sync_failed: bool) -> bool {
    !listed_staff && !sync_failed
}

/// Rule (4a): started at least 2 min before `now` and no staff member was
/// ever connected.
fn staff_never_entered(
    staff_joined_at: DateTime<Utc>,
    now: DateTime<Utc>,
    trusted: bool,
    staff: &StaffPresence,
) -> bool {
    trusted && now - staff_joined_at >= room_grace() && !staff.ever
}

/// Rule (4b): the call has rung for at least 2 min before `now` (since
/// `ring_since`) and nobody answered: fewer than two different people ever had a presence row, and
/// LiveKit lists fewer than two participants right now (`listed_people`, 0
/// when it was not asked), so a second person whose presence write failed
/// keeps the call open.
fn ring_unanswered(
    ring_since: DateTime<Utc>,
    now: DateTime<Utc>,
    people_ever: i64,
    listed_people: usize,
) -> bool {
    now - ring_since >= no_answer_limit() && people_ever < 2 && listed_people < 2
}

/// Reference timestamp for rule (4b) (`ring_unanswered`): for online
/// appointments, never earlier than `appointment_start_utc` so staff joining
/// early does not close the call before the appointment begins + 2 min. A
/// later invitation (`newest_invitation`, of people who have not declined)
/// rings its full time, but the call as a whole not longer than
/// [`total_ring_limit`].
fn effective_ring_since(
    staff_joined_at: DateTime<Utc>,
    appointment_start_utc: Option<DateTime<Utc>>,
    newest_invitation: Option<DateTime<Utc>>,
) -> DateTime<Utc> {
    let first = appointment_start_utc.map_or(staff_joined_at, |start| staff_joined_at.max(start));
    let latest = first + (total_ring_limit() - no_answer_limit());
    newest_invitation.map_or(first, |invited| invited.clamp(first, latest))
}

/// Rule (6): staff were in the call, none is connected and the last one left
/// at least 60 s before `now`.
fn staff_left_for_good(now: DateTime<Utc>, trusted: bool, staff: &StaffPresence) -> bool {
    trusted && staff.gone_since(now)
}

/// Rules (4)–(6). A failure that concerns one person (one join or leave to
/// record, one disconnect) is logged and the others go on; a failure to read
/// the call's state or LiveKit's participant list ends the call's turn.
async fn sync_call(
    state: &AppState,
    video: &VideoService,
    call: &CallRow,
    appointment_start_utc: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    outcome: &mut ReconcileOutcome,
    progress: &mut Progress,
) -> Result<Option<EndReason>, CallError> {
    let participants = participant_roles(state, call.id).await?;

    // (4) Presence follows LiveKit. The open rows are read before LiveKit is
    // asked, so a join recorded meanwhile is not taken for a stale row.
    let before = open_presence(state, call.id).await?;
    let in_room = video.list_participants(&call.room_name).await?;
    let open_sessions: HashSet<&str> = before.iter().map(|(_, sid)| sid.as_str()).collect();
    let listed_sessions: HashSet<&str> = in_room
        .iter()
        .map(|connection| connection.session_id.as_str())
        .collect();
    let mut strangers = BTreeSet::new();
    let mut connected = BTreeSet::new();
    let mut listed_staff = false;
    for connection in &in_room {
        let Some(user_id) = connection.user_id else {
            tracing::warn!(call_id = %call.id, "non-UUID identity detected in LiveKit room");
            strangers.insert(connection.identity.clone());
            continue;
        };
        let Some(role) = participants.get(&user_id) else {
            strangers.insert(connection.identity.clone());
            continue;
        };
        listed_staff |= role.is_some_and(counts_as_staff);
        connected.insert(user_id);
        if open_sessions.contains(connection.session_id.as_str()) {
            continue;
        }
        match lifecycle::record_join(state, call.id, user_id, &connection.session_id, now).await {
            Ok(true) => {
                outcome.presence_added += 1;
                progress.changed = true;
            }
            // The session has a row, closed: LiveKit's list is the truth.
            Ok(false) => {
                match lifecycle::reopen_presence(state, call.id, user_id, &connection.session_id)
                    .await
                {
                    Ok(true) => {
                        outcome.presence_reopened += 1;
                        progress.changed = true;
                    }
                    Ok(false) => {}
                    Err(error) => {
                        progress.sync_failed(call.id, "reopen a presence", &CallError::from(error));
                    }
                }
            }
            Err(error) => progress.sync_failed(call.id, "record a join", &CallError::from(error)),
        }
    }
    for stranger in strangers {
        match video
            .remove_participant_identity(&call.room_name, &stranger)
            .await
        {
            Ok(()) => outcome.strangers_removed += 1,
            Err(error) => progress.sync_failed(
                call.id,
                "disconnect a non-participant",
                &CallError::from(error),
            ),
        }
    }
    for (user_id, session_id) in &before {
        if listed_sessions.contains(session_id.as_str()) {
            continue;
        }
        match lifecycle::record_leave(state, call.id, *user_id, Some(session_id), now).await {
            Ok(LeaveOutcome::StillOpen) => {
                outcome.presence_closed += 1;
                progress.changed = true;
            }
            // Closed meanwhile (a webhook or a request): nothing left to do.
            Ok(LeaveOutcome::NotOpen | LeaveOutcome::Closed(_)) => return Ok(None),
            Err(error) => progress.sync_failed(call.id, "record a leave", &CallError::from(error)),
        }
    }

    let room = RoomView {
        trusted: staff_rows_are_trusted(listed_staff, progress.sync_failed),
        listed_people: connected.len(),
        appointment_start_utc,
    };

    // (4a) A staff member took a token but never connected: whoever waits in
    // the room would wait for nobody until the 4 h limit.
    if let Some(reason) =
        close_if_due(state, call, CloseRule::StaffNeverEntered, &room, now).await?
    {
        return Ok(Some(reason));
    }

    // (4b) Nobody answered the ring: the caller would wait until the 4 h
    // limit. `connected` holds the participants LiveKit lists right now.
    if let Some(reason) = close_if_due(state, call, CloseRule::RingUnanswered, &room, now).await? {
        return Ok(Some(reason));
    }

    // (5) Everybody connected must still have the right to the call. A
    // failure of the check itself removes nobody; the presence of a person
    // LiveKit could not disconnect stays as it is, for the next tick.
    connected.extend(
        open_presence(state, call.id)
            .await?
            .into_iter()
            .map(|(user_id, _)| user_id),
    );
    for user_id in connected {
        let may_stay = match participants.get(&user_id).copied().flatten() {
            // Fail closed: an unreadable or missing role cannot stay in a medical call.
            None => Ok(false),
            Some(role) => access::participant_may_stay_at(state, call, user_id, role, now).await,
        };
        match may_stay {
            Ok(true) => {}
            Ok(false) => {
                if let Err(error) = video.remove_participant(&call.room_name, user_id).await {
                    progress.failed(call.id, "disconnect a participant", &CallError::from(error));
                    continue;
                }
                match lifecycle::record_removal(state, call.id, user_id, REMOVAL_REASON, now).await
                {
                    Ok(true) => {
                        outcome.participants_removed += 1;
                        progress.changed = true;
                    }
                    Ok(false) => {}
                    Err(error) => {
                        progress.failed(call.id, "record a removal", &CallError::from(error));
                    }
                }
            }
            Err(_) => {
                tracing::warn!(
                    call_id = %call.id,
                    "video call access check failed; participant kept this tick"
                );
            }
        }
    }

    // (6) The last staff member left and did not come back.
    close_if_due(state, call, CloseRule::StaffLeft, &room, now).await
}

/// The closes that depend on who entered the call and when.
#[derive(Debug, Clone, Copy)]
enum CloseRule {
    /// Rule (2).
    NeverStarted,
    /// Rule (4a).
    StaffNeverEntered,
    /// Rule (4b).
    RingUnanswered,
    /// Rule (6).
    StaffLeft,
}

impl CloseRule {
    fn reason(self) -> EndReason {
        match self {
            Self::NeverStarted | Self::StaffNeverEntered | Self::RingUnanswered => {
                EndReason::Missed
            }
            Self::StaffLeft => EndReason::StaffLeft,
        }
    }
}

/// What the tick knows besides the database.
struct RoomView {
    /// [`staff_rows_are_trusted`].
    trusted: bool,
    /// Participants of the call LiveKit listed.
    listed_people: usize,
    appointment_start_utc: Option<DateTime<Utc>>,
}

/// Since when `rule` asks to close `call`; `None` when it does not.
async fn close_due_since(
    conn: &mut PgConnection,
    call: &CallRow,
    rule: CloseRule,
    room: &RoomView,
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    if matches!(rule, CloseRule::NeverStarted) {
        return Ok((age_rule(call, now) == Some(EndReason::Missed))
            .then(|| call.created_at + unentered_limit()));
    }
    let Some(staff_joined_at) = call.staff_joined_at else {
        return Ok(None);
    };
    Ok(match rule {
        CloseRule::NeverStarted => None,
        CloseRule::StaffNeverEntered => {
            let staff = staff_presence(conn, call.id).await?;
            staff_never_entered(staff_joined_at, now, room.trusted, &staff)
                .then(|| staff_joined_at + room_grace())
        }
        CloseRule::RingUnanswered => {
            let (people_ever, newest_invitation) = ring_facts(conn, call.id).await?;
            let since = effective_ring_since(
                staff_joined_at,
                room.appointment_start_utc,
                newest_invitation,
            );
            ring_unanswered(since, now, people_ever, room.listed_people)
                .then(|| since + no_answer_limit())
        }
        CloseRule::StaffLeft => {
            let staff = staff_presence(conn, call.id).await?;
            staff_left_for_good(now, room.trusted, &staff)
                .then(|| staff.last_left.unwrap_or(now) + staff_grace())
        }
    })
}

/// Closes the call when `rule` still asks for it under the call row's lock and
/// nobody is just joining. The first look without the lock keeps the tick from
/// locking every open call.
async fn close_if_due(
    state: &AppState,
    call: &CallRow,
    rule: CloseRule,
    room: &RoomView,
    now: DateTime<Utc>,
) -> Result<Option<EndReason>, CallError> {
    let mut conn = state.db.acquire().await?;
    let due = close_due_since(&mut conn, call, rule, room, now).await?;
    drop(conn);
    if due.is_none() {
        return Ok(None);
    }

    let mut tx = state.db.begin().await?;
    let Some(locked) = lifecycle::lock_call(&mut tx, call.id)
        .await?
        .filter(CallRow::is_open)
    else {
        return Ok(None);
    };
    let Some(due_since) = close_due_since(&mut tx, &locked, rule, room, now).await? else {
        return Ok(None);
    };
    if lifecycle::close_waits_for_joining(&mut tx, call.id, due_since, now).await? {
        return Ok(None);
    }
    let reason = rule.reason();
    let closed = lifecycle::close_call_in_tx(&mut tx, call.id, reason, None).await?;
    tx.commit().await?;
    let Some(closed) = closed else {
        return Ok(None);
    };
    lifecycle::after_close(state, &closed).await;
    Ok(Some(reason))
}

/// Rules (1) and (2): the 4 h limit closes whatever happens in the call, a
/// call nobody started only when still nobody did.
async fn close_by_age(
    state: &AppState,
    call: &CallRow,
    reason: EndReason,
    now: DateTime<Utc>,
) -> Result<Option<EndReason>, CallError> {
    if reason == EndReason::Timeout {
        return close(state, call.id, reason).await;
    }
    let room = RoomView {
        trusted: false,
        listed_people: 0,
        appointment_start_utc: None,
    };
    close_if_due(state, call, CloseRule::NeverStarted, &room, now).await
}

/// Closes a call whose online appointment no longer allows it, unless the
/// appointment does again under the call row's lock.
async fn close_changed_appointment(
    state: &AppState,
    call_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<EndReason>, CallError> {
    let mut tx = state.db.begin().await?;
    let Some(locked) = lifecycle::lock_call(&mut tx, call_id)
        .await?
        .filter(CallRow::is_open)
    else {
        return Ok(None);
    };
    if !matches!(
        check_appointment_call(&mut *tx, &locked, now).await?,
        AppointmentValidity::Invalid
    ) {
        return Ok(None);
    }
    let reason = EndReason::AppointmentChanged;
    let closed = lifecycle::close_call_in_tx(&mut tx, call_id, reason, None).await?;
    tx.commit().await?;
    let Some(closed) = closed else {
        return Ok(None);
    };
    lifecycle::after_close(state, &closed).await;
    Ok(Some(reason))
}

async fn close(
    state: &AppState,
    call_id: Uuid,
    reason: EndReason,
) -> Result<Option<EndReason>, CallError> {
    let closed = lifecycle::close_call(state, call_id, reason, None).await?;
    Ok(closed.then_some(reason))
}

async fn open_calls(state: &AppState) -> Result<Vec<CallRow>, sqlx::Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls
         WHERE ended_at IS NULL
         ORDER BY created_at, id"
    )))
    .fetch_all(&state.db)
    .await?;
    Ok(rows.iter().map(call_from_row).collect())
}

/// Every participant of the call (membership from the participants table
/// alone) with the role of their account; `None` for a role that does not
/// parse, which then counts as not staff.
async fn participant_roles(
    state: &AppState,
    call_id: Uuid,
) -> Result<HashMap<Uuid, Option<Role>>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT p.user_id, u.role
           FROM video_call_participants p
           LEFT JOIN users u ON u.id = p.user_id
           WHERE p.call_id = $1"#,
    )
    .bind(call_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let user_id: Uuid = row.get("user_id");
            let role = row
                .get::<Option<String>, _>("role")
                .as_deref()
                .and_then(Role::parse);
            if role.is_none() {
                tracing::warn!(%user_id, "video call participant with an unreadable role");
            }
            (user_id, role)
        })
        .collect())
}

/// `(user_id, session_id)` of the call's open presence rows.
async fn open_presence(
    state: &AppState,
    call_id: Uuid,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT user_id, session_id FROM video_call_presence
         WHERE call_id = $1 AND left_at IS NULL",
    )
    .bind(call_id)
    .fetch_all(&state.db)
    .await
}

/// How many different people ever had a presence row in the call, and the
/// newest invitation of somebody who has not declined.
async fn ring_facts(
    conn: &mut PgConnection,
    call_id: Uuid,
) -> Result<(i64, Option<DateTime<Utc>>), sqlx::Error> {
    sqlx::query_as(
        "SELECT (SELECT count(DISTINCT user_id) FROM video_call_presence WHERE call_id = $1),
                (SELECT max(invited_at) FROM video_call_participants
                 WHERE call_id = $1 AND declined_at IS NULL)",
    )
    .bind(call_id)
    .fetch_one(conn)
    .await
}

/// The staff side of a call's presence rows.
struct StaffPresence {
    /// A staff member has had a presence row.
    ever: bool,
    /// A staff member is connected now.
    connected: bool,
    /// When the last staff member left (rows that are closed).
    last_left: Option<DateTime<Utc>>,
}

impl StaffPresence {
    /// Staff were in the call, none is connected and the last one left at
    /// least 60 s before `now`.
    fn gone_since(&self, now: DateTime<Utc>) -> bool {
        self.ever
            && !self.connected
            && self
                .last_left
                .is_some_and(|left_at| now - left_at >= staff_grace())
    }
}

async fn staff_presence(
    conn: &mut PgConnection,
    call_id: Uuid,
) -> Result<StaffPresence, sqlx::Error> {
    let rows: Vec<(String, Option<DateTime<Utc>>)> = sqlx::query_as(
        r#"SELECT u.role, pr.left_at
           FROM video_call_presence pr
           JOIN users u ON u.id = pr.user_id
           WHERE pr.call_id = $1"#,
    )
    .bind(call_id)
    .fetch_all(conn)
    .await?;
    let mut staff = StaffPresence {
        ever: false,
        connected: false,
        last_left: None,
    };
    for (role, left_at) in rows {
        if !Role::parse(&role).is_some_and(counts_as_staff) {
            continue;
        }
        staff.ever = true;
        match left_at {
            None => staff.connected = true,
            Some(left_at) => staff.last_left = staff.last_left.max(Some(left_at)),
        }
    }
    Ok(staff)
}

/// Deletes the `gmed-` rooms that belong to no open call. The open calls are
/// read again here, so a call created during the tick keeps its room.
async fn delete_orphan_rooms(
    state: &AppState,
    video: &VideoService,
    candidates: Vec<String>,
    outcome: &mut ReconcileOutcome,
) {
    if candidates.is_empty() {
        return;
    }
    let owned: Vec<String> = match sqlx::query_scalar(
        "SELECT room_name FROM video_calls WHERE ended_at IS NULL AND room_name = ANY($1)",
    )
    .bind(&candidates)
    .fetch_all(&state.db)
    .await
    {
        Ok(owned) => owned,
        Err(error) => {
            tracing::error!(%error, "load the rooms of open video calls");
            return;
        }
    };
    let owned: HashSet<String> = owned.into_iter().collect();
    for room in candidates.iter().filter(|room| !owned.contains(*room)) {
        match video.delete_room(room).await {
            Ok(()) => outcome.rooms_deleted += 1,
            Err(error) => tracing::warn!(%error, "delete a LiveKit room without an open call"),
        }
    }
}

/// The session-level advisory lock one tick holds, on a connection of its
/// own (the pattern of `sanctions::download`'s guard). A tick that is
/// cancelled or panics closes the connection instead of returning it to the
/// pool, so PostgreSQL releases the lock at once.
struct TickLock {
    conn: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
}

impl TickLock {
    async fn try_acquire(db: &sqlx::PgPool) -> Result<Option<Self>, sqlx::Error> {
        let mut conn = db.acquire().await?;
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(TICK_LOCK_KEY)
            .fetch_one(&mut *conn)
            .await?;
        Ok(locked.then(|| Self { conn: Some(conn) }))
    }

    async fn release(mut self) {
        if let Some(mut conn) = self.conn.take()
            && sqlx::query("SELECT pg_advisory_unlock($1)")
                .bind(TICK_LOCK_KEY)
                .execute(&mut *conn)
                .await
                .is_err()
        {
            let _ = conn.detach().close().await;
        }
    }
}

impl Drop for TickLock {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            let raw = conn.detach();
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = raw.close().await;
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_that_only_failed_changed_nothing() {
        let outcome = ReconcileOutcome {
            skipped: true,
            failed_calls: 3,
            ..ReconcileOutcome::default()
        };
        assert!(!outcome.changed());
        let outcome = ReconcileOutcome {
            rooms_deleted: 1,
            ..ReconcileOutcome::default()
        };
        assert!(outcome.changed());
    }

    #[test]
    fn a_listed_staff_member_or_a_failed_sync_keeps_the_staff_rules_from_closing() {
        let now = Utc::now();
        let started = now - chrono::Duration::minutes(10);
        let never = StaffPresence {
            ever: false,
            connected: false,
            last_left: None,
        };
        let left_long_ago = StaffPresence {
            ever: true,
            connected: false,
            last_left: Some(now - chrono::Duration::minutes(5)),
        };
        // The database alone would close both calls.
        assert!(staff_rows_are_trusted(false, false));
        assert!(staff_never_entered(started, now, true, &never));
        assert!(staff_left_for_good(now, true, &left_long_ago));
        for (listed_staff, sync_failed) in [(true, false), (false, true), (true, true)] {
            let trusted = staff_rows_are_trusted(listed_staff, sync_failed);
            assert!(!trusted, "{listed_staff} {sync_failed}");
            assert!(!staff_never_entered(started, now, trusted, &never));
            assert!(!staff_left_for_good(now, trusted, &left_long_ago));
        }
        // The limits themselves.
        assert!(!staff_never_entered(
            now - chrono::Duration::seconds(119),
            now,
            true,
            &never
        ));
        assert!(staff_never_entered(
            now - chrono::Duration::seconds(120),
            now,
            true,
            &never
        ));
        assert!(!staff_never_entered(started, now, true, &left_long_ago));
    }

    #[test]
    fn the_limits_are_those_of_the_plan() {
        assert_eq!(max_call_age(), chrono::Duration::hours(4));
        assert_eq!(unentered_limit(), chrono::Duration::minutes(5));
        assert_eq!(room_grace(), chrono::Duration::minutes(2));
        assert_eq!(staff_grace(), chrono::Duration::seconds(60));
        assert_eq!(no_answer_limit(), chrono::Duration::minutes(2));
        assert_eq!(TICK_EVERY, Duration::from_secs(60));
    }

    #[test]
    fn a_ring_is_unanswered_after_two_minutes_with_fewer_than_two_people() {
        let now = Utc::now();
        let rang = |seconds| now - chrono::Duration::seconds(seconds);
        assert!(!ring_unanswered(rang(119), now, 1, 1));
        assert!(ring_unanswered(rang(120), now, 1, 1));
        assert!(ring_unanswered(rang(120), now, 0, 0));
        // A second person had a presence row, or LiveKit lists one now.
        assert!(!ring_unanswered(rang(600), now, 2, 1));
        assert!(!ring_unanswered(rang(600), now, 1, 2));
        assert!(!ring_unanswered(rang(600), now, 0, 2));
    }

    #[test]
    fn a_later_invitation_rings_its_full_time_within_the_total_limit() {
        let first = Utc::now();
        let after = |seconds| first + chrono::Duration::seconds(seconds);
        let since = |invited| effective_ring_since(first, None, invited);
        assert_eq!(since(None), first);
        // Invited while the caller was still checking the camera.
        assert_eq!(since(Some(after(-90))), first);
        assert_eq!(since(Some(after(100))), after(100));
        // 8 min + the 2 min of the last ring = 10 min in all.
        assert_eq!(since(Some(after(3600))), after(480));
        assert!(ring_unanswered(since(Some(after(3600))), after(600), 1, 1));
    }

    #[test]
    fn appointment_calls_skip_unentered_limit_and_wait_for_start_plus_two_minutes() {
        let now = Utc::now();
        let make_call = |kind: &str, created_at: DateTime<Utc>| CallRow {
            id: Uuid::nil(),
            room_name: "gmed-00000000000000000000000000000000".into(),
            kind: kind.into(),
            appointment_id: (kind == "appointment").then(Uuid::new_v4),
            patient_id: Some(Uuid::new_v4()),
            lead_id: None,
            created_by: Some(Uuid::new_v4()),
            created_at,
            staff_joined_at: None,
            ended_at: None,
            end_reason: None,
        };

        // Direct call closes after 5 min unentered; appointment call waits.
        let ten_min_ago = now - chrono::Duration::minutes(10);
        assert_eq!(
            age_rule(&make_call("direct", ten_min_ago), now),
            Some(EndReason::Missed)
        );
        assert_eq!(age_rule(&make_call("appointment", ten_min_ago), now), None);

        // Staff joined 10 min before appointment start -> not unanswered until start + 2 min.
        let appt_start = now + chrono::Duration::minutes(5);
        let staff_joined = now - chrono::Duration::minutes(5);
        let ring_since = effective_ring_since(staff_joined, Some(appt_start), None);
        assert_eq!(ring_since, appt_start);
        assert!(!ring_unanswered(ring_since, now, 1, 1));
        assert!(!ring_unanswered(
            ring_since,
            appt_start + chrono::Duration::seconds(119),
            1,
            1
        ));
        assert!(ring_unanswered(
            ring_since,
            appt_start + chrono::Duration::seconds(120),
            1,
            1
        ));

        let mut outcome = ReconcileOutcome::default();
        outcome.count_close(EndReason::AppointmentChanged);
        assert_eq!(outcome.closed_appointment_changed, 1);
        assert!(outcome.changed());
    }
}
