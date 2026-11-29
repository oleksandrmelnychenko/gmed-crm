//! Password policy and history shared by the administrator reset
//! (`POST /users/{id}/reset-password`) and the self-service change
//! (`PUT /me/password`). Both paths must apply exactly the same rules, so the
//! policy check, the recent-history check and the column update live here.

use rand::RngExt;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::password;

/// How many previous hashes (including the current one) a new password is
/// compared against.
pub const PASSWORD_HISTORY_LIMIT: i64 = 5;

const PASSWORD_POLICY_MESSAGE: &str =
    "Password must contain uppercase and lowercase letters, a number, and a symbol";
const PASSWORD_REUSED_MESSAGE: &str = "Password was used recently; choose a new one";

#[derive(Debug)]
pub enum PasswordChangeError {
    /// The new password violates the policy or repeats a recent one. The
    /// message is safe to show to the caller.
    Rejected(&'static str),
    /// No user row was updated.
    NotFound,
    Internal,
}

impl PasswordChangeError {
    pub fn message(&self) -> &'static str {
        match self {
            PasswordChangeError::Rejected(message) => message,
            PasswordChangeError::NotFound => "User not found",
            PasswordChangeError::Internal => "Failed to change password",
        }
    }
}

/// Length of a server-generated one-time password.
pub const ONE_TIME_PASSWORD_LENGTH: usize = 16;

/// Character groups for generated passwords: one character from every group is
/// guaranteed so the result always satisfies [`validate_password_policy`].
/// Ambiguous glyphs (`0/O`, `1/l/I`) are left out because the password is read
/// out or copied by hand once.
const ONE_TIME_PASSWORD_GROUPS: &[&[u8]] = &[
    b"ABCDEFGHJKLMNPQRSTUVWXYZ",
    b"abcdefghijkmnopqrstuvwxyz",
    b"23456789",
    b"!@#$%&*+-_=",
];

/// A strong random password for onboarding or an administrator reset. The
/// caller hands it over out of band and must never log it.
pub fn generate_one_time_password() -> String {
    let mut rng = rand::rng();
    let alphabet: Vec<u8> = ONE_TIME_PASSWORD_GROUPS.concat();
    let mut chars: Vec<u8> = ONE_TIME_PASSWORD_GROUPS
        .iter()
        .map(|group| group[rng.random_range(0..group.len())])
        .collect();
    while chars.len() < ONE_TIME_PASSWORD_LENGTH {
        chars.push(alphabet[rng.random_range(0..alphabet.len())]);
    }
    // Fisher-Yates so the guaranteed characters do not sit at fixed positions.
    for index in (1..chars.len()).rev() {
        let swap_with = rng.random_range(0..=index);
        chars.swap(index, swap_with);
    }
    String::from_utf8(chars).expect("ASCII alphabet")
}

#[derive(Debug, Clone, Copy)]
pub struct PasswordPolicyRules {
    pub min_length: usize,
    pub require_uppercase: bool,
    pub require_number: bool,
}

impl Default for PasswordPolicyRules {
    fn default() -> Self {
        Self {
            min_length: 8,
            require_uppercase: true,
            require_number: true,
        }
    }
}

pub fn validate_password_policy(password: &str) -> Result<(), &'static str> {
    validate_password_policy_with_rules(password, PasswordPolicyRules::default())
}

pub fn validate_password_policy_with_rules(
    password: &str,
    rules: PasswordPolicyRules,
) -> Result<(), &'static str> {
    let min_len = rules.min_length.clamp(8, 128);
    if password.len() > 256 || password.len() < 8 {
        return Err("Password must be 8-256 characters");
    }
    if password.len() < min_len {
        return Err("Password is shorter than the configured minimum length");
    }

    let has_lowercase = password.chars().any(|ch| ch.is_ascii_lowercase());
    let has_uppercase =
        !rules.require_uppercase || password.chars().any(|ch| ch.is_ascii_uppercase());
    let has_digit = !rules.require_number || password.chars().any(|ch| ch.is_ascii_digit());
    let has_symbol = password.chars().any(|ch| !ch.is_ascii_alphanumeric());

    if !(has_lowercase && has_uppercase && has_digit && has_symbol) {
        return Err(PASSWORD_POLICY_MESSAGE);
    }

    Ok(())
}

/// Load effective password policy rules from `system_settings` (falling back
/// to the baseline defaults when settings are absent or unparseable).
pub async fn load_password_policy_rules(conn: &mut PgConnection) -> PasswordPolicyRules {
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT key, value::TEXT
           FROM system_settings
           WHERE key IN ('password_min_length', 'password_require_uppercase', 'password_require_number')"#,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap_or_default();

    let mut rules = PasswordPolicyRules::default();
    for (key, raw) in rows {
        let trimmed = raw.trim().trim_matches('"');
        match key.as_str() {
            "password_min_length" => {
                if let Ok(parsed) = trimmed.parse::<usize>() {
                    rules.min_length = parsed.clamp(8, 128);
                }
            }
            "password_require_uppercase" => {
                if let Ok(parsed) = trimmed.parse::<bool>() {
                    // Never weaken below the mandatory baseline policy: if admin sets true it stays true.
                    rules.require_uppercase = parsed || true;
                }
            }
            "password_require_number" => {
                if let Ok(parsed) = trimmed.parse::<bool>() {
                    rules.require_number = parsed || true;
                }
            }
            _ => {}
        }
    }
    rules
}

/// The current hash plus the most recent history entries, newest first.
async fn recent_password_hashes(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT hash FROM (
               SELECT password_hash AS hash, 2147483647 AS age FROM users WHERE id = $1
               UNION ALL
               SELECT entry.value #>> '{}', entry.ordinality::int
               FROM users u,
                    jsonb_array_elements(COALESCE(u.password_history, '[]'::jsonb))
                        WITH ORDINALITY AS entry(value, ordinality)
               WHERE u.id = $1
               ORDER BY age DESC
               LIMIT $2
           ) recent
           WHERE hash IS NOT NULL"#,
    )
    .bind(user_id)
    .bind(PASSWORD_HISTORY_LIMIT)
    .fetch_all(&mut *conn)
    .await
}

/// Validate `new_password` against the policy and the user's recent history,
/// then store its hash. The previous hash is appended to `password_history`,
/// `password_changed_at` is refreshed and the login lockout counters are reset.
/// `require_change_at_next_login` sets `password_reset_required`: an
/// administrator reset hands over a temporary password that the person must
/// replace at the first login, a self-service change clears the flag. Session
/// revocation and auditing are left to the caller because they differ between
/// the two paths.
///
/// Runs on a connection of the pool outside a transaction; a caller that
/// couples the change with its audit row uses [`replace_password_in_tx`].
pub async fn replace_password(
    db: &PgPool,
    user_id: Uuid,
    new_password: &str,
    require_change_at_next_login: bool,
) -> Result<(), PasswordChangeError> {
    let mut conn = db.acquire().await.map_err(|error| {
        tracing::error!(%error, %user_id, "Failed to acquire a connection for the password change");
        PasswordChangeError::Internal
    })?;
    replace_password_in_tx(
        &mut conn,
        user_id,
        new_password,
        require_change_at_next_login,
    )
    .await
}

/// [`replace_password`] on the caller's connection or transaction: the new
/// hash is stored by `conn` and becomes final with the caller's commit, so a
/// failed audit row or session revocation after it leaves the old password.
pub async fn replace_password_in_tx(
    conn: &mut PgConnection,
    user_id: Uuid,
    new_password: &str,
    require_change_at_next_login: bool,
) -> Result<(), PasswordChangeError> {
    let rules = load_password_policy_rules(conn).await;
    validate_password_policy_with_rules(new_password, rules)
        .map_err(PasswordChangeError::Rejected)?;

    // The history was recorded on every reset but never consulted, so the 90-day
    // expiry could be satisfied by setting the same password again.
    let previous_hashes = recent_password_hashes(conn, user_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, %user_id, "Failed to load password history");
            PasswordChangeError::Internal
        })?;
    for prev_hash in previous_hashes {
        let reused = password::verify_password_async(new_password.to_string(), prev_hash)
            .await
            .unwrap_or(false);
        if reused {
            return Err(PasswordChangeError::Rejected(PASSWORD_REUSED_MESSAGE));
        }
    }

    let hash = password::hash_password_async(new_password.to_string())
        .await
        .map_err(|error| {
            tracing::error!(%error, %user_id, "Failed to hash password");
            PasswordChangeError::Internal
        })?;

    let result = sqlx::query(
        r#"UPDATE users
           SET password_history = COALESCE(password_history, '[]'::jsonb)
                                  || jsonb_build_array(password_hash),
               password_hash = $2,
               password_changed_at = now(),
               password_reset_required = $3,
               failed_login_attempts = 0,
               locked_until = NULL,
               totp_failed_attempts = 0,
               totp_lock_level = 0,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(user_id)
    .bind(hash)
    .bind(require_change_at_next_login)
    .execute(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, %user_id, "Failed to store new password");
        PasswordChangeError::Internal
    })?;

    if result.rows_affected() == 0 {
        return Err(PasswordChangeError::NotFound);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_requires_all_character_classes() {
        assert!(validate_password_policy("Replacement-password-2!").is_ok());
        assert_eq!(
            validate_password_policy("short1!A"),
            Ok(()),
            "eight characters with every class pass"
        );
        assert_eq!(
            validate_password_policy("Ab1!"),
            Err("Password must be 8-256 characters")
        );
        assert_eq!(
            validate_password_policy("alllowercase1!"),
            Err(PASSWORD_POLICY_MESSAGE)
        );
        assert_eq!(
            validate_password_policy("NoSymbol123"),
            Err(PASSWORD_POLICY_MESSAGE)
        );
        assert_eq!(
            validate_password_policy("NoDigits!!"),
            Err(PASSWORD_POLICY_MESSAGE)
        );
    }

    #[test]
    fn generated_one_time_password_satisfies_the_policy() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..50 {
            let password = generate_one_time_password();
            assert_eq!(password.len(), ONE_TIME_PASSWORD_LENGTH);
            assert_eq!(validate_password_policy(&password), Ok(()), "{password}");
            assert!(
                !password.contains(['0', 'O', '1', 'l', 'I']),
                "ambiguous glyphs are excluded: {password}"
            );
            seen.insert(password);
        }
        assert_eq!(seen.len(), 50, "generated passwords must not repeat");
    }
}
