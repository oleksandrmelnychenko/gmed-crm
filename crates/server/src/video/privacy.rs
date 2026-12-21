//! Call records and the two data-protection flows: erasure of a patient
//! record deletes the calls about the patient, and the Art. 15 export lists
//! them. A call between two colleagues has no patient and belongs to neither.

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub const RECORDINGS_UPLOAD_DIR: &str = "uploads/video-recordings";

#[derive(Debug, Default)]
pub struct ErasedPatientCalls {
    pub deleted_calls: u64,
    pub open_rooms: Vec<String>,
    pub recording_storage_keys: Vec<String>,
}

/// Deletes every call about the patient in the erasure transaction: the
/// participants, presence rows and recording rows go with it (foreign keys
/// cascade), the notifications that point at the calls go first. Returns the
/// deleted call count plus open room names (to delete on LiveKit right after
/// commit) and recording storage keys (to delete encrypted files from disk).
pub async fn delete_patient_calls_detailed_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<ErasedPatientCalls, sqlx::Error> {
    let open_rooms: Vec<String> = sqlx::query_scalar(
        "SELECT room_name FROM video_calls WHERE patient_id = $1 AND ended_at IS NULL",
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let recording_storage_keys: Vec<String> = sqlx::query_scalar(
        r#"SELECT r.storage_key
           FROM video_call_recordings r
           JOIN video_calls c ON c.id = r.call_id
           WHERE c.patient_id = $1"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call'
             AND entity_id IN (SELECT id FROM video_calls WHERE patient_id = $1)"#,
    )
    .bind(patient_id)
    .execute(&mut **tx)
    .await?;
    let deleted_calls = sqlx::query("DELETE FROM video_calls WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    Ok(ErasedPatientCalls {
        deleted_calls,
        open_rooms,
        recording_storage_keys,
    })
}

/// Deletes every call about the lead in the deletion/purge transaction:
/// participants, presence rows and recording rows cascade with the call, and
/// notifications pointing at the calls are deleted first. Returns the deleted
/// call count plus open room names (to delete on LiveKit right after commit)
/// and recording storage keys (to delete encrypted files from disk).
pub async fn delete_lead_calls_detailed_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
) -> Result<ErasedPatientCalls, sqlx::Error> {
    let open_rooms: Vec<String> = sqlx::query_scalar(
        "SELECT room_name FROM video_calls WHERE lead_id = $1 AND ended_at IS NULL",
    )
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await?;
    let recording_storage_keys: Vec<String> = sqlx::query_scalar(
        r#"SELECT r.storage_key
           FROM video_call_recordings r
           JOIN video_calls c ON c.id = r.call_id
           WHERE c.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call'
             AND entity_id IN (SELECT id FROM video_calls WHERE lead_id = $1)"#,
    )
    .bind(lead_id)
    .execute(&mut **tx)
    .await?;
    let deleted_calls = sqlx::query("DELETE FROM video_calls WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    Ok(ErasedPatientCalls {
        deleted_calls,
        open_rooms,
        recording_storage_keys,
    })
}

/// Convenience wrapper returning only the deleted call count.
pub async fn delete_patient_calls_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<u64, sqlx::Error> {
    Ok(delete_patient_calls_detailed_in_tx(tx, patient_id)
        .await?
        .deleted_calls)
}

/// Removes an encrypted video call recording blob from disk safely.
pub async fn remove_recording_blob(storage_key: &str) {
    let trimmed = storage_key.trim();
    if trimmed.is_empty() {
        return;
    }
    let mut components = std::path::Path::new(trimmed).components();
    let safe_path = match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(_)), None) => {
            std::path::Path::new(RECORDINGS_UPLOAD_DIR).join(trimmed)
        }
        _ => {
            tracing::warn!(storage_key = trimmed, "refused unsafe video recording path");
            return;
        }
    };
    if let Err(error) = tokio::fs::remove_file(&safe_path).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(storage_key = trimmed, %error, "failed to remove video recording blob");
    }
}

/// The calls about the patient for the data export, oldest first:
/// `[{ created_at, staff_joined_at, ended_at, end_reason, participants:
/// [{ role, joined_at, left_at }], recordings: [{ created_at, duration_seconds,
/// mime_type }] }]`. A participant is named by the role of the account only.
/// No user id, name, room name, storage key or call id.
pub async fn export_patient_calls(db: &PgPool, patient_id: Uuid) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar::<_, Value>(
        r#"SELECT COALESCE(jsonb_agg(
                      jsonb_build_object(
                          'created_at', c.created_at,
                          'staff_joined_at', c.staff_joined_at,
                          'ended_at', c.ended_at,
                          'end_reason', c.end_reason,
                          'participants', COALESCE((
                              SELECT jsonb_agg(
                                         jsonb_build_object(
                                             'role', u.role,
                                             'joined_at', presence.joined_at,
                                             'left_at', presence.left_at)
                                         ORDER BY presence.joined_at NULLS LAST, u.role)
                              FROM video_call_participants participant
                              JOIN users u ON u.id = participant.user_id
                              LEFT JOIN video_call_presence presence
                                     ON presence.call_id = participant.call_id
                                    AND presence.user_id = participant.user_id
                              WHERE participant.call_id = c.id
                          ), '[]'::jsonb),
                          'recordings', COALESCE((
                              SELECT jsonb_agg(
                                         jsonb_build_object(
                                             'created_at', r.created_at,
                                             'duration_seconds', r.duration_seconds,
                                             'mime_type', r.mime_type)
                                         ORDER BY r.created_at, r.id)
                              FROM video_call_recordings r
                              WHERE r.call_id = c.id
                          ), '[]'::jsonb))
                      ORDER BY c.created_at, c.id), '[]'::jsonb)
           FROM video_calls c
           WHERE c.patient_id = $1"#,
    )
    .bind(patient_id)
    .fetch_one(db)
    .await
}

/// How long a finished call's record (who, when, how long) is kept: twelve
/// calendar months after its end (spec decision 14).
pub const CALL_RETENTION_MONTHS: i32 = 12;
const RETENTION_FIRST_RUN_AFTER: std::time::Duration = std::time::Duration::from_secs(300);
const RETENTION_EVERY: std::time::Duration = std::time::Duration::from_secs(86_400);

/// Deletes the calls that ended more than [`CALL_RETENTION_MONTHS`] before
/// `now`, with their participants and presence rows (foreign keys cascade)
/// and the notifications that point at them, in one transaction. An open
/// call has no end and is never touched; the audit log keeps its own rules.
/// Returns the number of deleted calls.
pub async fn purge_expired_calls(
    db: &PgPool,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<u64, sqlx::Error> {
    let mut tx = db.begin().await?;
    let recording_storage_keys: Vec<String> = sqlx::query_scalar(
        r#"SELECT r.storage_key
           FROM video_call_recordings r
           JOIN video_calls c ON c.id = r.call_id
           WHERE c.ended_at < $1 - make_interval(months => $2)"#,
    )
    .bind(now)
    .bind(CALL_RETENTION_MONTHS)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call'
             AND entity_id IN (
                 SELECT id FROM video_calls
                 WHERE ended_at < $1 - make_interval(months => $2))"#,
    )
    .bind(now)
    .bind(CALL_RETENTION_MONTHS)
    .execute(&mut *tx)
    .await?;
    let deleted =
        sqlx::query("DELETE FROM video_calls WHERE ended_at < $1 - make_interval(months => $2)")
            .bind(now)
            .bind(CALL_RETENTION_MONTHS)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    tx.commit().await?;
    for key in recording_storage_keys {
        remove_recording_blob(&key).await;
    }
    Ok(deleted)
}

/// A file without a row younger than this may belong to a running upload.
const ORPHAN_RECORDING_AFTER: std::time::Duration = std::time::Duration::from_secs(86_400);

/// Removes recording files no row knows: what a crash left between writing a
/// file and saving its row, or between deleting a row and its file. Nothing is
/// removed unless the database answered. Returns the number of removed files.
pub async fn sweep_orphan_recordings(
    db: &PgPool,
    now: std::time::SystemTime,
) -> Result<u64, sqlx::Error> {
    let mut entries = match tokio::fs::read_dir(RECORDINGS_UPLOAD_DIR).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(sqlx::Error::Io(error)),
    };
    let mut old_files: Vec<String> = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(sqlx::Error::Io)? {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !name.ends_with(".enc") && !name.ends_with(".tmp") {
            continue;
        }
        let Ok(metadata) = entry.metadata().await else {
            continue;
        };
        let old = metadata.modified().is_ok_and(|modified| {
            now.duration_since(modified)
                .is_ok_and(|age| age > ORPHAN_RECORDING_AFTER)
        });
        if metadata.is_file() && old {
            old_files.push(name);
        }
    }
    if old_files.is_empty() {
        return Ok(0);
    }
    let known: std::collections::HashSet<String> = sqlx::query_scalar(
        "SELECT storage_key FROM video_call_recordings WHERE storage_key = ANY($1)",
    )
    .bind(&old_files)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    let mut removed = 0;
    for name in old_files.iter().filter(|name| !known.contains(*name)) {
        remove_recording_blob(name).await;
        removed += 1;
    }
    Ok(removed)
}

/// Daily retention run. It also runs while video calls are switched off, so
/// records of an earlier period still expire.
pub fn spawn_retention(db: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(RETENTION_FIRST_RUN_AFTER).await;
        let mut ticker = tokio::time::interval(RETENTION_EVERY);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match purge_expired_calls(&db, chrono::Utc::now()).await {
                Ok(0) => {}
                Ok(deleted) => tracing::info!(deleted, "expired video call records deleted"),
                Err(error) => tracing::warn!(%error, "delete expired video call records"),
            }
            match sweep_orphan_recordings(&db, std::time::SystemTime::now()).await {
                Ok(0) => {}
                Ok(removed) => tracing::info!(removed, "orphan video recording files deleted"),
                Err(error) => tracing::warn!(%error, "delete orphan video recording files"),
            }
        }
    });
}
