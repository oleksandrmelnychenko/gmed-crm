use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

pub async fn is_revoked(pool: &PgPool, jti: Uuid) -> Result<bool, sqlx::Error> {
    let row = sqlx::query("SELECT 1 AS one FROM revoked_access_tokens WHERE jti = $1 LIMIT 1")
        .bind(jti)
        .fetch_optional(pool)
        .await?;
    Ok(row.is_some())
}

pub async fn revoke_token(
    pool: &PgPool,
    jti: Uuid,
    user_id: Uuid,
    family_id: Uuid,
    expires_at: DateTime<Utc>,
    reason: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO revoked_access_tokens (jti, user_id, family_id, expires_at, reason)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (jti) DO NOTHING",
    )
    .bind(jti)
    .bind(user_id)
    .bind(family_id)
    .bind(expires_at)
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn blacklist_family<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    family_id: Uuid,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let expires_at = Utc::now() + chrono::Duration::days(30);
    let sentinel_user = Uuid::nil();
    sqlx::query(
        "INSERT INTO revoked_access_tokens (jti, user_id, family_id, expires_at, reason)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (jti) DO NOTHING",
    )
    .bind(family_id)
    .bind(sentinel_user)
    .bind(family_id)
    .bind(expires_at)
    .bind(reason)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn is_family_revoked(pool: &PgPool, family_id: Uuid) -> Result<bool, sqlx::Error> {
    let row = sqlx::query(
        "SELECT 1 AS one FROM revoked_access_tokens WHERE family_id = $1 AND user_id = $2 LIMIT 1",
    )
    .bind(family_id)
    .bind(Uuid::nil())
    .fetch_optional(pool)
    .await?;
    Ok(row.is_some())
}

pub async fn purge_expired(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM revoked_access_tokens WHERE expires_at < NOW()")
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}
