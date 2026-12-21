//! What tells the people of a call about it: the realtime events
//! (`video_call.ringing`, `video_call.updated`, `video_call.ended`), the bell
//! (`video_call_invite`, `video_call_missed`) and, for a portal login, one
//! invitation e-mail per call.
//!
//! An event is addressed to the participants only and carries exactly
//! `{ kind, initiator_user_id }`; the browser re-reads the call over HTTP. No
//! event, notice or e-mail carries the token, the room name, the patient or
//! why the call happens. Nothing here fails the request that caused it: a
//! failure is logged (ids only) and the call goes on.

use std::collections::HashSet;

use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use super::access;
use super::lifecycle::{CallRow, EndReason, load_call};
use crate::mail::OutgoingEmail;
use crate::mail::connection::current_mailer;
use crate::mail::templates::{self, MailLanguage, VideoCallInviteEmail};
use crate::realtime::{self, RealtimeEvent};
use crate::state::AppState;
use gmed_domain::role::Role;

const INVITE: &str = "video_call_invite";
const MISSED: &str = "video_call_missed";
const PATIENT_WAITING: &str = "video_call_patient_waiting";

/// A `video_call.*` event of `call` for `targets`.
fn call_event(event_type: &str, call: &CallRow, targets: Vec<Uuid>) -> RealtimeEvent {
    RealtimeEvent::new(event_type, "video_call", call.id)
        .target_users(targets)
        .payload(json!({ "kind": call.kind, "initiator_user_id": call.created_by }))
}

async fn current_call(state: &AppState, call_id: Uuid) -> Option<CallRow> {
    let loaded = match state.db.acquire().await {
        Ok(mut conn) => load_call(&mut conn, call_id).await,
        Err(error) => Err(error),
    };
    loaded.unwrap_or_else(|error| {
        tracing::warn!(%call_id, %error, "load a video call for its notices");
        None
    })
}

/// Everybody invited to the call, the caller included.
async fn participants(state: &AppState, call_id: Uuid) -> Option<Vec<Uuid>> {
    sqlx::query_scalar(
        "SELECT user_id FROM video_call_participants
         WHERE call_id = $1
         ORDER BY invited_at, user_id",
    )
    .bind(call_id)
    .fetch_all(&state.db)
    .await
    .inspect_err(|error| {
        tracing::warn!(%call_id, %error, "load the participants of a video call");
    })
    .ok()
}

/// The bell's own event for a written or removed notice.
async fn publish_notice_event(
    state: &AppState,
    event_type: &str,
    call_id: Uuid,
    notices: &[(Uuid, Uuid)],
) {
    for (notification_id, user_id) in notices {
        realtime::publish_notification_event(
            state,
            *user_id,
            event_type,
            Some(*notification_id),
            json!({ "entity_type": "video_call", "entity_id": call_id }),
        )
        .await;
    }
}

/// One bell row about the call. `title`/`body` are the English fallback
/// without names; the UI words the notice from `kind` and `params`. An
/// invitation is written only while the call is open: the check holds a share
/// lock on the call row, so a close either waits for the row (and then
/// removes it) or has committed and nothing is written. A person holds at most
/// one missed entry per call: [`lock_missed_notices`] must be held for a
/// `MISSED` row. `None` when nothing was written.
async fn insert_notice<'e, E>(
    executor: E,
    user_id: Uuid,
    kind: &str,
    call_id: Uuid,
    patient_id: Option<Uuid>,
    params: &Value,
) -> Result<Option<Uuid>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let (title, body, only_open) = match kind {
        MISSED => ("Missed video call", "Open chat", false),
        PATIENT_WAITING => ("Patient waiting for video call", "Open call", true),
        _ => ("Incoming video call", "Open call", true),
    };
    sqlx::query_scalar(
        r#"INSERT INTO user_notifications
               (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT $1, $2, $3, $4, 'video_call', $5, $6, $7
           WHERE (NOT $8
                  OR EXISTS (SELECT 1 FROM video_calls
                             WHERE id = $5 AND ended_at IS NULL
                             FOR SHARE))
             AND ($2 <> $9
                  OR NOT EXISTS (SELECT 1 FROM user_notifications
                                 WHERE user_id = $1 AND entity_type = 'video_call'
                                   AND entity_id = $5 AND kind = $9))
           RETURNING id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(call_id)
    .bind(patient_id)
    .bind(params)
    .bind(only_open)
    .bind(MISSED)
    .fetch_optional(executor)
    .await
}

/// Lets one writer at a time add missed entries about the call: the busy
/// notice and the settling of a close can run at once.
async fn lock_missed_notices(
    tx: &mut sqlx::PgConnection,
    call_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("video_call_missed:{call_id}"))
        .execute(tx)
        .await?;
    Ok(())
}

async fn write_busy_notice(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
    patient_id: Option<Uuid>,
    params: &Value,
) -> Result<Option<Uuid>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    lock_missed_notices(&mut tx, call_id).await?;
    let written = insert_notice(&mut *tx, user_id, MISSED, call_id, patient_id, params).await?;
    tx.commit().await?;
    Ok(written)
}

/// Whether the bell may hold a notice of a portal login about `patient_id`.
/// Not when staff closed the patient's cabinet: the portal lists none of its
/// notices, so a closed cabinet gets the ring event and the e-mail only.
/// Staff notices (`None`) always may. A failed check writes no row.
async fn cabinet_lists_notices(state: &AppState, patient_id: Option<Uuid>) -> bool {
    let Some(patient_id) = patient_id else {
        return true;
    };
    crate::routes::patient_portal_closure::gate_for(state, patient_id)
        .await
        .is_ok_and(|gate| !gate.is_closed())
}

/// Sends a one-time `video_call_patient_waiting` bell notification (deduplicated
/// per `(call_id, user_id)`) to the staff `targets` responsible for the
/// appointment when a patient opens an online appointment call before any
/// staff member has joined.
pub async fn notify_patient_waiting(
    state: &AppState,
    call: &CallRow,
    appointment_id: Uuid,
    targets: &[Uuid],
    patient_name: Option<&str>,
) {
    if targets.is_empty() || !call.is_open() || call.staff_joined_at.is_some() {
        return;
    }
    let call_id = call.id;
    let written =
        match write_patient_waiting_notices(state, call, appointment_id, targets, patient_name)
            .await
        {
            Ok(written) => written,
            Err(error) => {
                tracing::warn!(%call_id, %error, "write patient waiting video call notices");
                return;
            }
        };
    publish_notice_event(state, "notification.created", call_id, &written).await;
}

async fn write_patient_waiting_notices(
    state: &AppState,
    call: &CallRow,
    appointment_id: Uuid,
    targets: &[Uuid],
    patient_name: Option<&str>,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let lock_key = format!("video_call_waiting:{}", call.id);
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .execute(&mut *tx)
        .await?;
    let still_waiting: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM video_calls
         WHERE id = $1 AND ended_at IS NULL AND staff_joined_at IS NULL
         FOR SHARE",
    )
    .bind(call.id)
    .fetch_optional(&mut *tx)
    .await?;
    if still_waiting.is_none() {
        return Ok(Vec::new());
    }
    let params = json!({
        "patient_name": patient_name,
        "appointment_id": appointment_id,
    });
    let mut seen = HashSet::new();
    let mut written = Vec::new();
    for &user_id in targets {
        if !seen.insert(user_id) {
            continue;
        }
        let inserted: Option<Uuid> = sqlx::query_scalar(
            r#"INSERT INTO user_notifications
                   (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
               SELECT $1, $2, 'Patient waiting for video call', 'Open call', 'video_call', $3, $4, $5
               WHERE NOT EXISTS (
                   SELECT 1 FROM user_notifications
                   WHERE user_id = $1
                     AND entity_type = 'video_call'
                     AND entity_id = $3
                     AND kind = $2
               )
               RETURNING id"#,
        )
        .bind(user_id)
        .bind(PATIENT_WAITING)
        .bind(call.id)
        .bind(call.patient_id)
        .bind(&params)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = inserted {
            written.push((id, user_id));
        }
    }
    tx.commit().await?;
    Ok(written)
}

async fn clear_patient_waiting(state: &AppState, call_id: Uuid) {
    let removed: Vec<(Uuid, Uuid)> = match sqlx::query_as(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call' AND entity_id = $1 AND kind = $2
           RETURNING id, user_id"#,
    )
    .bind(call_id)
    .bind(PATIENT_WAITING)
    .fetch_all(&state.db)
    .await
    {
        Ok(removed) => removed,
        Err(error) => {
            tracing::warn!(%call_id, %error, "clear video call patient waiting notices");
            return;
        }
    };
    publish_notice_event(state, "notification.deleted", call_id, &removed).await;
}

/// Rings the call after its first staff join (`joiner`): every other
/// participant who is not in the call, has not declined and may still take
/// part gets `video_call.ringing` and a `video_call_invite` notice, and a
/// portal login one invitation e-mail per call. The initiator is never rung
/// except for `appointment` calls (where a patient may have opened the waiting
/// room first). Each notice and e-mail names the person who invited that
/// participant (`invited_by`), or the joining staff member for a waiting
/// appointment patient. A portal login's notice is listed under the call's
/// patient, so a parent sees it under the child the call is about; a cabinet
/// staff closed gets no notice, only the ring and the e-mail.
pub async fn ring(state: &AppState, call_id: Uuid, joiner: Uuid) {
    clear_patient_waiting(state, call_id).await;
    let Some(call) = current_call(state, call_id).await.filter(CallRow::is_open) else {
        return;
    };
    let Some(invitees) = ring_targets(state, &call, joiner, None).await else {
        return;
    };
    deliver_ring(state, &call, &invitees, false).await;
}

/// Rings `invitee` alone after `adder` added them to the running call
/// («Добавить участника»): one `video_call.ringing`, one `video_call_invite`
/// notice naming the adder and, for a portal login, the call's one
/// invitation e-mail; only while the call is open and only when the invitee
/// may take part. Nobody else is rung again.
pub async fn ring_added(state: &AppState, call_id: Uuid, adder: Uuid, invitee: Uuid) {
    let Some(call) = current_call(state, call_id).await.filter(CallRow::is_open) else {
        return;
    };
    let Some(invitees) = ring_targets(state, &call, adder, Some(invitee)).await else {
        return;
    };
    deliver_ring(state, &call, &invitees, false).await;
}

/// A busy person gets a missed-call bell entry without a ringing event,
/// e-mail or access to details about the other call.
pub async fn busy(state: &AppState, call: &CallRow, caller: Uuid, users: &[Uuid]) {
    if users.is_empty() {
        return;
    }
    let patient_notices = cabinet_lists_notices(state, call.patient_id).await;
    for &user_id in users {
        let Some(rows) = ring_targets(state, call, caller, Some(user_id)).await else {
            continue;
        };
        let Some(row) = rows.first() else { continue };
        let portal = Role::parse(row.get::<&str, _>("role")) == Some(Role::Patient);
        if portal && !patient_notices {
            continue;
        }
        withdraw_invitation(state, call.id, user_id).await;
        let params =
            json!({"caller_name":row.get::<Option<String>,_>("inviter_name"),"silent":true});
        let patient_id = if portal { call.patient_id } else { None };
        match write_busy_notice(state, call.id, user_id, patient_id, &params).await {
            Ok(Some(id)) => {
                publish_notice_event(state, "notification.created", call.id, &[(id, user_id)]).await
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error,call_id=%call.id,"write busy call notice"),
        }
    }
}

/// Rings `invitee` again («Позвонить ещё раз»): replaces any prior
/// `video_call_invite` row for `invitee` atomically inside the `FOR SHARE`
/// lock on the open call row, so a concurrent close sees either the old or
/// the replacement invite row and never loses `video_call_missed`.
pub async fn ring_again(state: &AppState, call_id: Uuid, caller: Uuid, invitee: Uuid) {
    let Some(call) = current_call(state, call_id).await.filter(CallRow::is_open) else {
        return;
    };
    let Some(invitees) = ring_targets(state, &call, caller, Some(invitee)).await else {
        return;
    };
    deliver_ring(state, &call, &invitees, true).await;
}

/// The participants of `call` a ring may reach: not `except` (whose action
/// rings), not the initiator, not declined, active, not in the call and
/// still allowed to take part ([`access::person_may_take_part`] with their
/// own inviter: a cabinet closed, an assignment revoked or a capability lost
/// since the invitation means no ring, no notice and no e-mail). `only`
/// narrows it to one person. Each row carries `inviter_name`, the name of
/// whoever invited that person. `None` when nothing could be read (logged).
async fn ring_targets(
    state: &AppState,
    call: &CallRow,
    except: Uuid,
    only: Option<Uuid>,
) -> Option<Vec<PgRow>> {
    let call_id = call.id;
    let is_appointment = call.kind == "appointment";
    // For appointment calls, a patient may have opened the waiting room first
    // (`created_by = patient_id`), so staff joining must still ring them.
    let exclude_initiator = (!is_appointment && only.is_none())
        .then_some(call.created_by)
        .flatten();
    let rows = sqlx::query(
        r#"SELECT p.user_id, p.invited_by, u.role, u.name, u.email, u.preferred_language,
                  CASE
                      WHEN $5::bool AND (p.invited_by IS NULL OR p.invited_by = p.user_id OR i.role = 'patient')
                          THEN NULLIF(btrim(actor.name), '')
                      ELSE NULLIF(btrim(i.name), '')
                  END AS inviter_name
           FROM video_call_participants p
           JOIN users u ON u.id = p.user_id
           LEFT JOIN users i ON i.id = p.invited_by
           LEFT JOIN users actor ON actor.id = $2
           WHERE p.call_id = $1
             AND p.user_id <> $2
             AND p.user_id IS DISTINCT FROM $3
             AND ($4::uuid IS NULL OR p.user_id = $4)
             AND p.declined_at IS NULL
             AND u.is_active
             AND NOT EXISTS (
                 SELECT 1 FROM video_call_presence pr
                 WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id
                   AND pr.left_at IS NULL
             )
           ORDER BY p.invited_at, p.user_id"#,
    )
    .bind(call_id)
    .bind(except)
    .bind(exclude_initiator)
    .bind(only)
    .bind(is_appointment)
    .fetch_all(&state.db)
    .await
    .inspect_err(|error| {
        tracing::warn!(%call_id, %error, "load the invitees of a video call");
    })
    .ok()?;
    if rows.is_empty() {
        return Some(rows);
    }
    let Ok(parties) = access::load_parties(state, call).await else {
        tracing::warn!(%call_id, "load the parties of a video call before its ring");
        return None;
    };
    let mut allowed = Vec::with_capacity(rows.len());
    for row in rows {
        let user_id: Uuid = row.get("user_id");
        let Some(role) = Role::parse(row.get::<&str, _>("role")) else {
            continue;
        };
        let inviter: Option<Uuid> = row.get("invited_by");
        match access::person_may_take_part(state, &parties, user_id, role, inviter).await {
            Ok(true) => allowed.push(row),
            Ok(false) => {}
            Err(_) => {
                tracing::warn!(%call_id, %user_id, "check a video call invitee before the ring");
            }
        }
    }
    Some(allowed)
}

/// The ring itself for rows of [`ring_targets`]. The bell rows first, only
/// while the call is still open, then the ring event; the transaction keeps
/// its share lock on the call until the ring is out, so a close waits and
/// then removes the rows. A call closed before leaves no invitation behind
/// and does not ring. Then the portal logins' e-mails.
async fn deliver_ring(
    state: &AppState,
    call: &CallRow,
    invitees: &[PgRow],
    replace_existing: bool,
) {
    if invitees.is_empty() {
        return;
    }
    let call_id = call.id;
    let patient_notices = cabinet_lists_notices(state, call.patient_id).await;
    let (replaced, written, still_invited) =
        match write_invitations(state, call, invitees, patient_notices, replace_existing).await {
            Ok(Some(pending)) => {
                let PendingInvitations {
                    tx,
                    replaced,
                    written,
                    still_invited,
                } = pending;
                let targets: Vec<Uuid> = invitees
                    .iter()
                    .map(|row| row.get("user_id"))
                    .filter(|user_id| still_invited.contains(user_id))
                    .collect();
                if !targets.is_empty() {
                    realtime::publish_event(state, call_event("video_call.ringing", call, targets))
                        .await;
                }
                if let Err(error) = tx.commit().await {
                    tracing::warn!(%call_id, %error, "commit the video call invitation notices");
                    return;
                }
                (replaced, written, still_invited)
            }
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%call_id, %error, "write the video call invitation notices");
                return;
            }
        };
    publish_notice_event(state, "notification.deleted", call_id, &replaced).await;
    publish_notice_event(state, "notification.created", call_id, &written).await;

    for row in invitees {
        let user_id: Uuid = row.get("user_id");
        let is_patient = Role::parse(row.get::<&str, _>("role")) == Some(Role::Patient);
        if is_patient && still_invited.contains(&user_id) {
            let inviter_name: Option<String> = row.get("inviter_name");
            send_invite_email(
                state,
                call_id,
                user_id,
                InviteRecipient {
                    email: row.get("email"),
                    name: row.get("name"),
                    language: row.get("preferred_language"),
                },
                inviter_name.as_deref(),
            )
            .await;
        }
    }
}

/// Removes the invitation notice of `user_id` about the call (they declined
/// a call that goes on) and tells their bell.
pub async fn withdraw_invitation(state: &AppState, call_id: Uuid, user_id: Uuid) {
    let removed: Vec<Uuid> = match sqlx::query_scalar(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call' AND entity_id = $1 AND kind = $2 AND user_id = $3
           RETURNING id"#,
    )
    .bind(call_id)
    .bind(INVITE)
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(removed) => removed,
        Err(error) => {
            tracing::warn!(%call_id, %user_id, %error, "remove a video call invitation notice");
            return;
        }
    };
    let removed: Vec<(Uuid, Uuid)> = removed.into_iter().map(|id| (id, user_id)).collect();
    publish_notice_event(state, "notification.deleted", call_id, &removed).await;
}

/// The open transaction holding the call's share lock, any replaced
/// `(notice id, user_id)` pairs, the newly written `(notice id, user_id)`
/// pairs and the invitees who had not declined when the lock was taken.
struct PendingInvitations {
    tx: sqlx::Transaction<'static, sqlx::Postgres>,
    replaced: Vec<(Uuid, Uuid)>,
    written: Vec<(Uuid, Uuid)>,
    still_invited: HashSet<Uuid>,
}

/// Locks the open call (`FOR SHARE`) and writes the invitation notices in a
/// transaction the caller commits after the ring. `None` when the call is
/// closed already. Who declined is read again under the lock: a decline
/// takes the call row `FOR UPDATE`, so it either committed before (and its
/// person is skipped here) or waits for this transaction and then removes
/// the notice itself. When `replace_existing` is true («Позвонить ещё раз»),
/// any prior `video_call_invite` rows for each target are deleted right
/// before inserting the replacement inside the same `FOR SHARE` transaction.
/// Each notice's `caller_name` is the row's `inviter_name`. A portal login
/// gets no notice when its cabinet is closed (`patient_notices` false).
async fn write_invitations(
    state: &AppState,
    call: &CallRow,
    invitees: &[PgRow],
    patient_notices: bool,
    replace_existing: bool,
) -> Result<Option<PendingInvitations>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let open: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM video_calls WHERE id = $1 AND ended_at IS NULL FOR SHARE",
    )
    .bind(call.id)
    .fetch_optional(&mut *tx)
    .await?;
    if open.is_none() {
        return Ok(None);
    }
    let candidates: Vec<Uuid> = invitees.iter().map(|row| row.get("user_id")).collect();
    let still_invited: HashSet<Uuid> = sqlx::query_scalar::<_, Uuid>(
        "SELECT user_id FROM video_call_participants
         WHERE call_id = $1 AND user_id = ANY($2) AND declined_at IS NULL AND NOT busy",
    )
    .bind(call.id)
    .bind(&candidates)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let mut replaced = Vec::new();
    let mut written = Vec::new();
    for row in invitees {
        let user_id: Uuid = row.get("user_id");
        if !still_invited.contains(&user_id) {
            continue;
        }
        let is_patient = Role::parse(row.get::<&str, _>("role")) == Some(Role::Patient);
        if is_patient && !patient_notices {
            continue;
        }
        if replace_existing {
            let old_ids: Vec<Uuid> = sqlx::query_scalar(
                r#"DELETE FROM user_notifications
                   WHERE entity_type = 'video_call'
                     AND entity_id = $1
                     AND kind = $2
                     AND user_id = $3
                   RETURNING id"#,
            )
            .bind(call.id)
            .bind(INVITE)
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?;
            replaced.extend(old_ids.into_iter().map(|id| (id, user_id)));
        }
        let patient_id = if is_patient { call.patient_id } else { None };
        let params = json!({ "caller_name": row.get::<Option<String>, _>("inviter_name") });
        if let Some(id) =
            insert_notice(&mut *tx, user_id, INVITE, call.id, patient_id, &params).await?
        {
            written.push((id, user_id));
        }
    }
    Ok(Some(PendingInvitations {
        tx,
        replaced,
        written,
        still_invited,
    }))
}

struct InviteRecipient {
    email: Option<String>,
    name: Option<String>,
    language: Option<String>,
}

/// Claims the call's one invitation e-mail to `user_id`
/// (`invite_email_sent_at`, set in the claiming statement, so two rings at
/// once send one) and sends it in a background task. Without a mailer, a
/// console URL or a valid address nothing is claimed or sent.
async fn send_invite_email(
    state: &AppState,
    call_id: Uuid,
    user_id: Uuid,
    recipient: InviteRecipient,
    caller_name: Option<&str>,
) {
    let skipped = |reason: &str| {
        tracing::info!(%call_id, %user_id, reason, "video call invitation e-mail skipped");
    };
    let mailer = match current_mailer(state).await {
        Ok(mailer) => mailer,
        Err(code) => return skipped(code),
    };
    let Some(console_url) = mailer.console_url().map(str::to_string) else {
        return skipped("mail_not_configured");
    };
    let Some(to) = crate::email_address::normalize_stored_email(
        recipient.email.as_deref().unwrap_or_default(),
    ) else {
        return skipped("no_valid_address");
    };
    let claimed = sqlx::query(
        r#"UPDATE video_call_participants p
           SET invite_email_sent_at = now()
           WHERE p.call_id = $1 AND p.user_id = $2
             AND p.invite_email_sent_at IS NULL
             AND (
                 SELECT count(*) FROM video_call_participants recent
                 WHERE recent.user_id = $2
                   AND recent.invite_email_sent_at > now() - interval '15 minutes'
             ) < 5
             AND EXISTS (SELECT 1 FROM video_calls c
                         WHERE c.id = p.call_id AND c.ended_at IS NULL
                         FOR SHARE)"#,
    )
    .bind(call_id)
    .bind(user_id)
    .execute(&state.db)
    .await;
    match claimed {
        Ok(done) if done.rows_affected() > 0 => {}
        Ok(_) => return,
        Err(error) => {
            tracing::warn!(%call_id, %user_id, %error, "claim the video call invitation e-mail");
            return;
        }
    }

    let db = state.db.clone();
    let inviter = caller_name.unwrap_or("GMED").to_string();
    tokio::spawn(async move {
        let agency = crate::mail::agency_identity(&db).await;
        let call_url = format!("{console_url}/call/{call_id}");
        let logo_url = templates::logo_url(&console_url);
        let rendered = templates::video_call_invite(&VideoCallInviteEmail {
            language: MailLanguage::from_code(recipient.language.as_deref()),
            recipient_name: recipient.name.as_deref().unwrap_or_default(),
            inviter_name: &inviter,
            call_url: &call_url,
            agency: &agency,
            logo_url: Some(&logo_url),
        });
        let outgoing = OutgoingEmail {
            to,
            subject: rendered.subject,
            text: rendered.text,
            html: rendered.html,
            idempotency_key: format!("video-call-invite:{call_id}:{user_id}"),
        };
        match mailer.send(&outgoing).await {
            Ok(_) => tracing::info!(%call_id, %user_id, "video call invitation e-mail sent"),
            Err(error) => tracing::warn!(
                %call_id,
                %user_id,
                code = error.code(),
                "video call invitation e-mail failed"
            ),
        }
    });
}

/// `video_call.updated` to every participant: somebody joined, left or
/// declined and the call goes on.
pub async fn changed(state: &AppState, call_id: Uuid) {
    let Some(call) = current_call(state, call_id).await else {
        return;
    };
    let Some(targets) = participants(state, call_id).await else {
        return;
    };
    realtime::publish_event(state, call_event("video_call.updated", &call, targets)).await;
}

/// After a committed close (`call` as it is after the close):
/// `video_call.ended` to every participant, the call's invitation notices
/// removed and, for a call that rang (a staff join), a `video_call_missed`
/// notice for each person rung who never entered it and did not decline,
/// whatever the end reason except `declined`.
pub async fn closed(state: &AppState, call: &CallRow) {
    if let Some(targets) = participants(state, call.id).await {
        realtime::publish_event(state, call_event("video_call.ended", call, targets)).await;
    }
    match settle_notices(state, call).await {
        Ok((removed, missed)) => {
            publish_notice_event(state, "notification.deleted", call.id, &removed).await;
            publish_notice_event(state, "notification.created", call.id, &missed).await;
        }
        Err(error) => {
            tracing::warn!(call_id = %call.id, %error, "settle the notices of a closed video call");
        }
    }
}

/// Removes the call's invitation notices and writes the missed ones from
/// them (the same person, patient and caller): only who was rung is missed,
/// so a second close finds nothing to turn into a notice. Whether a person
/// missed the call follows the facts, not the end reason (which of two
/// closes wins a race must not decide it): the call rang, the person never
/// had a presence row and did not decline. A declined call leaves none, and
/// somebody who already has the silent entry of a busy ring gets no second one.
/// `(id, user_id)` of the removed and of the written notices.
async fn settle_notices(
    state: &AppState,
    call: &CallRow,
) -> Result<(Vec<(Uuid, Uuid)>, Vec<(Uuid, Uuid)>), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    lock_missed_notices(&mut tx, call.id).await?;
    let removed = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call' AND entity_id = $1 AND kind IN ($2, $3)
           RETURNING id, user_id, kind, patient_id, params"#,
    )
    .bind(call.id)
    .bind(INVITE)
    .bind(PATIENT_WAITING)
    .fetch_all(&mut *tx)
    .await?;

    let rang = call.staff_joined_at.is_some()
        && !matches!(
            call.end_reason,
            Some(EndReason::Declined | EndReason::AppointmentChanged)
        );
    let mut missed = Vec::new();
    if rang {
        let mut seen = HashSet::new();
        for row in &removed {
            let kind: &str = row.get("kind");
            if kind != INVITE {
                continue;
            }
            let user_id: Uuid = row.get("user_id");
            if !seen.insert(user_id) {
                continue;
            }
            let (entered, declined): (bool, bool) = sqlx::query_as(
                r#"SELECT EXISTS (SELECT 1 FROM video_call_presence
                                  WHERE call_id = $1 AND user_id = $2),
                          EXISTS (SELECT 1 FROM video_call_participants
                                  WHERE call_id = $1 AND user_id = $2
                                    AND declined_at IS NOT NULL)"#,
            )
            .bind(call.id)
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
            if entered || declined {
                continue;
            }
            // A cabinet closed since the ring gets no missed notice either.
            let patient_id: Option<Uuid> = row.get("patient_id");
            if !cabinet_lists_notices(state, patient_id).await {
                continue;
            }
            let params = row
                .get::<Option<Value>, _>("params")
                .unwrap_or_else(|| json!({ "caller_name": null }));
            if let Some(id) =
                insert_notice(&mut *tx, user_id, MISSED, call.id, patient_id, &params).await?
            {
                missed.push((id, user_id));
            }
        }
    }
    tx.commit().await?;
    let removed = removed
        .iter()
        .map(|row| (row.get("id"), row.get("user_id")))
        .collect();
    Ok((removed, missed))
}
