//! State changes of a call: who is connected (presence rows written from
//! LiveKit's reports), leaving, closing, and what follows a close.
//!
//! A call is closed in one place ([`close_call_in_tx`]), which also writes
//! its `video_call_ended` audit row in the closing transaction. After that
//! transaction has committed, the closing code calls [`after_close`] once.

use std::fmt;

use chrono::{DateTime, Utc};
use rand::RngExt;
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::notify;
use crate::audit;
use crate::state::AppState;

/// Why a call was closed (`video_calls.end_reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// Everybody left after the call was answered.
    Completed,
    /// A staff participant pressed «Завершить для всех».
    EndedByStaff,
    /// The last staff member left and the grace time ran out (Task 7).
    StaffLeft,
    /// Nobody answered.
    Missed,
    /// The person called declined.
    Declined,
    /// The call ran too long or was never entered (Task 7).
    Timeout,
    /// The online appointment of the call moved or was cancelled (plan 2).
    AppointmentChanged,
}

impl EndReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::EndedByStaff => "ended_by_staff",
            Self::StaffLeft => "staff_left",
            Self::Missed => "missed",
            Self::Declined => "declined",
            Self::Timeout => "timeout",
            Self::AppointmentChanged => "appointment_changed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "completed" => Self::Completed,
            "ended_by_staff" => Self::EndedByStaff,
            "staff_left" => Self::StaffLeft,
            "missed" => Self::Missed,
            "declined" => Self::Declined,
            "timeout" => Self::Timeout,
            "appointment_changed" => Self::AppointmentChanged,
            _ => return None,
        })
    }
}

/// One row of `video_calls`. `Debug` leaves the room name out: it must not
/// reach a log.
#[derive(Clone)]
pub struct CallRow {
    pub id: Uuid,
    pub room_name: String,
    pub kind: String,
    pub appointment_id: Option<Uuid>,
    pub patient_id: Option<Uuid>,
    pub lead_id: Option<Uuid>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub staff_joined_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub end_reason: Option<EndReason>,
}

impl fmt::Debug for CallRow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CallRow")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("appointment_id", &self.appointment_id)
            .field("patient_id", &self.patient_id)
            .field("lead_id", &self.lead_id)
            .field("created_by", &self.created_by)
            .field("created_at", &self.created_at)
            .field("staff_joined_at", &self.staff_joined_at)
            .field("ended_at", &self.ended_at)
            .field("end_reason", &self.end_reason)
            .finish_non_exhaustive()
    }
}

impl CallRow {
    pub fn is_open(&self) -> bool {
        self.ended_at.is_none()
    }
}

pub(crate) const CALL_COLUMNS: &str = "id, room_name, kind, appointment_id, patient_id, lead_id, \
     created_by, created_at, staff_joined_at, ended_at, end_reason";

pub(crate) fn call_from_row(row: &PgRow) -> CallRow {
    CallRow {
        id: row.get("id"),
        room_name: row.get("room_name"),
        kind: row.get("kind"),
        appointment_id: row.get("appointment_id"),
        patient_id: row.get("patient_id"),
        lead_id: row.get("lead_id"),
        created_by: row.get("created_by"),
        created_at: row.get("created_at"),
        staff_joined_at: row.get("staff_joined_at"),
        ended_at: row.get("ended_at"),
        end_reason: row
            .get::<Option<String>, _>("end_reason")
            .as_deref()
            .and_then(EndReason::parse),
    }
}

/// The call `call_id`, if it exists.
pub async fn load_call(
    conn: &mut PgConnection,
    call_id: Uuid,
) -> Result<Option<CallRow>, sqlx::Error> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls WHERE id = $1"
    )))
    .bind(call_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.as_ref().map(call_from_row))
}

/// [`load_call`] with the row locked until the transaction ends.
pub async fn lock_call(
    conn: &mut PgConnection,
    call_id: Uuid,
) -> Result<Option<CallRow>, sqlx::Error> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls WHERE id = $1 FOR UPDATE"
    )))
    .bind(call_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.as_ref().map(call_from_row))
}

/// A new room name: `gmed-` and 32 hex characters from 16 random bytes.
pub fn new_room_name() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill(&mut bytes);
    format!("gmed-{}", hex::encode(bytes))
}

/// Closes an open call: sets the end and its reason, closes every open
/// presence row and writes `video_call_ended` (ids and the reason only).
/// Returns the call as it is after the close; `None` when it was already
/// closed or does not exist, and then nothing is written. The caller hands
/// the returned row to [`after_close`] once its transaction has committed.
pub async fn close_call_in_tx(
    tx: &mut PgConnection,
    call_id: Uuid,
    reason: EndReason,
    actor: Option<Uuid>,
) -> Result<Option<CallRow>, sqlx::Error> {
    let closed = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE video_calls
         SET ended_at = now(), end_reason = $2
         WHERE id = $1 AND ended_at IS NULL
         RETURNING {CALL_COLUMNS}"
    )))
    .bind(call_id)
    .bind(reason.as_str())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(closed) = closed.as_ref().map(call_from_row) else {
        return Ok(None);
    };
    sqlx::query(
        r#"UPDATE video_call_presence
           SET left_at = GREATEST(now(), joined_at)
           WHERE call_id = $1 AND left_at IS NULL"#,
    )
    .bind(call_id)
    .execute(&mut *tx)
    .await?;
    audit::write_in_transaction(
        &mut *tx,
        &audit::domain_event(
            "video_call_ended",
            actor,
            "video_call",
            Some(call_id),
            json!({ "call_id": call_id, "reason": reason.as_str() }),
        ),
    )
    .await?;
    Ok(Some(closed))
}

/// Closes every open video call linked to any appointment in `appointment_ids`
/// inside `tx`, with [`EndReason::AppointmentChanged`]. Callers hand each
/// returned [`CallRow`] to [`after_close`] after the transaction commits.
pub async fn close_appointment_calls_in_tx(
    tx: &mut PgConnection,
    appointment_ids: &[Uuid],
    actor: Option<Uuid>,
) -> Result<Vec<CallRow>, sqlx::Error> {
    if appointment_ids.is_empty() {
        return Ok(Vec::new());
    }
    let call_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM video_calls
         WHERE appointment_id = ANY($1) AND ended_at IS NULL
         ORDER BY id
         FOR UPDATE",
    )
    .bind(appointment_ids)
    .fetch_all(&mut *tx)
    .await?;

    let mut closed = Vec::with_capacity(call_ids.len());
    for call_id in call_ids {
        if let Some(row) =
            close_call_in_tx(&mut *tx, call_id, EndReason::AppointmentChanged, actor).await?
        {
            closed.push(row);
        }
    }
    Ok(closed)
}

/// Loads calls for `appointment_ids` that were closed with
/// [`EndReason::AppointmentChanged`] in the last 10 minutes, for post-commit
/// [`after_close`] publication when the cancellation transaction did not pass
/// the closed rows directly.
pub async fn load_recently_closed_appointment_calls(
    db: &sqlx::PgPool,
    appointment_ids: &[Uuid],
) -> Result<Vec<CallRow>, sqlx::Error> {
    if appointment_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM video_calls
         WHERE appointment_id = ANY($1)
           AND end_reason = $2
           AND ended_at >= now() - interval '10 minutes'
         ORDER BY ended_at DESC, id"
    )))
    .bind(appointment_ids)
    .bind(EndReason::AppointmentChanged.as_str())
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(call_from_row).collect())
}

/// Closes the call in its own transaction and runs [`after_close`]; `false`
/// when it was already closed.
pub async fn close_call(
    state: &AppState,
    call_id: Uuid,
    reason: EndReason,
    actor: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let Some(call) = close_call_in_tx(&mut tx, call_id, reason, actor).await? else {
        return Ok(false);
    };
    tx.commit().await?;
    after_close(state, &call).await;
    Ok(true)
}

/// What follows a committed close, given the call as it is after the close:
/// the LiveKit room is deleted, which disconnects whoever is still in it,
/// then the participants are told ([`notify::closed`]). A LiveKit failure is
/// logged (without the room name) and does not undo the close; LiveKit
/// removes an empty room by itself.
pub async fn after_close(state: &AppState, call: &CallRow) {
    if let Some(video) = state.video.as_ref()
        && let Err(error) = video.delete_room(&call.room_name).await
    {
        tracing::warn!(call_id = %call.id, %error, "delete the room of a closed video call");
    }
    notify::closed(state, call).await;
}

/// How long a close that is due waits for a person who holds a fresh join
/// token. Counted from the moment the close became due, so asking for one
/// token after another does not keep a call open.
pub(super) fn joining_hold() -> chrono::Duration {
    chrono::Duration::minutes(3)
}

/// Whether a close due since `due_since` still waits at `now`: somebody got a
/// join token that LiveKit has not confirmed yet and [`joining_hold`] is not
/// over. Called under the call row's lock.
pub(super) async fn close_waits_for_joining(
    conn: &mut PgConnection,
    call_id: Uuid,
    due_since: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    if now - due_since >= joining_hold() {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_participants
                        WHERE call_id = $1 AND joining_until > $2)",
    )
    .bind(call_id)
    .bind(now)
    .fetch_one(conn)
    .await
}

async fn open_session_ids(
    conn: &mut PgConnection,
    call_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT session_id FROM video_call_presence WHERE call_id = $1 AND left_at IS NULL",
    )
    .bind(call_id)
    .fetch_all(conn)
    .await
}

/// Closes a call whose media room is gone (LiveKit's `room_finished`, or the
/// reconciler finding no room): `completed` when at least two different
/// people were ever connected, otherwise `missed`. No actor. Runs
/// [`after_close`] after the commit. The report may be older than a new entry
/// into a room of the same name, so LiveKit is asked first who is in it, and
/// under the call row's lock the call stays open when somebody connected
/// meanwhile or is just joining ([`close_waits_for_joining`]). The closed row;
/// `None` when nothing was closed (the reconciler looks again).
pub async fn close_finished_call(
    state: &AppState,
    call_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<CallRow>, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(call) = load_call(&mut conn, call_id)
        .await?
        .filter(CallRow::is_open)
    else {
        return Ok(None);
    };
    let known_sessions = open_session_ids(&mut conn, call_id).await?;
    drop(conn);
    if let Some(video) = state.video.as_ref() {
        match video.list_participants(&call.room_name).await {
            Ok(listed) if listed.is_empty() => {}
            Ok(_) => return Ok(None),
            Err(error) => {
                tracing::warn!(%call_id, %error, "ask LiveKit who is in a finished room");
                return Ok(None);
            }
        }
    }

    let mut tx = state.db.begin().await?;
    let Some(call) = lock_call(&mut tx, call_id).await?.filter(CallRow::is_open) else {
        return Ok(None);
    };
    if open_session_ids(&mut tx, call_id)
        .await?
        .iter()
        .any(|session| !known_sessions.contains(session))
    {
        return Ok(None);
    }
    // Nobody is in the room: connections still open here end now.
    sqlx::query(
        "UPDATE video_call_presence SET left_at = GREATEST($2, joined_at)
         WHERE call_id = $1 AND left_at IS NULL",
    )
    .bind(call_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let last_left: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT max(left_at) FROM video_call_presence WHERE call_id = $1")
            .bind(call_id)
            .fetch_one(&mut *tx)
            .await?;
    let due_since = last_left
        .max(call.staff_joined_at)
        .unwrap_or(call.created_at);
    if close_waits_for_joining(&mut tx, call_id, due_since, now).await? {
        tx.commit().await?;
        return Ok(None);
    }
    let people: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT user_id) FROM video_call_presence WHERE call_id = $1",
    )
    .bind(call_id)
    .fetch_one(&mut *tx)
    .await?;
    let reason = if people >= 2 {
        EndReason::Completed
    } else {
        EndReason::Missed
    };
    let closed = close_call_in_tx(&mut tx, call_id, reason, None).await?;
    tx.commit().await?;
    if let Some(closed) = &closed {
        after_close(state, closed).await;
    }
    Ok(closed)
}

/// After the reconciler disconnected `user_id` from the call's room because
/// they lost the right to take part: closes their open presence rows and
/// writes `video_call_participant_removed` (call id, user id and
/// `reason_code` only, no actor) in the same transaction. `false` when the
/// call is no longer open, and then nothing is written.
pub async fn record_removal(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
    reason_code: &'static str,
    at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let open = lock_call(&mut tx, call_id)
        .await?
        .is_some_and(|call| call.is_open());
    if !open {
        return Ok(false);
    }
    sqlx::query(
        r#"UPDATE video_call_presence
           SET left_at = GREATEST($3, joined_at)
           WHERE call_id = $1 AND user_id = $2 AND left_at IS NULL"#,
    )
    .bind(call_id)
    .bind(user_id)
    .bind(at)
    .execute(&mut *tx)
    .await?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_participant_removed",
            None,
            "video_call",
            Some(call_id),
            json!({ "call_id": call_id, "user_id": user_id, "reason": reason_code }),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Records that `user_id` connected to the call's room with LiveKit's
/// participant `session_id`. Idempotent per `session_id`; nothing is written
/// for a closed call or for somebody who is not a participant. `true` when a
/// presence row was added.
pub async fn record_join(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
    session_id: &str,
    at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let open = lock_call(&mut tx, call_id)
        .await?
        .is_some_and(|call| call.is_open());
    if !open {
        return Ok(false);
    }
    let inserted = sqlx::query(
        r#"INSERT INTO video_call_presence (call_id, user_id, session_id, joined_at)
           SELECT $1, $2, $3, $4
           WHERE EXISTS (
               SELECT 1 FROM video_call_participants
               WHERE call_id = $1 AND user_id = $2
           )
           ON CONFLICT (call_id, session_id) DO NOTHING"#,
    )
    .bind(call_id)
    .bind(user_id)
    .bind(session_id)
    .bind(at)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if inserted {
        // The same call can grow from direct to group. Keep the first confirmed join
        // even across reconnects, including the users who joined before it grew.
        // Between two people a message written while it still rings is meant for
        // the one being called; in a group it stays with those who were there.
        sqlx::query(
            "UPDATE video_call_participants p SET chat_joined_at = COALESCE(p.chat_joined_at,
                    CASE WHEN c.kind = 'direct' THEN c.created_at ELSE clock_timestamp() END),
                joining_until=NULL, return_invited=false, busy=false
             FROM video_calls c
             WHERE c.id = p.call_id AND p.call_id = $1 AND p.user_id = $2",
        )
        .bind(call_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(inserted)
}

/// Reopens the closed presence row of `session_id` when LiveKit's
/// participant list shows that connection is still there (the reconciler
/// only: a webhook could be a late duplicate join of a connection that
/// really left). `true` when a row was reopened; nothing changes for a
/// closed call.
pub async fn reopen_presence(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
    session_id: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let open = lock_call(&mut tx, call_id)
        .await?
        .is_some_and(|call| call.is_open());
    if !open {
        return Ok(false);
    }
    let reopened = sqlx::query(
        r#"UPDATE video_call_presence
           SET left_at = NULL
           WHERE call_id = $1 AND user_id = $2 AND session_id = $3
             AND left_at IS NOT NULL"#,
    )
    .bind(call_id)
    .bind(user_id)
    .bind(session_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    tx.commit().await?;
    Ok(reopened)
}

/// Whether an un-entered call should close immediately when `user_id` calls
/// `/leave`: only for non-appointment calls before any staff join (an online
/// appointment waiting room stays open for other guardians/staff and preserves
/// `video_call_patient_waiting` deduplication).
fn initiator_cancels_before_ring(call: &CallRow, user_id: Uuid, session_id: Option<&str>) -> bool {
    session_id.is_none()
        && call.kind != "appointment"
        && call.created_by == Some(user_id)
        && call.staff_joined_at.is_none()
}
/// What [`record_leave`] did to the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaveOutcome {
    /// The call was already closed or does not exist; nothing changed.
    NotOpen,
    /// The call stays open.
    StillOpen,
    /// The leave closed the call with this reason; [`after_close`] has run.
    Closed(EndReason),
}

/// Records that `user_id` left the call.
///
/// `Some(session_id)` (a leave LiveKit reported) closes that one connection
/// and never closes the call: when a person reconnects, the leave of the old
/// connection can arrive before the join of the new one.
///
/// `None` (the person's own `POST /{id}/leave`) closes all of the person's
/// connections. When the person was ever in the call (a presence row, open
/// or already closed by LiveKit's report) and nobody in the call (direct or
/// conference) is connected any more, LiveKit is asked who is in the room,
/// without the call row's lock: only an answer listing nobody else closes
/// the call, as `missed` when no other participant was ever in it, otherwise
/// as `completed`. Anybody else listed is recorded as present and the call
/// stays open, and so it does when LiveKit cannot be asked (the reconciler
/// decides later). A person who was never in the call leaves it open,
/// except the initiator of a call that never rang (no staff join), whose
/// leave closes it at once as `missed` without asking LiveKit. A close writes `video_call_ended` with the
/// leaving person as the actor and runs [`after_close`] after the commit, so
/// a caller must not run it again.
pub async fn record_leave(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
    session_id: Option<&str>,
    at: DateTime<Utc>,
) -> Result<LeaveOutcome, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let Some(call) = lock_call(&mut tx, call_id).await? else {
        return Ok(LeaveOutcome::NotOpen);
    };
    if !call.is_open() {
        return Ok(LeaveOutcome::NotOpen);
    }

    if session_id.is_none() {
        sqlx::query(
            "UPDATE video_call_participants SET joining_until=NULL WHERE call_id=$1 AND user_id=$2",
        )
        .bind(call_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    }
    let closed_rows = sqlx::query(
        r#"UPDATE video_call_presence
           SET left_at = GREATEST($4, joined_at)
           WHERE call_id = $1
             AND user_id = $2
             AND ($3::text IS NULL OR session_id = $3)
             AND left_at IS NULL"#,
    )
    .bind(call_id)
    .bind(user_id)
    .bind(session_id)
    .bind(at)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    // The initiator cancelling a non-appointment call that never rang: no
    // staff member ever joined, so no token was issued and nobody can be in
    // the room; it closes at once as `missed` (no missed notices: it never
    // rang). Appointment calls stay open so closing a waiting room never
    // breaks the call for other guardians/staff or duplicates waiting notices.
    let initiator_cancels = initiator_cancels_before_ring(&call, user_id, session_id);
    // Otherwise only a person who was in the call ends it by leaving: a leave
    // without any presence row (an invitee cancelling, or a join whose
    // presence LiveKit has not reported yet) leaves the call to the age and
    // presence rules, so it cannot close a call the others may be entering.
    // The browser disconnects before it posts the leave, so LiveKit's own
    // report has usually closed the leaver's row already: a row closed
    // earlier counts as having been in the call.
    let was_in_call = closed_rows > 0
        || (session_id.is_none()
            && !initiator_cancels
            && sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS (SELECT 1 FROM video_call_presence
                                  WHERE call_id = $1 AND user_id = $2)"#,
            )
            .bind(call_id)
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?);
    if !initiator_cancels && (session_id.is_some() || !was_in_call) {
        tx.commit().await?;
        return Ok(LeaveOutcome::StillOpen);
    }
    if initiator_cancels {
        let closed = close_call_in_tx(&mut tx, call_id, EndReason::Missed, Some(user_id)).await?;
        tx.commit().await?;
        let Some(closed) = closed else {
            return Ok(LeaveOutcome::NotOpen);
        };
        after_close(state, &closed).await;
        return Ok(LeaveOutcome::Closed(EndReason::Missed));
    }

    if presence_after_leave(&mut tx, call_id, user_id).await?.0 {
        tx.commit().await?;
        return Ok(LeaveOutcome::StillOpen);
    }
    // Nobody is connected as far as the database knows, but a join LiveKit
    // has not reported yet would be lost by a close. The leaver's rows are
    // committed and LiveKit is asked without the call row's lock; then the
    // call is locked and checked again.
    tx.commit().await?;
    if !livekit_room_is_empty(state, &call, user_id, at).await {
        return Ok(LeaveOutcome::StillOpen);
    }
    let mut tx = state.db.begin().await?;
    if !lock_call(&mut tx, call_id)
        .await?
        .is_some_and(|call| call.is_open())
    {
        return Ok(LeaveOutcome::NotOpen);
    }
    let (anyone_present, others_ever_present) =
        presence_after_leave(&mut tx, call_id, user_id).await?;
    // Somebody else may just be joining; if they never arrive, the reconciler
    // closes the call.
    if anyone_present || close_waits_for_joining(&mut tx, call_id, at, at).await? {
        tx.commit().await?;
        return Ok(LeaveOutcome::StillOpen);
    }

    let reason = if others_ever_present {
        EndReason::Completed
    } else {
        EndReason::Missed
    };
    let closed = close_call_in_tx(&mut tx, call_id, reason, Some(user_id)).await?;
    tx.commit().await?;
    let Some(closed) = closed else {
        return Ok(LeaveOutcome::NotOpen);
    };
    after_close(state, &closed).await;
    Ok(LeaveOutcome::Closed(reason))
}

/// `(anybody connected, anybody but user_id ever connected)`.
async fn presence_after_leave(
    conn: &mut PgConnection,
    call_id: Uuid,
    user_id: Uuid,
) -> Result<(bool, bool), sqlx::Error> {
    sqlx::query_as(
        r#"SELECT
               EXISTS (SELECT 1 FROM video_call_presence
                       WHERE call_id = $1 AND left_at IS NULL),
               EXISTS (SELECT 1 FROM video_call_presence
                       WHERE call_id = $1 AND user_id <> $2)"#,
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_one(conn)
    .await
}

/// Whether LiveKit lists nobody but `leaver` in the call's room. Anybody else
/// listed is recorded as present the way the reconciler does it (a new
/// connection is joined, a closed row of a listed connection reopened) and
/// the answer is `false`; a failed request is `false` too, so the reconciler
/// decides later. Without LiveKit configured there is nobody to ask.
async fn livekit_room_is_empty(
    state: &AppState,
    call: &CallRow,
    leaver: Uuid,
    at: DateTime<Utc>,
) -> bool {
    let call_id = call.id;
    let Some(video) = state.video.as_ref() else {
        return true;
    };
    let listed = match video.list_participants(&call.room_name).await {
        Ok(listed) => listed,
        Err(error) => {
            tracing::warn!(%call_id, %error, "ask LiveKit who is in the room before a close");
            return false;
        }
    };
    let participants: std::collections::HashSet<Uuid> =
        match sqlx::query_scalar("SELECT user_id FROM video_call_participants WHERE call_id = $1")
            .bind(call_id)
            .fetch_all(&state.db)
            .await
        {
            Ok(rows) => rows.into_iter().collect(),
            Err(error) => {
                tracing::warn!(%call_id, %error, "load participants before closing video call");
                return false;
            }
        };
    let mut other_participants = false;
    for connection in listed {
        let Some(user_id) = connection.user_id else {
            tracing::warn!(%call_id, "disconnecting non-UUID stranger from LiveKit room during leave");
            let _ = video
                .remove_participant_identity(&call.room_name, &connection.identity)
                .await;
            continue;
        };
        if user_id == leaver {
            continue;
        }
        if !participants.contains(&user_id) {
            tracing::warn!(%call_id, %user_id, "disconnecting non-participant stranger from LiveKit room during leave");
            let _ = video
                .remove_participant_identity(&call.room_name, &connection.identity)
                .await;
            continue;
        }
        other_participants = true;
        let recorded = match record_join(state, call_id, user_id, &connection.session_id, at).await
        {
            Ok(true) => Ok(true),
            Ok(false) => reopen_presence(state, call_id, user_id, &connection.session_id).await,
            Err(error) => Err(error),
        };
        if let Err(error) = recorded {
            tracing::warn!(%call_id, %error, "record a connection LiveKit lists before a close");
        }
    }
    !other_participants
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_names_are_gmed_and_32_random_hex_characters() {
        let first = new_room_name();
        let second = new_room_name();
        for name in [&first, &second] {
            let hex = name.strip_prefix("gmed-").expect("gmed- prefix");
            assert_eq!(hex.len(), 32, "{name}");
            assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit()), "{name}");
        }
        assert_ne!(first, second);
    }

    #[test]
    fn end_reasons_round_trip_through_their_names() {
        for reason in [
            EndReason::Completed,
            EndReason::EndedByStaff,
            EndReason::StaffLeft,
            EndReason::Missed,
            EndReason::Declined,
            EndReason::Timeout,
            EndReason::AppointmentChanged,
        ] {
            assert_eq!(EndReason::parse(reason.as_str()), Some(reason));
        }
        assert_eq!(EndReason::parse("nope"), None);
    }

    #[test]
    fn a_call_row_never_prints_its_room_name() {
        let call = CallRow {
            id: Uuid::nil(),
            room_name: new_room_name(),
            kind: "direct".into(),
            appointment_id: None,
            patient_id: None,
            lead_id: None,
            created_by: None,
            created_at: Utc::now(),
            staff_joined_at: None,
            ended_at: None,
            end_reason: None,
        };
        assert!(!format!("{call:?}").contains(&call.room_name));
    }

    #[test]
    fn appointment_waiting_room_leave_never_cancels_the_call() {
        let creator = Uuid::new_v4();
        let make = |kind: &str| CallRow {
            id: Uuid::new_v4(),
            room_name: new_room_name(),
            kind: kind.into(),
            appointment_id: (kind == "appointment").then(Uuid::new_v4),
            patient_id: Some(Uuid::new_v4()),
            lead_id: None,
            created_by: Some(creator),
            created_at: Utc::now(),
            staff_joined_at: None,
            ended_at: None,
            end_reason: None,
        };
        assert!(initiator_cancels_before_ring(
            &make("direct"),
            creator,
            None
        ));
        assert!(initiator_cancels_before_ring(&make("group"), creator, None));
        assert!(!initiator_cancels_before_ring(
            &make("appointment"),
            creator,
            None
        ));
        assert!(!initiator_cancels_before_ring(
            &make("direct"),
            creator,
            Some("PA_1")
        ));
    }
}
