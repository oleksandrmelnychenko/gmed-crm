use chrono::{Duration, Utc};
use rand::RngExt;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{blacklist, jwt};
use crate::settings::TokenSettings;

const REFRESH_TOKEN_BYTES: usize = 48;

fn generate_refresh_token() -> (String, String) {
    let mut bytes = [0u8; REFRESH_TOKEN_BYTES];
    rand::rng().fill(&mut bytes);
    let raw = hex::encode(bytes);
    let hash = hex::encode(Sha256::digest(raw.as_bytes()));
    (raw, hash)
}

pub fn hash_token(raw: &str) -> String {
    hex::encode(Sha256::digest(raw.as_bytes()))
}

const PENDING_POLL_SECRET_BYTES: usize = 32;

/// The secret a signing-in client redeems its admin-approved login with
/// (`/auth/pending/{id}`): returns (raw for the client, SHA-256 to store).
pub fn generate_pending_poll_secret() -> (String, String) {
    let mut bytes = [0u8; PENDING_POLL_SECRET_BYTES];
    rand::rng().fill(&mut bytes);
    let raw = hex::encode(bytes);
    let hash = hash_token(&raw);
    (raw, hash)
}

/// Compares two hex digests in constant time without leaking where they differ.
pub fn same_token_hash(left: &str, right: &str) -> bool {
    use subtle::ConstantTimeEq;
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    left_bytes.len() == right_bytes.len() && bool::from(left_bytes.ct_eq(right_bytes))
}

pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    /// The account must replace its password before using the workspace.
    pub password_change_required: bool,
    /// The role must use a second factor and none is enrolled: the session
    /// reaches only the two-factor setup (`auth::mfa_policy`).
    pub totp_enrolment_required: bool,
}

struct CreatedSession {
    pair: TokenPair,
    family_id: Uuid,
    /// Older sessions ended to stay within `max_sessions_per_user`.
    evicted_families: Vec<Uuid>,
}

/// A session can still be refreshed: not revoked, active within
/// `session_idle_days` and holding an unused, unexpired refresh token.
/// `$idle` is the bind position of the idle limit in days.
fn live_family_condition(idle: &str) -> String {
    format!(
        "NOT tf.is_revoked
         AND tf.last_activity_at >= now() - ({idle}::bigint * interval '1 day')
         AND EXISTS (
             SELECT 1 FROM refresh_tokens rt
             WHERE rt.family_id = tf.id AND NOT rt.is_used AND rt.expires_at > now()
         )"
    )
}

/// Ends the least recently used sessions of `user_id` so that one more fits
/// under `max_sessions_per_user` (owner decision 2026-09-28, Q12). Runs under
/// the user row lock of the session being created; the ended sessions'
/// access tokens are blacklisted in the same transaction.
async fn evict_sessions_over_limit(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    settings: &TokenSettings,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let keep = settings.max_sessions_per_user.max(1) - 1;
    let evicted: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"WITH ranked AS (
               SELECT tf.id,
                      row_number() OVER (ORDER BY tf.last_activity_at DESC, tf.created_at DESC) AS position
               FROM token_families tf
               WHERE tf.user_id = $1 AND {}
           )
           UPDATE token_families tf
           SET is_revoked = true, revoked_reason = 'session_limit'
           FROM ranked
           WHERE tf.id = ranked.id AND ranked.position > $3
           RETURNING tf.id"#,
        live_family_condition("$2")
    )))
    .bind(user_id)
    .bind(settings.session_idle_days.max(1))
    .bind(keep)
    .fetch_all(&mut **tx)
    .await?;
    if !evicted.is_empty() {
        sqlx::query(
            "INSERT INTO revoked_access_tokens (jti, user_id, family_id, expires_at, reason)
             SELECT family_id, $2, family_id, now() + interval '30 days', 'session_limit'
             FROM unnest($1::uuid[]) AS family_id
             ON CONFLICT (jti) DO NOTHING",
        )
        .bind(&evicted)
        .bind(Uuid::nil())
        .execute(&mut **tx)
        .await?;
    }
    Ok(evicted)
}

/// Marks sessions that can no longer be used as revoked, so that active
/// session counts and lists stay right: idle longer than `session_idle_days`
/// (`idle_timeout`) or without a usable refresh token (`expired`). Their
/// access tokens are older than the access-token lifetime already.
/// Returns (idle, expired) counts.
pub async fn revoke_stale_families(
    pool: &PgPool,
    settings: &TokenSettings,
) -> Result<(u64, u64), sqlx::Error> {
    let reasons: Vec<Option<String>> = sqlx::query_scalar(
        r#"UPDATE token_families tf
           SET is_revoked = true,
               revoked_reason = CASE
                   WHEN tf.last_activity_at < now() - ($1::bigint * interval '1 day')
                       THEN 'idle_timeout'
                   ELSE 'expired'
               END
           WHERE NOT tf.is_revoked
             AND (
                 tf.last_activity_at < now() - ($1::bigint * interval '1 day')
                 OR NOT EXISTS (
                     SELECT 1 FROM refresh_tokens rt
                     WHERE rt.family_id = tf.id AND NOT rt.is_used AND rt.expires_at > now()
                 )
             )
           RETURNING tf.revoked_reason"#,
    )
    .bind(settings.session_idle_days.max(1))
    .fetch_all(pool)
    .await?;
    let idle = reasons
        .iter()
        .filter(|reason| reason.as_deref() == Some("idle_timeout"))
        .count() as u64;
    Ok((idle, reasons.len() as u64 - idle))
}

/// Every 15 minutes: revoke idle and expired sessions (`revoke_stale_families`).
pub fn spawn_session_sweeper(state: crate::state::AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(15 * 60));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            let settings = state.settings.get().await;
            match revoke_stale_families(&state.db, &settings).await {
                Ok((0, 0)) => {}
                Ok((idle, expired)) => {
                    tracing::info!(idle, expired, "Revoked idle and expired sessions");
                    state.audit_sender.try_send(crate::audit::domain_event(
                        "sessions_expired",
                        None,
                        "token_family",
                        None,
                        serde_json::json!({
                            "idle_timeout": idle,
                            "expired": expired,
                            "session_idle_days": settings.session_idle_days,
                        }),
                    ));
                }
                Err(error) => tracing::warn!(%error, "Session sweep failed"),
            }
            // Old sign-in counts and ended holds are forgotten (QA E-19).
            if let Err(error) = super::login_throttle::purge_stale(&state.db).await {
                tracing::warn!(%error, "Sign-in throttle sweep failed");
            }
        }
    });
}

#[derive(sqlx::FromRow)]
struct SessionUserRow {
    email: String,
    role: String,
    is_active: bool,
    locked_until: Option<chrono::DateTime<Utc>>,
    password_reset_required: bool,
    password_changed_at: Option<chrono::DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct RefreshTokenRow {
    rt_id: Uuid,
    family_id: Uuid,
    is_used: bool,
    expires_at: chrono::DateTime<Utc>,
    user_id: Uuid,
    is_revoked: bool,
    last_activity_at: chrono::DateTime<Utc>,
    email: String,
    role: String,
    is_active: bool,
    locked_until: Option<chrono::DateTime<Utc>>,
    password_reset_required: bool,
    password_changed_at: Option<chrono::DateTime<Utc>>,
}

#[allow(clippy::too_many_arguments)]
async fn create_session_record(
    tx: &mut Transaction<'_, Postgres>,
    jwt_secret: &str,
    user_id: Uuid,
    role: &str,
    expected_password_changed_at: Option<chrono::DateTime<Utc>>,
    device_fingerprint: Option<&str>,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    settings: &TokenSettings,
) -> Result<CreatedSession, TokenError> {
    let account = sqlx::query_as::<_, SessionUserRow>(
        "SELECT email, role, is_active, locked_until, password_reset_required, password_changed_at
         FROM users WHERE id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, %user_id, "Failed to lock user for session creation");
        TokenError::Internal
    })?
    .ok_or(TokenError::FamilyRevoked)?;
    // A pending forced password change (`password_reset_required`) or an
    // expired password no longer blocks the session: the middleware confines
    // such a session to the self-service password endpoints instead.
    let credentials_changed = expected_password_changed_at
        .is_some_and(|expected| account.password_changed_at != Some(expected));
    let is_locked = account.locked_until.is_some_and(|until| until > Utc::now());
    let blocked_external =
        crate::routes::users::email_is_blocked_external_staff(&mut **tx, &account.email).await;
    if !account.is_active
        || is_locked
        || blocked_external
        || credentials_changed
        || account.role != role
    {
        return Err(TokenError::FamilyRevoked);
    }
    let password_change_required = super::middleware::password_change_required(
        account.password_reset_required,
        account.password_changed_at,
        settings.password_expire_days,
    );

    let totp_enrolment_required =
        super::mfa_policy::totp_enrolment_pending(&mut **tx, user_id, role)
            .await
            .map_err(|error| {
                tracing::error!(%error, %user_id, "Failed to check the second-factor requirement");
                TokenError::Internal
            })?;

    let evicted_families = evict_sessions_over_limit(tx, user_id, settings)
        .await
        .map_err(|error| {
            tracing::error!(%error, %user_id, "Failed to enforce the session limit");
            TokenError::Internal
        })?;

    let family = sqlx::query!(
        "INSERT INTO token_families (user_id, device_fingerprint, ip_address, user_agent)
         VALUES ($1, $2, $3, $4) RETURNING id",
        user_id,
        device_fingerprint,
        ip_address,
        user_agent
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(user_id = %user_id, error = %e, "Failed to create token family");
        TokenError::Internal
    })?;

    let (raw_refresh, refresh_hash) = generate_refresh_token();
    let expires_at = Utc::now() + Duration::days(settings.refresh_token_days);
    sqlx::query!(
        "INSERT INTO refresh_tokens (family_id, token_hash, expires_at) VALUES ($1, $2, $3)",
        family.id,
        refresh_hash,
        expires_at
    )
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(family_id = %family.id, error = %e, "Failed to create refresh token");
        TokenError::Internal
    })?;

    let access_token = jwt::issue_session_access_token(
        jwt_secret,
        user_id,
        role,
        family.id,
        settings.access_token_minutes,
        totp_enrolment_required,
    )
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to issue access token");
        TokenError::Internal
    })?;

    Ok(CreatedSession {
        family_id: family.id,
        evicted_families,
        pair: TokenPair {
            access_token,
            refresh_token: raw_refresh,
            expires_in: settings.access_token_minutes * 60,
            password_change_required,
            totp_enrolment_required,
        },
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_session_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    jwt_secret: &str,
    user_id: Uuid,
    role: &str,
    device_fingerprint: Option<&str>,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    settings: &TokenSettings,
) -> Result<TokenPair, TokenError> {
    Ok(create_session_record(
        tx,
        jwt_secret,
        user_id,
        role,
        None,
        device_fingerprint,
        ip_address,
        user_agent,
        settings,
    )
    .await?
    .pair)
}

#[allow(clippy::too_many_arguments)]
pub async fn create_session(
    pool: &PgPool,
    jwt_secret: &str,
    user_id: Uuid,
    role: &str,
    expected_password_changed_at: Option<chrono::DateTime<Utc>>,
    device_fingerprint: Option<&str>,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    settings: &TokenSettings,
) -> Result<TokenPair, TokenError> {
    let mut tx = pool.begin().await.map_err(|e| {
        tracing::error!(error = %e, "Failed to begin session transaction");
        TokenError::Internal
    })?;
    let created = create_session_record(
        &mut tx,
        jwt_secret,
        user_id,
        role,
        expected_password_changed_at,
        device_fingerprint,
        ip_address,
        user_agent,
        settings,
    )
    .await?;
    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, "Failed to commit session transaction");
        TokenError::Internal
    })?;

    if let Err(e) = sqlx::query!(
        "INSERT INTO audit_log (user_id, action, entity_type, entity_id, context)
         VALUES ($1, 'login', 'token_family', $2, $3)",
        user_id,
        created.family_id,
        serde_json::json!({
            "ip_present": ip_address.is_some(),
            "device": device_fingerprint,
            "sessions_ended_by_limit": created.evicted_families,
        })
    )
    .execute(pool)
    .await
    {
        tracing::warn!(error = %e, "Failed to write login audit log");
    }

    Ok(created.pair)
}

pub async fn rotate_refresh_token(
    pool: &PgPool,
    jwt_secret: &str,
    raw_refresh_token: &str,
    settings: &TokenSettings,
) -> Result<TokenPair, TokenError> {
    let token_hash = hash_token(raw_refresh_token);
    let mut tx = pool.begin().await.map_err(|e| {
        tracing::error!(error = %e, "Failed to begin token rotation transaction");
        TokenError::Internal
    })?;

    let row = sqlx::query_as::<_, RefreshTokenRow>(
        r#"SELECT rt.id AS rt_id, rt.family_id, rt.is_used, rt.expires_at,
                  tf.user_id, tf.is_revoked, tf.last_activity_at,
                  u.email, u.role, u.is_active, u.locked_until,
                  u.password_reset_required, u.password_changed_at
           FROM refresh_tokens rt
           JOIN token_families tf ON tf.id = rt.family_id
           JOIN users u ON u.id = tf.user_id
           WHERE rt.token_hash = $1
           FOR UPDATE OF rt, tf, u"#,
    )
    .bind(token_hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "DB error during token rotation");
        TokenError::Internal
    })?
    .ok_or(TokenError::InvalidToken)?;

    if row.is_revoked {
        return Err(TokenError::FamilyRevoked);
    }

    if row.expires_at < Utc::now() {
        return Err(TokenError::Expired);
    }

    // THEFT DETECTION
    if row.is_used {
        tracing::warn!(
            family_id = %row.family_id,
            user_id = %row.user_id,
            "Refresh token reuse detected — revoking entire family"
        );
        sqlx::query(
            "UPDATE token_families SET is_revoked = true, revoked_reason = 'refresh_token_reuse_detected'
             WHERE id = $1",
        )
        .bind(row.family_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| TokenError::Internal)?;
        sqlx::query(
            "INSERT INTO revoked_access_tokens (jti, user_id, family_id, expires_at, reason)
             VALUES ($1, $2, $1, now() + interval '30 days', 'refresh_token_reuse_detected')
             ON CONFLICT (jti) DO NOTHING",
        )
        .bind(row.family_id)
        .bind(Uuid::nil())
        .execute(&mut *tx)
        .await
        .map_err(|_| TokenError::Internal)?;

        if let Err(e) = sqlx::query!(
            "INSERT INTO audit_log (user_id, action, entity_type, entity_id, context)
             VALUES ($1, 'token_theft_detected', 'token_family', $2, $3)",
            row.user_id,
            row.family_id,
            serde_json::json!({ "detail": "Refresh token reuse — family revoked" })
        )
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, "Failed to write theft audit log");
        }

        tx.commit().await.map_err(|_| TokenError::Internal)?;
        return Err(TokenError::TheftDetected);
    }

    // Forced or expired passwords keep refreshing: the session is confined to
    // the password-change endpoints by the middleware until it is replaced.
    // Inactive, locked, or blocked external-staff accounts cannot refresh.
    let is_locked = row.locked_until.is_some_and(|until| until > Utc::now());
    let blocked_external =
        crate::routes::users::email_is_blocked_external_staff(&mut *tx, &row.email).await;
    if !row.is_active || is_locked || blocked_external {
        sqlx::query(
            "UPDATE token_families SET is_revoked = true, revoked_reason = 'account_restricted'
             WHERE id = $1",
        )
        .bind(row.family_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| TokenError::Internal)?;
        sqlx::query(
            "INSERT INTO revoked_access_tokens (jti, user_id, family_id, expires_at, reason)
             VALUES ($1, $2, $1, now() + interval '30 days', 'account_restricted')
             ON CONFLICT (jti) DO NOTHING",
        )
        .bind(row.family_id)
        .bind(Uuid::nil())
        .execute(&mut *tx)
        .await
        .map_err(|_| TokenError::Internal)?;
        tx.commit().await.map_err(|_| TokenError::Internal)?;
        return Err(TokenError::FamilyRevoked);
    }

    // Maintenance mode blocks non-admin token refreshes without revoking the
    // token so users can resume as soon as maintenance ends.
    if settings.maintenance_mode && !matches!(row.role.as_str(), "ceo" | "it_admin") {
        return Err(TokenError::MaintenanceMode);
    }

    // A session unused for `session_idle_days` ends (owner decision
    // 2026-09-28, Q12); the periodic sweeper revokes the ones never refreshed.
    if row.last_activity_at < Utc::now() - Duration::days(settings.session_idle_days.max(1)) {
        sqlx::query(
            "UPDATE token_families SET is_revoked = true, revoked_reason = 'idle_timeout'
             WHERE id = $1",
        )
        .bind(row.family_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| TokenError::Internal)?;
        sqlx::query(
            "INSERT INTO revoked_access_tokens (jti, user_id, family_id, expires_at, reason)
             VALUES ($1, $2, $1, now() + interval '30 days', 'idle_timeout')
             ON CONFLICT (jti) DO NOTHING",
        )
        .bind(row.family_id)
        .bind(Uuid::nil())
        .execute(&mut *tx)
        .await
        .map_err(|_| TokenError::Internal)?;
        tx.commit().await.map_err(|_| TokenError::Internal)?;
        return Err(TokenError::Expired);
    }

    let claimed = sqlx::query(
        "UPDATE refresh_tokens SET is_used = true, used_at = now()
         WHERE id = $1 AND NOT is_used",
    )
    .bind(row.rt_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to mark token as used");
        TokenError::Internal
    })?;
    if claimed.rows_affected() != 1 {
        return Err(TokenError::TheftDetected);
    }

    // A refreshed session of a role that must use a second factor stays
    // confined to the setup until a factor is confirmed; after the enrolment
    // the refresh lifts the confinement.
    let totp_enrolment_required =
        super::mfa_policy::totp_enrolment_pending(&mut *tx, row.user_id, &row.role)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "Failed to check the second-factor requirement");
                TokenError::Internal
            })?;

    let (new_raw, new_hash) = generate_refresh_token();
    let new_expires = Utc::now() + Duration::days(settings.refresh_token_days);

    sqlx::query!(
        "INSERT INTO refresh_tokens (family_id, token_hash, expires_at) VALUES ($1, $2, $3)",
        row.family_id,
        new_hash,
        new_expires
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to create new refresh token");
        TokenError::Internal
    })?;

    sqlx::query!(
        "UPDATE token_families SET last_activity_at = now() WHERE id = $1",
        row.family_id
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to update family activity");
        TokenError::Internal
    })?;

    let access_token = jwt::issue_session_access_token(
        jwt_secret,
        row.user_id,
        &row.role,
        row.family_id,
        settings.access_token_minutes,
        totp_enrolment_required,
    )
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to issue access token on refresh");
        TokenError::Internal
    })?;

    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, "Failed to commit token rotation");
        TokenError::Internal
    })?;

    Ok(TokenPair {
        access_token,
        refresh_token: new_raw,
        expires_in: settings.access_token_minutes * 60,
        password_change_required: super::middleware::password_change_required(
            row.password_reset_required,
            row.password_changed_at,
            settings.password_expire_days,
        ),
        totp_enrolment_required,
    })
}

pub async fn revoke_family(pool: &PgPool, family_id: Uuid, reason: &str) {
    let Ok(mut tx) = pool.begin().await else {
        tracing::error!(family_id = %family_id, "Failed to begin transaction for family revocation");
        return;
    };
    if let Err(e) = sqlx::query!(
        "UPDATE token_families SET is_revoked = true, revoked_reason = $2 WHERE id = $1",
        family_id,
        reason
    )
    .execute(&mut *tx)
    .await
    {
        tracing::error!(family_id = %family_id, error = %e, "Failed to revoke token family");
        return;
    }
    if let Err(e) = blacklist::blacklist_family(&mut *tx, family_id, reason).await {
        tracing::error!(family_id = %family_id, error = %e, "Failed to add family to access-token blacklist");
        return;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(family_id = %family_id, error = %e, "Failed to commit family revocation");
    }
}

/// Revoke every session of `user_id` in one transaction of its own; errors
/// are logged, as the callers (password resets, deactivation) have already
/// made their change. A caller that couples the revocation with its own
/// change uses [`revoke_all_families_in_tx`].
pub async fn revoke_all_families(pool: &PgPool, user_id: Uuid, reason: &str) {
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(user_id = %user_id, error = %e, "Failed to begin the revocation of all families");
            return;
        }
    };
    if let Err(e) = revoke_all_families_in_tx(&mut tx, user_id, reason).await {
        tracing::error!(user_id = %user_id, error = %e, "Failed to revoke all families");
        return;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(user_id = %user_id, error = %e, "Failed to commit the revocation of all families");
    }
}

/// [`revoke_all_families`] on the caller's connection or transaction: the
/// families, their access-token blacklist markers, unconsumed TOTP challenges,
/// and the audit row become final with the caller's commit, so a password
/// change and the end of the old sessions are one unit.
pub async fn revoke_all_families_in_tx(
    conn: &mut PgConnection,
    user_id: Uuid,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let families: Vec<Uuid> = sqlx::query_scalar::<_, Uuid>(
        "UPDATE token_families SET is_revoked = true, revoked_reason = $2
         WHERE user_id = $1 AND NOT is_revoked
         RETURNING id",
    )
    .bind(user_id)
    .bind(reason)
    .fetch_all(&mut *conn)
    .await?;

    for family_id in families {
        blacklist::blacklist_family(&mut *conn, family_id, reason).await?;
    }

    // Invalidate any in-flight TOTP login challenges for this account.
    sqlx::query("DELETE FROM totp_login_challenges WHERE user_id = $1 AND consumed_at IS NULL")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;

    sqlx::query!(
        "INSERT INTO audit_log (user_id, action, entity_type, context)
         VALUES ($1, 'revoke_all_sessions', 'token_family', $2)",
        user_id,
        serde_json::json!({ "reason": reason })
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Revoke every active session of `user_id` except `keep_family_id` on an
/// existing connection/transaction. Also deletes unconsumed TOTP challenges.
pub async fn revoke_other_families_in_tx(
    conn: &mut PgConnection,
    user_id: Uuid,
    keep_family_id: Uuid,
    reason: &str,
) -> Result<u64, sqlx::Error> {
    let families: Vec<Uuid> = sqlx::query_scalar::<_, Uuid>(
        "UPDATE token_families SET is_revoked = true, revoked_reason = $3
         WHERE user_id = $1 AND id <> $2 AND NOT is_revoked
         RETURNING id",
    )
    .bind(user_id)
    .bind(keep_family_id)
    .bind(reason)
    .fetch_all(&mut *conn)
    .await?;

    for family_id in &families {
        blacklist::blacklist_family(&mut *conn, *family_id, reason).await?;
    }

    sqlx::query("DELETE FROM totp_login_challenges WHERE user_id = $1 AND consumed_at IS NULL")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;

    Ok(families.len() as u64)
}

/// Revoke every active session of `user_id` except `keep_family_id` (the one
/// the caller is using right now). Returns how many families were revoked.
pub async fn revoke_other_families(
    pool: &PgPool,
    user_id: Uuid,
    keep_family_id: Uuid,
    reason: &str,
) -> u64 {
    let Ok(mut tx) = pool.begin().await else {
        tracing::error!(user_id = %user_id, "Failed to begin tx to revoke other families");
        return 0;
    };
    let count = match revoke_other_families_in_tx(&mut tx, user_id, keep_family_id, reason).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(user_id = %user_id, error = %e, "Failed to revoke other families");
            return 0;
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(user_id = %user_id, error = %e, "Failed to commit revoke other families");
        return 0;
    }
    count
}

/// Revoke all sessions for ALL users (admin force-logout-all). With
/// `include_ceo = false` (a caller without `users.manage_ceo`) the sessions
/// of CEO accounts stay, like every other change to a CEO account.
pub async fn revoke_all_users(pool: &PgPool, admin_id: Uuid, reason: &str, include_ceo: bool) {
    let Ok(mut tx) = pool.begin().await else {
        tracing::error!("Failed to begin tx to revoke all user sessions");
        return;
    };

    let families: Vec<Uuid> = if include_ceo {
        match sqlx::query_scalar::<_, Uuid>(
            "UPDATE token_families SET is_revoked = true, revoked_reason = $1
             WHERE NOT is_revoked
             RETURNING id",
        )
        .bind(reason)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(f) => f,
            Err(e) => {
                tracing::error!(error = %e, "Failed to revoke all user sessions");
                return;
            }
        }
    } else {
        match sqlx::query_scalar::<_, Uuid>(
            "UPDATE token_families tf SET is_revoked = true, revoked_reason = $1
             WHERE NOT tf.is_revoked
               AND NOT EXISTS (SELECT 1 FROM users u WHERE u.id = tf.user_id AND u.role = 'ceo')
             RETURNING tf.id",
        )
        .bind(reason)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(f) => f,
            Err(e) => {
                tracing::error!(error = %e, "Failed to revoke all non-CEO user sessions");
                return;
            }
        }
    };

    for family_id in families {
        if let Err(e) = blacklist::blacklist_family(&mut *tx, family_id, reason).await {
            tracing::error!(family_id = %family_id, error = %e, "Failed to add family to access-token blacklist");
            return;
        }
    }

    let challenge_clear = if include_ceo {
        sqlx::query("DELETE FROM totp_login_challenges WHERE consumed_at IS NULL")
            .execute(&mut *tx)
            .await
    } else {
        sqlx::query(
            "DELETE FROM totp_login_challenges c
             WHERE c.consumed_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM users u WHERE u.id = c.user_id AND u.role = 'ceo')",
        )
        .execute(&mut *tx)
        .await
    };
    if let Err(e) = challenge_clear {
        tracing::error!(error = %e, "Failed to clear TOTP challenges during force logout all");
        return;
    }

    if let Err(e) = sqlx::query!(
        "INSERT INTO audit_log (user_id, action, entity_type, context)
         VALUES ($1, 'revoke_all_users_sessions', 'token_family', $2)",
        admin_id,
        serde_json::json!({ "reason": reason, "ceo_sessions_included": include_ceo })
    )
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "Failed to write revoke-all-users audit log");
        return;
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "Failed to commit revoke-all-users transaction");
    }
}

// --- Types ---

#[derive(Debug)]
pub enum TokenError {
    InvalidToken,
    Expired,
    FamilyRevoked,
    TheftDetected,
    MaintenanceMode,
    Internal,
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenError::InvalidToken => write!(f, "Invalid refresh token"),
            TokenError::Expired => write!(f, "Refresh token expired"),
            TokenError::FamilyRevoked => write!(f, "Session revoked"),
            TokenError::TheftDetected => write!(f, "Token reuse detected — all sessions revoked"),
            TokenError::MaintenanceMode => write!(f, "System is in maintenance mode"),
            TokenError::Internal => write!(f, "Internal error"),
        }
    }
}
