use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use sqlx::Row;
use std::sync::Arc;
use tokio::sync::RwLock;

pub const PATIENT_PORTAL_DEFAULT_THEME: &str = "patient_portal_default_theme";
pub const GUARDIAN_PORTAL_DEFAULT_THEME: &str = "guardian_portal_default_theme";
pub const LEAD_PORTAL_DEFAULT_THEME: &str = "lead_portal_default_theme";

/// Cached system settings loaded from the `system_settings` table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSettings {
    pub access_token_minutes: i64,
    pub refresh_token_days: i64,
    pub max_sessions_per_user: i64,
    pub session_idle_days: i64,
    pub password_expire_days: i64,
    /// The browser signs out after this many minutes without input (0 = off).
    /// Sent to every signed-in client in `GET /me`.
    pub idle_logout_minutes: i64,
    pub maintenance_mode: bool,
    pub maintenance_message: String,
    pub ip_whitelist_enabled: bool,
}

impl Default for TokenSettings {
    fn default() -> Self {
        Self {
            access_token_minutes: 60,
            refresh_token_days: 30,
            max_sessions_per_user: 10,
            session_idle_days: 7,
            password_expire_days: 90,
            idle_logout_minutes: DEFAULT_IDLE_LOGOUT_MINUTES,
            maintenance_mode: false,
            maintenance_message: String::new(),
            ip_whitelist_enabled: false,
        }
    }
}

/// Thread-safe settings cache.
#[derive(Clone)]
pub struct SettingsCache {
    inner: Arc<RwLock<TokenSettings>>,
}

impl SettingsCache {
    pub fn new(settings: TokenSettings) -> Self {
        Self {
            inner: Arc::new(RwLock::new(settings)),
        }
    }

    pub async fn get(&self) -> TokenSettings {
        self.inner.read().await.clone()
    }

    pub async fn reload(&self, pool: &PgPool) {
        match load_from_db(pool).await {
            Ok(s) => {
                *self.inner.write().await = s;
                tracing::info!("Settings cache reloaded");
            }
            Err(e) => tracing::error!(error = %e, "Failed to reload settings"),
        }
    }
}

async fn get_i64(pool: &PgPool, key: &str, default: i64) -> i64 {
    match sqlx::query(r#"SELECT value::TEXT AS value_text FROM system_settings WHERE key = $1"#)
        .bind(key)
        .fetch_optional(pool)
        .await
    {
        Ok(Some(row)) => row
            .try_get::<String, _>("value_text")
            .ok()
            .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
            .unwrap_or(default),
        _ => default,
    }
}

async fn get_bool(pool: &PgPool, key: &str, default: bool) -> bool {
    match sqlx::query(r#"SELECT value::TEXT AS value_text FROM system_settings WHERE key = $1"#)
        .bind(key)
        .fetch_optional(pool)
        .await
    {
        Ok(Some(row)) => row
            .try_get::<String, _>("value_text")
            .ok()
            .and_then(|value| value.trim().trim_matches('"').parse::<bool>().ok())
            .unwrap_or(default),
        _ => default,
    }
}

async fn get_string(pool: &PgPool, key: &str, default: &str) -> String {
    match sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT value #>> '{}' FROM system_settings WHERE key = $1"#,
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    {
        Ok(Some(Some(value))) => value,
        _ => default.to_string(),
    }
}

pub async fn load_from_db(pool: &PgPool) -> Result<TokenSettings, sqlx::Error> {
    Ok(TokenSettings {
        access_token_minutes: get_i64(pool, "access_token_minutes", 60).await,
        refresh_token_days: get_i64(pool, "refresh_token_days", 30).await,
        max_sessions_per_user: get_i64(pool, "max_sessions_per_user", 10).await,
        session_idle_days: get_i64(pool, "session_idle_days", 7).await,
        password_expire_days: get_i64(pool, "password_expire_days", 90).await,
        idle_logout_minutes: idle_logout_minutes_or_default(
            get_i64(
                pool,
                IDLE_LOGOUT_MINUTES_SETTING,
                DEFAULT_IDLE_LOGOUT_MINUTES,
            )
            .await,
        ),
        maintenance_mode: get_bool(pool, "maintenance_mode", false).await,
        maintenance_message: get_string(pool, "maintenance_message", "").await,
        ip_whitelist_enabled: get_bool(pool, "ip_whitelist_enabled", false).await,
    })
}

/// Minutes without input before the browser signs out (owner 2026-10-26:
/// default 120, 15–720, 0 = off). A business decision: changed by the CEO.
pub const IDLE_LOGOUT_MINUTES_SETTING: &str = "idle_logout_minutes";
pub const DEFAULT_IDLE_LOGOUT_MINUTES: i64 = 120;
pub const IDLE_LOGOUT_MINUTES_RANGE: std::ops::RangeInclusive<i64> = 15..=720;

/// A stored value outside the allowed values (edited in the database) falls
/// back to the default instead of reaching the browser.
fn idle_logout_minutes_or_default(value: i64) -> i64 {
    if value == 0 || IDLE_LOGOUT_MINUTES_RANGE.contains(&value) {
        value
    } else {
        DEFAULT_IDLE_LOGOUT_MINUTES
    }
}

/// Settings owned by the personnel file module.
pub const PERSONNEL_SETTING_PREFIX: &str = "personnel_";

/// Technical settings the IT admin (`admin.settings`) changes: sessions,
/// passwords, lockout, maintenance and technical housekeeping. Every other
/// key is a business or legal decision — the agency profile with the bank
/// account printed on invoices, VAT and tax numbers, retention periods,
/// access periods, document rules, dunning and service lead times — and is
/// changed by the CEO only (QA E-31, 2026-10-11). New keys are CEO-only until
/// they are listed here.
pub const TECHNICAL_SETTING_KEYS: &[&str] = &[
    "access_token_minutes",
    "refresh_token_days",
    "max_sessions_per_user",
    "session_idle_days",
    "password_expire_days",
    "password_min_length",
    "password_require_number",
    "password_require_uppercase",
    "max_failed_login_attempts",
    "lockout_duration_minutes",
    "ip_whitelist_enabled",
    "maintenance_mode",
    "maintenance_message",
    "mfa_totp_required_roles",
    "cleanup_expired_tokens_days",
    "cleanup_audit_http_days",
    crate::document_signatures::closure::STUCK_DAYS_SETTING,
];

/// Whether the IT admin may change `key` (see [`TECHNICAL_SETTING_KEYS`]).
pub fn is_technical_setting(key: &str) -> bool {
    TECHNICAL_SETTING_KEYS.contains(&key)
}

/// Whether `key` exists for the settings page: personnel settings and the
/// blocked countries have their own CEO pages and are not part of it.
pub async fn is_listed_setting(pool: &PgPool, key: &str) -> Result<bool, sqlx::Error> {
    if key.starts_with(PERSONNEL_SETTING_PREFIX)
        || key == crate::sanctions::policy::BLOCKED_COUNTRIES_SETTING
    {
        return Ok(false);
    }
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM system_settings WHERE key = $1)")
        .bind(key)
        .fetch_one(pool)
        .await
}

/// List all settings as key-value pairs (for admin UI). `business_editable`:
/// the caller may change business and legal settings too (the CEO); every
/// row says whether this caller may change it.
pub async fn list_all(
    pool: &PgPool,
    business_editable: bool,
) -> Result<Vec<SettingRow>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT key, value::TEXT AS value_text, description, updated_at
           FROM system_settings
           WHERE key NOT LIKE 'personnel\_%'
           ORDER BY key"#,
    )
    .fetch_all(pool)
    .await?;

    let mut settings = Vec::with_capacity(rows.len());
    for row in rows {
        let key: String = row.try_get("key")?;
        let editable = business_editable || is_technical_setting(&key);
        settings.push(SettingRow {
            key,
            value: row.try_get("value_text")?,
            description: row.try_get("description")?,
            updated_at: row.try_get("updated_at")?,
            editable,
        });
    }
    Ok(settings)
}

/// Update a single setting.
pub async fn update_setting(
    pool: &PgPool,
    key: &str,
    value: &str,
    user_id: uuid::Uuid,
    can_manage_ceo: bool,
    can_manage_portal: bool,
) -> Result<(), UpdateError> {
    // Personnel file settings (deletion switch, TSA) belong to the CEO and are
    // changed through `/personnel/settings`, not the IT admin settings page.
    if key.starts_with(PERSONNEL_SETTING_PREFIX) {
        return Err(UpdateError::NotFound);
    }
    // The blocked countries belong to the CEO (`PUT /sanctions/settings/
    // blocked-countries`), not to the IT admin settings page.
    if key == crate::sanctions::policy::BLOCKED_COUNTRIES_SETTING {
        return Err(UpdateError::NotFound);
    }
    let json_value = match key {
        "agency_name" => validate_string_setting(value, 160, false, "Agency name")?,
        "agency_care_of" => validate_string_setting(value, 160, true, "Agency care-of")?,
        "agency_address" => validate_string_setting(value, 500, true, "Agency address")?,
        "agency_phone" => validate_string_setting(value, 64, true, "Agency phone")?,
        "agency_email" => validate_email_setting(value)?,
        "agency_website" => validate_optional_website_setting(value)?,
        "agency_principal_birth_date" => validate_optional_date_setting(value)?,
        "agency_privacy_email" => validate_email_setting(value)?,
        "agency_sign_place" => {
            validate_string_setting(value, 160, false, "Agency signature place")?
        }
        "agency_data_system_name" => {
            validate_string_setting(value, 160, false, "Agency data system name")?
        }
        "agency_data_controller_statement" => {
            validate_string_setting(value, 1_000, false, "Agency data controller statement")?
        }
        "agency_data_processor_notice" => {
            validate_string_setting(value, 4_000, true, "Agency data processor notice")?
        }
        "agency_bank_holder" => {
            validate_string_setting(value, 160, true, "Agency bank account holder")?
        }
        "agency_bank_name" => validate_string_setting(value, 160, true, "Agency bank name")?,
        "agency_bank_swift" => validate_bic_setting(value)?,
        "agency_bank_iban" => validate_iban_setting(value)?,
        "agency_vat_id" | "agency_tax_number" => {
            validate_tax_registration_setting(pool, key, value).await?
        }
        "agency_country_code" => validate_string_setting(value, 2, false, "Agency country code")?,
        "required_patient_documents" => validate_required_patient_documents_setting(value)?,
        PATIENT_PORTAL_DEFAULT_THEME
        | LEAD_PORTAL_DEFAULT_THEME
        | GUARDIAN_PORTAL_DEFAULT_THEME => portal_theme_snapshot(pool, user_id, value).await?,
        "ip_whitelist_enabled"
        | "password_require_uppercase"
        | "password_require_number"
        | "maintenance_mode"
        | crate::document_signatures::retention::DELETION_ENABLED_SETTING => match value.trim() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => {
                return Err(UpdateError::InvalidValue("Must be true or false".into()));
            }
        },
        "maintenance_message" => validate_string_setting(value, 500, true, "Maintenance message")?,
        "mfa_totp_required_roles" => validate_mfa_totp_required_roles_setting(value)?,
        _ => validate_positive_integer_setting(key, value)?,
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| UpdateError::Db(e.to_string()))?;

    let result = sqlx::query(
        "UPDATE system_settings SET value = $2, updated_by = $3, updated_at = now() WHERE key = $1",
    )
    .bind(key)
    .bind(json_value.clone())
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| UpdateError::Db(e.to_string()))?;

    if result.rows_affected() == 0 {
        return Err(UpdateError::NotFound);
    }

    // When additional roles are made mandatory for TOTP, immediately revoke
    // active sessions of unenrolled users in those roles so the next sign-in
    // enters the enrolment-only flow (AUTH-02).
    if key == "mfa_totp_required_roles"
        && let Some(roles) = json_value.as_array()
    {
        let role_list: Vec<String> = roles
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        if !role_list.is_empty() {
            let unenrolled_users: Vec<uuid::Uuid> = sqlx::query_scalar(
                r#"SELECT u.id
                   FROM users u
                   WHERE u.role = ANY($1::text[])
                     AND u.is_active
                     AND ($2::bool OR u.role <> 'ceo')
                     AND ($3::bool OR u.role <> 'patient')
                     AND NOT EXISTS (
                         SELECT 1 FROM user_totp t
                         WHERE t.user_id = u.id AND t.confirmed_at IS NOT NULL
                     )"#,
            )
            .bind(&role_list)
            .bind(can_manage_ceo)
            .bind(can_manage_portal)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| UpdateError::Db(e.to_string()))?;

            for target_user_id in unenrolled_users {
                crate::auth::tokens::revoke_all_families_in_tx(
                    &mut tx,
                    target_user_id,
                    "mfa_policy_required",
                )
                .await
                .map_err(|e| UpdateError::Db(e.to_string()))?;
            }
        }
    }

    // Audit in the same transaction.
    sqlx::query!(
        "INSERT INTO audit_log (user_id, action, entity_type, entity_id, context)
         VALUES ($1, 'update_setting', 'system_settings', NULL, $2)",
        user_id,
        serde_json::json!({ "key": key, "value": json_value })
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| UpdateError::Db(e.to_string()))?;

    tx.commit()
        .await
        .map_err(|e| UpdateError::Db(e.to_string()))?;

    Ok(())
}

#[derive(Debug, Serialize)]
pub struct SettingRow {
    pub key: String,
    pub value: String,
    pub description: Option<String>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    /// The signed-in administrator may change this setting.
    pub editable: bool,
}

/// Publish just the selected palette. An imported theme stays available to the
/// portal even if the CEO later removes it from their own account.
async fn portal_theme_snapshot(
    pool: &PgPool,
    user_id: uuid::Uuid,
    id: &str,
) -> Result<Value, UpdateError> {
    let themes = match id {
        "gmed-graphite" | "gmed-orange" | "gmed-clay" | "gmed-ink" | "gmed-green" => vec![],
        _ => {
            let theme = sqlx::query_scalar::<_, Value>(
                "SELECT theme FROM users u,
                 LATERAL jsonb_array_elements(u.appearance_preferences->'themes') AS theme
                 WHERE u.id = $1 AND theme->>'id' = $2 LIMIT 1",
            )
            .bind(user_id)
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|error| UpdateError::Db(error.to_string()))?
            .ok_or_else(|| UpdateError::InvalidValue("Unknown theme".into()))?;
            vec![theme]
        }
    };
    Ok(serde_json::json!({ "selectedId": id, "themes": themes }))
}

/// Length of an IBAN per country (ISO 13616 registry, SEPA countries and the
/// usual non-SEPA partners). An unknown country falls back to the generic
/// 15–34 character rule; the checksum is always verified.
const IBAN_LENGTHS: &[(&str, usize)] = &[
    ("AD", 24),
    ("AE", 23),
    ("AT", 20),
    ("BE", 16),
    ("BG", 22),
    ("CH", 21),
    ("CY", 28),
    ("CZ", 24),
    ("DE", 22),
    ("DK", 18),
    ("EE", 20),
    ("ES", 24),
    ("FI", 18),
    ("FR", 27),
    ("GB", 22),
    ("GI", 23),
    ("GR", 27),
    ("HR", 21),
    ("HU", 28),
    ("IE", 22),
    ("IS", 26),
    ("IT", 27),
    ("LI", 21),
    ("LT", 20),
    ("LU", 20),
    ("LV", 21),
    ("MC", 27),
    ("MT", 31),
    ("NL", 18),
    ("NO", 15),
    ("PL", 28),
    ("PT", 25),
    ("RO", 24),
    ("SA", 24),
    ("SE", 24),
    ("SI", 19),
    ("SK", 24),
    ("SM", 27),
    ("TR", 26),
    ("UA", 29),
    ("VA", 22),
];

/// Validates an IBAN (country code, length, ISO 7064 mod 97-10 checksum).
/// Spaces are allowed for readability; the value is stored in the usual
/// printed form: upper case, groups of four.
pub fn normalize_iban(value: &str) -> Result<String, &'static str> {
    let compact: String = value
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    if compact.len() < 15 || compact.len() > 34 {
        return Err("IBAN must have 15 to 34 characters");
    }
    if !compact.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return Err("IBAN may contain only letters and digits");
    }
    let bytes = compact.as_bytes();
    if !bytes[0].is_ascii_uppercase()
        || !bytes[1].is_ascii_uppercase()
        || !bytes[2].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
    {
        return Err("IBAN must start with a country code and two check digits");
    }
    let country = &compact[..2];
    if let Some((_, expected)) = IBAN_LENGTHS.iter().find(|(code, _)| *code == country)
        && compact.len() != *expected
    {
        return Err("IBAN has the wrong length for its country");
    }
    let rearranged = format!("{}{}", &compact[4..], &compact[..4]);
    let mut remainder: u32 = 0;
    for ch in rearranged.chars() {
        let digits = match ch.to_digit(36) {
            Some(value) => value,
            None => return Err("IBAN may contain only letters and digits"),
        };
        remainder = if digits >= 10 {
            (remainder * 100 + digits) % 97
        } else {
            (remainder * 10 + digits) % 97
        };
    }
    if remainder != 1 {
        return Err("IBAN check digits are wrong");
    }
    let grouped = compact
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(grouped)
}

/// The BIC has neither 8 nor 11 characters.
pub const BIC_LENGTH_ERROR: &str =
    "BIC must have 8 or 11 characters: bank code, country, location and optional branch";
/// Characters 1–4 (bank code) are not all letters.
pub const BIC_BANK_CODE_ERROR: &str = "BIC bank code (characters 1-4) must be letters";
/// Characters 5–6 (country) are not letters.
pub const BIC_COUNTRY_ERROR: &str = "BIC country code (characters 5-6) must be letters";
/// Location or branch hold other characters than letters and digits.
pub const BIC_LOCATION_ERROR: &str =
    "BIC location and branch (characters 7-11) may contain only letters and digits";

/// Validates a BIC (ISO 9362): 4 letters bank code, 2 letters country,
/// 2 letters or digits location, optionally 3 letters or digits branch.
/// Each failure has its own message, so the form names the wrong part
/// instead of always blaming the length (QA R3-04).
pub fn normalize_bic(value: &str) -> Result<String, &'static str> {
    let compact: String = value
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    let chars: Vec<char> = compact.chars().collect();
    if !(chars.len() == 8 || chars.len() == 11) {
        return Err(BIC_LENGTH_ERROR);
    }
    if !chars[..4].iter().all(char::is_ascii_uppercase) {
        return Err(BIC_BANK_CODE_ERROR);
    }
    if !chars[4..6].iter().all(char::is_ascii_uppercase) {
        return Err(BIC_COUNTRY_ERROR);
    }
    if !chars[6..].iter().all(char::is_ascii_alphanumeric) {
        return Err(BIC_LOCATION_ERROR);
    }
    Ok(compact)
}

/// The USt-IdNr. is not a country prefix of an EU member state followed by
/// that state's number.
pub const VAT_ID_FORMAT_ERROR: &str =
    "VAT ID must be an EU country code followed by its number, for example DE123456789";
/// A German USt-IdNr. is `DE` and nine digits.
pub const VAT_ID_GERMAN_ERROR: &str = "VAT ID of Germany must be DE followed by 9 digits";
/// The Steuernummer has none of the German forms.
pub const TAX_NUMBER_FORMAT_ERROR: &str = "Tax number must be a German Steuernummer: 10 or 11 digits as the tax office writes it (for example 143/123/12345) or the 13 digits of the federal form";

/// Country prefixes of the EU VAT identification numbers (VIES): the member
/// states — Greece as `EL` — and Northern Ireland as `XI`.
const VAT_ID_COUNTRIES: &[&str] = &[
    "AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "EL", "ES", "FI", "FR", "HR", "HU", "IE", "IT",
    "LT", "LU", "LV", "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK", "XI",
];

/// Validates a USt-IdNr.: the country prefix of an EU member state and its
/// number — for Germany exactly nine digits, for the other states 2 to 12
/// letters and digits with at least one digit (the widest national pattern).
/// Spaces, dots and dashes are allowed for readability; the value is stored
/// compact and upper case, as invoices and the e-invoice print it. The check
/// digit is not verified.
pub fn normalize_vat_id(value: &str) -> Result<String, &'static str> {
    let compact: String = value
        .chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, '.' | '-'))
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    if !compact.is_ascii() || compact.len() < 4 {
        return Err(VAT_ID_FORMAT_ERROR);
    }
    let (country, number) = compact.split_at(2);
    if !VAT_ID_COUNTRIES.contains(&country) {
        return Err(VAT_ID_FORMAT_ERROR);
    }
    if country == "DE" {
        if number.len() != 9 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(VAT_ID_GERMAN_ERROR);
        }
        return Ok(compact);
    }
    if number.len() > 12
        || !number.bytes().all(|byte| byte.is_ascii_alphanumeric())
        || !number.bytes().any(|byte| byte.is_ascii_digit())
    {
        return Err(VAT_ID_FORMAT_ERROR);
    }
    Ok(compact)
}

/// Validates a German Steuernummer: digits, grouped with slashes or spaces as
/// the tax office writes it — 10 or 11 digits in the forms of the federal
/// states (`143/123/12345`, `21/815/08150`, `93815/08152`) or the 13 digits of
/// the federal form (`9143012312345`). Stored as entered, with single spaces.
pub fn normalize_tax_number(value: &str) -> Result<String, &'static str> {
    let cleaned = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let digits = cleaned.chars().filter(char::is_ascii_digit).count();
    let well_formed = cleaned
        .chars()
        .all(|ch| ch.is_ascii_digit() || ch == '/' || ch == ' ')
        && cleaned.starts_with(|ch: char| ch.is_ascii_digit())
        && cleaned.ends_with(|ch: char| ch.is_ascii_digit())
        && !cleaned.contains("//");
    if !well_formed || !matches!(digits, 10 | 11 | 13) {
        return Err(TAX_NUMBER_FORMAT_ERROR);
    }
    Ok(cleaned)
}

/// GMED's own USt-IdNr. or Steuernummer, printed on every invoice and written
/// into the e-invoice (§ 14 Abs. 4 Nr. 2 UStG): empty, or in its format (QA
/// 2026-11-10, D-06 and E F-3 — any text was stored and unlocked invoicing).
/// Only a change is validated: the value already stored may be saved again as
/// it is, so an older entry does not block the settings form.
async fn validate_tax_registration_setting(
    pool: &PgPool,
    key: &str,
    value: &str,
) -> Result<Value, UpdateError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(Value::String(String::new()));
    }
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT value #>> '{}' FROM system_settings WHERE key = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(|error| UpdateError::Db(error.to_string()))?
    .flatten();
    if stored.as_deref().map(str::trim) == Some(trimmed) {
        return Ok(Value::String(trimmed.to_string()));
    }
    let normalized = if key == "agency_vat_id" {
        normalize_vat_id(trimmed)
    } else {
        normalize_tax_number(trimmed)
    };
    normalized
        .map(Value::String)
        .map_err(|message| UpdateError::InvalidValue(message.into()))
}

fn validate_iban_setting(value: &str) -> Result<Value, UpdateError> {
    if value.trim().is_empty() {
        return Ok(Value::String(String::new()));
    }
    normalize_iban(value)
        .map(Value::String)
        .map_err(|message| UpdateError::InvalidValue(message.into()))
}

fn validate_bic_setting(value: &str) -> Result<Value, UpdateError> {
    if value.trim().is_empty() {
        return Ok(Value::String(String::new()));
    }
    normalize_bic(value)
        .map(Value::String)
        .map_err(|message| UpdateError::InvalidValue(message.into()))
}

#[derive(Debug)]
pub enum UpdateError {
    InvalidValue(String),
    NotFound,
    Db(String),
}

fn validate_positive_integer_setting(key: &str, value: &str) -> Result<Value, UpdateError> {
    let parsed: i64 = value
        .trim()
        .parse()
        .map_err(|_| UpdateError::InvalidValue("Must be a positive integer".into()))?;

    if key == "password_expire_days" && parsed == 0 {
        return Ok(Value::from(0));
    }
    if key == IDLE_LOGOUT_MINUTES_SETTING {
        if parsed != 0 && !IDLE_LOGOUT_MINUTES_RANGE.contains(&parsed) {
            return Err(UpdateError::InvalidValue(
                "The idle sign-out must be between 15 and 720 minutes, or 0 to switch it off"
                    .into(),
            ));
        }
        return Ok(Value::from(parsed));
    }
    // 0 sends the first automatic reminder the day after the due date.
    if key == "auto_dunning_grace_days" {
        if !(0..=90).contains(&parsed) {
            return Err(UpdateError::InvalidValue(
                "The dunning grace period must be between 0 and 90 days".into(),
            ));
        }
        return Ok(Value::from(parsed));
    }
    if parsed < 1 {
        return Err(UpdateError::InvalidValue("Value must be at least 1".into()));
    }

    match key {
        "access_token_minutes" if parsed > 1440 => {
            return Err(UpdateError::InvalidValue(
                "Access token cannot exceed 24 hours (1440 min)".into(),
            ));
        }
        "refresh_token_days" if parsed > 365 => {
            return Err(UpdateError::InvalidValue(
                "Refresh token cannot exceed 365 days".into(),
            ));
        }
        "max_sessions_per_user" if parsed > 100 => {
            return Err(UpdateError::InvalidValue(
                "Max sessions cannot exceed 100".into(),
            ));
        }
        "session_idle_days" if parsed > 365 => {
            return Err(UpdateError::InvalidValue(
                "Session idle timeout cannot exceed 365 days".into(),
            ));
        }
        "password_expire_days" if parsed > 3650 => {
            return Err(UpdateError::InvalidValue(
                "Password expiration cannot exceed 3650 days".into(),
            ));
        }
        "password_min_length" if !(8..=128).contains(&parsed) => {
            return Err(UpdateError::InvalidValue(
                "Password minimum length must be between 8 and 128 characters".into(),
            ));
        }
        "concierge_reminder_lead_hours" | "concierge_prep_lead_hours" if parsed > 336 => {
            return Err(UpdateError::InvalidValue(
                "Concierge lead time cannot exceed 336 hours (14 days)".into(),
            ));
        }
        crate::document_signatures::retention::DELETION_DAYS_SETTING
            if parsed > crate::document_signatures::retention::MAX_DELETION_DAYS =>
        {
            return Err(UpdateError::InvalidValue(
                "Signature requests are deleted at the provider at most 365 days after archiving"
                    .into(),
            ));
        }
        crate::document_signatures::closure::STUCK_DAYS_SETTING
            if parsed > crate::document_signatures::closure::MAX_STUCK_DAYS =>
        {
            return Err(UpdateError::InvalidValue(
                "Signature requests can stay untrackable for at most 90 days".into(),
            ));
        }
        crate::services::interpreter_booking_links::ACCESS_DAYS_SETTING
            if parsed > crate::services::interpreter_booking_links::MAX_ACCESS_DAYS =>
        {
            return Err(UpdateError::InvalidValue(
                "Interpreter patient access cannot exceed 365 days after the last booking".into(),
            ));
        }
        _ => {}
    }

    Ok(Value::from(parsed))
}

fn validate_string_setting(
    value: &str,
    max_len: usize,
    allow_empty: bool,
    field_name: &str,
) -> Result<Value, UpdateError> {
    let trimmed = value.trim();

    if trimmed.is_empty() && !allow_empty {
        return Err(UpdateError::InvalidValue(format!(
            "{field_name} cannot be empty"
        )));
    }

    if trimmed.len() > max_len {
        return Err(UpdateError::InvalidValue(format!(
            "{field_name} cannot exceed {max_len} characters"
        )));
    }

    Ok(Value::String(trimmed.to_string()))
}

fn validate_email_setting(value: &str) -> Result<Value, UpdateError> {
    let trimmed = value.trim();

    if trimmed.is_empty() {
        return Ok(Value::String(String::new()));
    }

    if !crate::email_address::is_valid_email(trimmed) {
        return Err(UpdateError::InvalidValue("Agency email is invalid".into()));
    }

    Ok(Value::String(trimmed.to_string()))
}

fn validate_optional_website_setting(value: &str) -> Result<Value, UpdateError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(Value::String(String::new()));
    }
    if trimmed.chars().count() > 300 || trimmed.chars().any(char::is_whitespace) {
        return Err(UpdateError::InvalidValue(
            "Agency website must be a valid URL up to 300 characters".into(),
        ));
    }
    if trimmed.contains("://")
        && !trimmed.starts_with("http://")
        && !trimmed.starts_with("https://")
    {
        return Err(UpdateError::InvalidValue(
            "Agency website must be a valid HTTP(S) URL".into(),
        ));
    }

    let candidate = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let uri = candidate.parse::<http::Uri>().map_err(|_| {
        UpdateError::InvalidValue("Agency website must be a valid HTTP(S) URL".into())
    })?;
    let scheme_is_supported = matches!(uri.scheme_str(), Some("http" | "https"));
    let host_is_present = uri
        .authority()
        .map(|authority| !authority.host().trim().is_empty())
        .unwrap_or(false);
    if !scheme_is_supported || !host_is_present {
        return Err(UpdateError::InvalidValue(
            "Agency website must be a valid HTTP(S) URL".into(),
        ));
    }

    Ok(Value::String(trimmed.to_string()))
}

fn validate_optional_date_setting(value: &str) -> Result<Value, UpdateError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(Value::String(String::new()));
    }
    chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| UpdateError::InvalidValue("Date must use YYYY-MM-DD".into()))?;
    Ok(Value::String(trimmed.to_string()))
}

fn validate_mfa_totp_required_roles_setting(value: &str) -> Result<Value, UpdateError> {
    let parsed: Value = serde_json::from_str(value.trim()).map_err(|_| {
        UpdateError::InvalidValue(
            "mfa_totp_required_roles must be a JSON array of role names".into(),
        )
    })?;
    let items = parsed.as_array().ok_or_else(|| {
        UpdateError::InvalidValue("mfa_totp_required_roles must be a JSON array".into())
    })?;
    let mut roles = Vec::with_capacity(items.len());
    for item in items {
        let Some(raw) = item.as_str() else {
            return Err(UpdateError::InvalidValue(
                "Each entry in mfa_totp_required_roles must be a role string".into(),
            ));
        };
        let role = gmed_domain::role::Role::parse(raw).ok_or_else(|| {
            UpdateError::InvalidValue(format!("Unknown role '{raw}' in mfa_totp_required_roles"))
        })?;
        if role == gmed_domain::role::Role::Patient {
            return Err(UpdateError::InvalidValue(
                "Portal role 'patient' cannot be added to mfa_totp_required_roles".into(),
            ));
        }
        let canonical = role.as_str().to_string();
        if !roles.contains(&canonical) {
            roles.push(canonical);
        }
    }
    for mandatory in crate::auth::mfa_policy::MANDATORY_TOTP_ROLES {
        if !roles.iter().any(|r| r == mandatory) {
            return Err(UpdateError::InvalidValue(format!(
                "Mandatory TOTP role '{mandatory}' cannot be removed"
            )));
        }
    }
    Ok(Value::Array(roles.into_iter().map(Value::String).collect()))
}

fn validate_required_patient_documents_setting(value: &str) -> Result<Value, UpdateError> {
    let parsed: Value = serde_json::from_str(value.trim()).map_err(|_| {
        UpdateError::InvalidValue("Required patient documents must be a valid JSON array".into())
    })?;

    let items = parsed.as_array().ok_or_else(|| {
        UpdateError::InvalidValue("Required patient documents must be a JSON array".into())
    })?;

    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        let object = item.as_object().ok_or_else(|| {
            UpdateError::InvalidValue(
                "Each required patient document rule must be a JSON object".into(),
            )
        })?;

        let raw_key = object
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                UpdateError::InvalidValue(
                    "Each required patient document rule must include a key".into(),
                )
            })?;
        let key = raw_key.to_lowercase().replace([' ', '-'], "_");
        if key.len() > 80
            || !key
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        {
            return Err(UpdateError::InvalidValue(
                "Required patient document keys must use letters, digits, spaces or hyphens".into(),
            ));
        }

        let label = object
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                UpdateError::InvalidValue(
                    "Each required patient document rule must include a label".into(),
                )
            })?;
        if label.len() > 120 {
            return Err(UpdateError::InvalidValue(
                "Required patient document labels cannot exceed 120 characters".into(),
            ));
        }

        let normalize_matchers = |field_name: &str| -> Result<Vec<String>, UpdateError> {
            let Some(value) = object.get(field_name) else {
                return Ok(Vec::new());
            };
            let items = value.as_array().ok_or_else(|| {
                UpdateError::InvalidValue(format!(
                    "Required patient document field '{field_name}' must be an array"
                ))
            })?;

            let mut normalized_items = Vec::new();
            for item in items {
                let entry = item
                        .as_str()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| {
                            UpdateError::InvalidValue(format!(
                                "Required patient document field '{field_name}' must contain only strings"
                            ))
                        })?;
                let normalized_entry = entry.to_lowercase().replace([' ', '-'], "_");
                if !normalized_items.contains(&normalized_entry) {
                    normalized_items.push(normalized_entry);
                }
            }
            Ok(normalized_items)
        };

        let art = normalize_matchers("art")?;
        let category = normalize_matchers("category")?;
        if art.is_empty() && category.is_empty() {
            return Err(UpdateError::InvalidValue(
                "Each required patient document rule must define at least one art or category matcher"
                    .into(),
            ));
        }
        // `signed`: only a signed document fulfils the rule (the consent form).
        let signed = match object.get("signed") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                return Err(UpdateError::InvalidValue(
                    "Required patient document field 'signed' must be true or false".into(),
                ));
            }
        };

        let mut rule = serde_json::json!({
            "key": key,
            "label": label,
            "art": art,
            "category": category,
        });
        if signed {
            rule["signed"] = Value::Bool(true);
        }
        normalized.push(rule);
    }

    Ok(Value::Array(normalized))
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_IDLE_LOGOUT_MINUTES, UpdateError, idle_logout_minutes_or_default,
        is_technical_setting, normalize_bic, normalize_iban, validate_optional_website_setting,
        validate_positive_integer_setting, validate_required_patient_documents_setting,
    };
    use serde_json::{Value, json};

    /// The consent form asks for a signed document (QA 2026-10-11 B-06); the
    /// flag survives an administrator's save and must be a boolean.
    #[test]
    fn required_patient_documents_keep_the_signed_flag() {
        let saved = validate_required_patient_documents_setting(
            r#"[
              {"key":"passport","label":"Reisepass","art":["Passport-Scan"],"category":["personal_passport"]},
              {"key":"consent_form","label":"Einverständniserklärung","art":["privacy_consents"],"signed":true}
            ]"#,
        )
        .unwrap();
        assert_eq!(
            saved,
            json!([
                {"key":"passport","label":"Reisepass","art":["passport_scan"],"category":["personal_passport"]},
                {"key":"consent_form","label":"Einverständniserklärung","art":["privacy_consents"],"category":[],"signed":true}
            ])
        );
        assert!(matches!(
            validate_required_patient_documents_setting(
                r#"[{"key":"consent_form","label":"Consent","art":["consent"],"signed":"yes"}]"#
            ),
            Err(UpdateError::InvalidValue(_))
        ));
    }

    #[test]
    fn iban_needs_a_valid_country_length_and_checksum() {
        assert_eq!(
            normalize_iban("de89370400440532013000").unwrap(),
            "DE89 3704 0044 0532 0130 00"
        );
        assert_eq!(
            normalize_iban("DE02 1203 0000 0000 2020 51").unwrap(),
            "DE02 1203 0000 0000 2020 51"
        );
        assert_eq!(
            normalize_iban("AT61 1904 3002 3457 3201").unwrap(),
            "AT61 1904 3002 3457 3201"
        );
        for invalid in [
            "DE00 0000 0000 0000 0000 00",
            "DE89 3704 0044 0532 0130 01",
            "DE89 3704 0044 0532 0130",
            "8937 0400 4405 3201 3000",
            "DE89-3704-0044-0532-0130-00",
        ] {
            assert!(normalize_iban(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn bic_has_eight_or_eleven_characters_in_the_iso_layout() {
        assert_eq!(normalize_bic("cobadeffxxx").unwrap(), "COBADEFFXXX");
        assert_eq!(normalize_bic("MARK DE F1 100").unwrap(), "MARKDEF1100");
        assert_eq!(normalize_bic("BYLADEM1").unwrap(), "BYLADEM1");
        for invalid in [
            "MUSTERBIC",
            "COBA1EFF",
            "COBADEF",
            "COBADEFFXX",
            "COBADE-FXXX",
        ] {
            assert!(normalize_bic(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn bic_errors_name_the_wrong_part() {
        assert_eq!(normalize_bic("MUSTERBIC"), Err(super::BIC_LENGTH_ERROR));
        assert_eq!(normalize_bic("COBADEFF1"), Err(super::BIC_LENGTH_ERROR));
        assert_eq!(normalize_bic("COBADÉFFXXX"), Err(super::BIC_COUNTRY_ERROR));
        assert_eq!(
            normalize_bic("C0BADEFFXXX"),
            Err(super::BIC_BANK_CODE_ERROR)
        );
        // QA R3-04: eleven characters, but a digit in the country part.
        assert_eq!(normalize_bic("COBA1EFFXXX"), Err(super::BIC_COUNTRY_ERROR));
        assert_eq!(normalize_bic("COBADE-FXXX"), Err(super::BIC_LOCATION_ERROR));
    }

    /// QA 2026-11-10 (D-06, E F-3): "XX12" was stored as the agency's
    /// USt-IdNr. and unlocked invoicing.
    #[test]
    fn vat_id_is_an_eu_country_prefix_with_its_number() {
        assert_eq!(
            super::normalize_vat_id("DE999999999").unwrap(),
            "DE999999999"
        );
        assert_eq!(
            super::normalize_vat_id(" de 123.456.789 ").unwrap(),
            "DE123456789"
        );
        assert_eq!(
            super::normalize_vat_id("ATU12345678").unwrap(),
            "ATU12345678"
        );
        assert_eq!(
            super::normalize_vat_id("NL 123456789B01").unwrap(),
            "NL123456789B01"
        );
        assert_eq!(
            super::normalize_vat_id("EL123456789").unwrap(),
            "EL123456789"
        );
        for (invalid, error) in [
            ("XX12", super::VAT_ID_FORMAT_ERROR),
            ("abc", super::VAT_ID_FORMAT_ERROR),
            ("123456789", super::VAT_ID_FORMAT_ERROR),
            ("DE", super::VAT_ID_FORMAT_ERROR),
            ("DE12345678", super::VAT_ID_GERMAN_ERROR),
            ("DE1234567890", super::VAT_ID_GERMAN_ERROR),
            ("DE12345678A", super::VAT_ID_GERMAN_ERROR),
            ("ATUABCDEFGH", super::VAT_ID_FORMAT_ERROR),
            ("FR1234567890123", super::VAT_ID_FORMAT_ERROR),
            ("DÉ123456789", super::VAT_ID_FORMAT_ERROR),
            ("GR123456789", super::VAT_ID_FORMAT_ERROR),
        ] {
            assert_eq!(super::normalize_vat_id(invalid), Err(error), "{invalid}");
        }
    }

    #[test]
    fn tax_number_has_a_german_form() {
        for valid in [
            "143/999/00001",
            "143/123/12345",
            "21/815/08150",
            "133/8150/8159",
            "93815/08152",
            "013 815 08153",
            "9143012312345",
        ] {
            assert_eq!(
                super::normalize_tax_number(valid).unwrap(),
                valid,
                "{valid}"
            );
        }
        assert_eq!(
            super::normalize_tax_number("  143 / 999 /  00001 ").unwrap(),
            "143 / 999 / 00001"
        );
        for invalid in [
            "abc",
            "XX12",
            "123",
            "143/999/000",
            "143/999/000012",
            "143-999-00001",
            "/143/999/00001",
            "143//999/00001",
            "DE999999999",
        ] {
            assert_eq!(
                super::normalize_tax_number(invalid),
                Err(super::TAX_NUMBER_FORMAT_ERROR),
                "{invalid}"
            );
        }
    }

    #[test]
    fn only_technical_settings_are_left_to_the_it_admin() {
        for key in [
            "access_token_minutes",
            "max_failed_login_attempts",
            "lockout_duration_minutes",
            "signature_stuck_request_days",
        ] {
            assert!(is_technical_setting(key), "{key}");
        }
        for key in [
            "agency_bank_iban",
            "agency_bank_swift",
            "agency_vat_id",
            "agency_tax_number",
            "agency_name",
            "clinical_case_retention_years",
            "patient_file_retention_days",
            "unqualified_lead_retention_days",
            "interpreter_booking_access_days",
            "required_patient_documents",
            "auto_dunning_grace_days",
            "signature_provider_deletion_days",
            "cleanup_audit_log_days",
            "idle_logout_minutes",
            "some_future_setting",
        ] {
            assert!(!is_technical_setting(key), "{key}");
        }
    }

    #[test]
    fn agency_website_accepts_optional_http_urls_and_rejects_invalid_values() {
        assert_eq!(
            validate_optional_website_setting("").unwrap(),
            Value::String(String::new())
        );
        assert_eq!(
            validate_optional_website_setting("gmed-health.com").unwrap(),
            Value::String("gmed-health.com".to_string())
        );
        assert_eq!(
            validate_optional_website_setting("https://gmed-health.com/kontakt").unwrap(),
            Value::String("https://gmed-health.com/kontakt".to_string())
        );

        let overlong_url = format!("https://{}.com", "a".repeat(300));
        for invalid in [
            "ftp://gmed-health.com",
            "https://gmed health.com",
            overlong_url.as_str(),
        ] {
            assert!(matches!(
                validate_optional_website_setting(invalid),
                Err(UpdateError::InvalidValue(_))
            ));
        }
    }

    #[test]
    fn password_expiration_accepts_documented_zero_and_rejects_out_of_range_values() {
        assert_eq!(
            validate_positive_integer_setting("password_expire_days", "0").unwrap(),
            Value::from(0)
        );
        assert!(matches!(
            validate_positive_integer_setting("password_expire_days", "3651"),
            Err(UpdateError::InvalidValue(_))
        ));
        assert!(matches!(
            validate_positive_integer_setting("refresh_token_days", "0"),
            Err(UpdateError::InvalidValue(_))
        ));
    }

    #[test]
    fn interpreter_booking_access_days_stay_between_one_day_and_a_year() {
        let key = crate::services::interpreter_booking_links::ACCESS_DAYS_SETTING;
        assert_eq!(
            validate_positive_integer_setting(key, "14").unwrap(),
            Value::from(14)
        );
        assert_eq!(
            validate_positive_integer_setting(key, "365").unwrap(),
            Value::from(365)
        );
        for invalid in ["0", "366", "two weeks"] {
            assert!(matches!(
                validate_positive_integer_setting(key, invalid),
                Err(UpdateError::InvalidValue(_))
            ));
        }
    }

    #[test]
    fn dunning_grace_days_allow_zero_up_to_ninety() {
        for (raw, value) in [("0", 0), ("7", 7), ("90", 90)] {
            assert_eq!(
                validate_positive_integer_setting("auto_dunning_grace_days", raw).unwrap(),
                Value::from(value)
            );
        }
        for invalid in ["-1", "91", "a week"] {
            assert!(matches!(
                validate_positive_integer_setting("auto_dunning_grace_days", invalid),
                Err(UpdateError::InvalidValue(_))
            ));
        }
    }

    /// Owner 2026-10-26: 15 to 720 minutes, 0 switches the idle sign-out off.
    #[test]
    fn idle_logout_minutes_allow_zero_or_fifteen_to_seven_hundred_twenty() {
        for (raw, value) in [("0", 0), ("15", 15), ("120", 120), ("720", 720)] {
            assert_eq!(
                validate_positive_integer_setting("idle_logout_minutes", raw).unwrap(),
                Value::from(value)
            );
        }
        for invalid in ["-1", "1", "14", "721", "two hours"] {
            assert!(matches!(
                validate_positive_integer_setting("idle_logout_minutes", invalid),
                Err(UpdateError::InvalidValue(_))
            ));
        }
    }

    #[test]
    fn an_idle_logout_value_edited_out_of_range_falls_back_to_the_default() {
        assert_eq!(idle_logout_minutes_or_default(0), 0);
        assert_eq!(idle_logout_minutes_or_default(45), 45);
        for stored in [-5, 3, 721] {
            assert_eq!(
                idle_logout_minutes_or_default(stored),
                DEFAULT_IDLE_LOGOUT_MINUTES
            );
        }
    }

    #[test]
    fn mfa_totp_required_roles_rejects_portal_patient_role() {
        assert!(matches!(
            super::validate_mfa_totp_required_roles_setting(
                r#"["ceo", "it_admin", "patient_manager", "patient"]"#
            ),
            Err(UpdateError::InvalidValue(_))
        ));
        assert!(
            super::validate_mfa_totp_required_roles_setting(
                r#"["ceo", "it_admin", "patient_manager", "billing"]"#
            )
            .is_ok()
        );
    }
}
