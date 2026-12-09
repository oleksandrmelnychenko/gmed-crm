//! Self-service account endpoints for every authenticated user (staff and
//! patients): own password, own profile. Sessions stay on `/auth/sessions`.

use axum::{
    Json, Router,
    extract::{Extension, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, put},
};
use gmed_domain::role::Role;
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;

use crate::audit;
use crate::auth::{middleware::AuthUser, password, password_policy, tokens};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/appearance", get(get_appearance).put(save_appearance))
        .route("/me/password", put(change_own_password))
        .route("/me/profile", get(get_own_profile).put(update_own_profile))
}

async fn get_appearance(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    axum::extract::Query(query): axum::extract::Query<AppearanceReadQuery>,
) -> axum::response::Response {
    if query.portal_default {
        if auth.role != Role::Patient {
            return Json(serde_json::Value::Null).into_response();
        }
        let key = match super::lead_portal_intake::is_lead_only_login(&state.db, auth.user_id).await
        {
            Ok(true) => crate::settings::LEAD_PORTAL_DEFAULT_THEME,
            Ok(false) => crate::settings::PATIENT_PORTAL_DEFAULT_THEME,
            Err(error) => {
                tracing::error!(%error, "resolve portal for default theme");
                return internal();
            }
        };
        use super::lead_portal_intake::{OWN_LOGIN_CLOSED_SQL, PORTAL_LEAD_SQL};
        return match sqlx::query_scalar::<_, serde_json::Value>(sqlx::AssertSqlSafe(format!(
            r#"SELECT value FROM system_settings WHERE key = CASE WHEN (
                 EXISTS (SELECT 1 FROM lead_portal_access a JOIN leads l ON l.id = a.lead_id
                         WHERE a.user_id = $2 AND a.kind = 'guardian' AND a.revoked_at IS NULL
                           AND {PORTAL_LEAD_SQL} AND {OWN_LOGIN_CLOSED_SQL})
                 OR EXISTS (SELECT 1 FROM patient_assignments a JOIN patients p ON p.id = a.patient_id
                            WHERE a.user_id = $2 AND a.source = 'lead_guardian' AND a.revoked_at IS NULL
                              AND p.lifecycle_status = 'active' AND p.is_active
                              AND (p.birth_date IS NULL OR p.birth_date > ($4::date - INTERVAL '18 years')::date))
               ) THEN $3::text ELSE $1::text END"#
        )))
        .bind(key)
        .bind(auth.user_id)
        .bind(crate::settings::GUARDIAN_PORTAL_DEFAULT_THEME)
        .bind(crate::app_time::today())
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => Json(value).into_response(),
            Err(error) => {
                tracing::error!(%error, "read portal default theme");
                internal()
            }
        };
    }
    match sqlx::query_scalar::<_, Option<serde_json::Value>>(
        "SELECT appearance_preferences FROM users WHERE id = $1 AND is_active",
    )
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => Json(value).into_response(),
        Err(error) => {
            tracing::error!(%error, "read account appearance");
            internal()
        }
    }
}

#[derive(Deserialize)]
struct AppearanceReadQuery {
    #[serde(default)]
    portal_default: bool,
}

#[derive(Deserialize)]
struct AppearanceQuery {
    #[serde(default)]
    initialize: bool,
}

fn valid_appearance(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    fn id(value: &Value) -> bool {
        value.as_str().is_some_and(|s| {
            !s.is_empty()
                && s.len() <= 48
                && !s.starts_with('-')
                && s.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
    }
    fn colors(value: &Value) -> bool {
        value.as_object().is_some_and(|m| {
            m.len() <= 100
                && m.iter().all(|(key, v)| {
                    key.len() <= 48
                        && key.bytes().all(|c| c.is_ascii_alphanumeric())
                        && v.as_str().is_some_and(|s| {
                            s.len() == 7
                                && s.starts_with('#')
                                && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
                        })
                })
        })
    }
    let Some(obj) = value.as_object() else {
        return false;
    };
    id(&value["selectedId"])
        && obj.keys().all(|k| {
            matches!(
                k.as_str(),
                "selectedId" | "themes" | "controls" | "contrast"
            )
        })
        && obj.get("controls").is_none_or(colors)
        && obj
            .get("contrast")
            .is_none_or(|v| matches!(v.as_str(), Some("standard" | "soft" | "softer")))
        && value["themes"].as_array().is_some_and(|themes| {
            themes.len() <= 30
                && themes.iter().all(|t| {
                    t.as_object().is_some_and(|m| m.len() == 4)
                        && t["version"].as_u64() == Some(1)
                        && id(&t["id"])
                        && colors(&t["colors"])
                        && t["name"]
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= 64)
                })
        })
}

async fn save_appearance(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    axum::extract::Query(query): axum::extract::Query<AppearanceQuery>,
    Json(value): Json<serde_json::Value>,
) -> axum::response::Response {
    if !valid_appearance(&value) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_appearance",
            "Invalid appearance preferences",
        );
    }
    // When importing a browser's legacy preferences, preserve any existing server choice.
    match sqlx::query_scalar::<_, serde_json::Value>(
        "UPDATE users SET appearance_preferences = CASE WHEN $3 THEN COALESCE(appearance_preferences, $2) ELSE $2 END
         WHERE id = $1 AND is_active RETURNING appearance_preferences",
    ).bind(auth.user_id).bind(value).bind(query.initialize).fetch_one(&state.db).await {
        Ok(saved) => Json(saved).into_response(),
        Err(error) => { tracing::error!(%error, "save account appearance"); internal() }
    }
}

pub const PROFILE_NAME_MAX: usize = 200;
pub const PROFILE_PHONE_MAX: usize = 40;
/// The staff console speaks RU and DE; the patient/lead portals and e-mails
/// also support EN and ES. Ukrainian is no choice any more (owner 2026-12-09,
/// QA T9-15); a `uk` stored before stays and reads as no language.
pub const SUPPORTED_LANGUAGES: &[&str] = &["ru", "de", "en", "es"];

#[derive(Deserialize)]
struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

#[derive(Deserialize)]
struct UpdateProfileRequest {
    name: Option<String>,
    phone: Option<String>,
    preferred_language: Option<String>,
}

/// Normalised profile input, ready to store.
#[derive(Debug, PartialEq, Eq)]
pub struct ProfileInput {
    pub name: Option<String>,
    pub phone: Option<Option<String>>,
    pub preferred_language: Option<Option<String>>,
}

/// Validate the profile body. `None` fields are left untouched; an empty phone
/// or language clears the column.
pub fn validate_profile(
    name: Option<&str>,
    phone: Option<&str>,
    preferred_language: Option<&str>,
) -> Result<ProfileInput, &'static str> {
    let name = match name {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > PROFILE_NAME_MAX {
                return Err("Name must be 1-200 characters");
            }
            Some(trimmed.to_string())
        }
    };
    let phone = match phone {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Some(None)
            } else if trimmed.chars().count() > PROFILE_PHONE_MAX
                || !trimmed.chars().all(|ch| {
                    ch.is_ascii_digit() || matches!(ch, '+' | ' ' | '-' | '(' | ')' | '/')
                })
            {
                return Err("Phone must be up to 40 characters: digits, +, spaces, -, ( )");
            } else {
                Some(Some(trimmed.to_string()))
            }
        }
    };
    let preferred_language = match preferred_language {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim().to_ascii_lowercase();
            if trimmed.is_empty() {
                Some(None)
            } else if SUPPORTED_LANGUAGES.contains(&trimmed.as_str()) {
                Some(Some(trimmed))
            } else {
                return Err("Language must be de, ru, en or es");
            }
        }
    };
    Ok(ProfileInput {
        name,
        phone,
        preferred_language,
    })
}

async fn change_own_password(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<ChangePasswordRequest>,
) -> axum::response::Response {
    if body.current_password.is_empty() || body.current_password.len() > 256 {
        return err(
            StatusCode::BAD_REQUEST,
            "invalid_current_password",
            "The current password is incorrect",
        );
    }

    let (max_attempts, lockout_minutes) = super::auth::login_lockout_settings(&state).await;
    let row = match sqlx::query(
        "SELECT password_hash, failed_login_attempts, locked_until
         FROM users WHERE id = $1 AND is_active",
    )
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Account not found",
            );
        }
        Err(error) => {
            tracing::error!(%error, user_id = %auth.user_id, "load password hash for own change");
            return internal();
        }
    };
    let locked_until: Option<chrono::DateTime<chrono::Utc>> =
        row.try_get("locked_until").unwrap_or_default();
    if locked_until.is_some_and(|until| until > chrono::Utc::now()) {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
            "Too many failed password attempts. Try again later",
        );
    }
    let stored_hash: String = row.try_get("password_hash").unwrap_or_default();
    let current_valid = if stored_hash.starts_with("$argon2") {
        password::verify_password_async(body.current_password.clone(), stored_hash)
            .await
            .unwrap_or(false)
    } else {
        // Legacy pgcrypto hashes from before the Argon2 migration.
        sqlx::query_scalar::<_, bool>("SELECT ($1::text = crypt($2::text, $1::text))")
            .bind(&stored_hash)
            .bind(&body.current_password)
            .fetch_one(&state.db)
            .await
            .unwrap_or(false)
    };
    if !current_valid {
        let threshold = max_attempts.max(1);
        let lock_until = chrono::Utc::now() + chrono::Duration::minutes(lockout_minutes.max(1));
        let (new_attempts, locked_now): (i32, Option<chrono::DateTime<chrono::Utc>>) =
            match sqlx::query_as(
                r#"UPDATE users
                   SET failed_login_attempts =
                           CASE
                               WHEN locked_until IS NOT NULL AND locked_until <= now() THEN 0
                               ELSE failed_login_attempts
                           END + 1,
                       locked_until = CASE
                           WHEN (
                               CASE
                                   WHEN locked_until IS NOT NULL AND locked_until <= now() THEN 0
                                   ELSE failed_login_attempts
                               END + 1
                           ) >= $2 THEN $3
                           WHEN locked_until IS NOT NULL AND locked_until <= now() THEN NULL
                           ELSE locked_until
                       END
                   WHERE id = $1
                   RETURNING failed_login_attempts, locked_until"#,
            )
            .bind(auth.user_id)
            .bind(threshold)
            .bind(lock_until)
            .fetch_one(&state.db)
            .await
            {
                Ok(values) => values,
                Err(error) => {
                    tracing::error!(%error, user_id = %auth.user_id, "record failed own password attempt");
                    let prev_attempts: i32 = row.try_get("failed_login_attempts").unwrap_or(0);
                    (prev_attempts.saturating_add(1), None)
                }
            };
        state.audit_sender.try_send(audit::domain_event(
            "change_own_password_rejected",
            Some(auth.user_id),
            "user",
            Some(auth.user_id),
            json!({
                "reason": "invalid_current_password",
                "failed_attempts": new_attempts,
                "locked_until": locked_now,
            }),
        ));
        return err(
            StatusCode::BAD_REQUEST,
            "invalid_current_password",
            "The current password is incorrect",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, user_id = %auth.user_id, "begin own password change tx");
            return internal();
        }
    };
    match password_policy::replace_password_in_tx(&mut tx, auth.user_id, &body.new_password, false)
        .await
    {
        Ok(()) => {}
        Err(password_policy::PasswordChangeError::Rejected(message)) => {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "password_policy", message);
        }
        Err(password_policy::PasswordChangeError::NotFound) => {
            return err(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Account not found",
            );
        }
        Err(password_policy::PasswordChangeError::Internal) => return internal(),
    }

    if let Err(error) = sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, user_id = %auth.user_id, "reject pending logins on own password change");
        return internal();
    }
    let revoked = match tokens::revoke_other_families_in_tx(
        &mut tx,
        auth.user_id,
        auth.family_id,
        "password_change",
    )
    .await
    {
        Ok(count) => count,
        Err(error) => {
            tracing::error!(%error, user_id = %auth.user_id, "revoke other sessions on own password change");
            return internal();
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "change_own_password",
            Some(auth.user_id),
            "user",
            Some(auth.user_id),
            json!({ "other_sessions_revoked": revoked }),
        ),
    )
    .await
    {
        tracing::error!(%error, user_id = %auth.user_id, "audit own password change");
        return internal();
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, user_id = %auth.user_id, "commit own password change");
        return internal();
    }
    tracing::info!(user_id = %auth.user_id, other_sessions_revoked = revoked, "Password changed by owner");

    let mut resp =
        Json(json!({ "status": "ok", "other_sessions_revoked": revoked })).into_response();
    resp.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store, no-cache, must-revalidate"),
    );
    resp
}

async fn get_own_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    match load_profile(&state, &auth).await {
        Ok(Some(profile)) => Json(profile).into_response(),
        Ok(None) => err(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Account not found",
        ),
        Err(()) => internal(),
    }
}

async fn update_own_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<UpdateProfileRequest>,
) -> axum::response::Response {
    let input = match validate_profile(
        body.name.as_deref(),
        body.phone.as_deref(),
        body.preferred_language.as_deref(),
    ) {
        Ok(input) => input,
        Err(message) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
                message,
            );
        }
    };

    let before = match load_profile(&state, &auth).await {
        Ok(Some(profile)) => profile,
        Ok(None) => {
            return err(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Account not found",
            );
        }
        Err(()) => return internal(),
    };

    // `$n_set` flags distinguish "leave as is" from "clear".
    let result = sqlx::query(
        r#"UPDATE users
           SET name = CASE WHEN $2 THEN $3 ELSE name END,
               phone = CASE WHEN $4 THEN $5 ELSE phone END,
               preferred_language = CASE WHEN $6 THEN $7 ELSE preferred_language END,
               updated_at = now()
           WHERE id = $1 AND is_active"#,
    )
    .bind(auth.user_id)
    .bind(input.name.is_some())
    .bind(input.name.as_deref())
    .bind(input.phone.is_some())
    .bind(input.phone.clone().flatten())
    .bind(input.preferred_language.is_some())
    .bind(input.preferred_language.clone().flatten())
    .execute(&state.db)
    .await;
    match result {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Account not found",
            );
        }
        Err(error) => {
            tracing::error!(%error, user_id = %auth.user_id, "update own profile");
            return internal();
        }
    }

    let after = match load_profile(&state, &auth).await {
        Ok(Some(profile)) => profile,
        Ok(None) => {
            return err(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Account not found",
            );
        }
        Err(()) => return internal(),
    };
    state.audit_sender.try_send(audit::domain_diff_event(
        "update_own_profile",
        Some(auth.user_id),
        "user",
        Some(auth.user_id),
        json!({
            "name": before["name"],
            "phone": before["phone"],
            "preferred_language": before["preferred_language"],
        }),
        json!({
            "name": after["name"],
            "phone": after["phone"],
            "preferred_language": after["preferred_language"],
        }),
    ));
    Json(after).into_response()
}

async fn load_profile(state: &AppState, auth: &AuthUser) -> Result<Option<serde_json::Value>, ()> {
    let row = sqlx::query(
        "SELECT id, email, name, role, phone, preferred_language, password_changed_at
         FROM users WHERE id = $1 AND is_active",
    )
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, user_id = %auth.user_id, "load own profile");
    })?;
    Ok(row.map(|row| {
        json!({
            "id": row.try_get::<uuid::Uuid, _>("id").ok(),
            "email": row.try_get::<String, _>("email").ok(),
            "name": row.try_get::<String, _>("name").ok(),
            "role": row.try_get::<String, _>("role").ok(),
            "phone": row.try_get::<Option<String>, _>("phone").ok().flatten(),
            "preferred_language": row
                .try_get::<Option<String>, _>("preferred_language")
                .ok()
                .flatten(),
            "password_changed_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("password_changed_at")
                .ok()
                .flatten(),
        })
    }))
}

fn internal() -> axum::response::Response {
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "An internal error occurred",
    )
}

fn err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_validation_trims_and_normalises() {
        let input = validate_profile(
            Some("  Anna Schmidt "),
            Some(" +49 30 1234-567 "),
            Some("DE"),
        )
        .unwrap();
        assert_eq!(
            input,
            ProfileInput {
                name: Some("Anna Schmidt".into()),
                phone: Some(Some("+49 30 1234-567".into())),
                preferred_language: Some(Some("de".into())),
            }
        );
    }

    #[test]
    fn profile_validation_clears_optional_fields_and_keeps_missing_ones() {
        let input = validate_profile(None, Some("   "), Some("")).unwrap();
        assert_eq!(
            input,
            ProfileInput {
                name: None,
                phone: Some(None),
                preferred_language: Some(None),
            }
        );
    }

    #[test]
    fn profile_validation_rejects_bad_values() {
        assert!(validate_profile(Some("   "), None, None).is_err());
        assert!(validate_profile(Some(&"x".repeat(PROFILE_NAME_MAX + 1)), None, None).is_err());
        assert!(validate_profile(None, Some("call me maybe"), None).is_err());
        assert!(validate_profile(None, Some(&"1".repeat(PROFILE_PHONE_MAX + 1)), None).is_err());
        assert!(validate_profile(None, None, Some("fr")).is_err());
    }

    #[test]
    fn the_portal_languages_are_accepted_and_ukrainian_is_not() {
        for code in ["de", "ru", "en", "es", " EN ", " ES "] {
            let input = validate_profile(None, None, Some(code)).unwrap();
            assert_eq!(
                input.preferred_language,
                Some(Some(code.trim().to_ascii_lowercase()))
            );
        }
        // Owner 2026-12-09, QA T9-15: no Ukrainian anywhere.
        for code in ["uk", " UK ", "ua"] {
            assert!(validate_profile(None, None, Some(code)).is_err(), "{code}");
        }
    }
}
