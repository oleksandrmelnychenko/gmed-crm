//! Call records and the two data-protection flows: erasure of a patient
//! record deletes the calls about the patient, and the Art. 15 export lists
//! them. A call between two colleagues has no patient and belongs to neither.

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// Deletes every call about the patient in the erasure transaction: the
/// participants and the presence rows go with it (foreign keys cascade), the
/// notifications that point at the calls go first. A call that is still open
/// loses its row only; the reconciler deletes a media room that belongs to no
/// open call. Returns the number of deleted calls.
pub async fn delete_patient_calls_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'video_call'
             AND entity_id IN (SELECT id FROM video_calls WHERE patient_id = $1)"#,
    )
    .bind(patient_id)
    .execute(&mut **tx)
    .await?;
    let deleted = sqlx::query("DELETE FROM video_calls WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    Ok(deleted)
}

/// The calls about the patient for the data export, oldest first:
/// `[{ created_at, staff_joined_at, ended_at, end_reason, participants:
/// [{ role, joined_at, left_at }] }]`. A participant is named by the role of
/// the account only, once per connection (presence row); one who never
/// connected appears once with both times null. No user id, name, room name
/// or call id.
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
    Ok(deleted)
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
        }
    });
}
