use std::net::SocketAddr;

use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};

use crate::crypto::{Domain, KeyRegistry, derive_hkdf_sha256};

/// SHA-256 hex digest of the committed `.env.dev` `JWT_SECRET`.
/// Refused on hosted/production deployments.
const COMMITTED_DEV_JWT_SECRET_SHA256: &str =
    "9821108a10352ce1f9e89a8dcc43771befa7aee373641e6c5f3265a8ed4046c5";

const PRODUCTION_CONSOLE_URL: &str = "https://console.gmed-health.com";

pub struct Config {
    pub database_url: String,
    pub listen_addr: SocketAddr,
    pub jwt_secret: SecretString,
    /// Comma-separated exact web/native origins allowed to call the API.
    pub cors_origin: String,
    pub message_key_registry: KeyRegistry,
    /// Salt used to pseudonymise peer IPs and login throttle subjects.
    /// Production deployments must set a dedicated `AUDIT_IP_SALT` (>= 32 chars).
    /// Non-production environments derive a separate domain-scoped fallback via
    /// HKDF-SHA256 rather than reusing the raw `JWT_SECRET`.
    pub audit_ip_salt: SecretString,
    /// Address the Prometheus `/metrics` endpoint binds to. Defaults to
    /// `0.0.0.0:9091`. Set to an empty string to disable the metrics
    /// listener entirely (useful in unit tests; PROD always runs it).
    pub metrics_listen: Option<SocketAddr>,
    /// Permanent automated G-BA AIS download URL issued after accepting the
    /// official terms. It may contain an access token, so it is never used as
    /// public provenance or returned by an API.
    pub gba_ais_download_url: Option<SecretString>,
    /// Optional external AI used only to draft a privacy-minimised medication
    /// evidence summary. External calls are possible only when both explicit
    /// gates and a bounded environment governance-review identifier are present.
    pub medication_ai: MedicationAiConfig,
    /// Optional offline machine-translation drafts for the document
    /// translation workspace, served by the internal translation service.
    pub machine_translation: MachineTranslationConfig,
    /// Outgoing e-mail through a Resend-compatible API (eusend, hosted in
    /// Germany). Without an API key no e-mail is sent.
    pub mail: MailConfig,
    /// Explicit DEV-only test onboarding; never grants legal signature effects.
    pub dev_demo_onboarding: bool,
    /// DEV only (`GMED_DEV_SKIP_TOTP`): sign-in without a second factor;
    /// refused behind the PROD console (`auth::mfa_policy::dev_skip_totp_allowed`).
    pub dev_skip_totp: bool,
    /// Video calls through the self-hosted LiveKit server; `None` (all three
    /// `GMED_LIVEKIT_*` values unset or blank) keeps the feature off.
    pub video: Option<VideoConfig>,
}

/// LiveKit server of the video calls. `Debug` shows the secret redacted.
#[derive(Clone, Debug)]
pub struct VideoConfig {
    /// Base URL of the LiveKit server for the room API, e.g.
    /// `http://livekit:7880`, without a trailing slash.
    pub livekit_url: String,
    pub api_key: String,
    pub api_secret: SecretString,
}

const VIDEO_CONFIG_INCOMPLETE: &str = "GMED_LIVEKIT_URL, GMED_LIVEKIT_API_KEY and GMED_LIVEKIT_API_SECRET must be set together or all left empty";
const LIVEKIT_MIN_SECRET_CHARS: usize = 32;

/// All three LiveKit values or none: a blank value counts as not set. The
/// error names the variables, never a value.
pub fn video_config_from(
    url: Option<String>,
    key: Option<String>,
    secret: Option<String>,
) -> Result<Option<VideoConfig>, &'static str> {
    let present = |value: Option<String>| {
        value
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    match (present(url), present(key), present(secret)) {
        (None, None, None) => Ok(None),
        (Some(url), Some(api_key), Some(secret)) => {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("GMED_LIVEKIT_URL must be an http(s):// URL");
            }
            if secret.chars().count() < LIVEKIT_MIN_SECRET_CHARS {
                return Err("GMED_LIVEKIT_API_SECRET must be at least 32 characters");
            }
            Ok(Some(VideoConfig {
                livekit_url: url.trim_end_matches('/').to_string(),
                api_key,
                api_secret: SecretString::from(secret),
            }))
        }
        _ => Err(VIDEO_CONFIG_INCOMPLETE),
    }
}

/// Base URL of the e-mail API: eusend (API in Nuremberg, mail servers in
/// Falkenstein, data in Frankfurt). Requests go to `{base}/emails` and
/// `{base}/emails/{id}`.
pub const MAIL_DEFAULT_API_URL: &str = "https://api.eusend.dev";

#[derive(Clone, Default)]
pub struct MailConfig {
    /// `eu_live_…` key from the eusend dashboard.
    pub api_key: Option<SecretString>,
    /// API base URL; [`MAIL_DEFAULT_API_URL`] unless overridden (tests only).
    pub api_url: Option<String>,
    /// Sender on a domain verified at the provider, e.g. `zugang@gmed-health.com`.
    pub from: Option<String>,
    pub reply_to: Option<String>,
    /// Origin of the staff/patient console the e-mails link to, e.g.
    /// `https://console.gmed-health.com`.
    pub console_url: Option<String>,
}

fn env_text(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// The console origin for links in e-mails: `GMED_CONSOLE_URL`, otherwise the
/// first `https://` entry of `CORS_ORIGIN` (the console itself).
fn console_url_from(explicit: Option<String>, cors_origin: &str) -> Option<String> {
    explicit
        .or_else(|| {
            cors_origin
                .split(',')
                .map(str::trim)
                .find(|origin| origin.starts_with("https://"))
                .map(str::to_string)
        })
        .map(|url| url.trim_end_matches('/').to_string())
}

#[derive(Clone, Default)]
pub struct MachineTranslationConfig {
    /// Base URL of the internal service, e.g. `http://machine-translation:8092`.
    pub service_url: Option<String>,
}

#[derive(Clone, Default)]
pub struct MedicationAiConfig {
    pub enabled: bool,
    pub explicitly_configured: bool,
    pub patient_data_transfer_approved: bool,
    /// Opaque identifier of the environment-specific governance approval.
    /// Kept server-side and intentionally excluded from capability payloads.
    pub governance_review_id: Option<String>,
    pub openai_api_key: Option<SecretString>,
    pub openai_model: Option<String>,
}

fn env_flag(name: &str) -> (bool, bool) {
    match std::env::var(name) {
        Ok(value) => {
            let enabled = match value.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => true,
                "0" | "false" | "no" | "off" | "" => false,
                _ => panic!("{name} must be a boolean (true/false)"),
            };
            (enabled, true)
        }
        Err(_) => (false, false),
    }
}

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

pub fn is_production_env(console_url: Option<&str>, cors_origin: &str) -> bool {
    let explicit_prod = std::env::var("GMED_ENV").ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "prod" | "production"
        )
    });
    let same_prod = |url: &str| {
        url.trim()
            .trim_end_matches('/')
            .eq_ignore_ascii_case(PRODUCTION_CONSOLE_URL)
    };
    explicit_prod || console_url.is_some_and(same_prod) || cors_origin.split(',').any(same_prod)
}

/// Process-env check used by helpers that run before `Config` is constructed
/// (for example `rate_limit::limiter_disabled_for_e2e`).
pub fn is_production_env_from_process() -> bool {
    let console_url = std::env::var("GMED_CONSOLE_URL").ok();
    let cors_origin =
        std::env::var("CORS_ORIGIN").unwrap_or_else(|_| "http://localhost:8080".into());
    is_production_env(console_url.as_deref(), &cors_origin)
}

fn is_hosted_env(console_url: Option<&str>, cors_origin: &str) -> bool {
    if is_production_env(console_url, cors_origin) {
        return true;
    }
    if console_url.is_some_and(|url| !is_loopback_origin(url)) {
        return true;
    }
    cors_origin
        .split(',')
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .any(|o| !is_loopback_origin(o))
}

impl Config {
    pub fn from_env() -> Self {
        let port: u16 = std::env::var("PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(3000);

        let cors_origin =
            std::env::var("CORS_ORIGIN").unwrap_or_else(|_| "http://localhost:8080".into());
        let mail_api_url = env_text("GMED_MAIL_API_URL");
        let console_url = console_url_from(env_text("GMED_CONSOLE_URL"), &cors_origin);
        let is_prod = is_production_env(console_url.as_deref(), &cors_origin);
        let is_hosted = is_hosted_env(console_url.as_deref(), &cors_origin);

        let jwt_secret_raw = std::env::var("JWT_SECRET")
            .expect("JWT_SECRET must be set. Generate with: openssl rand -base64 48");
        let jwt_secret_trimmed = jwt_secret_raw.trim().to_string();

        if jwt_secret_trimmed.len() < 32 {
            panic!("JWT_SECRET must be at least 32 characters");
        }
        if is_prod && jwt_secret_trimmed.len() < 48 {
            panic!(
                "JWT_SECRET must be at least 48 characters on production. Generate with: openssl rand -base64 48"
            );
        }
        if jwt_secret_trimmed == "dev-only-secret-minimum-32-characters-long!!"
            || jwt_secret_trimmed == "change-me-in-production"
        {
            panic!("JWT_SECRET is set to a known placeholder value — rotate immediately");
        }
        if is_hosted {
            let jwt_hash = hex::encode(Sha256::digest(jwt_secret_trimmed.as_bytes()));
            if jwt_hash == COMMITTED_DEV_JWT_SECRET_SHA256 {
                panic!(
                    "JWT_SECRET matches the committed .env.dev secret — rotate immediately before starting a hosted environment"
                );
            }
        }
        let jwt_secret = SecretString::from(jwt_secret_trimmed);

        let message_key_registry = KeyRegistry::from_env().unwrap_or_else(|e| {
            panic!(
                "Failed to load message encryption keys: {e}. Set MESSAGE_ENCRYPTION_KEYS=v1:<base64 32 bytes> (generate with: openssl rand -base64 32)."
            )
        });
        if is_hosted && let Err(problem) = message_key_registry.validate_for_hosted_environment() {
            panic!("{problem}");
        }

        if env_flag("GMED_DOCUMENT_ENCRYPTION_DISABLED").0 && is_hosted {
            panic!(
                "GMED_DOCUMENT_ENCRYPTION_DISABLED cannot be enabled on hosted or production environments"
            );
        }
        if env_flag("ENABLE_E2E_SUPPORT").0 && is_prod {
            panic!("ENABLE_E2E_SUPPORT must never be enabled on production");
        }

        let audit_ip_salt = match std::env::var("AUDIT_IP_SALT") {
            Ok(raw) => {
                let trimmed = raw.trim().to_string();
                if trimmed.is_empty() {
                    panic!(
                        "AUDIT_IP_SALT is set but empty — remove it or provide at least 32 random characters"
                    );
                }
                if is_hosted && trimmed.len() < 32 {
                    panic!(
                        "AUDIT_IP_SALT must be at least 32 characters on hosted/production environments"
                    );
                }
                SecretString::from(trimmed)
            }
            Err(_) if is_prod => {
                panic!(
                    "AUDIT_IP_SALT must be explicitly set on production (generate with: openssl rand -base64 32)"
                );
            }
            Err(_) => {
                tracing::warn!(
                    "AUDIT_IP_SALT is not set — deriving a domain-separated fallback via HKDF-SHA256. \
                     Set a dedicated AUDIT_IP_SALT (e.g. `openssl rand -base64 32`) to keep hash stability across JWT rotations."
                );
                let derived = derive_hkdf_sha256(
                    jwt_secret.expose_secret().as_bytes(),
                    Domain::AuditIpSalt.kdf_info(),
                );
                SecretString::from(hex::encode(*derived))
            }
        };

        // Empty METRICS_LISTEN disables the endpoint. Unset uses the
        // default (`0.0.0.0:9091`). Anything else must parse to a valid
        // socket address.
        let metrics_listen = match std::env::var("METRICS_LISTEN") {
            Ok(s) if s.trim().is_empty() => None,
            Ok(s) => Some(s.parse().unwrap_or_else(|e| {
                panic!("METRICS_LISTEN ({s}) is not a valid socket address: {e}")
            })),
            Err(_) => Some(SocketAddr::from(([0, 0, 0, 0], 9091))),
        };

        let gba_ais_download_url = std::env::var("GMED_GBA_AIS_DOWNLOAD_URL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(SecretString::from);

        let (medication_ai_enabled, medication_ai_explicitly_configured) =
            env_flag("GMED_MEDICATION_AI_ENABLED");
        let (patient_data_transfer_approved, _) =
            env_flag("GMED_MEDICATION_AI_DATA_TRANSFER_APPROVED");
        let governance_review_id = std::env::var("GMED_MEDICATION_AI_GOVERNANCE_REVIEW_ID")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let openai_api_key = std::env::var("GMED_OPENAI_API_KEY")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(SecretString::from);
        let openai_model = std::env::var("GMED_OPENAI_MODEL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let machine_translation_url = std::env::var("GMED_MACHINE_TRANSLATION_URL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if let Some(url) = &machine_translation_url
            && !(url.starts_with("http://") || url.starts_with("https://"))
        {
            panic!("GMED_MACHINE_TRANSLATION_URL must be an http(s):// URL");
        }
        if let Some(model) = &openai_model
            && (model.len() > 96
                || !model
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')))
        {
            panic!("GMED_OPENAI_MODEL contains unsupported characters");
        }

        let dev_skip_totp = env_flag("GMED_DEV_SKIP_TOTP").0;
        if dev_skip_totp
            && (is_prod
                || !crate::auth::mfa_policy::dev_skip_totp_allowed(
                    console_url.as_deref(),
                    &cors_origin,
                ))
        {
            panic!("GMED_DEV_SKIP_TOTP is only allowed on DEV or a local console");
        }
        for (name, url) in [
            ("GMED_MAIL_API_URL", &mail_api_url),
            ("GMED_CONSOLE_URL", &console_url),
        ] {
            if let Some(url) = url
                && !url.starts_with("https://")
            {
                panic!("{name} must be an https:// URL");
            }
        }
        let mail = MailConfig {
            api_key: env_text("GMED_MAIL_API_KEY").map(SecretString::from),
            api_url: mail_api_url,
            from: env_text("GMED_MAIL_FROM"),
            reply_to: env_text("GMED_MAIL_REPLY_TO"),
            console_url,
        };
        let video = video_config_from(
            env_text("GMED_LIVEKIT_URL"),
            env_text("GMED_LIVEKIT_API_KEY"),
            env_text("GMED_LIVEKIT_API_SECRET"),
        )
        .unwrap_or_else(|problem| panic!("{problem}"));

        Self {
            database_url: std::env::var("DATABASE_URL").expect("DATABASE_URL must be set"),
            listen_addr: SocketAddr::from(([0, 0, 0, 0], port)),
            jwt_secret,
            cors_origin,
            message_key_registry,
            audit_ip_salt,
            metrics_listen,
            gba_ais_download_url,
            medication_ai: MedicationAiConfig {
                enabled: medication_ai_enabled,
                explicitly_configured: medication_ai_explicitly_configured,
                patient_data_transfer_approved,
                governance_review_id,
                openai_api_key,
                openai_model,
            },
            machine_translation: MachineTranslationConfig {
                service_url: machine_translation_url,
            },
            mail,
            dev_demo_onboarding: env_flag("GMED_DEV_DEMO_ONBOARDING").0,
            dev_skip_totp,
            video,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_url_falls_back_to_the_first_https_cors_origin() {
        assert_eq!(
            console_url_from(
                None,
                "http://localhost:5173, https://console.gmed-health.com/"
            )
            .as_deref(),
            Some("https://console.gmed-health.com")
        );
        assert_eq!(
            console_url_from(
                Some("https://console-dev.gmed-health.com".into()),
                "https://other.example"
            )
            .as_deref(),
            Some("https://console-dev.gmed-health.com")
        );
        assert_eq!(console_url_from(None, "http://localhost:8080"), None);
    }

    const FAKE_LIVEKIT_SECRET: &str = "fake-livekit-secret-for-unit-tests-only-0000";

    fn some(value: &str) -> Option<String> {
        Some(value.to_string())
    }

    #[test]
    fn video_config_needs_all_three_values_or_none() {
        assert!(video_config_from(None, None, None).unwrap().is_none());

        let config = video_config_from(
            some("https://video-dev.example.test/"),
            some("test-key"),
            some(FAKE_LIVEKIT_SECRET),
        )
        .unwrap()
        .expect("all three values turn video on");
        assert_eq!(config.livekit_url, "https://video-dev.example.test");
        assert_eq!(config.api_key, "test-key");
        assert_eq!(config.api_secret.expose_secret(), FAKE_LIVEKIT_SECRET);
        assert!(!format!("{config:?}").contains(FAKE_LIVEKIT_SECRET));

        for (url, key, secret) in [
            (some("http://127.0.0.1:7880"), None, None),
            (None, some("test-key"), None),
            (None, None, some(FAKE_LIVEKIT_SECRET)),
            (some("http://127.0.0.1:7880"), some("test-key"), None),
            (None, some("test-key"), some(FAKE_LIVEKIT_SECRET)),
            (
                some("http://127.0.0.1:7880"),
                None,
                some(FAKE_LIVEKIT_SECRET),
            ),
        ] {
            let problem = video_config_from(url, key, secret).unwrap_err();
            assert!(problem.contains("GMED_LIVEKIT_URL"), "{problem}");
            assert!(problem.contains("GMED_LIVEKIT_API_KEY"), "{problem}");
            assert!(problem.contains("GMED_LIVEKIT_API_SECRET"), "{problem}");
            assert!(!problem.contains(FAKE_LIVEKIT_SECRET), "{problem}");
        }

        let problem = video_config_from(
            some("ws://127.0.0.1:7880"),
            some("test-key"),
            some(FAKE_LIVEKIT_SECRET),
        )
        .unwrap_err();
        assert!(problem.contains("GMED_LIVEKIT_URL"), "{problem}");
    }

    #[test]
    fn blank_livekit_values_mean_video_off() {
        assert!(
            video_config_from(some(""), some("  "), some("\t\n"))
                .unwrap()
                .is_none()
        );
        assert!(
            video_config_from(some(" "), None, some(""))
                .unwrap()
                .is_none()
        );
        // A blank value next to real ones is a partial set, not "off".
        assert!(
            video_config_from(
                some("http://127.0.0.1:7880"),
                some(" "),
                some(FAKE_LIVEKIT_SECRET)
            )
            .is_err()
        );
    }

    #[test]
    fn a_short_livekit_secret_is_refused() {
        let short = "x".repeat(31);
        let problem =
            video_config_from(some("http://127.0.0.1:7880"), some("test-key"), Some(short))
                .unwrap_err();
        assert!(problem.contains("GMED_LIVEKIT_API_SECRET"), "{problem}");
        assert!(problem.contains("32"), "{problem}");

        let config = video_config_from(
            some("http://127.0.0.1:7880"),
            some("test-key"),
            Some(format!("  {}  ", "x".repeat(32))),
        )
        .unwrap()
        .expect("32 characters are enough");
        assert_eq!(config.api_secret.expose_secret(), "x".repeat(32));
    }
}
