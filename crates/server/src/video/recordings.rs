//! Encrypted call media keys (E2EE), explicit per-participant recording consent
//! (§ 201 StGB / DSGVO Art. 9), AES-256-GCM encrypted recording storage +
//! playback-only HTTP Range streaming, and full call CRUD (details, encrypted
//! title/notes, delete).

use std::path::Path as FsPath;

use axum::{
    Extension, Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use base64::Engine as _;
use chrono::{DateTime, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_shared::crypto::{Domain, KeyRegistry};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::access::{self, counts_as_staff};
use super::calls::{call_view, spawn_changed};
use super::lifecycle::{self, CALL_COLUMNS, CallRow, call_from_row, lock_call};
use super::privacy::{RECORDINGS_UPLOAD_DIR, remove_recording_blob};
use crate::audit::{self, AuditContext};
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::routes::patients;
use crate::state::AppState;

const MAX_RECORDING_BYTES: usize = 150 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 200;
const MAX_NOTES_CHARS: usize = 10_000;
const MAX_CLINICAL_ENTRY_CHARS: usize = 5_000;
/// The browser keeps the file and retries for a while after a lost connection.
const RECORDING_POST_END_GRACE_SECONDS: i64 = 3_600;
/// More people than ever pass through one call.
const MAX_PAUSED_FOR: usize = 100;

pub fn router() -> Router<AppState> {
    let upload_router = Router::new()
        .route("/video-calls/{call_id}/recordings", post(upload_recording))
        .layer(DefaultBodyLimit::max(MAX_RECORDING_BYTES + 256 * 1024));

    Router::new()
        .route(
            "/video-calls/{call_id}/details",
            get(get_call_details)
                .patch(update_call_metadata)
                .delete(delete_call),
        )
        .route(
            "/video-calls/{call_id}",
            axum::routing::patch(update_call_metadata).delete(delete_call),
        )
        .route(
            "/video-calls/{call_id}/clinical-entries",
            post(add_clinical_entry),
        )
        .route(
            "/video-calls/{call_id}/recording/request",
            post(request_recording),
        )
        .route(
            "/video-calls/{call_id}/recording/consent",
            post(respond_recording_consent),
        )
        .route(
            "/video-calls/{call_id}/recording/cancel",
            post(cancel_recording),
        )
        .route(
            "/video-calls/{call_id}/recordings/{recording_id}/stream",
            get(stream_recording),
        )
        .route(
            "/video-calls/{call_id}/recordings/{recording_id}",
            delete(delete_recording),
        )
        .merge(upload_router)
}

fn failed(error: impl std::fmt::Display, step: &'static str) -> Response {
    tracing::error!(%error, step, "video call recording/crud");
    coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
}

fn not_found() -> Response {
    coded(StatusCode::NOT_FOUND, "not_found", "Video call not found")
}

fn recording_not_found() -> Response {
    coded(
        StatusCode::NOT_FOUND,
        "not_found",
        "Video call recording not found",
    )
}

fn call_ended() -> Response {
    coded(
        StatusCode::CONFLICT,
        "video_call_ended",
        "The video call has ended",
    )
}

fn e2ee_aad(call_id: Uuid) -> String {
    format!("video_call_e2ee:{call_id}")
}

fn title_aad(call_id: Uuid) -> String {
    format!("video_call_title:{call_id}")
}

fn notes_aad(call_id: Uuid, user_id: Uuid, legacy: bool) -> String {
    if legacy {
        format!("video_call_notes:{call_id}")
    } else {
        format!("video_call_notes:{call_id}:{user_id}")
    }
}

fn clinical_entry_aad(entry_id: Uuid) -> String {
    format!("video_call_clinical_entry:{entry_id}")
}

/// Ensures `call_id` has a 256-bit CSPRNG E2EE media key sealed in `video_calls`
/// (with `Domain::VideoCallMediaKeys`) and returns the base64 key material for
/// authenticated participants. Never sent to LiveKit or logged.
pub(super) async fn ensure_call_e2ee_key(
    keys: &KeyRegistry,
    conn: &mut PgConnection,
    call_id: Uuid,
) -> Result<String, Response> {
    let row = sqlx::query(
        "SELECT e2ee_key_ciphertext, e2ee_key_nonce, e2ee_key_id
         FROM video_calls WHERE id = $1",
    )
    .bind(call_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| failed(error, "load call e2ee key"))?
    .ok_or_else(not_found)?;

    let aad = e2ee_aad(call_id);
    let existing_ct: Option<Vec<u8>> = row.get("e2ee_key_ciphertext");
    let existing_nonce: Option<Vec<u8>> = row.get("e2ee_key_nonce");
    let existing_key_id: Option<String> = row.get("e2ee_key_id");

    if let (Some(ct), Some(nonce), Some(key_id)) = (existing_ct, existing_nonce, existing_key_id) {
        let raw = keys
            .decrypt_aad_zeroizing(
                &key_id,
                Domain::VideoCallMediaKeys,
                aad.as_bytes(),
                &ct,
                &nonce,
            )
            .map_err(|error| failed(error, "decrypt call e2ee key"))?;
        return Ok(base64::engine::general_purpose::STANDARD.encode(&*raw));
    }

    let mut raw = zeroize::Zeroizing::new([0u8; 32]);
    rand::rng().fill(&mut *raw);
    let (ct, nonce, key_id) = keys
        .encrypt_aad(Domain::VideoCallMediaKeys, aad.as_bytes(), &*raw)
        .map_err(|error| failed(error, "encrypt call e2ee key"))?;
    sqlx::query(
        "UPDATE video_calls
         SET e2ee_key_ciphertext = $2, e2ee_key_nonce = $3, e2ee_key_id = $4
         WHERE id = $1",
    )
    .bind(call_id)
    .bind(&ct)
    .bind(&nonce)
    .bind(&key_id)
    .execute(&mut *conn)
    .await
    .map_err(|error| failed(error, "store call e2ee key"))?;

    Ok(base64::engine::general_purpose::STANDARD.encode(*raw))
}

pub(super) fn decrypt_optional_field(
    keys: &KeyRegistry,
    aad: &str,
    ct: Option<Vec<u8>>,
    nonce: Option<Vec<u8>>,
    key_id: Option<String>,
) -> Option<String> {
    let (Some(ct), Some(nonce), Some(key_id)) = (ct, nonce, key_id) else {
        return None;
    };
    match keys.decrypt_to_string_aad(&key_id, Domain::VideoCallNotes, aad.as_bytes(), &ct, &nonce) {
        Ok(text) => (!text.trim().is_empty()).then_some(text),
        Err(error) => {
            tracing::warn!(%error, "decrypt video call encrypted field");
            None
        }
    }
}

pub(super) fn decrypt_call_title(
    keys: &KeyRegistry,
    call_id: Uuid,
    ct: Option<Vec<u8>>,
    nonce: Option<Vec<u8>>,
    key_id: Option<String>,
) -> Option<String> {
    decrypt_optional_field(keys, &title_aad(call_id), ct, nonce, key_id)
}

/// Loads `call_id` if `auth` is CEO (can manage any call) or a staff participant
/// who still passes the call access rule (`reads_call`).
async fn load_manageable_staff_call(
    state: &AppState,
    auth: &AuthUser,
    call_id: Uuid,
) -> Result<CallRow, Response> {
    if !counts_as_staff(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only GMED staff can manage video call history and recordings",
        ));
    }
    auth.require_capability(Capability::VideoCallsUse)?;

    let row = if auth.role == Role::Ceo {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {CALL_COLUMNS} FROM video_calls WHERE id = $1"
        )))
        .bind(call_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| failed(error, "load video call for ceo"))?
    } else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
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
        .map_err(|error| failed(error, "load video call for participant"))?
    };

    let Some(call) = row.as_ref().map(call_from_row) else {
        return Err(not_found());
    };
    if auth.role == Role::Ceo {
        return Ok(call);
    }
    let allowed = if call.is_open() {
        access::caller_may_stay(state, &call, auth).await?
    } else {
        access::user_can_read_ended_call(state, &call, auth).await?
    };
    if !allowed {
        return Err(not_found());
    }
    Ok(call)
}

/// Whether the user was in the call, not only invited.
async fn attended_call<'e, E>(executor: E, call_id: Uuid, user_id: Uuid) -> Result<bool, Response>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_presence
                        WHERE call_id = $1 AND user_id = $2)",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_one(executor)
    .await
    .map_err(|error| failed(error, "check video call attendance"))
}

/// The recordings of a call belong to the people who were in it; the CEO
/// manages all of them.
async fn manages_recordings<'e, E>(
    executor: E,
    auth: &AuthUser,
    call_id: Uuid,
) -> Result<bool, Response>
where
    E: sqlx::PgExecutor<'e>,
{
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    attended_call(executor, call_id, auth.user_id).await
}

/// Who may delete an ended call: the CEO, a person who was in it, and the
/// initiator as long as no recording of the others goes with it.
pub(super) fn may_delete_call(
    role: Role,
    attended: bool,
    initiated: bool,
    has_recording: bool,
) -> bool {
    role == Role::Ceo || attended || (initiated && !has_recording)
}

/// People whose consent stands behind a recording. Entries marked `paused`
/// were in the call without an answer while the recorder stood still.
fn consented_count(snapshot: &serde_json::Value) -> usize {
    snapshot.as_array().map_or(0, |entries| {
        entries
            .iter()
            .filter(|entry| entry["paused"] != json!(true))
            .count()
    })
}

#[derive(Debug, Clone, Serialize)]
struct PresenceSessionView {
    joined_at: DateTime<Utc>,
    left_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
struct DetailedParticipantView {
    user_id: Uuid,
    name: String,
    role: String,
    is_staff: bool,
    state: &'static str,
    invited_by: Option<Uuid>,
    invited_at: DateTime<Utc>,
    recording_consent: Option<&'static str>,
    sessions: Vec<PresenceSessionView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordingView {
    pub id: Uuid,
    pub call_id: Uuid,
    pub recorded_by: Option<Uuid>,
    pub recorded_by_name: Option<String>,
    pub mime_type: String,
    pub size_bytes: i64,
    pub duration_seconds: Option<i32>,
    pub consent_count: usize,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
struct ClinicalEntryView {
    id: Uuid,
    target: String,
    text: String,
    created_by_name: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
struct CallDetailsView {
    id: Uuid,
    kind: String,
    state: &'static str,
    end_reason: Option<&'static str>,
    created_at: DateTime<Utc>,
    staff_joined_at: Option<DateTime<Utc>>,
    ended_at: Option<DateTime<Utc>>,
    duration_seconds: Option<i64>,
    appointment_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    initiator_user_id: Option<Uuid>,
    title: Option<String>,
    notes: Option<String>,
    notes_updated_at: Option<DateTime<Utc>>,
    notes_updated_by_name: Option<String>,
    participants: Vec<DetailedParticipantView>,
    recordings: Vec<RecordingView>,
    /// What went from this call into the medical record, oldest first.
    clinical_entries: Vec<ClinicalEntryView>,
    can_edit: bool,
    can_delete: bool,
    can_end: bool,
}

async fn load_recordings_for_call(
    state: &AppState,
    call_id: Uuid,
) -> Result<Vec<RecordingView>, Response> {
    let rows = sqlx::query(
        r#"SELECT r.id, r.call_id, r.recorded_by, u.name AS recorded_by_name,
                  r.mime_type, r.size_bytes, r.duration_seconds,
                  r.consent_snapshot, r.created_at
           FROM video_call_recordings r
           LEFT JOIN users u ON u.id = r.recorded_by
           WHERE r.call_id = $1
           ORDER BY r.created_at DESC, r.id"#,
    )
    .bind(call_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load video call recordings"))?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let snapshot: serde_json::Value = row.get("consent_snapshot");
            let consent_count = consented_count(&snapshot);
            RecordingView {
                id: row.get("id"),
                call_id: row.get("call_id"),
                recorded_by: row.get("recorded_by"),
                recorded_by_name: row.get("recorded_by_name"),
                mime_type: row.get("mime_type"),
                size_bytes: row.get("size_bytes"),
                duration_seconds: row.get("duration_seconds"),
                consent_count,
                created_at: row.get("created_at"),
            }
        })
        .collect())
}

/// Empty for roles that never read the medical record (interpreters).
async fn load_clinical_entries(
    state: &AppState,
    auth: &AuthUser,
    call_id: Uuid,
) -> Result<Vec<ClinicalEntryView>, Response> {
    if patients::require_clinical_record_access(auth).is_err() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        r#"SELECT e.id, e.target, e.text_ciphertext, e.text_nonce, e.text_key_id,
                  e.created_at, u.name AS created_by_name
           FROM video_call_clinical_entries e
           LEFT JOIN users u ON u.id = e.created_by
           WHERE e.call_id = $1
           ORDER BY e.created_at, e.id"#,
    )
    .bind(call_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load video call clinical entries"))?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let id: Uuid = row.get("id");
            let text = decrypt_optional_field(
                &state.message_keys,
                &clinical_entry_aad(id),
                row.get("text_ciphertext"),
                row.get("text_nonce"),
                row.get("text_key_id"),
            )?;
            Some(ClinicalEntryView {
                id,
                target: row.get("target"),
                text,
                created_by_name: row.get("created_by_name"),
                created_at: row.get("created_at"),
            })
        })
        .collect())
}

async fn build_call_details(
    state: &AppState,
    call: &CallRow,
    auth: &AuthUser,
) -> Result<CallDetailsView, Response> {
    let base = call_view(&state.db, call, auth.user_id, auth.role)
        .await
        .map_err(|error| failed(error, "load call view for details"))?;

    let meta_row = sqlx::query(
        r#"SELECT c.title_ciphertext, c.title_nonce, c.title_key_id,
                  n.notes_ciphertext, n.notes_nonce, n.notes_key_id, n.legacy_aad,
                  n.updated_at AS notes_updated_at, u.name AS notes_updated_by_name,
                  (SELECT floor(EXTRACT(EPOCH FROM (
                              (SELECT max(pr.left_at) FROM video_call_presence pr
                               WHERE pr.call_id = c.id)
                            - (SELECT firsts.first_join FROM (
                                   SELECT min(pr.joined_at) AS first_join
                                   FROM video_call_presence pr
                                   WHERE pr.call_id = c.id
                                   GROUP BY pr.user_id
                                   ORDER BY first_join
                                   OFFSET 1 LIMIT 1) firsts))))::bigint) AS talk_seconds
           FROM video_calls c
           LEFT JOIN video_call_personal_notes n ON n.call_id = c.id AND n.user_id = $2
           LEFT JOIN users u ON u.id = n.user_id
           WHERE c.id = $1"#,
    )
    .bind(call.id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "load video call encrypted metadata"))?
    .ok_or_else(not_found)?;

    let title = decrypt_call_title(
        &state.message_keys,
        call.id,
        meta_row.get("title_ciphertext"),
        meta_row.get("title_nonce"),
        meta_row.get("title_key_id"),
    );
    let notes = decrypt_optional_field(
        &state.message_keys,
        &notes_aad(
            call.id,
            auth.user_id,
            meta_row
                .get::<Option<bool>, _>("legacy_aad")
                .unwrap_or(false),
        ),
        meta_row.get("notes_ciphertext"),
        meta_row.get("notes_nonce"),
        meta_row.get("notes_key_id"),
    );
    let notes_updated_at: Option<DateTime<Utc>> = meta_row.get("notes_updated_at");
    let notes_updated_by_name: Option<String> = meta_row.get("notes_updated_by_name");
    let duration_seconds: Option<i64> = meta_row
        .get::<Option<i64>, _>("talk_seconds")
        .map(|seconds| seconds.max(0));

    let presence_rows = sqlx::query(
        r#"SELECT user_id, joined_at, left_at
           FROM video_call_presence
           WHERE call_id = $1
           ORDER BY joined_at, id"#,
    )
    .bind(call.id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load video call presence sessions"))?;
    let mut sessions_by_user: std::collections::HashMap<Uuid, Vec<PresenceSessionView>> =
        std::collections::HashMap::new();
    for row in presence_rows {
        sessions_by_user
            .entry(row.get("user_id"))
            .or_default()
            .push(PresenceSessionView {
                joined_at: row.get("joined_at"),
                left_at: row.get("left_at"),
            });
    }

    let participants = base
        .participants
        .into_iter()
        .map(|p| DetailedParticipantView {
            sessions: sessions_by_user.remove(&p.user_id).unwrap_or_default(),
            user_id: p.user_id,
            name: p.name,
            role: p.role,
            is_staff: p.is_staff,
            state: p.state,
            invited_by: p.invited_by,
            invited_at: p.invited_at,
            recording_consent: p.recording_consent,
        })
        .collect();

    let recordings = load_recordings_for_call(state, call.id).await?;
    let attended = attended_call(&state.db, call.id, auth.user_id).await?;
    let can_delete = !call.is_open()
        && may_delete_call(
            auth.role,
            attended,
            call.created_by == Some(auth.user_id),
            !recordings.is_empty(),
        );
    // No list of files that cannot be opened.
    let recordings = if attended || auth.role == Role::Ceo {
        recordings
    } else {
        Vec::new()
    };
    let clinical_entries = load_clinical_entries(state, auth, call.id).await?;

    Ok(CallDetailsView {
        id: base.id,
        kind: base.kind,
        state: base.state,
        end_reason: base.end_reason,
        created_at: base.created_at,
        staff_joined_at: base.staff_joined_at,
        ended_at: base.ended_at,
        duration_seconds,
        appointment_id: base.appointment_id,
        patient_id: base.patient_id,
        lead_id: base.lead_id,
        initiator_user_id: base.initiator_user_id,
        title,
        notes,
        notes_updated_at,
        notes_updated_by_name,
        participants,
        recordings,
        clinical_entries,
        can_edit: true,
        can_delete,
        can_end: base.can_end,
    })
}

/// `GET /video-calls/{call_id}/details`: full call details, presence timeline,
/// decrypted title/notes, and encrypted recording list.
async fn get_call_details(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_ctx): Extension<AuditContext>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    let call = load_manageable_staff_call(&state, &auth, call_id).await?;
    audit_ctx.set_action("video_call_details_viewed");
    audit_ctx.set_entity("video_call", call.id);
    let details = build_call_details(&state, &call, &auth).await?;
    Ok(Json(details).into_response())
}

// Missing leaves a field alone; explicit null clears it.
fn metadata_field<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Deserialize)]
struct UpdateCallMetadata {
    #[serde(default, deserialize_with = "metadata_field")]
    title: Option<Option<String>>,
    #[serde(default, deserialize_with = "metadata_field")]
    notes: Option<Option<String>>,
    /// The notes this edit started from (`""` for none). When given and the
    /// stored notes differ, nothing is saved (409 `video_call_notes_changed`):
    /// two windows of the same account cannot silently overwrite each other.
    #[serde(default)]
    notes_base: Option<String>,
}

/// Whether the stored notes of the locked call still are `base`. Stored notes
/// that cannot be decrypted never match, so they are not overwritten.
async fn notes_unchanged_since(
    keys: &KeyRegistry,
    conn: &mut PgConnection,
    call_id: Uuid,
    user_id: Uuid,
    base: &str,
) -> Result<bool, Response> {
    let Some(row) = sqlx::query(
        "SELECT notes_ciphertext, notes_nonce, notes_key_id, legacy_aad
         FROM video_call_personal_notes WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_optional(conn)
    .await
    .map_err(|error| failed(error, "load video call notes for comparison"))?
    else {
        return Ok(base.trim().is_empty());
    };
    let stored = decrypt_optional_field(
        keys,
        &notes_aad(call_id, user_id, row.get("legacy_aad")),
        row.get("notes_ciphertext"),
        row.get("notes_nonce"),
        row.get("notes_key_id"),
    );
    Ok(stored.is_some_and(|text| text.trim() == base.trim()))
}

/// `PATCH /video-calls/{call_id}` (and `PATCH /video-calls/{call_id}/details`):
/// updates encrypted call title and/or notes. Only field names are written to
/// `audit_log` (never plaintext content).
async fn update_call_metadata(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
    body: Result<Json<UpdateCallMetadata>, JsonRejection>,
) -> Result<Response, Response> {
    let call = load_manageable_staff_call(&state, &auth, call_id).await?;
    let Ok(Json(body)) = body else {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            "Invalid call update payload",
        ));
    };

    let mut changed_fields: Vec<&'static str> = Vec::new();
    let title_update: Option<Option<String>> = match body.title {
        None => None,
        Some(None) => {
            changed_fields.push("title");
            Some(None)
        }
        Some(Some(raw)) => {
            let trimmed = raw.trim().to_string();
            if trimmed.chars().count() > MAX_TITLE_CHARS {
                return Err(coded(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "video_call_title_too_long",
                    "Call title must be at most 200 characters",
                ));
            }
            changed_fields.push("title");
            Some((!trimmed.is_empty()).then_some(trimmed))
        }
    };
    let notes_update: Option<Option<String>> = match body.notes {
        None => None,
        Some(None) => {
            changed_fields.push("notes");
            Some(None)
        }
        Some(Some(raw)) => {
            let trimmed = raw.trim().to_string();
            if trimmed.chars().count() > MAX_NOTES_CHARS {
                return Err(coded(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "video_call_notes_too_long",
                    "Call notes must be at most 10000 characters",
                ));
            }
            changed_fields.push("notes");
            Some((!trimmed.is_empty()).then_some(trimmed))
        }
    };

    if changed_fields.is_empty() {
        let details = build_call_details(&state, &call, &auth).await?;
        return Ok(Json(details).into_response());
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin video call metadata update"))?;
    let Some(locked) = lock_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "lock video call for metadata update"))?
    else {
        return Err(not_found());
    };

    if notes_update.is_some()
        && let Some(base) = body.notes_base.as_deref()
        && !notes_unchanged_since(&state.message_keys, &mut tx, locked.id, auth.user_id, base)
            .await?
    {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_notes_changed",
            "Your notes were changed in another window",
        ));
    }

    if let Some(next_title) = title_update {
        match next_title {
            Some(plain) => {
                let (ct, nonce, key_id) = state
                    .message_keys
                    .encrypt_str_aad(
                        Domain::VideoCallNotes,
                        title_aad(locked.id).as_bytes(),
                        &plain,
                    )
                    .map_err(|error| failed(error, "encrypt video call title"))?;
                sqlx::query(
                    "UPDATE video_calls
                     SET title_ciphertext = $2, title_nonce = $3, title_key_id = $4
                     WHERE id = $1",
                )
                .bind(locked.id)
                .bind(&ct)
                .bind(&nonce)
                .bind(&key_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| failed(error, "save encrypted video call title"))?;
            }
            None => {
                sqlx::query(
                    "UPDATE video_calls
                     SET title_ciphertext = NULL, title_nonce = NULL, title_key_id = NULL
                     WHERE id = $1",
                )
                .bind(locked.id)
                .execute(&mut *tx)
                .await
                .map_err(|error| failed(error, "clear video call title"))?;
            }
        }
    }

    if let Some(next_notes) = notes_update {
        match next_notes {
            Some(plain) => {
                let (ct, nonce, key_id) = state
                    .message_keys
                    .encrypt_str_aad(
                        Domain::VideoCallNotes,
                        notes_aad(locked.id, auth.user_id, false).as_bytes(),
                        &plain,
                    )
                    .map_err(|error| failed(error, "encrypt video call notes"))?;
                sqlx::query(
                    "INSERT INTO video_call_personal_notes
                         (call_id, user_id, notes_ciphertext, notes_nonce, notes_key_id)
                     VALUES ($1, $2, $3, $4, $5)
                     ON CONFLICT (call_id, user_id) DO UPDATE
                     SET notes_ciphertext = EXCLUDED.notes_ciphertext,
                         notes_nonce = EXCLUDED.notes_nonce, notes_key_id = EXCLUDED.notes_key_id,
                         updated_at = now(), legacy_aad = false",
                )
                .bind(locked.id)
                .bind(auth.user_id)
                .bind(&ct)
                .bind(&nonce)
                .bind(&key_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| failed(error, "save encrypted video call notes"))?;
            }
            None => {
                sqlx::query(
                    "DELETE FROM video_call_personal_notes WHERE call_id = $1 AND user_id = $2",
                )
                .bind(locked.id)
                .bind(auth.user_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| failed(error, "clear video call notes"))?;
            }
        }
    }

    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_updated",
            Some(auth.user_id),
            "video_call",
            Some(locked.id),
            json!({
                "call_id": locked.id,
                "changed_fields": changed_fields,
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit video call updated"))?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit video call metadata update"))?;

    let details = build_call_details(&state, &locked, &auth).await?;
    Ok(Json(details).into_response())
}

#[derive(Debug, Deserialize)]
struct AddClinicalEntry {
    /// Chosen by the browser: sending the same entry again after a lost answer
    /// must not write it into the record twice.
    #[serde(default)]
    id: Option<Uuid>,
    target: String,
    text: String,
}

/// `POST /video-calls/{call_id}/clinical-entries`: adds a piece of the notes to
/// the medical record of the call's patient and remembers it with the call, in
/// one transaction. The patient always comes from the call, never from the
/// request. The same right and patient access as editing the record by hand.
async fn add_clinical_entry(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
    body: Result<Json<AddClinicalEntry>, JsonRejection>,
) -> Result<Response, Response> {
    let call = load_manageable_staff_call(&state, &auth, call_id).await?;
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let Ok(Json(body)) = body else {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            "Invalid clinical entry payload",
        ));
    };
    let Some(target) = patients::ClinicalAppendTarget::parse(&body.target) else {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "video_call_clinical_target_unknown",
            "Unknown section of the medical record",
        ));
    };
    let text = body.text.trim();
    if !text.chars().any(char::is_alphanumeric) || text.chars().count() > MAX_CLINICAL_ENTRY_CHARS {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "video_call_clinical_text_invalid",
            "The text must have 1 to 5000 characters",
        ));
    }
    let Some(patient_id) = call.patient_id else {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_without_patient",
            "The call has no patient",
        ));
    };
    if !patients::has_patient_edit_access(&state, &auth, patient_id).await? {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Insufficient permissions",
        ));
    }

    let entry_id = body.id.unwrap_or_else(Uuid::new_v4);
    let (ciphertext, nonce, key_id) = state
        .message_keys
        .encrypt_str_aad(
            Domain::VideoCallNotes,
            clinical_entry_aad(entry_id).as_bytes(),
            text,
        )
        .map_err(|error| failed(error, "encrypt video call clinical entry"))?;
    let retention_years = patients::load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin video call clinical entry"))?;
    let inserted = sqlx::query(
        "INSERT INTO video_call_clinical_entries
             (id, call_id, target, text_ciphertext, text_nonce, text_key_id, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(entry_id)
    .bind(call.id)
    .bind(&body.target)
    .bind(&ciphertext)
    .bind(&nonce)
    .bind(&key_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "save video call clinical entry"))?;
    if inserted.rows_affected() == 0 {
        if !is_same_clinical_entry(&state, &mut tx, entry_id, &call, &auth, &body.target, text)
            .await?
        {
            return Err(coded(
                StatusCode::CONFLICT,
                "video_call_clinical_entry_conflict",
                "The entry id is already used",
            ));
        }
        return Ok((StatusCode::OK, Json(json!({ "id": entry_id }))).into_response());
    }
    let source_note = format!("Videoanruf {}", crate::app_time::today().format("%d.%m.%Y"));
    patients::append_clinical_text(
        &mut tx,
        patient_id,
        auth.user_id,
        target,
        text,
        &source_note,
        retention_years,
    )
    .await
    .map_err(|error| failed(error, "append to the medical record"))?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_clinical_entry_added",
            Some(auth.user_id),
            "patient",
            Some(patient_id),
            json!({ "call_id": call.id, "entry_id": entry_id, "target": body.target }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit video call clinical entry"))?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit video call clinical entry"))?;

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_id,
        json!({ "section": target.section() }),
    )
    .await;
    Ok((StatusCode::CREATED, Json(json!({ "id": entry_id }))).into_response())
}

/// Whether the stored entry is this very one: same call, author, section and text.
async fn is_same_clinical_entry(
    state: &AppState,
    conn: &mut PgConnection,
    entry_id: Uuid,
    call: &CallRow,
    auth: &AuthUser,
    target: &str,
    text: &str,
) -> Result<bool, Response> {
    let stored = sqlx::query(
        "SELECT text_ciphertext, text_nonce, text_key_id
         FROM video_call_clinical_entries
         WHERE id = $1 AND call_id = $2 AND created_by = $3 AND target = $4",
    )
    .bind(entry_id)
    .bind(call.id)
    .bind(auth.user_id)
    .bind(target)
    .fetch_optional(conn)
    .await
    .map_err(|error| failed(error, "load video call clinical entry"))?;
    Ok(stored
        .and_then(|row| {
            decrypt_optional_field(
                &state.message_keys,
                &clinical_entry_aad(entry_id),
                row.get("text_ciphertext"),
                row.get("text_nonce"),
                row.get("text_key_id"),
            )
        })
        .is_some_and(|saved| saved == text))
}

/// `DELETE /video-calls/{call_id}`: permanently deletes an ended call, its
/// notifications, and all associated encrypted recording blobs on disk.
/// `audit_log` keeps an immutable `video_call_deleted` record.
async fn delete_call(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    let call = load_manageable_staff_call(&state, &auth, call_id).await?;
    if call.is_open() {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_still_open",
            "End the video call before deleting it",
        ));
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin delete video call"))?;
    let Some(locked) = lock_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "lock video call for delete"))?
    else {
        return Err(not_found());
    };
    if locked.is_open() {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_still_open",
            "End the video call before deleting it",
        ));
    }

    let storage_keys: Vec<String> =
        sqlx::query_scalar("SELECT storage_key FROM video_call_recordings WHERE call_id = $1")
            .bind(locked.id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| failed(error, "load recording keys for call delete"))?;
    let attended = attended_call(&mut *tx, locked.id, auth.user_id).await?;
    if !may_delete_call(
        auth.role,
        attended,
        locked.created_by == Some(auth.user_id),
        !storage_keys.is_empty(),
    ) {
        return Err(not_found());
    }

    sqlx::query(
        "DELETE FROM user_notifications
         WHERE entity_type = 'video_call' AND entity_id = $1",
    )
    .bind(locked.id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "delete notifications for deleted video call"))?;

    sqlx::query("DELETE FROM video_calls WHERE id = $1")
        .bind(locked.id)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "delete video call row"))?;

    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_deleted",
            Some(auth.user_id),
            "video_call",
            Some(locked.id),
            json!({
                "call_id": locked.id,
                "recordings_deleted": storage_keys.len(),
                "had_patient": locked.patient_id.is_some(),
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit video call deleted"))?;

    tx.commit()
        .await
        .map_err(|error| failed(error, "commit delete video call"))?;

    for key in &storage_keys {
        remove_recording_blob(key).await;
    }

    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Helper: loads an open call for a participant (staff OR patient) who is
/// currently allowed to stay in it.
async fn load_open_participant_call(
    state: &AppState,
    auth: &AuthUser,
    call_id: Uuid,
) -> Result<CallRow, Response> {
    if counts_as_staff(auth.role) {
        auth.require_capability(Capability::VideoCallsUse)?;
    }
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
    .map_err(|error| failed(error, "load open video call"))?;
    let Some(call) = row.as_ref().map(call_from_row) else {
        return Err(not_found());
    };
    if !call.is_open() {
        return Err(call_ended());
    }
    if !access::caller_may_stay(state, &call, auth).await? {
        return Err(not_found());
    }
    Ok(call)
}

async fn is_present_in_call<'e, E>(
    executor: E,
    call_id: Uuid,
    user_id: Uuid,
) -> Result<bool, Response>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_presence
                        WHERE call_id = $1 AND user_id = $2 AND left_at IS NULL)",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_one(executor)
    .await
    .map_err(|error| failed(error, "check video call presence"))
}

/// Whether the running request (if any) is held by somebody else who is still
/// in the call: only that person starts over or stops it.
async fn request_held_by_other(
    conn: &mut PgConnection,
    call_id: Uuid,
    user_id: Uuid,
) -> Result<bool, Response> {
    let requester: Option<Uuid> =
        sqlx::query_scalar("SELECT recording_requested_by FROM video_calls WHERE id = $1")
            .bind(call_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| failed(error, "load recording requester"))?;
    match requester {
        Some(requester) if requester != user_id => {
            is_present_in_call(&mut *conn, call_id, requester).await
        }
        _ => Ok(false),
    }
}

/// Keeps the consents of the running request of somebody else before it is
/// ended or replaced: that person may still be uploading the finished file.
async fn keep_ended_request(
    conn: &mut PgConnection,
    call_id: Uuid,
    user_id: Uuid,
) -> Result<(), Response> {
    let running: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT recording_requested_by, recording_requested_at FROM video_calls
         WHERE id = $1 AND recording_requested_by <> $2 AND recording_requested_at IS NOT NULL",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| failed(error, "load recording request to keep"))?;
    let Some((requester, requested_at)) = running else {
        return Ok(());
    };
    let consents = current_consents(&mut *conn, call_id, requester, requested_at).await?;
    sqlx::query(
        "INSERT INTO video_call_ended_recording_requests
             (call_id, requested_by, requested_at, consents)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT DO NOTHING",
    )
    .bind(call_id)
    .bind(requester)
    .bind(requested_at)
    .bind(serde_json::Value::Array(consents))
    .execute(&mut *conn)
    .await
    .map_err(|error| failed(error, "keep ended recording request"))?;
    Ok(())
}

/// A refusal also reaches the ended requests this person was part of (all of
/// them, or the one named). Returns whether there was any.
async fn withdraw_from_ended_requests(
    conn: &mut PgConnection,
    call_id: Uuid,
    user_id: Uuid,
    requested_at: Option<DateTime<Utc>>,
) -> Result<bool, Response> {
    let removed = sqlx::query(
        "DELETE FROM video_call_ended_recording_requests
         WHERE call_id = $1
           AND consents @> jsonb_build_array(jsonb_build_object('user_id', $2::uuid::text))
           AND ($3::timestamptz IS NULL OR requested_at = $3)",
    )
    .bind(call_id)
    .bind(user_id)
    .bind(requested_at)
    .execute(conn)
    .await
    .map_err(|error| failed(error, "withdraw from ended recording requests"))?;
    Ok(removed.rows_affected() > 0)
}

fn recording_held_by_other() -> Response {
    coded(
        StatusCode::CONFLICT,
        "video_call_recording_by_other",
        "Another participant is recording this call",
    )
}

/// `POST /video-calls/{call_id}/recording/request`: a present staff member
/// initiates a recording consent request (§ 201 StGB / DSGVO Art. 9).
async fn request_recording(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
) -> Result<Response, Response> {
    if !counts_as_staff(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only GMED staff can request call recording",
        ));
    }
    let call = load_open_participant_call(&state, &auth, call_id).await?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin recording request"))?;
    let Some(locked) = lock_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "lock call for recording request"))?
        .filter(CallRow::is_open)
    else {
        return Err(call_ended());
    };
    if !is_present_in_call(&mut *tx, locked.id, auth.user_id).await? {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "video_call_not_present",
            "Only a participant currently in the call can request recording",
        ));
    }
    if request_held_by_other(&mut tx, locked.id, auth.user_id).await? {
        return Err(recording_held_by_other());
    }
    keep_ended_request(&mut tx, locked.id, auth.user_id).await?;

    sqlx::query(
        "UPDATE video_calls
         SET recording_requested_by = $2, recording_requested_at = now()
         WHERE id = $1",
    )
    .bind(locked.id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "set recording request"))?;

    // Reset others' consent so every participant explicitly consents to this
    // recording request; requester consents implicitly by requesting.
    sqlx::query(
        r#"UPDATE video_call_participants
           SET recording_consent = CASE WHEN user_id = $2 THEN 'granted' ELSE NULL END,
               recording_consent_at = CASE WHEN user_id = $2 THEN now() ELSE NULL END
           WHERE call_id = $1"#,
    )
    .bind(locked.id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "reset participant recording consents"))?;

    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_recording_requested",
            Some(auth.user_id),
            "video_call",
            Some(locked.id),
            json!({ "call_id": locked.id }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit recording request"))?;
    let reloaded = lifecycle::load_call(&mut tx, locked.id)
        .await
        .map_err(|error| failed(error, "reload call after recording request"))?
        .ok_or_else(not_found)?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit recording request"))?;

    spawn_changed(&state, reloaded.id);
    let view = call_view(&state.db, &reloaded, auth.user_id, auth.role)
        .await
        .map_err(|error| failed(error, "build view after recording request"))?;
    Ok(Json(view).into_response())
}

// Pin delayed requests to the consent prompt that the browser displayed.
#[derive(Debug, Deserialize)]
struct RecordingVersion {
    requested_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct RecordingConsentBody {
    consent: String,
}

/// `POST /video-calls/{call_id}/recording/consent`: any present participant
/// (staff or patient) explicitly grants or declines/withdraws recording consent.
async fn respond_recording_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
    Query(version): Query<RecordingVersion>,
    body: Result<Json<RecordingConsentBody>, JsonRejection>,
) -> Result<Response, Response> {
    let call = load_open_participant_call(&state, &auth, call_id).await?;
    let Ok(Json(body)) = body else {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "invalid_consent",
            "Consent must be 'granted' or 'declined'",
        ));
    };
    let decision = match body.consent.as_str() {
        "granted" => "granted",
        "declined" => "declined",
        _ => {
            return Err(coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_consent",
                "Consent must be 'granted' or 'declined'",
            ));
        }
    };

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin recording consent"))?;
    let Some(locked) = lock_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "lock call for recording consent"))?
        .filter(CallRow::is_open)
    else {
        return Err(call_ended());
    };
    let active: bool = sqlx::query_scalar(
        "SELECT recording_requested_by IS NOT NULL
            AND ($2::timestamptz IS NULL OR recording_requested_at = $2)
         FROM video_calls WHERE id = $1",
    )
    .bind(locked.id)
    .bind(version.requested_at)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "check recording request state"))?;
    // A refusal of the running request reaches the earlier ones too; one that
    // names an ended request reaches only that one.
    let withdrawn = decision == "declined"
        && (active || version.requested_at.is_some())
        && withdraw_from_ended_requests(
            &mut tx,
            locked.id,
            auth.user_id,
            version.requested_at.filter(|_| !active),
        )
        .await?;
    if !active && !withdrawn {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_recording_not_requested",
            "No active recording request for this call",
        ));
    }

    if active {
        sqlx::query(
            "UPDATE video_call_participants
             SET recording_consent = $3, recording_consent_at = now()
             WHERE call_id = $1 AND user_id = $2",
        )
        .bind(locked.id)
        .bind(auth.user_id)
        .bind(decision)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "save recording consent"))?;
    }

    // § 201 StGB: any participant declining or withdrawing consent immediately
    // cancels the active recording request across the entire call.
    if active && decision == "declined" {
        sqlx::query(
            "UPDATE video_calls
             SET recording_requested_by = NULL, recording_requested_at = NULL
             WHERE id = $1",
        )
        .bind(locked.id)
        .execute(&mut *tx)
        .await
        .map_err(|error| failed(error, "clear recording request on decline"))?;
    }

    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_recording_consent",
            Some(auth.user_id),
            "video_call",
            Some(locked.id),
            json!({
                "call_id": locked.id,
                "consent": decision,
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit recording consent"))?;
    let reloaded = lifecycle::load_call(&mut tx, locked.id)
        .await
        .map_err(|error| failed(error, "reload call after recording consent"))?
        .ok_or_else(not_found)?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit recording consent"))?;

    spawn_changed(&state, reloaded.id);
    let view = call_view(&state.db, &reloaded, auth.user_id, auth.role)
        .await
        .map_err(|error| failed(error, "build view after recording consent"))?;
    Ok(Json(view).into_response())
}

/// `POST /video-calls/{call_id}/recording/cancel`: the requester stops the
/// recording or its consent request, also after leaving the call. Anybody else
/// must be staff in the call, and only once the requester is gone: the
/// requester's browser holds the file.
async fn cancel_recording(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
    Query(version): Query<RecordingVersion>,
) -> Result<Response, Response> {
    if !counts_as_staff(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only GMED staff can stop call recording",
        ));
    }
    let call = load_open_participant_call(&state, &auth, call_id).await?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin cancel recording"))?;
    let Some(locked) = lock_call(&mut tx, call.id)
        .await
        .map_err(|error| failed(error, "lock call for cancel recording"))?
        .filter(CallRow::is_open)
    else {
        return Err(call_ended());
    };
    let is_requester: bool = sqlx::query_scalar(
        "SELECT COALESCE(recording_requested_by = $2, false) FROM video_calls WHERE id = $1",
    )
    .bind(locked.id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| failed(error, "check recording requester"))?;
    if !is_requester {
        if !is_present_in_call(&mut *tx, locked.id, auth.user_id).await? {
            return Err(coded(
                StatusCode::FORBIDDEN,
                "video_call_not_present",
                "Only a participant currently in the call can stop recording",
            ));
        }
        if request_held_by_other(&mut tx, locked.id, auth.user_id).await? {
            return Err(recording_held_by_other());
        }
        keep_ended_request(&mut tx, locked.id, auth.user_id).await?;
    }
    let changed = sqlx::query(
        "UPDATE video_calls
         SET recording_requested_by = NULL, recording_requested_at = NULL
         WHERE id = $1 AND ($2::timestamptz IS NULL OR recording_requested_at = $2)",
    )
    .bind(locked.id)
    .bind(version.requested_at)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "clear recording request"))?;
    if changed.rows_affected() == 0 {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_recording_not_requested",
            "Recording request has changed",
        ));
    }
    sqlx::query(
        "UPDATE video_call_participants
         SET recording_consent = NULL, recording_consent_at = NULL
         WHERE call_id = $1",
    )
    .bind(locked.id)
    .execute(&mut *tx)
    .await
    .map_err(|error| failed(error, "clear participant recording consents"))?;

    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_recording_stopped",
            Some(auth.user_id),
            "video_call",
            Some(locked.id),
            json!({ "call_id": locked.id }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit cancel recording"))?;
    let reloaded = lifecycle::load_call(&mut tx, locked.id)
        .await
        .map_err(|error| failed(error, "reload call after cancel recording"))?
        .ok_or_else(not_found)?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit cancel recording"))?;

    spawn_changed(&state, reloaded.id);
    let view = call_view(&state.db, &reloaded, auth.user_id, auth.role)
        .await
        .map_err(|error| failed(error, "build view after cancel recording"))?;
    Ok(Json(view).into_response())
}

fn consent_required() -> Response {
    coded(
        StatusCode::FORBIDDEN,
        "video_call_recording_consent_required",
        "All participants must explicitly consent before recording can be saved",
    )
}

/// The answers to the request of everybody who was in the call since then:
/// `granted`, `null` for no answer, or `refused`. A participant who left
/// before the request was never part of its recording.
async fn current_consents(
    conn: &mut PgConnection,
    call_id: Uuid,
    requester: Uuid,
    requested_at: DateTime<Utc>,
) -> Result<Vec<serde_json::Value>, Response> {
    let rows = sqlx::query(
        "SELECT p.user_id, u.role, p.recording_consent, p.recording_consent_at
         FROM video_call_participants p JOIN users u ON u.id = p.user_id
         WHERE p.call_id = $1 AND (p.user_id = $2 OR EXISTS (
             SELECT 1 FROM video_call_presence pr
             WHERE pr.call_id = p.call_id AND pr.user_id = p.user_id
               AND (pr.left_at IS NULL OR pr.left_at >= $3)
         ))",
    )
    .bind(call_id)
    .bind(requester)
    .bind(requested_at)
    .fetch_all(conn)
    .await
    .map_err(|error| failed(error, "load recording consent rows"))?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let consent: Option<String> = row.get("recording_consent");
            let consent_at: Option<DateTime<Utc>> = row.get("recording_consent_at");
            let answer = consent.map(|consent| {
                if consent == "granted" && consent_at.is_some_and(|at| at >= requested_at) {
                    "granted"
                } else {
                    "refused"
                }
            });
            json!({
                "user_id": row.get::<Uuid, _>("user_id"),
                "role": row.get::<String, _>("role"),
                "consent": answer,
                "consented_at": consent_at.map(|at| at.to_rfc3339()),
            })
        })
        .collect())
}

/// The snapshot stored with a recording; `None` when the consents do not allow
/// it. `paused_for` are the people the recorder saw in the call without an
/// answer and stood still for: only a missing answer is accepted for them,
/// never a refusal, and the snapshot says that they did not consent.
fn consent_snapshot_of(
    consents: &[serde_json::Value],
    recorder: Uuid,
    paused_for: &[Uuid],
) -> Option<serde_json::Value> {
    let recorder = json!(recorder);
    let mut snapshot = Vec::with_capacity(consents.len());
    for person in consents {
        let user_id = &person["user_id"];
        let paused = person["consent"].is_null()
            && *user_id != recorder
            && paused_for.iter().any(|id| *user_id == json!(id));
        if paused {
            snapshot.push(json!({ "user_id": user_id, "role": person["role"], "paused": true }));
        } else if person["consent"] == "granted" {
            snapshot.push(json!({
                "user_id": user_id,
                "role": person["role"],
                "consented_at": person["consented_at"],
            }));
        } else {
            return None;
        }
    }
    (!snapshot.is_empty()).then_some(serde_json::Value::Array(snapshot))
}

// Serialize the final snapshot with consent, cancellation and presence changes.
// A request a colleague ended meanwhile counts with the consents of that moment.
async fn locked_recording_consent(
    conn: &mut PgConnection,
    call_id: Uuid,
    recorder: Uuid,
    requested_at: DateTime<Utc>,
    paused_for: &[Uuid],
) -> Result<serde_json::Value, Response> {
    let running: Option<bool> = sqlx::query_scalar(
        "SELECT COALESCE(recording_requested_by = $2 AND recording_requested_at = $3, false)
         FROM video_calls
         WHERE id = $1
           AND (ended_at IS NULL OR ended_at >= now() - make_interval(secs => $4))
         FOR UPDATE",
    )
    .bind(call_id)
    .bind(recorder)
    .bind(requested_at)
    .bind(RECORDING_POST_END_GRACE_SECONDS as f64)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| failed(error, "lock recording request"))?;
    let consents = match running {
        Some(true) => current_consents(&mut *conn, call_id, recorder, requested_at).await?,
        Some(false) => {
            let kept: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT consents FROM video_call_ended_recording_requests
                 WHERE call_id = $1 AND requested_by = $2 AND requested_at = $3
                   AND ended_at >= now() - make_interval(secs => $4)",
            )
            .bind(call_id)
            .bind(recorder)
            .bind(requested_at)
            .bind(RECORDING_POST_END_GRACE_SECONDS as f64)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| failed(error, "load ended recording request"))?;
            kept.and_then(|consents| consents.as_array().cloned())
                .ok_or_else(consent_required)?
        }
        None => return Err(consent_required()),
    };
    consent_snapshot_of(&consents, recorder, paused_for).ok_or_else(consent_required)
}

/// Locks the call and returns the recording this person already saved from the
/// very same bytes.
async fn saved_recording(
    conn: &mut PgConnection,
    call_id: Uuid,
    recorder: Uuid,
    sha256_hex: &str,
) -> Result<Option<Uuid>, Response> {
    if lock_call(&mut *conn, call_id)
        .await
        .map_err(|error| failed(error, "lock call for recording"))?
        .is_none()
    {
        return Err(not_found());
    }
    sqlx::query_scalar(
        "SELECT id FROM video_call_recordings
         WHERE call_id = $1 AND recorded_by = $2 AND sha256_hex = $3
         LIMIT 1",
    )
    .bind(call_id)
    .bind(recorder)
    .bind(sha256_hex)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| failed(error, "look for a saved recording"))
}

/// Validates container magic bytes and returns a normalized safe MIME type.
fn sniff_recording_mime(bytes: &[u8], declared_mime: Option<&str>) -> Option<&'static str> {
    // WebM / Matroska EBML header: 0x1A 0x45 0xDF 0xA3
    if bytes.len() >= 4 && bytes[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        let is_audio_only = declared_mime
            .map(|m| m.trim().to_ascii_lowercase().starts_with("audio/"))
            .unwrap_or(false);
        return Some(if is_audio_only {
            "audio/webm"
        } else {
            "video/webm"
        });
    }
    // ISO BMFF / MP4: bytes 4..8 == "ftyp"
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let is_audio_only = declared_mime
            .map(|m| m.trim().to_ascii_lowercase().starts_with("audio/"))
            .unwrap_or(false);
        return Some(if is_audio_only {
            "audio/mp4"
        } else {
            "video/mp4"
        });
    }
    // OGG: "OggS"
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return Some("audio/ogg");
    }
    None
}

/// `POST /video-calls/{call_id}/recordings`: uploads an E2EE-compatible
/// browser recording for `call_id`, verifying § 201 StGB recording consent,
/// sniffing container magic bytes, and encrypting with AES-256-GCM at rest.
async fn upload_recording(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(call_id): Path<Uuid>,
    Query(version): Query<RecordingVersion>,
    mut multipart: Multipart,
) -> Result<Response, Response> {
    let call = load_manageable_staff_call(&state, &auth, call_id).await?;
    if let Some(ended_at) = call.ended_at
        && (Utc::now() - ended_at).num_seconds() > RECORDING_POST_END_GRACE_SECONDS
    {
        return Err(coded(
            StatusCode::CONFLICT,
            "video_call_recording_window_closed",
            "Recording uploads are only accepted during or right after a call",
        ));
    }

    // Never hold a row lock or a connection while receiving a large upload.
    let requested_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT recording_requested_at FROM video_calls
         WHERE id = $1 AND recording_requested_by = $2 AND recording_requested_at IS NOT NULL
           AND ($3::timestamptz IS NULL OR recording_requested_at = $3)
         UNION ALL
         SELECT requested_at FROM video_call_ended_recording_requests
         WHERE call_id = $1 AND requested_by = $2 AND requested_at = $3
         LIMIT 1",
    )
    .bind(call.id)
    .bind(auth.user_id)
    .bind(version.requested_at)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "check recording request"))?;
    let requested_at = requested_at.ok_or_else(consent_required)?;

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut declared_mime: Option<String> = None;
    let mut duration_seconds: Option<i32> = None;
    let mut paused_for: Vec<Uuid> = Vec::new();

    while let Some(field) = multipart.next_field().await.map_err(|_| {
        coded(
            StatusCode::BAD_REQUEST,
            "invalid_multipart",
            "Invalid recording upload payload",
        )
    })? {
        match field.name() {
            Some("file") => {
                declared_mime = field.content_type().map(str::to_string);
                let data = field.bytes().await.map_err(|_| {
                    coded(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "recording_too_large",
                        "Recording exceeds maximum allowed size",
                    )
                })?;
                if data.is_empty() || data.len() > MAX_RECORDING_BYTES {
                    return Err(coded(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "invalid_recording_size",
                        "Recording file is empty or exceeds size limit",
                    ));
                }
                file_bytes = Some(data.to_vec());
            }
            Some("duration_seconds") => {
                if let Ok(text) = field.text().await
                    && let Ok(parsed) = text.trim().parse::<i32>()
                    && parsed >= 0
                {
                    duration_seconds = Some(parsed);
                }
            }
            Some("paused_for") => {
                paused_for = field
                    .text()
                    .await
                    .ok()
                    .and_then(|text| serde_json::from_str::<Vec<Uuid>>(&text).ok())
                    .filter(|ids| ids.len() <= MAX_PAUSED_FOR)
                    .ok_or_else(|| {
                        coded(
                            StatusCode::BAD_REQUEST,
                            "invalid_paused_for",
                            "paused_for must be a JSON array of user ids",
                        )
                    })?;
            }
            _ => {}
        }
    }

    let Some(plaintext) = file_bytes else {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "missing_recording_file",
            "Missing recording file",
        ));
    };
    let Some(mime_type) = sniff_recording_mime(&plaintext, declared_mime.as_deref()) else {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unsupported_recording_format",
            "Only WebM, MP4 or OGG media recordings are accepted",
        ));
    };

    let size_bytes = i64::try_from(plaintext.len()).map_err(|_| {
        coded(
            StatusCode::PAYLOAD_TOO_LARGE,
            "recording_too_large",
            "Recording exceeds maximum size",
        )
    })?;
    let sha256_hex = hex::encode(Sha256::digest(&plaintext));
    let encryption_key_id = state.message_keys.active_id().to_string();
    let sealed = state
        .message_keys
        .seal_blob_for_domain(Domain::VideoCallRecordings, &plaintext)
        .map_err(|error| failed(error, "encrypt video call recording"))?;

    let recording_id = Uuid::new_v4();
    let storage_key = format!("{recording_id}.enc");
    tokio::fs::create_dir_all(FsPath::new(RECORDINGS_UPLOAD_DIR))
        .await
        .map_err(|error| failed(error, "create recordings upload dir"))?;
    let temp_path = FsPath::new(RECORDINGS_UPLOAD_DIR).join(format!("{recording_id}.tmp"));
    let final_path = FsPath::new(RECORDINGS_UPLOAD_DIR).join(&storage_key);
    tokio::fs::write(&temp_path, &sealed)
        .await
        .map_err(|error| failed(error, "write temporary encrypted recording"))?;
    if let Err(error) = tokio::fs::rename(&temp_path, &final_path).await {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(failed(error, "finalize encrypted recording file"));
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            remove_recording_blob(&storage_key).await;
            return Err(failed(error, "begin insert recording"));
        }
    };
    // A repeated upload whose first answer got lost is the same recording. The
    // call row stays locked, so two attempts cannot both miss it.
    let saved = match saved_recording(&mut tx, call.id, auth.user_id, &sha256_hex).await {
        Ok(saved) => saved,
        Err(response) => {
            let _ = tx.rollback().await;
            remove_recording_blob(&storage_key).await;
            return Err(response);
        }
    };
    if let Some(saved_id) = saved {
        let _ = tx.rollback().await;
        remove_recording_blob(&storage_key).await;
        let saved = load_recordings_for_call(&state, call.id)
            .await?
            .into_iter()
            .find(|recording| recording.id == saved_id)
            .ok_or_else(recording_not_found)?;
        return Ok((StatusCode::OK, Json(saved)).into_response());
    }
    let consent_snapshot =
        match locked_recording_consent(&mut tx, call.id, auth.user_id, requested_at, &paused_for)
            .await
        {
            Ok(snapshot) => snapshot,
            Err(response) => {
                let _ = tx.rollback().await;
                remove_recording_blob(&storage_key).await;
                return Err(response);
            }
        };
    let consent_count = consented_count(&consent_snapshot);
    let paused_count = consent_snapshot.as_array().map_or(0, Vec::len) - consent_count;
    let inserted = sqlx::query(
        r#"INSERT INTO video_call_recordings
               (id, call_id, recorded_by, storage_key, mime_type, size_bytes,
                duration_seconds, sha256_hex, encryption_key_id, consent_snapshot)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
           RETURNING created_at"#,
    )
    .bind(recording_id)
    .bind(call.id)
    .bind(auth.user_id)
    .bind(&storage_key)
    .bind(mime_type)
    .bind(size_bytes)
    .bind(duration_seconds)
    .bind(&sha256_hex)
    .bind(&encryption_key_id)
    .bind(&consent_snapshot)
    .fetch_one(&mut *tx)
    .await;

    let row = match inserted {
        Ok(row) => row,
        Err(error) => {
            let _ = tx.rollback().await;
            remove_recording_blob(&storage_key).await;
            return Err(failed(error, "insert video call recording row"));
        }
    };
    let created_at: DateTime<Utc> = row.get("created_at");

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_recording_created",
            Some(auth.user_id),
            "video_call_recording",
            Some(recording_id),
            json!({
                "call_id": call.id,
                "recording_id": recording_id,
                "mime_type": mime_type,
                "size_bytes": size_bytes,
                "duration_seconds": duration_seconds,
                "consent_count": consent_count,
                "paused_count": paused_count,
            }),
        ),
    )
    .await
    {
        let _ = tx.rollback().await;
        remove_recording_blob(&storage_key).await;
        return Err(failed(error, "audit video call recording created"));
    }

    if let Err(error) = tx.commit().await {
        remove_recording_blob(&storage_key).await;
        return Err(failed(error, "commit video call recording"));
    }

    let recorder_name: Option<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(auth.user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();

    Ok((
        StatusCode::CREATED,
        Json(RecordingView {
            id: recording_id,
            call_id: call.id,
            recorded_by: Some(auth.user_id),
            recorded_by_name: recorder_name,
            mime_type: mime_type.to_string(),
            size_bytes,
            duration_seconds,
            consent_count,
            created_at,
        }),
    )
        .into_response())
}

fn parse_byte_range(header_val: &str, total: usize) -> Option<(usize, usize)> {
    let spec = header_val.trim().strip_prefix("bytes=")?;
    if spec.contains(',') || total == 0 {
        return None;
    }
    let (start_str, end_str) = spec.split_once('-')?;
    if start_str.is_empty() {
        let suffix: usize = end_str.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        Some((start, total - 1))
    } else {
        let start: usize = start_str.parse().ok()?;
        if start >= total {
            return None;
        }
        let end = if end_str.is_empty() {
            total - 1
        } else {
            end_str.parse::<usize>().ok()?.min(total - 1)
        };
        (start <= end).then_some((start, end))
    }
}

/// `GET /video-calls/{call_id}/recordings/{recording_id}/stream`: decrypts and
/// streams a recording for inline playback inside GMED (no download
/// disposition, `Cache-Control: no-store, private`, synchronously audited).
async fn stream_recording(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((call_id, recording_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Response, Response> {
    let call = load_manageable_staff_call(&state, &auth, call_id).await?;
    if !manages_recordings(&state.db, &auth, call.id).await? {
        return Err(recording_not_found());
    }
    let row = sqlx::query(
        "SELECT storage_key, mime_type
         FROM video_call_recordings
         WHERE id = $1 AND call_id = $2",
    )
    .bind(recording_id)
    .bind(call.id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "load recording metadata for stream"))?
    .ok_or_else(recording_not_found)?;

    let storage_key: String = row.get("storage_key");
    let mime_type: String = row.get("mime_type");
    let mut components = FsPath::new(storage_key.trim()).components();
    let path = match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(_)), None) => {
            FsPath::new(RECORDINGS_UPLOAD_DIR).join(storage_key.trim())
        }
        _ => return Err(recording_not_found()),
    };

    let sealed = tokio::fs::read(&path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            recording_not_found()
        } else {
            failed(error, "read encrypted recording blob")
        }
    })?;
    let plaintext = state
        .message_keys
        .open_blob_for_domain(Domain::VideoCallRecordings, &sealed, true)
        .map_err(|error| failed(error, "decrypt recording blob"))?;

    let mut audit_tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin playback audit tx"))?;
    audit::write_in_transaction(
        &mut audit_tx,
        &audit::domain_event(
            "video_call_recording_played",
            Some(auth.user_id),
            "video_call_recording",
            Some(recording_id),
            json!({
                "call_id": call.id,
                "recording_id": recording_id,
                "has_range": headers.contains_key(header::RANGE),
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit video call recording played"))?;
    audit_tx
        .commit()
        .await
        .map_err(|error| failed(error, "commit playback audit tx"))?;

    let total = plaintext.len();
    let content_type = mime_type
        .parse::<header::HeaderValue>()
        .unwrap_or_else(|_| header::HeaderValue::from_static("video/webm"));

    if let Some(range_header) = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
    {
        let Some((start, end)) = parse_byte_range(range_header, total) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{total}"))],
            )
                .into_response());
        };
        let slice = plaintext[start..=end].to_vec();
        let len = slice.len();
        return Ok(Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::CONTENT_LENGTH, len.to_string())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{end}/{total}"),
            )
            .header(header::CONTENT_DISPOSITION, "inline")
            .header(header::CACHE_CONTROL, "no-store, private")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(Body::from(slice))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()));
    }

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, total.to_string())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_DISPOSITION, "inline")
        .header(header::CACHE_CONTROL, "no-store, private")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from(plaintext))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()))
}

/// `DELETE /video-calls/{call_id}/recordings/{recording_id}`: permanently
/// deletes a recording row and its encrypted blob on disk.
async fn delete_recording(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((call_id, recording_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, Response> {
    let call = load_manageable_staff_call(&state, &auth, call_id).await?;
    if !manages_recordings(&state.db, &auth, call.id).await? {
        return Err(recording_not_found());
    }
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "begin delete recording"))?;
    let storage_key: Option<String> = sqlx::query_scalar(
        "DELETE FROM video_call_recordings
         WHERE id = $1 AND call_id = $2
         RETURNING storage_key",
    )
    .bind(recording_id)
    .bind(call.id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| failed(error, "delete recording row"))?;

    let Some(storage_key) = storage_key else {
        return Err(recording_not_found());
    };
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_recording_deleted",
            Some(auth.user_id),
            "video_call_recording",
            Some(recording_id),
            json!({
                "call_id": call.id,
                "recording_id": recording_id,
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit delete recording"))?;
    tx.commit()
        .await
        .map_err(|error| failed(error, "commit delete recording"))?;

    remove_recording_blob(&storage_key).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_only_supported_media_magic_bytes() {
        assert_eq!(
            sniff_recording_mime(&[0x1A, 0x45, 0xDF, 0xA3, 0x01], Some("video/webm")),
            Some("video/webm")
        );
        assert_eq!(
            sniff_recording_mime(
                &[0x1A, 0x45, 0xDF, 0xA3, 0x01],
                Some("audio/webm;codecs=opus")
            ),
            Some("audio/webm")
        );
        assert_eq!(
            sniff_recording_mime(b"\x00\x00\x00\x18ftypisom\x00\x00", Some("video/mp4")),
            Some("video/mp4")
        );
        assert_eq!(
            sniff_recording_mime(b"OggS\x00\x02", None),
            Some("audio/ogg")
        );
        assert_eq!(
            sniff_recording_mime(b"<svg onload=alert(1)>", Some("video/webm")),
            None
        );
        assert_eq!(
            sniff_recording_mime(b"<!DOCTYPE html>", Some("video/webm")),
            None
        );
        assert_eq!(sniff_recording_mime(b"MZ\x90\x00", Some("video/mp4")), None);
    }

    #[test]
    fn paused_people_are_not_counted_as_consenting() {
        assert_eq!(
            consented_count(&json!([
                { "role": "ceo", "consented_at": "2026-12-22T10:00:00Z" },
                { "role": "patient", "paused": true },
            ])),
            1
        );
    }

    #[test]
    fn only_a_missing_answer_of_a_named_person_counts_as_paused() {
        let [recorder, patient, newcomer] = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        let person = |id: Uuid, consent: Option<&str>| json!({ "user_id": id, "role": "x", "consent": consent });
        let with = |answer| {
            [
                person(recorder, Some("granted")),
                person(patient, Some("granted")),
                person(newcomer, answer),
            ]
        };
        let saved = consent_snapshot_of(&with(None), recorder, &[newcomer]).unwrap();
        assert_eq!(consented_count(&saved), 2);
        assert!(consent_snapshot_of(&with(None), recorder, &[]).is_none());
        assert!(consent_snapshot_of(&with(Some("refused")), recorder, &[newcomer]).is_none());
        assert!(consent_snapshot_of(&[person(recorder, None)], recorder, &[recorder]).is_none());
        assert!(consent_snapshot_of(&[], recorder, &[]).is_none());
    }

    #[test]
    fn an_absent_initiator_deletes_a_call_only_without_a_recording() {
        let role = Role::PatientManager;
        assert!(may_delete_call(role, true, false, true));
        assert!(may_delete_call(role, false, true, false));
        assert!(!may_delete_call(role, false, true, true));
        assert!(!may_delete_call(role, false, false, false));
        assert!(may_delete_call(Role::Ceo, false, false, true));
    }

    #[test]
    fn parses_single_http_byte_ranges() {
        assert_eq!(parse_byte_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_byte_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_byte_range("bytes=-200", 1000), Some((800, 999)));
        assert_eq!(parse_byte_range("bytes=0-5000", 1000), Some((0, 999)));
        assert_eq!(parse_byte_range("bytes=1000-1001", 1000), None);
        assert_eq!(parse_byte_range("bytes=0-10, 20-30", 1000), None);
        assert_eq!(parse_byte_range("bytes=50-10", 1000), None);
    }
}
