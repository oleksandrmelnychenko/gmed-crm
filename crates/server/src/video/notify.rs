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
use uuid::Uuid;

use super::lifecycle::{CallRow, EndReason, load_call};
use crate::mail::OutgoingEmail;
use crate::mail::connection::current_mailer;
use crate::mail::templates::{self, MailLanguage, VideoCallInviteEmail};
use crate::realtime::{self, RealtimeEvent};
use crate::state::AppState;
use gmed_domain::role::Role;

const INVITE: &str = "video_call_invite";
const MISSED: &str = "video_call_missed";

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
/// without names; the UI words the notice from `kind` and `params`.
async fn insert_notice<'e, E>(
    executor: E,
    user_id: Uuid,
    kind: &str,
    call_id: Uuid,
    patient_id: Option<Uuid>,
    params: &Value,
) -> Result<Uuid, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let (title, body) = if kind == MISSED {
        ("Missed video call", "Open chat")
    } else {
        ("Incoming video call", "Open call")
    };
    sqlx::query_scalar(
        r#"INSERT INTO user_notifications
               (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           VALUES ($1, $2, $3, $4, 'video_call', $5, $6, $7)
           RETURNING id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(call_id)
    .bind(patient_id)
    .bind(params)
    .fetch_one(executor)
    .await
}

/// Rings the call after its first staff join (`joiner`): every other
/// participant who is not in the call and has not declined gets
/// `video_call.ringing` and a `video_call_invite` notice, and a portal login
/// one invitation e-mail per call. A portal login's notice is listed under
/// the call's patient, so a parent sees it under the child the call is about.
pub async fn ring(state: &AppState, call_id: Uuid, joiner: Uuid) {
    let Some(call) = current_call(state, call_id).await.filter(CallRow::is_open) else {
        return;
    };
    let caller_name: Option<String> =
        sqlx::query_scalar("SELECT NULLIF(btrim(name), '') FROM users WHERE id = $1")
            .bind(joiner)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%call_id, %error, "load the caller of a video call");
                None
            })
            .flatten();
    let invitees = match sqlx::query(
        r#"SELECT p.user_id, u.role, u.name, u.email, u.preferred_language
           FROM video_call_participants p
           JOIN users u ON u.id = p.user_id
           WHERE p.call_id = $1
             AND p.user_id <> $2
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
    .bind(joiner)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%call_id, %error, "load the invitees of a video call");
            return;
        }
    };
    if invitees.is_empty() {
        return;
    }

    let targets = invitees.iter().map(|row| row.get("user_id")).collect();
    realtime::publish_event(state, call_event("video_call.ringing", &call, targets)).await;

    let params = json!({ "caller_name": caller_name });
    for row in &invitees {
        let user_id: Uuid = row.get("user_id");
        let is_patient = Role::parse(row.get::<&str, _>("role")) == Some(Role::Patient);
        let patient_id = if is_patient { call.patient_id } else { None };
        match insert_notice(&state.db, user_id, INVITE, call_id, patient_id, &params).await {
            Ok(id) => {
                publish_notice_event(state, "notification.created", call_id, &[(id, user_id)]).await
            }
            Err(error) => {
                tracing::warn!(%call_id, %user_id, %error, "write the video call invitation notice");
            }
        }
        if is_patient {
            send_invite_email(
                state,
                call_id,
                user_id,
                InviteRecipient {
                    email: row.get("email"),
                    name: row.get("name"),
                    language: row.get("preferred_language"),
                },
                caller_name.as_deref(),
            )
            .await;
        }
    }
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
             AND EXISTS (SELECT 1 FROM video_calls c
                         WHERE c.id = p.call_id AND c.ended_at IS NULL)"#,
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
/// removed and, for a call that rang and nobody answered (`missed` after a
/// staff join), a `video_call_missed` notice for each person rung who never
/// entered it.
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
/// them (the same person, patient and caller): only who was rung is missed.
/// `(id, user_id)` of the removed and of the written notices.
async fn settle_notices(
    state: &AppState,
    call: &CallRow,
) -> Result<(Vec<(Uuid, Uuid)>, Vec<(Uuid, Uuid)>), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let removed = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call' AND entity_id = $1 AND kind = $2
           RETURNING id, user_id, patient_id, params"#,
    )
    .bind(call.id)
    .bind(INVITE)
    .fetch_all(&mut *tx)
    .await?;

    let rang = call.end_reason == Some(EndReason::Missed) && call.staff_joined_at.is_some();
    let mut missed = Vec::new();
    if rang {
        let mut seen = HashSet::new();
        for row in &removed {
            let user_id: Uuid = row.get("user_id");
            if !seen.insert(user_id) {
                continue;
            }
            let entered: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM video_call_presence
                                WHERE call_id = $1 AND user_id = $2)",
            )
            .bind(call.id)
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
            if entered {
                continue;
            }
            let params = row
                .get::<Option<Value>, _>("params")
                .unwrap_or_else(|| json!({ "caller_name": null }));
            let id = insert_notice(
                &mut *tx,
                user_id,
                MISSED,
                call.id,
                row.get("patient_id"),
                &params,
            )
            .await?;
            missed.push((id, user_id));
        }
    }
    tx.commit().await?;
    let removed = removed
        .iter()
        .map(|row| (row.get("id"), row.get("user_id")))
        .collect();
    Ok((removed, missed))
}
