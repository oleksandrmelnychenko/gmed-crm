//! One durable chat per call, whether two people talk or six. Joining the media room (not an invitation,
//! a token or permission to administer video history) establishes membership.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_shared::crypto::Domain;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::{
    access,
    lifecycle::{self, CallRow},
};
use crate::{
    audit::{self, AuditContext},
    auth::middleware::AuthUser,
    mail::coded,
    routes::{me, patient_portal_closure, patients, portal_subscription},
    state::AppState,
};

mod attachments;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .merge(attachments::router())
        .route("/video-calls/chats", get(list))
        .route("/video-calls/{call_id}/chat", get(history).post(send))
        .route("/video-calls/{call_id}/chat/read", post(read))
}

fn missing() -> Response {
    coded(
        StatusCode::NOT_FOUND,
        "conference_chat_not_found",
        "Conference chat not available",
    )
}

fn failed(error: impl std::fmt::Display) -> Response {
    tracing::error!(%error, "conference chat");
    coded(
        StatusCode::INTERNAL_SERVER_ERROR,
        "conference_chat_failed",
        "Conference chat unavailable",
    )
}

#[derive(Serialize)]
struct Thread {
    id: Uuid,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    members: Value,
    unread: i64,
    #[serde(skip)]
    joined: DateTime<Utc>,
    #[serde(skip)]
    deletion_rev: i64,
    #[serde(skip)]
    patient_id: Option<Uuid>,
    #[serde(skip)]
    lead_id: Option<Uuid>,
}

// Keep checking the current patient / lead relationship after hangup. An
// appointment's join window is not the lifetime of permission to read its history.
async fn permitted(state: &AppState, auth: &AuthUser, call: &CallRow) -> Result<bool, Response> {
    if let Some(patient) = call.patient_id {
        if auth.role == Role::Patient && me::resolve_self_patient_id(state, auth).await? != patient
        {
            return Ok(false);
        }
        // While the call lasts, whoever may be in it may write in it; the rule
        // for joining already knows about a closed cabinet.
        if call.ended_at.is_some()
            && patient_portal_closure::gate_for(state, patient)
                .await?
                .is_closed()
        {
            return Ok(false);
        }
        if let Err(error) = patients::ensure_patient_processing_not_restricted(state, patient).await
        {
            return if error.status().is_client_error() {
                Ok(false)
            } else {
                Err(error)
            };
        }
    }
    if call.appointment_id.is_some() {
        return access::user_can_read_ended_call(state, call, auth).await;
    }
    if call.patient_id.is_none() && call.lead_id.is_none() {
        return Ok(access::counts_as_staff(auth.role));
    }
    let parties = access::load_parties(state, call).await?;
    access::person_may_take_part(state, &parties, auth.user_id, auth.role, None).await
}

async fn in_running_call(
    state: &AppState,
    user_id: Uuid,
    id: Option<Uuid>,
) -> Result<bool, Response> {
    let Some(id) = id else {
        return Ok(false);
    };
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_participants p
            JOIN video_calls c ON c.id = p.call_id
            WHERE p.call_id = $1 AND p.user_id = $2
              AND p.chat_joined_at IS NOT NULL AND c.ended_at IS NULL)",
    )
    .bind(id)
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(failed)
}

const PAGE: i64 = 30;
async fn threads(
    state: &AppState,
    auth: &AuthUser,
    id: Option<Uuid>,
    offset: i64,
) -> Result<(Vec<Thread>, bool), Response> {
    if state.video.is_none() {
        return Err(missing());
    }
    if access::counts_as_staff(auth.role) {
        auth.require_capability(Capability::ChatUse)?;
        auth.require_capability(Capability::VideoCallsUse)?;
    } else if !in_running_call(state, auth.user_id, id).await? {
        // Everybody in a call has its chat (owner, 2026-12-26), a lead and a
        // patient without a plan too. Afterwards the usual chat gate applies.
        portal_subscription::require_subscription_or_pause(state, auth).await?;
    }
    let rows = sqlx::query(
        r#"SELECT c.id, c.room_name, c.kind, c.appointment_id, c.patient_id, c.lead_id,
            c.created_by, c.created_at, c.staff_joined_at, c.ended_at, c.end_reason, p.chat_joined_at,
            COALESCE((SELECT MAX(m.attachment_deleted_rev) FROM video_call_chat_messages m
                WHERE m.call_id=c.id AND m.created_at>=p.chat_joined_at),0) AS deletion_rev,
            COALESCE((SELECT m.created_at FROM video_call_chat_messages m
                WHERE m.call_id=c.id AND m.created_at>=p.chat_joined_at ORDER BY seq DESC LIMIT 1),c.created_at) AS updated,
            (SELECT count(*) FROM video_call_chat_messages m WHERE m.call_id=c.id
                AND m.seq>p.chat_read_seq AND m.sender_id<>$1 AND m.created_at>=p.chat_joined_at) AS unread,
            (SELECT jsonb_agg(jsonb_build_object('id',a.user_id,'name',u.name) ORDER BY a.chat_joined_at,a.user_id)
                FROM video_call_participants a JOIN users u ON u.id=a.user_id
                WHERE a.call_id=c.id AND a.chat_joined_at IS NOT NULL) AS members
          FROM video_call_participants p JOIN video_calls c ON c.id=p.call_id
          WHERE p.user_id=$1 AND p.chat_joined_at IS NOT NULL AND ($2::uuid IS NULL OR c.id=$2)
            -- The list of chats names a call of two only once something was written.
            AND ($2::uuid IS NOT NULL OR c.kind='group'
              OR EXISTS (SELECT 1 FROM video_call_participants x WHERE x.call_id=c.id OFFSET 2)
              OR EXISTS (SELECT 1 FROM video_call_chat_messages m
                  WHERE m.call_id=c.id AND m.created_at>=p.chat_joined_at))
          ORDER BY updated DESC,c.id DESC LIMIT $3 OFFSET $4"#)
        .bind(auth.user_id).bind(id).bind(PAGE+1).bind(offset)
        .fetch_all(&state.db).await.map_err(failed)?;
    let more = rows.len() > PAGE as usize;
    let mut visible = Vec::new();
    for row in rows.into_iter().take(PAGE as usize) {
        let call = lifecycle::call_from_row(&row);
        if !permitted(state, auth, &call).await? {
            continue;
        }
        visible.push(Thread {
            id: call.id,
            created_at: call.created_at,
            updated_at: row.get("updated"),
            joined: row.get("chat_joined_at"),
            deletion_rev: row.get("deletion_rev"),
            members: row.get("members"),
            unread: row.get("unread"),
            patient_id: call.patient_id,
            lead_id: call.lead_id,
        });
    }
    Ok((visible, more))
}

async fn thread(state: &AppState, auth: &AuthUser, id: Uuid) -> Result<Thread, Response> {
    threads(state, auth, Some(id), 0)
        .await?
        .0
        .pop()
        .ok_or_else(missing)
}

#[derive(Deserialize, Default)]
struct ListQuery {
    call_id: Option<Uuid>,
    #[serde(default)]
    offset: u32,
}

async fn list(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, Response> {
    let offset = i64::from(q.offset);
    let (items, more) = threads(&state, &auth, q.call_id, offset).await?;
    Ok(Json(
        json!({"items":items,"next":more.then_some(offset+PAGE)}),
    ))
}

fn aad(id: Uuid, sender: Uuid, client: Uuid) -> String {
    format!("video_call_chat:{id}:{sender}:{client}")
}

#[derive(Deserialize)]
struct Cursor {
    before: Option<i64>,
    after: Option<i64>,
    deleted_after: Option<i64>,
}

async fn history(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(ctx): Extension<AuditContext>,
    Path(id): Path<Uuid>,
    Query(q): Query<Cursor>,
) -> Result<Json<Value>, Response> {
    let group = thread(&state, &auth, id).await?;
    // Read the removal watermark before the message page. A concurrent
    // removal is then visible either in this response or on the next poll.
    let mut deletion_rev = group.deletion_rev;
    let mut removed = Vec::new();
    if let Some(after) = q.deleted_after.filter(|after| *after < deletion_rev) {
        let changes: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT seq, attachment_deleted_rev FROM video_call_chat_messages
             WHERE call_id=$1 AND created_at >= $2 AND attachment_deleted_rev > $3
               AND attachment_deleted_rev <= $4 ORDER BY attachment_deleted_rev LIMIT 50",
        )
        .bind(id)
        .bind(group.joined)
        .bind(after)
        .bind(deletion_rev)
        .fetch_all(&state.db)
        .await
        .map_err(failed)?;
        for (seq, rev) in changes {
            removed.push(seq);
            deletion_rev = rev;
        }
    }
    let mut rows = sqlx::query(
        r#"SELECT seq,sender_id,client_id,created_at,ciphertext,nonce,key_id,attachment_size,
                  attachment_deleted_rev IS NOT NULL AS attachment_deleted
           FROM video_call_chat_messages WHERE call_id=$1 AND created_at >= $2
             AND ($3::bigint IS NULL OR seq<$3) AND ($4::bigint IS NULL OR seq>$4)
           ORDER BY CASE WHEN $4::bigint IS NOT NULL THEN seq END ASC,seq DESC LIMIT 51"#,
    )
    .bind(id)
    .bind(group.joined)
    .bind(q.before)
    .bind(q.after)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;
    let more = rows.len() > 50;
    rows.truncate(50);
    if q.after.is_none() {
        rows.reverse();
    }
    if q.after.is_none() || !rows.is_empty() {
        ctx.set_action("video_call_chat_viewed");
        ctx.set_entity("video_call", id);
    }
    let mut messages = Vec::with_capacity(rows.len());
    for row in rows {
        let sender: Uuid = row.get("sender_id");
        let client: Uuid = row.get("client_id");
        let text = state
            .message_keys
            .decrypt_to_string_aad(
                row.get::<&str, _>("key_id"),
                Domain::DirectMessages,
                aad(id, sender, client).as_bytes(),
                row.get("ciphertext"),
                row.get("nonce"),
            )
            .map_err(failed)?;
        let size: Option<i64> = row.get("attachment_size");
        let (text, filename) = if size.is_some() {
            let metadata: attachments::Caption = serde_json::from_str(&text).map_err(failed)?;
            (metadata.text, Some(metadata.filename))
        } else {
            (text, None)
        };
        messages.push(
            json!({"seq":row.get::<i64,_>("seq"),"sender_id":sender,"text":text,
            "attachment_deleted":row.get::<bool,_>("attachment_deleted"),
            "attachment_filename":filename,"attachment_size":size,
            "created_at":row.get::<DateTime<Utc>,_>("created_at")}),
        );
    }
    Ok(Json(json!({"thread":group,"messages":messages,"more":more,
            "deleted_attachments":removed,"deletion_rev":deletion_rev})))
}

#[derive(Deserialize)]
struct Send {
    client_id: Uuid,
    text: String,
}

async fn send(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(input): Json<Send>,
) -> Result<Json<Value>, Response> {
    save(&state, &auth, id, input, None).await
}

async fn lock_thread(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    group: &Thread,
) -> Result<(), Response> {
    let locked = lifecycle::lock_call(tx, group.id)
        .await
        .map_err(failed)?
        .ok_or_else(missing)?;
    if locked.patient_id != group.patient_id || locked.lead_id != group.lead_id {
        return Err(missing());
    }
    Ok(())
}

async fn save(
    state: &AppState,
    auth: &AuthUser,
    id: Uuid,
    input: Send,
    file: Option<attachments::Encrypted>,
) -> Result<Json<Value>, Response> {
    let text = input.text.trim();
    if (text.is_empty() && file.is_none()) || text.contains('\0') || text.chars().count() > 4000 {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_chat_text",
            "Expected 1–4000 characters",
        ));
    }
    let group = thread(state, auth, id).await?;
    let sender = auth.user_id;
    let metadata = file
        .as_ref()
        .map(|f| serde_json::to_string(&f.caption))
        .transpose()
        .map_err(failed)?;
    let (ct, nonce, key) = state
        .message_keys
        .encrypt_str_aad(
            Domain::DirectMessages,
            aad(id, sender, input.client_id).as_bytes(),
            metadata.as_deref().unwrap_or(text),
        )
        .map_err(failed)?;
    let mut tx = state.db.begin().await.map_err(failed)?;
    // Serialize with new joins and other sends: an incremental read must never
    // miss a lower sequence number committed after a higher one.
    lock_thread(&mut tx, &group).await?;
    let size = file.as_ref().map(|f| f.size);
    let seq: Option<i64> = sqlx::query_scalar(
        "INSERT INTO video_call_chat_messages(call_id,sender_id,client_id,ciphertext,nonce,key_id,
            attachment_size,attachment_ciphertext,attachment_nonce,attachment_key_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
         ON CONFLICT(call_id,sender_id,client_id) DO NOTHING RETURNING seq",
    )
    .bind(id)
    .bind(sender)
    .bind(input.client_id)
    .bind(ct)
    .bind(nonce)
    .bind(key)
    .bind(size)
    .bind(file.as_ref().map(|f| f.ciphertext.as_slice()))
    .bind(file.as_ref().map(|f| f.nonce.as_slice()))
    .bind(file.as_ref().map(|f| f.key.as_str()))
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let mut usage = None;
    if let Some(seq) = seq {
        if size.is_some() {
            // The insert is visible to this transaction. A duplicate takes no capacity.
            usage = Some(
                gmed_mod_platform::messages::check_chat_attachment_quota(&mut tx, sender, 0)
                    .await?,
            );
        }
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "video_call_chat_message_sent",
                Some(sender),
                "video_call",
                Some(id),
                json!({"seq":seq}),
            ),
        )
        .await
        .map_err(failed)?;
    }
    tx.commit().await.map_err(failed)?;
    if let Some(bytes) = usage {
        metrics::gauge!(crate::business_metrics::CHAT_ATTACHMENT_STORAGE_BYTES).set(bytes as f64);
    }
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
struct Read {
    seq: i64,
}

async fn read(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(input): Json<Read>,
) -> Result<StatusCode, Response> {
    let group = thread(&state, &auth, id).await?;
    sqlx::query(
        "UPDATE video_call_participants SET chat_read_seq=$3
         WHERE call_id=$1 AND user_id=$2 AND chat_read_seq<$3
         AND EXISTS (SELECT 1 FROM video_call_chat_messages WHERE call_id=$1 AND seq=$3 AND created_at >= $4)")
        .bind(id).bind(auth.user_id).bind(input.seq).bind(group.joined)
        .execute(&state.db).await.map_err(failed)?;
    Ok(StatusCode::NO_CONTENT)
}
