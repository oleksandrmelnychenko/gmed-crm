use std::sync::atomic::{AtomicBool, Ordering};

use sqlx::{Postgres, Row};
use uuid::Uuid;

const PROD_CONSOLE: &str = "https://console.gmed-health.com";
const DEV_CONSOLE: &str = "https://console-dev.gmed-health.com";

static DEV_SKIP_TOTP: AtomicBool = AtomicBool::new(false);

fn is_loopback_origin(origin: &str) -> bool {
    let trimmed = origin.trim().trim_end_matches('/').to_ascii_lowercase();
    trimmed.starts_with("http://localhost")
        || trimmed.starts_with("https://localhost")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("https://127.0.0.1")
        || trimmed.starts_with("http://[::1]")
        || trimmed.starts_with("https://[::1]")
        || trimmed == "capacitor://localhost"
        || trimmed == "ionic://localhost"
}

pub fn dev_skip_totp_allowed(console_url: Option<&str>, cors_origin: &str) -> bool {
    let same = |url: &str, expected: &str| {
        url.trim()
            .trim_end_matches('/')
            .eq_ignore_ascii_case(expected)
    };
    if console_url.is_some_and(|url| same(url, PROD_CONSOLE))
        || cors_origin
            .split(',')
            .any(|origin| same(origin, PROD_CONSOLE))
    {
        return false;
    }
    match console_url {
        Some(url) => same(url, DEV_CONSOLE),
        None => {
            let origins: Vec<&str> = cors_origin
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            !origins.is_empty() && origins.into_iter().all(is_loopback_origin)
        }
    }
}

pub fn set_dev_skip_totp(enabled: bool) {
    DEV_SKIP_TOTP.store(enabled, Ordering::Relaxed);
}

pub fn dev_skip_totp() -> bool {
    DEV_SKIP_TOTP.load(Ordering::Relaxed)
}

pub const MANDATORY_TOTP_ROLES: &[&str] = &["ceo", "it_admin", "patient_manager"];

pub fn role_requires_totp(role: &str, configured_roles: &[String]) -> bool {
    MANDATORY_TOTP_ROLES.contains(&role) || configured_roles.iter().any(|value| value == role)
}

pub fn is_totp_enrolment_allowed_path(path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    matches!(
        path,
        "/me"
            | "/me/totp"
            | "/me/totp/setup"
            | "/me/totp/confirm"
            | "/me/password"
            | "/auth/logout"
            | "/auth/logout-all"
            | "/auth/sessions"
    ) || path.starts_with("/auth/sessions/")
}

fn e2e_support_enabled() -> bool {
    std::env::var("ENABLE_E2E_SUPPORT")
        .ok()
        .as_deref()
        .is_some_and(|value| matches!(value, "1" | "true" | "TRUE" | "yes" | "YES"))
}

fn is_e2e_seeded_email(email: &str) -> bool {
    let email = email.trim().to_ascii_lowercase();
    email.ends_with("@example.com") && email.contains(".e2e-")
}

pub async fn totp_enrolment_pending<'e, E>(
    executor: E,
    user_id: Uuid,
    role: &str,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    if dev_skip_totp() {
        return Ok(false);
    }
    let row = sqlx::query(
        r#"SELECT u.email,
                  EXISTS (
                      SELECT 1 FROM user_totp t
                      WHERE t.user_id = u.id AND t.confirmed_at IS NOT NULL
                  ) AS enrolled,
                  COALESCE(
                      (SELECT s.value FROM system_settings s
                       WHERE s.key = 'mfa_totp_required_roles'),
                      '[]'::jsonb
                  ) AS configured_roles
           FROM users u
           WHERE u.id = $1"#,
    )
    .bind(user_id)
    .fetch_optional(executor)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    if row.try_get::<bool, _>("enrolled").unwrap_or(false) {
        return Ok(false);
    }
    let configured: Vec<String> = row
        .try_get::<serde_json::Value, _>("configured_roles")
        .ok()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    if !role_requires_totp(role, &configured) {
        return Ok(false);
    }
    let email: String = row.try_get("email").unwrap_or_default();
    Ok(!(e2e_support_enabled() && is_e2e_seeded_email(&email)))
}

#[cfg(test)]
mod tests {
    use super::dev_skip_totp_allowed;

    #[test]
    fn the_dev_switch_never_acts_behind_the_prod_console() {
        let dev_cors =
            "https://console-dev.gmed-health.com,https://localhost,capacitor://localhost";
        assert!(dev_skip_totp_allowed(
            Some("https://console-dev.gmed-health.com"),
            dev_cors
        ));
        assert!(dev_skip_totp_allowed(None, "http://localhost:5173"));
        assert!(!dev_skip_totp_allowed(
            Some("https://console.gmed-health.com/"),
            "https://console.gmed-health.com"
        ));
        assert!(!dev_skip_totp_allowed(
            Some("https://console-dev.gmed-health.com"),
            "https://console.gmed-health.com"
        ));
        assert!(!dev_skip_totp_allowed(
            Some("https://example.org"),
            "https://example.org"
        ));
    }

    use super::*;

    #[test]
    fn ceo_it_admin_and_patient_manager_always_need_a_second_factor() {
        for role in ["ceo", "it_admin", "patient_manager"] {
            assert!(role_requires_totp(role, &[]), "{role}");
        }
        for role in ["billing", "sales", "interpreter", "patient"] {
            assert!(!role_requires_totp(role, &[]), "{role}");
        }
        assert!(role_requires_totp("billing", &["billing".to_string()]));
    }

    #[test]
    fn enrolment_only_sessions_reach_the_setup_identity_and_sign_out() {
        for path in [
            "/api/v1/me",
            "/api/v1/me/totp",
            "/api/v1/me/totp/setup",
            "/api/v1/me/totp/confirm",
            "/api/v1/auth/logout",
            "/api/v1/auth/sessions/abc/revoke",
        ] {
            assert!(is_totp_enrolment_allowed_path(path), "{path}");
        }
        for path in [
            "/api/v1/me/totp/disable",
            "/api/v1/patients",
            "/api/v1/users",
            "/api/v1/admin/settings",
            "/api/v1/messages/ws",
            "/api/v1/me/profile",
        ] {
            assert!(!is_totp_enrolment_allowed_path(path), "{path}");
        }
    }

    #[test]
    fn only_bootstrap_accounts_look_like_e2e_accounts() {
        assert!(is_e2e_seeded_email(
            "ceo.e2e-2613072a295e405e8579b7ab8bffad5a@example.com"
        ));
        assert!(!is_e2e_seeded_email("ceo@gmed-health.com"));
        assert!(!is_e2e_seeded_email("ceo.e2e-1@gmed-health.com"));
        assert!(!is_e2e_seeded_email("anna.muster@example.com"));
    }
}
