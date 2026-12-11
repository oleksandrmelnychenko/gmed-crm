use std::net::SocketAddr;

use axum::{
    Json, Router,
    extract::{ConnectInfo, Extension, Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use serde_json::json;

use crate::audit;
use crate::auth::{blacklist, login_throttle, middleware::AuthUser, password, tokens};
use crate::business_metrics::LOGIN_ATTEMPTS_TOTAL;
use crate::state::AppState;

/// Hash an optional string-form IP through the current audit sender.
/// Used by the auth handlers to attach a pseudonymised peer IP to every
/// login / refresh audit event.
fn ip_hash_opt(state: &AppState, ip: Option<&str>) -> Option<String> {
    ip.and_then(|raw| state.audit_sender.hash_ip_from_str(raw))
}

pub fn public_router() -> Router<AppState> {
    Router::new()
        .route("/auth/login", post(login))
        .route("/auth/refresh", post(refresh))
        .route("/auth/logout-session", post(logout_by_refresh_cookie))
        .route("/auth/pending/{pending_id}", get(check_pending))
}

pub fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/auth/logout", post(logout))
        .route("/auth/logout-all", post(logout_all))
        .route("/auth/sessions", get(list_sessions))
        .route("/auth/sessions/{family_id}/revoke", post(revoke_session))
}

#[derive(Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
    device_info: Option<serde_json::Value>,
}

#[derive(sqlx::FromRow)]
struct LoginUserRow {
    id: Uuid,
    password_hash: String,
    role: String,
    is_active: bool,
    mfa_required: bool,
    failed_login_attempts: i32,
    locked_until: Option<chrono::DateTime<chrono::Utc>>,
    password_changed_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Deserialize, Default)]
struct RefreshRequest {
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Serialize)]
struct AuthResponse {
    access_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    token_type: &'static str,
    expires_in: i64,
    /// The account must replace its password before using the workspace.
    password_change_required: bool,
    /// The role must use a second factor and none is enrolled yet: the
    /// session reaches only the two-factor setup.
    totp_enrolment_required: bool,
}

pub(crate) const REFRESH_COOKIE_NAME: &str = "gmed_refresh_token";
const REFRESH_COOKIE_PATH: &str = "/api/v1/auth";
const AUTH_TRANSPORT_HEADER: &str = "x-auth-transport";

/// Web browsers opt into cookie-only refresh transport by sending
/// `X-Auth-Transport: cookie`. Native clients (Android Keystore, scan-agent)
/// omit the header and keep receiving `refresh_token` in JSON.
pub(crate) fn prefers_cookie_transport(headers: &HeaderMap) -> bool {
    headers
        .get(AUTH_TRANSPORT_HEADER)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("cookie"))
}

fn should_set_secure_cookie(headers: &HeaderMap, state: &AppState) -> bool {
    if headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .is_some_and(|proto| proto.trim().eq_ignore_ascii_case("https"))
    {
        return true;
    }
    if std::env::var("GMED_ENV")
        .ok()
        .is_some_and(|env| env.trim().eq_ignore_ascii_case("production"))
    {
        return true;
    }
    let mut origins = state
        .cors_origin
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .peekable();
    origins.peek().is_some() && origins.all(|origin| origin.starts_with("https://"))
}

pub(crate) fn refresh_cookie_max_age_secs(settings: &crate::settings::TokenSettings) -> i64 {
    settings.refresh_token_days.max(1).saturating_mul(86_400)
}

fn build_refresh_cookie_header(token: &str, max_age_secs: i64, secure: bool) -> Option<String> {
    if !token
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return None;
    }
    let mut cookie = format!(
        "{REFRESH_COOKIE_NAME}={token}; HttpOnly; SameSite=Strict; Path={REFRESH_COOKIE_PATH}; Max-Age={max_age_secs}"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    Some(cookie)
}

pub(crate) fn attach_refresh_cookie(
    response: &mut axum::response::Response,
    headers: &HeaderMap,
    state: &AppState,
    refresh_token: &str,
    settings: &crate::settings::TokenSettings,
) {
    let secure = should_set_secure_cookie(headers, state);
    if let Some(cookie) =
        build_refresh_cookie_header(refresh_token, refresh_cookie_max_age_secs(settings), secure)
        && let Ok(header_value) = axum::http::HeaderValue::from_str(&cookie)
    {
        response
            .headers_mut()
            .append(axum::http::header::SET_COOKIE, header_value);
    }
}

pub(crate) fn attach_clear_refresh_cookie(
    response: &mut axum::response::Response,
    headers: &HeaderMap,
    state: &AppState,
) {
    let secure = should_set_secure_cookie(headers, state);
    if let Some(cookie) = build_refresh_cookie_header("", 0, secure)
        && let Ok(header_value) = axum::http::HeaderValue::from_str(&cookie)
    {
        response
            .headers_mut()
            .append(axum::http::header::SET_COOKIE, header_value);
    }
}

fn extract_refresh_cookie(headers: &HeaderMap) -> Option<String> {
    for header_value in headers.get_all(axum::http::header::COOKIE) {
        let Ok(raw) = header_value.to_str() else {
            continue;
        };
        for pair in raw.split(';') {
            let Some((name, value)) = pair.trim().split_once('=') else {
                continue;
            };
            if name.trim() == REFRESH_COOKIE_NAME {
                let token = value.trim();
                if !token.is_empty() {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

/// Defense-in-depth CSRF check for cookie-authenticated refresh calls: if the
/// browser sent an `Origin` header, it must match an allowed `CORS_ORIGIN` or
/// the request's own `Host`.
fn check_cookie_refresh_origin(headers: &HeaderMap, state: &AppState) -> bool {
    let Some(origin) = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return true;
    };
    if state
        .cors_origin
        .split(',')
        .map(str::trim)
        .any(|allowed| !allowed.is_empty() && allowed.eq_ignore_ascii_case(origin))
    {
        return true;
    }
    if let Some(host) = headers
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let origin_host = origin
            .strip_prefix("https://")
            .or_else(|| origin.strip_prefix("http://"));
        if origin_host.is_some_and(|candidate| candidate.eq_ignore_ascii_case(host)) {
            return true;
        }
    }
    false
}

#[derive(Serialize)]
struct SessionInfo {
    family_id: Uuid,
    is_current: bool,
    device_fingerprint: Option<String>,
    ip_address: Option<String>,
    user_agent: Option<String>,
    created_at: chrono::DateTime<chrono::Utc>,
    last_activity_at: chrono::DateTime<chrono::Utc>,
}

fn validate_login(req: &LoginRequest) -> Result<(), &'static str> {
    if req.email.is_empty() || req.email.len() > 320 || !req.email.contains('@') {
        return Err("Invalid email");
    }
    if req.password.len() < 8 || req.password.len() > 256 {
        return Err("Invalid password");
    }
    Ok(())
}

fn validate_refresh_token(token: &str) -> Result<(), &'static str> {
    if token.is_empty() || token.len() > 256 {
        return Err("Invalid refresh token");
    }
    Ok(())
}

/// The client address of a public sign-in request
/// (`rate_limit::client_ip`: forwarding headers only when trusted).
pub(crate) fn request_ip(
    headers: &HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> Option<String> {
    crate::rate_limit::client_ip(headers, peer.map(|Extension(ConnectInfo(addr))| addr))
}

/// Whether an allow-list entry covers the client address. Entries that are
/// no IP address or network are ignored (and logged), never an error.
pub(crate) fn ip_whitelist_allows(client_ip: &str, entries: &[String]) -> bool {
    let Ok(client) = client_ip.trim().parse::<std::net::IpAddr>() else {
        return false;
    };
    entries.iter().any(
        |entry| match crate::routes::admin_security::parse_ip_network(entry) {
            Some(network) => crate::routes::admin_security::ip_in_network(client, network),
            None => {
                tracing::warn!(entry = %entry, "Ignoring an invalid IP whitelist entry");
                false
            }
        },
    )
}

/// Whether the IP allow-list (`ip_whitelist_enabled`) refuses this address.
/// An unknown address is refused while the list is on.
pub(crate) async fn blocked_by_ip_whitelist(state: &AppState, ip: Option<&str>) -> bool {
    let ip_whitelist_enabled = sqlx::query_scalar!(
        r#"SELECT value::TEXT AS "v!" FROM system_settings WHERE key = 'ip_whitelist_enabled'"#
    )
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
        == "true";
    if !ip_whitelist_enabled {
        return false;
    }

    let client_ip = ip.unwrap_or("0.0.0.0");
    // The entries are matched here, not with `cidr::inet` in SQL: one stored
    // entry that is no address made that cast fail for every sign-in
    // (QA 2026-11-12 E-4). An invalid entry is skipped with a warning.
    let entries =
        sqlx::query_scalar::<_, String>("SELECT cidr FROM ip_whitelist WHERE is_active = true")
            .fetch_all(&state.db)
            .await
            .unwrap_or_else(|e| {
                tracing::error!(error = %e, "Read the IP whitelist");
                Vec::new()
            });
    let allowed = ip_whitelist_allows(client_ip, &entries);
    if !allowed {
        let ip_hash = state.audit_sender.hash_ip_from_str(client_ip);
        tracing::warn!(ip_hash = ?ip_hash, "Blocked by IP whitelist");
    }
    !allowed
}

async fn login(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> impl IntoResponse {
    if let Err(msg) = validate_login(&body) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", msg);
    }

    let ip = request_ip(&headers, peer);

    if blocked_by_ip_whitelist(&state, ip.as_deref()).await {
        state.audit_sender.try_send(audit::auth_event(
            "login_blocked",
            None,
            ip_hash_opt(&state, ip.as_deref()),
            json!({ "reason": "ip_whitelist" }),
        ));
        metrics::counter!(
            LOGIN_ATTEMPTS_TOTAL,
            "outcome" => "blocked",
            "reason" => "ip_whitelist",
        )
        .increment(1);
        return err(
            StatusCode::FORBIDDEN,
            "ip_blocked",
            "Access denied from this IP address",
        );
    }

    // E-mail addresses match case-insensitively (owner decision 2026-09-28,
    // Q12). New and edited accounts cannot collide that way (users.rs); for a
    // legacy pair differing only in case, the exact spelling wins.
    let user = match sqlx::query_as::<_, LoginUserRow>(
        "SELECT id, password_hash, role, is_active, mfa_required, failed_login_attempts, locked_until,
                password_changed_at
         FROM users
         WHERE lower(btrim(email)) = lower(btrim($1))
         ORDER BY (email = btrim($1)) DESC, created_at
         LIMIT 1",
    )
    .bind(&body.email)
    .fetch_optional(&state.db)
    .await
    {
        Ok(u) => u,
        Err(e) => {
            tracing::error!(error = %e, "DB error during login");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "An internal error occurred",
            );
        }
    };

    // Failed sign-ins are throttled per account (as typed) and client
    // address (`auth::login_throttle`); every refusal before the password
    // proved the account answers like a wrong password, so the response
    // reveals neither which addresses exist nor which are held (QA E-19).
    let ip_hash_value = ip_hash_opt(&state, ip.as_deref()).unwrap_or_default();
    let subject = state.audit_sender.hash_login_subject(&body.email);
    let (max_attempts, lockout_min) = login_lockout_settings(&state).await;

    let held = match login_throttle::is_held(&state.db, &subject, &ip_hash_value).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "Failed to read the sign-in throttle");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "An internal error occurred",
            );
        }
    };
    let account_locked = user.as_ref().is_some_and(|user| {
        user.locked_until
            .is_some_and(|locked_until| locked_until > chrono::Utc::now())
    });
    if held || account_locked {
        // Same work and answer as a wrong password (offloaded from Tokio workers).
        let _ = password::hash_password_async("dummy-for-timing".to_string()).await;
        state.audit_sender.try_send(audit::auth_event(
            "login_blocked",
            user.as_ref().map(|user| user.id),
            ip_hash_opt(&state, ip.as_deref()),
            json!({
                "reason": if account_locked { "account_locked" } else { "throttled" },
                "locked_until": user.as_ref().and_then(|user| user.locked_until),
            }),
        ));
        metrics::counter!(
            LOGIN_ATTEMPTS_TOTAL,
            "outcome" => "blocked",
            "reason" => if account_locked { "account_locked" } else { "throttled" },
        )
        .increment(1);
        return invalid_credentials();
    }

    let user = match user {
        Some(u) => u,
        None => {
            let _ = password::hash_password_async("dummy-for-timing".to_string()).await;
            record_login_failure(&state, &subject, &ip_hash_value, max_attempts, lockout_min).await;
            state.audit_sender.try_send(audit::auth_event(
                "login_failure",
                None,
                ip_hash_opt(&state, ip.as_deref()),
                json!({ "reason": "unknown_email" }),
            ));
            metrics::counter!(
                LOGIN_ATTEMPTS_TOTAL,
                "outcome" => "failure",
                "reason" => "unknown_email",
            )
            .increment(1);
            return invalid_credentials();
        }
    };

    let is_legacy_hash = !user.password_hash.starts_with("$argon2");
    let password_valid = if !is_legacy_hash {
        password::verify_password_async(body.password.clone(), user.password_hash.clone())
            .await
            .unwrap_or(false)
    } else {
        sqlx::query_scalar!(
            "SELECT ($1::text = crypt($2::text, $1::text)) AS \"valid!\"",
            user.password_hash,
            body.password
        )
        .fetch_one(&state.db)
        .await
        .unwrap_or(false)
    };

    if !password_valid {
        record_login_failure(&state, &subject, &ip_hash_value, max_attempts, lockout_min).await;
        // Once a lock has run out the account starts over with the full
        // number of attempts; otherwise the next typo would lock it again.
        let lock_expired = user
            .locked_until
            .is_some_and(|locked_until| locked_until <= chrono::Utc::now());
        let previous_attempts = if lock_expired {
            0
        } else {
            user.failed_login_attempts
        };
        let new_attempts = previous_attempts + 1;
        // The account-wide lock is a temporary safety net against guessing
        // spread over many addresses; one address is held long before.
        let account_threshold = max_attempts
            .max(1)
            .saturating_mul(login_throttle::ACCOUNT_LOCK_FACTOR);

        if new_attempts >= account_threshold {
            let lock_until = chrono::Utc::now() + chrono::Duration::minutes(lockout_min.max(1));
            let _ = sqlx::query(
                "UPDATE users SET failed_login_attempts = $2, locked_until = $3 WHERE id = $1",
            )
            .bind(user.id)
            .bind(new_attempts)
            .bind(lock_until)
            .execute(&state.db)
            .await;
            tracing::warn!(user_id = %user.id, attempts = new_attempts, "Account locked");
            state.audit_sender.try_send(audit::auth_event(
                "login_blocked",
                Some(user.id),
                ip_hash_opt(&state, ip.as_deref()),
                json!({
                    "reason": "auto_locked",
                    "failed_attempts": new_attempts,
                    "locked_until": lock_until,
                }),
            ));
            metrics::counter!(
                LOGIN_ATTEMPTS_TOTAL,
                "outcome" => "blocked",
                "reason" => "auto_locked",
            )
            .increment(1);
            return invalid_credentials();
        } else {
            let _ = sqlx::query(
                "UPDATE users SET failed_login_attempts = $2,
                        locked_until = CASE WHEN locked_until <= now() THEN NULL ELSE locked_until END
                 WHERE id = $1",
            )
            .bind(user.id)
            .bind(new_attempts)
            .execute(&state.db)
            .await;
        }

        state.audit_sender.try_send(audit::auth_event(
            "login_failure",
            Some(user.id),
            ip_hash_opt(&state, ip.as_deref()),
            json!({ "reason": "wrong_password", "failed_attempts": new_attempts }),
        ));
        metrics::counter!(
            LOGIN_ATTEMPTS_TOTAL,
            "outcome" => "failure",
            "reason" => "wrong_password",
        )
        .increment(1);
        return invalid_credentials();
    }

    // Only someone who knows the password learns that the account is
    // deactivated or not permitted to sign in.
    if !user.is_active {
        state.audit_sender.try_send(audit::auth_event(
            "login_blocked",
            Some(user.id),
            ip_hash_opt(&state, ip.as_deref()),
            json!({ "reason": "account_inactive" }),
        ));
        metrics::counter!(
            LOGIN_ATTEMPTS_TOTAL,
            "outcome" => "blocked",
            "reason" => "account_inactive",
        )
        .increment(1);
        return err(StatusCode::FORBIDDEN, "forbidden", "Account is deactivated");
    }

    // External contractors / staff with unspecified status (Внешний / не указано)
    // must never sign in, even if a `users` row already exists for them.
    if crate::routes::users::email_is_blocked_external_staff(&state.db, &body.email).await {
        state.audit_sender.try_send(audit::auth_event(
            "login_blocked",
            Some(user.id),
            ip_hash_opt(&state, ip.as_deref()),
            json!({ "reason": "external_contractor" }),
        ));
        metrics::counter!(
            LOGIN_ATTEMPTS_TOTAL,
            "outcome" => "blocked",
            "reason" => "external_contractor",
        )
        .increment(1);
        return err(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Account is not permitted to sign in",
        );
    }

    // Upgrade legacy pgcrypto password hashes transparently to Argon2id on
    // successful password verification without altering password_changed_at.
    if is_legacy_hash
        && let Ok(upgraded_hash) = password::hash_password_async(body.password.clone()).await
        // Only over the hash just verified: a password change or reset that
        // landed meanwhile is kept (security review F-040).
        && let Err(e) =
            sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1 AND password_hash = $3")
                .bind(user.id)
                .bind(upgraded_hash)
                .bind(&user.password_hash)
                .execute(&state.db)
                .await
    {
        tracing::warn!(user_id = %user.id, error = %e, "Failed to upgrade legacy password hash to Argon2id");
    }

    // A forced reset (`password_reset_required`) or an expired password no
    // longer blocks sign-in: the session is created, flagged
    // (`TokenPair::password_change_required`) and confined by the middleware
    // to the password-change endpoints until the password is replaced.
    let settings = state.settings.get().await;

    if settings.maintenance_mode && !matches!(user.role.as_str(), "ceo" | "it_admin") {
        let message = if settings.maintenance_message.trim().is_empty() {
            "System is currently under maintenance. Please try again later."
        } else {
            settings.maintenance_message.as_str()
        };
        return err(StatusCode::SERVICE_UNAVAILABLE, "maintenance_mode", message);
    }

    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(512).collect::<String>());

    // An enrolled authenticator app is asked for before any session exists;
    // an `mfa_required` account then still waits for admin approval
    // (`complete_totp_login`).
    // DEV only (`GMED_DEV_SKIP_TOTP`, never behind the PROD console): no code asked.
    let enrolled = if crate::auth::mfa_policy::dev_skip_totp() {
        Ok(false)
    } else {
        super::totp::has_confirmed_totp(&state, user.id).await
    };
    match enrolled {
        Ok(true) => {
            match super::totp::open_challenge(
                &state,
                user.id,
                ip.as_deref(),
                ua.as_deref(),
                body.device_info.as_ref(),
                user.password_changed_at,
                &user.role,
            )
            .await
            {
                Ok(challenge_id) => {
                    state.audit_sender.try_send(audit::auth_event(
                        "login_totp_requested",
                        Some(user.id),
                        ip_hash_opt(&state, ip.as_deref()),
                        json!({ "challenge_id": challenge_id }),
                    ));
                    return with_no_store(
                        Json(serde_json::json!({
                            "status": "totp_required",
                            "challenge_id": challenge_id,
                            "message": "Enter the code from your authenticator app"
                        }))
                        .into_response(),
                    );
                }
                Err(e) => {
                    tracing::error!(error = %e, "Failed to open TOTP challenge");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        "An internal error occurred",
                    );
                }
            }
        }
        Ok(false) => {}
        Err(e) => {
            tracing::error!(error = %e, "Failed to check TOTP enrolment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "An internal error occurred",
            );
        }
    }

    // The password was the whole proof: the failure counts start over. With
    // an authenticator code still to come they stay until the code matched
    // (`complete_totp_login`), so a known password does not buy fresh guesses.
    if let Err(e) = login_throttle::clear_pair(&state.db, &subject, &ip_hash_value).await {
        tracing::warn!(error = %e, "Failed to clear the sign-in throttle");
    }
    let _ = sqlx::query!(
        "UPDATE users SET failed_login_attempts = 0, locked_until = NULL WHERE id = $1",
        user.id
    )
    .execute(&state.db)
    .await;

    if user.mfa_required {
        let pending = sqlx::query!(
            "INSERT INTO pending_logins (user_id, ip_address, user_agent, device_info)
             VALUES ($1, $2, $3, $4) RETURNING id",
            user.id,
            ip.as_deref(),
            ua.as_deref(),
            body.device_info
        )
        .fetch_one(&state.db)
        .await;

        let pending = match pending {
            Ok(row) => issue_pending_poll_secret(&state.db, row.id)
                .await
                .map(|secret| (row, secret)),
            Err(e) => Err(e),
        };

        match pending {
            Ok((row, poll_secret)) => {
                tracing::info!(user_id = %user.id, pending = %row.id, "MFA pending login created");
                state.audit_sender.try_send(audit::auth_event(
                    "login_mfa_requested",
                    Some(user.id),
                    ip_hash_opt(&state, ip.as_deref()),
                    json!({ "pending_id": row.id }),
                ));
                metrics::counter!(
                    LOGIN_ATTEMPTS_TOTAL,
                    "outcome" => "mfa_pending",
                    "reason" => "mfa_required",
                )
                .increment(1);
                return with_no_store(
                    Json(serde_json::json!({
                        "status": "mfa_pending",
                        "pending_id": row.id,
                        "poll_secret": poll_secret,
                        "message": "Login requires admin approval"
                    }))
                    .into_response(),
                );
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to create pending login");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "An internal error occurred",
                );
            }
        }
    }

    let pair = match tokens::create_session(
        &state.db,
        state.jwt_secret(),
        user.id,
        &user.role,
        user.password_changed_at,
        None,
        ip.as_deref(),
        ua.as_deref(),
        &settings,
    )
    .await
    {
        Ok(p) => p,
        Err(tokens::TokenError::FamilyRevoked) => {
            return err(
                StatusCode::FORBIDDEN,
                "account_restricted",
                "Account state changed before the session could be created",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to create session");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "An internal error occurred",
            );
        }
    };

    tracing::info!(user_id = %user.id, role = %user.role, "User logged in");
    state.audit_sender.try_send(audit::auth_event(
        "login_success",
        Some(user.id),
        ip_hash_opt(&state, ip.as_deref()),
        json!({ "role": user.role, "password_change_required": pair.password_change_required }),
    ));
    metrics::counter!(
        LOGIN_ATTEMPTS_TOTAL,
        "outcome" => "success",
        "reason" => "ok",
    )
    .increment(1);

    let cookie_only = prefers_cookie_transport(&headers);
    let mut response = with_no_store(
        Json(AuthResponse {
            access_token: pair.access_token,
            refresh_token: (!cookie_only).then(|| pair.refresh_token.clone()),
            token_type: "Bearer",
            expires_in: pair.expires_in,
            password_change_required: pair.password_change_required,
            totp_enrolment_required: pair.totp_enrolment_required,
        })
        .into_response(),
    );
    attach_refresh_cookie(
        &mut response,
        &headers,
        &state,
        &pair.refresh_token,
        &settings,
    );
    response
}

async fn refresh(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Option<Json<RefreshRequest>>,
) -> impl IntoResponse {
    let ip = request_ip(&headers, peer);
    let body_token = body
        .and_then(|Json(payload)| payload.refresh_token)
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty());
    let (refresh_token, from_cookie) = match body_token {
        Some(token) => (token, false),
        None => match extract_refresh_cookie(&headers) {
            Some(token) => (token, true),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_error",
                    "Invalid refresh token",
                );
            }
        },
    };
    if let Err(msg) = validate_refresh_token(&refresh_token) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", msg);
    }
    if from_cookie && !check_cookie_refresh_origin(&headers, &state) {
        return err(
            StatusCode::FORBIDDEN,
            "csrf_origin_mismatch",
            "Cross-origin cookie refresh is not permitted",
        );
    }

    // The IP allow-list holds for the whole session, not only its start. The
    // refresh token is left untouched, so it works again from an allowed
    // address.
    if blocked_by_ip_whitelist(&state, ip.as_deref()).await {
        state.audit_sender.try_send(audit::auth_event(
            "login_blocked",
            None,
            ip_hash_opt(&state, ip.as_deref()),
            json!({ "reason": "ip_whitelist", "step": "refresh" }),
        ));
        return err(
            StatusCode::FORBIDDEN,
            "ip_blocked",
            "Access denied from this IP address",
        );
    }

    let settings = state.settings.get().await;
    let cookie_only = prefers_cookie_transport(&headers) || from_cookie;
    match tokens::rotate_refresh_token(&state.db, state.jwt_secret(), &refresh_token, &settings)
        .await
    {
        Ok(pair) => {
            let mut response = with_no_store(
                Json(AuthResponse {
                    access_token: pair.access_token,
                    refresh_token: (!cookie_only).then(|| pair.refresh_token.clone()),
                    token_type: "Bearer",
                    expires_in: pair.expires_in,
                    password_change_required: pair.password_change_required,
                    totp_enrolment_required: pair.totp_enrolment_required,
                })
                .into_response(),
            );
            attach_refresh_cookie(
                &mut response,
                &headers,
                &state,
                &pair.refresh_token,
                &settings,
            );
            response
        }

        Err(tokens::TokenError::TheftDetected) => {
            state.audit_sender.try_send(audit::auth_event(
                "refresh_token_theft",
                None,
                ip_hash_opt(&state, ip.as_deref()),
                json!({ "severity": "critical" }),
            ));
            let mut response = err(
                StatusCode::UNAUTHORIZED,
                "token_theft_detected",
                "Suspicious token reuse detected. All sessions have been revoked.",
            );
            attach_clear_refresh_cookie(&mut response, &headers, &state);
            response
        }
        Err(tokens::TokenError::InvalidToken | tokens::TokenError::Expired) => {
            let mut response = err(
                StatusCode::UNAUTHORIZED,
                "invalid_token",
                "Refresh token is invalid or expired",
            );
            attach_clear_refresh_cookie(&mut response, &headers, &state);
            response
        }
        Err(tokens::TokenError::FamilyRevoked) => {
            state.audit_sender.try_send(audit::auth_event(
                "refresh_family_revoked",
                None,
                ip_hash_opt(&state, ip.as_deref()),
                json!({}),
            ));
            let mut response = err(
                StatusCode::UNAUTHORIZED,
                "session_revoked",
                "This session has been revoked",
            );
            attach_clear_refresh_cookie(&mut response, &headers, &state);
            response
        }
        Err(tokens::TokenError::MaintenanceMode) => {
            let msg = if settings.maintenance_message.trim().is_empty() {
                "System is currently under maintenance. Please try again later."
            } else {
                settings.maintenance_message.as_str()
            };
            err(StatusCode::SERVICE_UNAVAILABLE, "maintenance_mode", msg)
        }
        Err(tokens::TokenError::Internal) => err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "An internal error occurred",
        ),
    }
}

async fn logout(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
) -> axum::response::Response {
    if let Err(e) = blacklist::revoke_token(
        &state.db,
        auth.access_token_jti,
        auth.user_id,
        auth.family_id,
        auth.access_token_expires_at,
        "user_logout",
    )
    .await
    {
        tracing::error!(error = %e, jti = %auth.access_token_jti, "Failed to blacklist current access token on logout");
    }
    tokens::revoke_family(&state.db, auth.family_id, "user_logout").await;
    tracing::info!(user_id = %auth.user_id, family_id = %auth.family_id, "User logged out");
    let mut response = StatusCode::NO_CONTENT.into_response();
    attach_clear_refresh_cookie(&mut response, &headers, &state);
    response
}

/// Ends the session named by the refresh cookie when the access token is
/// gone or expired: `/auth/logout` then answers 401 and the server session
/// and the cookie would outlive the sign-out (security review F-013). Always
/// clears the cookie.
async fn logout_by_refresh_cookie(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> axum::response::Response {
    if !check_cookie_refresh_origin(&headers, &state) {
        return err(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Cross-origin cookie logout is not permitted",
        );
    }
    if let Some(raw) = extract_refresh_cookie(&headers) {
        let family = sqlx::query_scalar::<_, Uuid>(
            "SELECT family_id FROM refresh_tokens WHERE token_hash = $1",
        )
        .bind(tokens::hash_token(&raw))
        .fetch_optional(&state.db)
        .await;
        match family {
            Ok(Some(family_id)) => {
                tokens::revoke_family(&state.db, family_id, "user_logout").await;
                tracing::info!(family_id = %family_id, "Session ended by refresh cookie");
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, "Failed to look up the session of a refresh cookie");
            }
        }
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    attach_clear_refresh_cookie(&mut response, &headers, &state);
    response
}

async fn logout_all(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
) -> axum::response::Response {
    if let Err(e) = blacklist::revoke_token(
        &state.db,
        auth.access_token_jti,
        auth.user_id,
        auth.family_id,
        auth.access_token_expires_at,
        "user_logout_all",
    )
    .await
    {
        tracing::error!(error = %e, jti = %auth.access_token_jti, "Failed to blacklist current access token on logout-all");
    }
    tokens::revoke_all_families(&state.db, auth.user_id, "user_logout_all").await;
    tracing::info!(user_id = %auth.user_id, "User logged out from all devices");
    let mut response = StatusCode::NO_CONTENT.into_response();
    attach_clear_refresh_cookie(&mut response, &headers, &state);
    response
}

async fn list_sessions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> impl IntoResponse {
    match sqlx::query!(
        "SELECT id, device_fingerprint, ip_address, user_agent, created_at, last_activity_at
         FROM token_families
         WHERE user_id = $1 AND NOT is_revoked
         ORDER BY last_activity_at DESC",
        auth.user_id
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut sessions = Vec::with_capacity(rows.len());
            for r in rows {
                sessions.push(SessionInfo {
                    family_id: r.id,
                    is_current: r.id == auth.family_id,
                    device_fingerprint: r.device_fingerprint,
                    ip_address: r.ip_address,
                    user_agent: r.user_agent,
                    created_at: r.created_at,
                    last_activity_at: r.last_activity_at,
                });
            }
            Json(sessions).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to list sessions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "An internal error occurred",
            )
        }
    }
}

async fn revoke_session(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
    Path(family_id): Path<Uuid>,
) -> impl IntoResponse {
    let belongs = sqlx::query_scalar!(
        r#"SELECT EXISTS(
            SELECT 1 FROM token_families WHERE id = $1 AND user_id = $2 AND NOT is_revoked
        ) AS "exists!""#,
        family_id,
        auth.user_id
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    if !belongs {
        return StatusCode::NOT_FOUND.into_response();
    }

    if family_id == auth.family_id
        && let Err(e) = blacklist::revoke_token(
            &state.db,
            auth.access_token_jti,
            auth.user_id,
            auth.family_id,
            auth.access_token_expires_at,
            "user_revoked_session",
        )
        .await
    {
        tracing::error!(error = %e, jti = %auth.access_token_jti, "Failed to blacklist current access token on session revoke");
    }
    tokens::revoke_family(&state.db, family_id, "user_revoked_session").await;
    tracing::info!(user_id = %auth.user_id, family_id = %family_id, "Session revoked");
    let mut response = StatusCode::NO_CONTENT.into_response();
    if family_id == auth.family_id {
        attach_clear_refresh_cookie(&mut response, &headers, &state);
    }
    response
}

/// Stores the hash of a fresh poll secret on a pending login and returns the
/// secret for the signing-in client. The row id alone (administrators see it)
/// does not redeem the approved login.
pub(crate) async fn issue_pending_poll_secret(
    db: &sqlx::PgPool,
    pending_id: Uuid,
) -> Result<String, sqlx::Error> {
    let (secret, hash) = tokens::generate_pending_poll_secret();
    sqlx::query("UPDATE pending_logins SET poll_secret_hash = $2 WHERE id = $1")
        .bind(pending_id)
        .bind(hash)
        .execute(db)
        .await?;
    Ok(secret)
}

/// The poll secret of a pending login travels as `Authorization: Bearer`,
/// never in the URL.
fn pending_poll_secret(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|secret| !secret.is_empty() && secret.len() <= 256)
}

/// Whether `presented` is the secret whose hash the pending login stores.
/// A row without a hash (created before poll secrets) matches nothing.
fn poll_secret_matches(stored_hash: Option<&str>, presented: Option<&str>) -> bool {
    match (stored_hash, presented) {
        (Some(stored), Some(presented)) => {
            tokens::same_token_hash(stored, &tokens::hash_token(presented))
        }
        _ => false,
    }
}

async fn check_pending(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Path(pending_id): Path<Uuid>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let ip = request_ip(&headers, peer);
    if blocked_by_ip_whitelist(&state, ip.as_deref()).await {
        state.audit_sender.try_send(audit::auth_event(
            "login_blocked",
            None,
            ip_hash_opt(&state, ip.as_deref()),
            json!({ "reason": "ip_whitelist", "step": "pending_redeem" }),
        ));
        return err(
            StatusCode::FORBIDDEN,
            "ip_blocked",
            "Access denied from this IP address",
        );
    }

    let settings = state.settings.get().await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, "begin pending login redemption");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed");
        }
    };
    let row = match sqlx::query(
        r#"SELECT pl.status, pl.user_id, pl.ip_address, pl.user_agent, pl.created_at,
                  pl.expires_at, pl.consumed_at, pl.poll_secret_hash,
                  u.email, u.role, u.is_active, u.locked_until, u.password_changed_at
           FROM pending_logins pl
           JOIN users u ON u.id = pl.user_id
           WHERE pl.id = $1
           FOR UPDATE OF pl, u"#,
    )
    .bind(pending_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "not_found",
                "Pending login not found",
            );
        }
        Err(error) => {
            tracing::error!(%error, "check pending login");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed");
        }
    };

    // Only the client that started the sign-in holds the secret. A login
    // waiting since before poll secrets existed has none: sign in again.
    let stored_hash: Option<String> = row.try_get("poll_secret_hash").unwrap_or_default();
    if stored_hash.is_none() {
        return Json(serde_json::json!({ "status": "rejected" })).into_response();
    }
    if !poll_secret_matches(stored_hash.as_deref(), pending_poll_secret(&headers)) {
        return err(
            StatusCode::UNAUTHORIZED,
            "pending_secret_required",
            "Sign in again",
        );
    }

    let status: String = row.try_get("status").unwrap_or_default();
    let expires_at: chrono::DateTime<chrono::Utc> = match row.try_get("expires_at") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed"),
    };
    let consumed_at: Option<chrono::DateTime<chrono::Utc>> =
        row.try_get("consumed_at").unwrap_or_default();
    if status == "rejected" || status == "expired" {
        return Json(serde_json::json!({ "status": "rejected" })).into_response();
    }
    if expires_at <= chrono::Utc::now() {
        let _ = sqlx::query(
            "UPDATE pending_logins SET status = 'expired', resolved_at = COALESCE(resolved_at, now())
             WHERE id = $1 AND status IN ('pending', 'approved') AND consumed_at IS NULL",
        )
        .bind(pending_id)
        .execute(&mut *tx)
        .await;
        let _ = tx.commit().await;
        return Json(serde_json::json!({ "status": "rejected" })).into_response();
    }
    if status != "approved" {
        return Json(serde_json::json!({ "status": "pending" })).into_response();
    }
    let is_active: bool = row.try_get("is_active").unwrap_or(false);
    let locked_until: Option<chrono::DateTime<chrono::Utc>> =
        row.try_get("locked_until").unwrap_or_default();
    let is_locked = locked_until.is_some_and(|until| until > chrono::Utc::now());
    let email: String = row.try_get("email").unwrap_or_default();
    let blocked_external =
        crate::routes::users::email_is_blocked_external_staff(&mut *tx, &email).await;
    let password_changed_at: Option<chrono::DateTime<chrono::Utc>> =
        row.try_get("password_changed_at").unwrap_or_default();
    let pending_created_at: chrono::DateTime<chrono::Utc> = match row.try_get("created_at") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed"),
    };
    let credentials_changed =
        password_changed_at.is_some_and(|changed_at| changed_at > pending_created_at);

    if consumed_at.is_some()
        || expires_at <= chrono::Utc::now()
        || !is_active
        || is_locked
        || blocked_external
        || credentials_changed
    {
        let _ = sqlx::query(
            "UPDATE pending_logins
             SET status = CASE WHEN expires_at <= now() THEN 'expired' ELSE 'rejected' END,
                 resolved_at = COALESCE(resolved_at, now())
             WHERE id = $1 AND consumed_at IS NULL",
        )
        .bind(pending_id)
        .execute(&mut *tx)
        .await;
        let _ = tx.commit().await;
        return Json(serde_json::json!({ "status": "rejected" })).into_response();
    }

    let user_id: Uuid = match row.try_get("user_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed"),
    };
    let role: String = row.try_get("role").unwrap_or_default();
    if settings.maintenance_mode && !matches!(role.as_str(), "ceo" | "it_admin") {
        let msg = if settings.maintenance_message.trim().is_empty() {
            "System is currently under maintenance. Please try again later."
        } else {
            settings.maintenance_message.as_str()
        };
        return err(StatusCode::SERVICE_UNAVAILABLE, "maintenance_mode", msg);
    }

    let ip_address: Option<String> = row.try_get("ip_address").unwrap_or_default();
    let user_agent: Option<String> = row.try_get("user_agent").unwrap_or_default();
    let pair = match tokens::create_session_in_transaction(
        &mut tx,
        state.jwt_secret(),
        user_id,
        &role,
        None,
        ip.as_deref().or(ip_address.as_deref()),
        user_agent.as_deref(),
        &settings,
    )
    .await
    {
        Ok(pair) => pair,
        Err(error) => {
            tracing::error!(%error, "create session after MFA approval");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed");
        }
    };
    let consumed = sqlx::query(
        "UPDATE pending_logins SET consumed_at = now()
         WHERE id = $1 AND status = 'approved' AND consumed_at IS NULL AND expires_at > now()",
    )
    .bind(pending_id)
    .execute(&mut *tx)
    .await;
    if !matches!(consumed, Ok(ref result) if result.rows_affected() == 1) {
        return err(
            StatusCode::CONFLICT,
            "already_consumed",
            "Pending login already consumed",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, "commit pending login redemption");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed");
    }

    state.audit_sender.try_send(audit::auth_event(
        "login_success",
        Some(user_id),
        ip_hash_opt(&state, ip.as_deref().or(ip_address.as_deref())),
        json!({
            "role": role,
            "second_factor": "admin_approval",
            "pending_id": pending_id,
            "password_change_required": pair.password_change_required,
        }),
    ));

    let cookie_only = prefers_cookie_transport(&headers);
    let mut payload = serde_json::json!({
        "status": "approved",
        "access_token": pair.access_token,
        "token_type": "Bearer",
        "expires_in": pair.expires_in,
        "password_change_required": pair.password_change_required,
        "totp_enrolment_required": pair.totp_enrolment_required,
    });
    if !cookie_only && let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "refresh_token".to_string(),
            serde_json::Value::String(pair.refresh_token.clone()),
        );
    }
    let mut response = with_no_store(Json(payload).into_response());
    attach_refresh_cookie(
        &mut response,
        &headers,
        &state,
        &pair.refresh_token,
        &settings,
    );
    response
}

fn with_no_store(mut response: axum::response::Response) -> axum::response::Response {
    use axum::http::{HeaderValue, header};
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate"),
    );
    response
        .headers_mut()
        .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

/// The one answer for an unknown e-mail, a wrong password and a held
/// account (QA E-19).
fn invalid_credentials() -> axum::response::Response {
    err(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "Invalid email or password",
    )
}

/// `max_failed_login_attempts` and `lockout_duration_minutes` from the
/// system settings (defaults 5 and 30).
pub(crate) async fn login_lockout_settings(state: &AppState) -> (i32, i64) {
    async fn setting(pool: &sqlx::PgPool, key: &str) -> Option<String> {
        sqlx::query_scalar::<_, String>("SELECT value::TEXT FROM system_settings WHERE key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
    }
    let max_attempts = setting(&state.db, "max_failed_login_attempts")
        .await
        .and_then(|v| v.trim_matches('"').parse::<i32>().ok())
        .unwrap_or(5);
    let lockout_minutes = setting(&state.db, "lockout_duration_minutes")
        .await
        .and_then(|v| v.trim_matches('"').parse::<i64>().ok())
        .unwrap_or(30);
    (max_attempts, lockout_minutes)
}

async fn record_login_failure(
    state: &AppState,
    subject: &str,
    ip_hash: &str,
    max_attempts: i32,
    lockout_minutes: i64,
) {
    match login_throttle::record_failure(&state.db, subject, ip_hash, max_attempts, lockout_minutes)
        .await
    {
        Ok(Some(until)) => {
            tracing::warn!(locked_until = %until, "Sign-ins of an account from one address are held");
        }
        Ok(None) => {}
        Err(e) => tracing::error!(error = %e, "Failed to record a failed sign-in"),
    }
}

fn err(status: StatusCode, error: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": error, "message": message })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_login_is_redeemed_only_with_its_own_secret() {
        let (secret, hash) = tokens::generate_pending_poll_secret();
        assert_eq!(secret.len(), 64);
        assert!(poll_secret_matches(Some(&hash), Some(&secret)));
        assert!(!poll_secret_matches(Some(&hash), Some("another-secret")));
        assert!(!poll_secret_matches(Some(&hash), None));
        // A login waiting since before poll secrets existed.
        assert!(!poll_secret_matches(None, Some(&secret)));
        assert!(!poll_secret_matches(None, None));
    }

    #[test]
    fn the_poll_secret_is_read_from_the_bearer_header_only() {
        let mut headers = HeaderMap::new();
        assert_eq!(pending_poll_secret(&headers), None);
        headers.insert(
            axum::http::header::AUTHORIZATION,
            "Bearer abc123".parse().unwrap(),
        );
        assert_eq!(pending_poll_secret(&headers), Some("abc123"));
        headers.insert(
            axum::http::header::AUTHORIZATION,
            "Bearer ".parse().unwrap(),
        );
        assert_eq!(pending_poll_secret(&headers), None);
    }

    #[test]
    fn refresh_cookie_parses_and_formats_strict_httponly_attributes() {
        let mut headers = HeaderMap::new();
        assert_eq!(extract_refresh_cookie(&headers), None);
        headers.insert(
            axum::http::header::COOKIE,
            "other=1; gmed_refresh_token=deadbeef0123; theme=dark"
                .parse()
                .unwrap(),
        );
        assert_eq!(
            extract_refresh_cookie(&headers).as_deref(),
            Some("deadbeef0123")
        );

        let secure_cookie = build_refresh_cookie_header("deadbeef0123", 604_800, true).unwrap();
        assert_eq!(
            secure_cookie,
            "gmed_refresh_token=deadbeef0123; HttpOnly; SameSite=Strict; Path=/api/v1/auth; Max-Age=604800; Secure"
        );
        let clear_cookie = build_refresh_cookie_header("", 0, false).unwrap();
        assert_eq!(
            clear_cookie,
            "gmed_refresh_token=; HttpOnly; SameSite=Strict; Path=/api/v1/auth; Max-Age=0"
        );
        assert!(build_refresh_cookie_header("bad;injected", 60, true).is_none());
    }

    #[test]
    fn cookie_transport_header_controls_json_refresh_token_omission() {
        let mut headers = HeaderMap::new();
        assert!(!prefers_cookie_transport(&headers));
        headers.insert("x-auth-transport", "cookie".parse().unwrap());
        assert!(prefers_cookie_transport(&headers));

        let omitted = serde_json::to_value(AuthResponse {
            access_token: "acc".to_string(),
            refresh_token: None,
            token_type: "Bearer",
            expires_in: 900,
            password_change_required: false,
            totp_enrolment_required: false,
        })
        .unwrap();
        assert!(omitted.get("refresh_token").is_none());
    }
}
