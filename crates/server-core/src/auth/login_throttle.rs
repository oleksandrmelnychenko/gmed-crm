use chrono::{DateTime, Duration, Utc};
use gmed_shared::crypto::{Domain, derive_hkdf_sha256};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};

pub const ACCOUNT_LOCK_FACTOR: i32 = 10;

const MAX_LOCK_MINUTES: i64 = 24 * 60;

const LOCK_LEVEL_DECAY_HOURS: i64 = 24;

const NOOP_THROTTLE_SALT: &str = "noop-salt";

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        key_block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    outer.finalize().into()
}

pub fn subject_hash_with_salt(email: &str, salt: &str) -> String {
    let normalized = email.trim().to_lowercase();
    let key = derive_hkdf_sha256(salt.as_bytes(), Domain::LoginThrottle.kdf_info());
    hex::encode(hmac_sha256(&*key, normalized.as_bytes()))
}

pub fn subject_hash(email: &str) -> String {
    subject_hash_with_salt(email, NOOP_THROTTLE_SALT)
}

pub fn lock_minutes(base_minutes: i64, lock_level: i32) -> i64 {
    let base = base_minutes.clamp(1, MAX_LOCK_MINUTES);
    let doublings = u32::try_from(lock_level.saturating_sub(1).clamp(0, 16)).unwrap_or(0);
    base.saturating_mul(1_i64 << doublings)
        .min(MAX_LOCK_MINUTES)
}

pub async fn is_held(pool: &PgPool, subject: &str, ip_hash: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM login_attempt_throttle
             WHERE subject_hash = $1 AND ip_hash = $2 AND locked_until > now()
         )",
    )
    .bind(subject)
    .bind(ip_hash)
    .fetch_one(pool)
    .await
}

pub async fn record_failure(
    pool: &PgPool,
    subject: &str,
    ip_hash: &str,
    max_attempts: i32,
    base_minutes: i64,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    let max_attempts = max_attempts.max(1);
    let row = sqlx::query(
        r#"INSERT INTO login_attempt_throttle (subject_hash, ip_hash, failed_attempts, last_failed_at)
           VALUES ($1, $2, 1, now())
           ON CONFLICT (subject_hash, ip_hash) DO UPDATE
           SET failed_attempts = CASE
                   WHEN login_attempt_throttle.locked_until IS NOT NULL
                        AND login_attempt_throttle.locked_until <= now()
                       THEN 1
                   ELSE login_attempt_throttle.failed_attempts + 1
               END,
               lock_level = CASE
                   WHEN login_attempt_throttle.last_failed_at < now() - ($3::bigint * interval '1 hour')
                       THEN 0
                   ELSE login_attempt_throttle.lock_level
               END,
               locked_until = CASE
                   WHEN login_attempt_throttle.locked_until IS NOT NULL
                        AND login_attempt_throttle.locked_until <= now()
                       THEN NULL
                   ELSE login_attempt_throttle.locked_until
               END,
               last_failed_at = now()
           RETURNING failed_attempts, lock_level"#,
    )
    .bind(subject)
    .bind(ip_hash)
    .bind(LOCK_LEVEL_DECAY_HOURS)
    .fetch_one(pool)
    .await?;
    let failed: i32 = row.try_get("failed_attempts").unwrap_or(1);
    let level: i32 = row.try_get("lock_level").unwrap_or(0);
    if failed < max_attempts {
        return Ok(None);
    }
    let next_level = level.saturating_add(1);
    let until = Utc::now() + Duration::minutes(lock_minutes(base_minutes, next_level));
    sqlx::query(
        "UPDATE login_attempt_throttle
         SET failed_attempts = 0, lock_level = $3, locked_until = $4
         WHERE subject_hash = $1 AND ip_hash = $2",
    )
    .bind(subject)
    .bind(ip_hash)
    .bind(next_level)
    .bind(until)
    .execute(pool)
    .await?;
    Ok(Some(until))
}

pub async fn clear_pair(pool: &PgPool, subject: &str, ip_hash: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM login_attempt_throttle WHERE subject_hash = $1 AND ip_hash = $2")
        .bind(subject)
        .bind(ip_hash)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn clear_account_subject(pool: &PgPool, subject: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM login_attempt_throttle WHERE subject_hash = $1")
        .bind(subject)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn clear_account(pool: &PgPool, email: &str) -> Result<(), sqlx::Error> {
    clear_account_subject(pool, &subject_hash(email)).await
}

pub async fn purge_stale(pool: &PgPool) -> Result<u64, sqlx::Error> {
    sqlx::query(
        "DELETE FROM login_attempt_throttle
         WHERE last_failed_at < now() - interval '2 days'
           AND (locked_until IS NULL OR locked_until < now())",
    )
    .execute(pool)
    .await
    .map(|result| result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_matches_rfc_4231_vectors() {
        assert_eq!(
            hex::encode(hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn holds_double_and_stop_at_a_day() {
        assert_eq!(lock_minutes(30, 1), 30);
        assert_eq!(lock_minutes(30, 2), 60);
        assert_eq!(lock_minutes(30, 3), 120);
        assert_eq!(lock_minutes(30, 6), 960);
        assert_eq!(lock_minutes(30, 7), 1440);
        assert_eq!(lock_minutes(30, 40), 1440);
        assert_eq!(lock_minutes(0, 1), 1);
    }

    #[test]
    fn the_subject_ignores_case_and_spaces() {
        assert_eq!(
            subject_hash(" Anna.Muster@Example.com "),
            subject_hash("anna.muster@example.com")
        );
        assert_ne!(
            subject_hash("anna.muster@example.com"),
            subject_hash("ben.muster@example.com")
        );
    }
}
