//! Offline machine-translation drafts for the document translation workspace.
//!
//! Drafts come from the internal `machine-translation` service (TranslateGemma
//! 4B GGUF via `llama-server` when mounted, with CTranslate2 OPUS-MT fallback,
//! inside the clinical-document-parser image). Document text never leaves the
//! host. The draft is a starting point for a human reviewer, never a completed
//! translation.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::MachineTranslationConfig;

pub const LOCAL_PROVIDER_ID: &str = "local";
/// Upper bound for one workspace draft; larger documents stay manual.
pub const MAX_SOURCE_CHARS: usize = 100_000;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_ERROR_BODY_BYTES: usize = 8 * 1024;
const MAX_PROTECTED_ITEMS: usize = 200;
const MAX_PROTECTED_ITEM_CHARS: usize = 256;
const MAX_GLOSSARY_ENTRIES: usize = 500;
const MIN_PROD_API_KEY_CHARS: usize = 32;
/// CPU inference of a long document takes minutes, not seconds.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(170);
const CIRCUIT_BREAKER_FAILURE_THRESHOLD: u32 = 5;
const CIRCUIT_BREAKER_COOLDOWN: Duration = Duration::from_secs(15);

/// Languages the bundled models translate between.
const SUPPORTED_LANGUAGES: &[&str] = &["de", "en", "es", "ru", "uk"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlossaryOverrideEntry {
    pub entry_kind: String,
    pub source_language: String,
    pub target_language: Option<String>,
    pub source_text: String,
    pub target_text: String,
    pub case_sensitive: bool,
}

#[derive(Debug, Default)]
struct CircuitBreaker {
    consecutive_failures: u32,
    open_until: Option<Instant>,
}

impl CircuitBreaker {
    fn is_open(&mut self, now: Instant) -> bool {
        match self.open_until {
            Some(until) if now < until => true,
            Some(_) => {
                self.open_until = None;
                self.consecutive_failures = 0;
                false
            }
            None => false,
        }
    }

    fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.open_until = None;
    }

    fn record_failure(&mut self, now: Instant) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if self.consecutive_failures >= CIRCUIT_BREAKER_FAILURE_THRESHOLD {
            self.open_until = Some(now + CIRCUIT_BREAKER_COOLDOWN);
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MachineTranslationCapability {
    pub provider: &'static str,
    pub status: &'static str,
    /// Kept under this name for the workspace client: true when drafts can
    /// be requested. No call ever leaves the host.
    pub external_calls_enabled: bool,
    pub reason_code: &'static str,
}

#[derive(Clone)]
pub struct MachineTranslator {
    state: TranslatorState,
}

#[derive(Clone)]
enum TranslatorState {
    NotConfigured,
    Blocked {
        reason_code: &'static str,
    },
    Ready {
        base_url: String,
        api_key: Option<secrecy::SecretString>,
        client: reqwest::Client,
        circuit: Arc<Mutex<CircuitBreaker>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineTranslation {
    pub text: String,
    pub detected_source_language: Option<String>,
    pub characters: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineTranslationBatchItem {
    pub source: String,
    pub text: Option<String>,
    pub detected_source_language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineTranslationBatch {
    pub translations: Vec<MachineTranslationBatchItem>,
    pub failed: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum MachineTranslationError {
    #[error("machine translation is not configured")]
    Unavailable,
    #[error("unsupported translation language")]
    UnsupportedLanguage,
    #[error("source text is empty")]
    EmptyText,
    #[error("source text exceeds the machine translation limit")]
    TooLarge,
    #[error("translation service is busy")]
    Busy,
    #[error("translation service timed out")]
    Timeout,
    #[error("translation service request failed")]
    Request,
    #[error("translation service returned HTTP {0}")]
    UpstreamStatus(u16),
    #[error("translation service response exceeded the size limit")]
    ResponseTooLarge,
    #[error("translation service response could not be parsed")]
    InvalidOutput,
}

impl MachineTranslationError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "provider_unavailable",
            Self::UnsupportedLanguage => "unsupported_language",
            Self::EmptyText => "empty_source_text",
            Self::TooLarge => "source_text_too_large",
            Self::Busy => "provider_busy",
            Self::Timeout => "provider_timeout",
            Self::Request => "provider_request_failed",
            Self::UpstreamStatus(_) => "provider_upstream_error",
            Self::ResponseTooLarge => "provider_response_too_large",
            Self::InvalidOutput => "provider_invalid_output",
        }
    }
}

#[derive(Deserialize)]
struct ServiceResponse {
    text: String,
    #[serde(default)]
    detected_source_language: Option<String>,
}

#[derive(Deserialize)]
struct ServiceBatchItemResponse {
    source: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    detected_source_language: Option<String>,
}

#[derive(Deserialize)]
struct ServiceBatchResponse {
    translations: Vec<ServiceBatchItemResponse>,
    #[serde(default)]
    failed: usize,
}

#[derive(Deserialize)]
struct ServiceErrorEnvelope {
    detail: Option<ServiceErrorDetail>,
}

#[derive(Deserialize)]
struct ServiceErrorDetail {
    code: Option<String>,
}

fn validate_service_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .ok_or("invalid_translation_service_url")?;
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("invalid_translation_service_url");
    }
    Ok(trimmed.to_string())
}

fn map_unprocessable_body(bytes: &[u8]) -> MachineTranslationError {
    let code = serde_json::from_slice::<ServiceErrorEnvelope>(bytes)
        .ok()
        .and_then(|envelope| envelope.detail)
        .and_then(|detail| detail.code);
    match code.as_deref() {
        Some("empty_text") => MachineTranslationError::EmptyText,
        Some("too_large") => MachineTranslationError::TooLarge,
        _ => MachineTranslationError::UnsupportedLanguage,
    }
}

fn bounded_protected_terms(protected: &[String]) -> Vec<String> {
    protected
        .iter()
        .map(|term| term.trim())
        .filter(|term| !term.is_empty() && term.chars().count() <= MAX_PROTECTED_ITEM_CHARS)
        .take(MAX_PROTECTED_ITEMS)
        .map(str::to_string)
        .collect()
}

impl MachineTranslator {
    pub fn new(config: MachineTranslationConfig) -> Self {
        Self::from_parts(
            config,
            std::env::var("GMED_MT_API_KEY").ok(),
            crate::config::is_production_env_from_process(),
        )
    }

    fn from_parts(
        config: MachineTranslationConfig,
        raw_api_key: Option<String>,
        is_production: bool,
    ) -> Self {
        let api_key_str = raw_api_key
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let state = match config.service_url {
            None => TranslatorState::NotConfigured,
            Some(url) => match validate_service_url(&url) {
                Err(reason_code) => TranslatorState::Blocked { reason_code },
                Ok(base_url) => {
                    if is_production
                        && api_key_str
                            .as_deref()
                            .is_none_or(|key| key.len() < MIN_PROD_API_KEY_CHARS)
                    {
                        TranslatorState::Blocked {
                            reason_code: "translation_auth_not_configured",
                        }
                    } else {
                        match reqwest::Client::builder()
                            .connect_timeout(Duration::from_secs(5))
                            .timeout(REQUEST_TIMEOUT)
                            .redirect(reqwest::redirect::Policy::none())
                            .build()
                        {
                            Ok(client) => TranslatorState::Ready {
                                base_url,
                                api_key: api_key_str.map(secrecy::SecretString::from),
                                client,
                                circuit: Arc::new(Mutex::new(CircuitBreaker::default())),
                            },
                            Err(_) => TranslatorState::Blocked {
                                reason_code: "client_initialization_failed",
                            },
                        }
                    }
                }
            },
        };
        Self { state }
    }

    pub fn capability(&self) -> MachineTranslationCapability {
        match &self.state {
            TranslatorState::NotConfigured => MachineTranslationCapability {
                provider: LOCAL_PROVIDER_ID,
                status: "not_configured",
                external_calls_enabled: false,
                reason_code: "translation_service_not_configured",
            },
            TranslatorState::Blocked { reason_code } => MachineTranslationCapability {
                provider: LOCAL_PROVIDER_ID,
                status: "blocked",
                external_calls_enabled: false,
                reason_code,
            },
            TranslatorState::Ready { .. } => MachineTranslationCapability {
                provider: LOCAL_PROVIDER_ID,
                status: "ready",
                external_calls_enabled: true,
                reason_code: "ready",
            },
        }
    }

    /// Translate `text` from `source_language` (base code, or `None` for
    /// detection) into `target_language`. Line structure is preserved.
    pub async fn translate(
        &self,
        text: &str,
        source_language: Option<&str>,
        target_language: &str,
    ) -> Result<MachineTranslation, MachineTranslationError> {
        self.translate_protected(text, source_language, target_language, &[])
            .await
    }

    /// Like `translate`, but `protected` strings (names, addresses) come
    /// back exactly as written.
    pub async fn translate_protected(
        &self,
        text: &str,
        source_language: Option<&str>,
        target_language: &str,
        protected: &[String],
    ) -> Result<MachineTranslation, MachineTranslationError> {
        self.translate_protected_with_glossary(
            text,
            source_language,
            target_language,
            protected,
            &[],
        )
        .await
    }

    /// Like `translate_protected`, additionally forwarding active dynamic
    /// glossary overrides so staff-reviewed terminology applies immediately.
    pub async fn translate_protected_with_glossary(
        &self,
        text: &str,
        source_language: Option<&str>,
        target_language: &str,
        protected: &[String],
        glossary_entries: &[GlossaryOverrideEntry],
    ) -> Result<MachineTranslation, MachineTranslationError> {
        let TranslatorState::Ready {
            base_url,
            api_key,
            client,
            circuit,
        } = &self.state
        else {
            return Err(MachineTranslationError::Unavailable);
        };
        if let Ok(mut breaker) = circuit.lock()
            && breaker.is_open(Instant::now())
        {
            return Err(MachineTranslationError::Unavailable);
        }
        let source = source_language.map(normalize_language).transpose()?;
        let target = normalize_language(target_language)?;
        let text = text.trim();
        if text.is_empty() {
            return Err(MachineTranslationError::EmptyText);
        }
        let characters = text.chars().count();
        if characters > MAX_SOURCE_CHARS {
            return Err(MachineTranslationError::TooLarge);
        }

        let bounded_protected = bounded_protected_terms(protected);
        let mut body = json!({
            "text": text,
            "source_language": source,
            "target_language": target,
            "protected": bounded_protected,
        });
        if !glossary_entries.is_empty() {
            let bounded_glossary: Vec<&GlossaryOverrideEntry> =
                glossary_entries.iter().take(MAX_GLOSSARY_ENTRIES).collect();
            body["glossary_entries"] = json!(bounded_glossary);
        }
        let mut request = client
            .post(format!("{base_url}/v1/translate"))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&body).map_err(|_| MachineTranslationError::InvalidOutput)?);
        if let Some(key) = api_key {
            use secrecy::ExposeSecret;
            request = request.header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", key.expose_secret()),
            );
        }
        let mut response = match request.send().await {
            Ok(response) => response,
            Err(err) => {
                if let Ok(mut breaker) = circuit.lock() {
                    breaker.record_failure(Instant::now());
                }
                if err.is_timeout() {
                    return Err(MachineTranslationError::Timeout);
                }
                return Err(MachineTranslationError::Request);
            }
        };
        let status = response.status();
        if status == reqwest::StatusCode::UNPROCESSABLE_ENTITY {
            if let Ok(mut breaker) = circuit.lock() {
                breaker.record_success();
            }
            let mut err_bytes = Vec::new();
            while let Ok(Some(chunk)) = response.chunk().await {
                if err_bytes.len() + chunk.len() > MAX_ERROR_BODY_BYTES {
                    break;
                }
                err_bytes.extend_from_slice(&chunk);
            }
            return Err(map_unprocessable_body(&err_bytes));
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(MachineTranslationError::Busy);
        }
        if status == reqwest::StatusCode::GATEWAY_TIMEOUT {
            if let Ok(mut breaker) = circuit.lock() {
                breaker.record_failure(Instant::now());
            }
            return Err(MachineTranslationError::Timeout);
        }
        if !status.is_success() {
            if status.is_server_error()
                && let Ok(mut breaker) = circuit.lock()
            {
                breaker.record_failure(Instant::now());
            }
            return Err(MachineTranslationError::UpstreamStatus(status.as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE_BYTES as u64)
        {
            return Err(MachineTranslationError::ResponseTooLarge);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| {
            if let Ok(mut breaker) = circuit.lock() {
                breaker.record_failure(Instant::now());
            }
            MachineTranslationError::Request
        })? {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(MachineTranslationError::ResponseTooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        let parsed = parse_response(&bytes)?;
        if let Ok(mut breaker) = circuit.lock() {
            breaker.record_success();
        }
        Ok(MachineTranslation {
            text: parsed.text,
            detected_source_language: parsed
                .detected_source_language
                .and_then(|value| normalize_language(&value).ok())
                .map(str::to_string),
            characters,
        })
    }

    /// Translate a batch of short screen texts in one HTTP call so the
    /// translation service can process them concurrently across its slots.
    pub async fn translate_batch(
        &self,
        texts: &[String],
        source_language: Option<&str>,
        target_language: &str,
    ) -> Result<MachineTranslationBatch, MachineTranslationError> {
        self.translate_batch_with_glossary(texts, source_language, target_language, &[])
            .await
    }

    /// Like `translate_batch`, forwarding active dynamic glossary overrides.
    pub async fn translate_batch_with_glossary(
        &self,
        texts: &[String],
        source_language: Option<&str>,
        target_language: &str,
        glossary_entries: &[GlossaryOverrideEntry],
    ) -> Result<MachineTranslationBatch, MachineTranslationError> {
        let TranslatorState::Ready {
            base_url,
            api_key,
            client,
            circuit,
        } = &self.state
        else {
            return Err(MachineTranslationError::Unavailable);
        };
        if let Ok(mut breaker) = circuit.lock()
            && breaker.is_open(Instant::now())
        {
            return Err(MachineTranslationError::Unavailable);
        }
        let source = source_language.map(normalize_language).transpose()?;
        let target = normalize_language(target_language)?;
        if texts.is_empty() {
            return Ok(MachineTranslationBatch {
                translations: Vec::new(),
                failed: 0,
            });
        }
        let total_chars: usize = texts.iter().map(|item| item.chars().count()).sum();
        if total_chars > MAX_SOURCE_CHARS {
            return Err(MachineTranslationError::TooLarge);
        }

        let mut body = json!({
            "texts": texts,
            "source_language": source,
            "target_language": target,
            "protected": [],
        });
        if !glossary_entries.is_empty() {
            let bounded_glossary: Vec<&GlossaryOverrideEntry> =
                glossary_entries.iter().take(MAX_GLOSSARY_ENTRIES).collect();
            body["glossary_entries"] = json!(bounded_glossary);
        }
        let mut request = client
            .post(format!("{base_url}/v1/translate/batch"))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&body).map_err(|_| MachineTranslationError::InvalidOutput)?);
        if let Some(key) = api_key {
            use secrecy::ExposeSecret;
            request = request.header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", key.expose_secret()),
            );
        }
        let mut response = match request.send().await {
            Ok(response) => response,
            Err(err) => {
                if let Ok(mut breaker) = circuit.lock() {
                    breaker.record_failure(Instant::now());
                }
                if err.is_timeout() {
                    return Err(MachineTranslationError::Timeout);
                }
                return Err(MachineTranslationError::Request);
            }
        };
        let status = response.status();
        if status == reqwest::StatusCode::UNPROCESSABLE_ENTITY {
            if let Ok(mut breaker) = circuit.lock() {
                breaker.record_success();
            }
            let mut err_bytes = Vec::new();
            while let Ok(Some(chunk)) = response.chunk().await {
                if err_bytes.len() + chunk.len() > MAX_ERROR_BODY_BYTES {
                    break;
                }
                err_bytes.extend_from_slice(&chunk);
            }
            return Err(map_unprocessable_body(&err_bytes));
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(MachineTranslationError::Busy);
        }
        if status == reqwest::StatusCode::GATEWAY_TIMEOUT {
            if let Ok(mut breaker) = circuit.lock() {
                breaker.record_failure(Instant::now());
            }
            return Err(MachineTranslationError::Timeout);
        }
        if !status.is_success() {
            if status.is_server_error()
                && let Ok(mut breaker) = circuit.lock()
            {
                breaker.record_failure(Instant::now());
            }
            return Err(MachineTranslationError::UpstreamStatus(status.as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE_BYTES as u64)
        {
            return Err(MachineTranslationError::ResponseTooLarge);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| {
            if let Ok(mut breaker) = circuit.lock() {
                breaker.record_failure(Instant::now());
            }
            MachineTranslationError::Request
        })? {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(MachineTranslationError::ResponseTooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        let parsed = parse_batch_response(&bytes)?;
        if let Ok(mut breaker) = circuit.lock() {
            breaker.record_success();
        }
        Ok(parsed)
    }
}

fn parse_batch_response(bytes: &[u8]) -> Result<MachineTranslationBatch, MachineTranslationError> {
    let parsed: ServiceBatchResponse =
        serde_json::from_slice(bytes).map_err(|_| MachineTranslationError::InvalidOutput)?;
    let translations = parsed
        .translations
        .into_iter()
        .map(|item| MachineTranslationBatchItem {
            source: item.source,
            text: item
                .text
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            detected_source_language: item
                .detected_source_language
                .and_then(|value| normalize_language(&value).ok())
                .map(str::to_string),
        })
        .collect();
    Ok(MachineTranslationBatch {
        translations,
        failed: parsed.failed,
    })
}

fn parse_response(bytes: &[u8]) -> Result<ServiceResponse, MachineTranslationError> {
    let parsed: ServiceResponse =
        serde_json::from_slice(bytes).map_err(|_| MachineTranslationError::InvalidOutput)?;
    if parsed.text.trim().is_empty() {
        return Err(MachineTranslationError::InvalidOutput);
    }
    Ok(parsed)
}

/// Normalise a workspace language value (`de`, `de-DE`, `ru_RU`) to a
/// supported base code. Bilingual markers such as `de-ru` are not a single
/// language and are rejected.
pub fn normalize_language(value: &str) -> Result<&'static str, MachineTranslationError> {
    let lowered = value.trim().to_ascii_lowercase();
    let mut parts = lowered.split(['-', '_']);
    let base = parts.next().unwrap_or_default();
    if parts
        .next()
        .is_some_and(|region| SUPPORTED_LANGUAGES.contains(&region) && region != base)
    {
        return Err(MachineTranslationError::UnsupportedLanguage);
    }
    SUPPORTED_LANGUAGES
        .iter()
        .copied()
        .find(|candidate| *candidate == base)
        .ok_or(MachineTranslationError::UnsupportedLanguage)
}

/// Longest first, so "Anna Beispiel" wins over "Anna"; very short or empty
/// strings are dropped because they would match inside ordinary words.
pub fn normalize_protected_terms(terms: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut terms: Vec<String> = terms
        .into_iter()
        .map(|term| term.trim().to_string())
        .filter(|term| {
            let count = term.chars().count();
            (3..=MAX_PROTECTED_ITEM_CHARS).contains(&count)
        })
        .collect();
    terms.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    terms.dedup();
    terms.truncate(MAX_PROTECTED_ITEMS);
    terms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_terms_are_ordered_longest_first_without_short_fragments() {
        let terms = normalize_protected_terms(vec![
            "Anna".to_string(),
            " Anna Beispiel ".to_string(),
            "Al".to_string(),
            "Anna".to_string(),
        ]);
        assert_eq!(terms, vec!["Anna Beispiel".to_string(), "Anna".to_string()]);
    }

    #[test]
    fn protected_terms_are_capped_to_service_limit() {
        let many: Vec<String> = (0..350).map(|i| format!("PatientName{i:04}")).collect();
        let normalized = normalize_protected_terms(many);
        assert_eq!(normalized.len(), MAX_PROTECTED_ITEMS);
    }

    #[test]
    fn only_bundled_languages_are_accepted() {
        assert_eq!(normalize_language("de-DE").unwrap(), "de");
        assert_eq!(normalize_language(" RU ").unwrap(), "ru");
        assert_eq!(normalize_language("uk_UA").unwrap(), "uk");
        assert_eq!(normalize_language("es-ES").unwrap(), "es");
        assert_eq!(normalize_language("en").unwrap(), "en");
        assert!(normalize_language("de-ru").is_err());
        assert!(normalize_language("de-es").is_err());
        assert!(normalize_language("fr").is_err());
        assert!(normalize_language("").is_err());
    }

    #[test]
    fn service_response_must_carry_text() {
        let parsed =
            parse_response(br#"{"text":"Befund","detected_source_language":"ru"}"#).unwrap();
        assert_eq!(parsed.text, "Befund");
        assert!(matches!(
            parse_response(br#"{"text":"  "}"#),
            Err(MachineTranslationError::InvalidOutput)
        ));
        assert!(matches!(
            parse_response(b"not json"),
            Err(MachineTranslationError::InvalidOutput)
        ));
    }

    #[test]
    fn capability_follows_service_configuration() {
        let missing =
            MachineTranslator::from_parts(MachineTranslationConfig::default(), None, false);
        assert_eq!(missing.capability().status, "not_configured");
        assert!(!missing.capability().external_calls_enabled);
        let ready = MachineTranslator::from_parts(
            MachineTranslationConfig {
                service_url: Some("http://machine-translation:8092/".to_string()),
            },
            None,
            false,
        );
        assert_eq!(ready.capability().status, "ready");
        assert_eq!(ready.capability().provider, LOCAL_PROVIDER_ID);
        match &ready.state {
            TranslatorState::Ready { base_url, .. } => {
                assert_eq!(base_url, "http://machine-translation:8092");
            }
            _ => panic!("expected ready state"),
        }
    }

    #[test]
    fn production_requires_strong_api_key_and_safe_service_url() {
        let cfg = MachineTranslationConfig {
            service_url: Some("http://machine-translation:8092".to_string()),
        };
        let blocked_missing = MachineTranslator::from_parts(cfg.clone(), None, true);
        assert_eq!(blocked_missing.capability().status, "blocked");
        assert_eq!(
            blocked_missing.capability().reason_code,
            "translation_auth_not_configured"
        );

        let blocked_short =
            MachineTranslator::from_parts(cfg.clone(), Some("short-key".to_string()), true);
        assert_eq!(blocked_short.capability().status, "blocked");

        let ready_prod = MachineTranslator::from_parts(
            cfg,
            Some("0123456789abcdef0123456789abcdef".to_string()),
            true,
        );
        assert_eq!(ready_prod.capability().status, "ready");

        let bad_url = MachineTranslator::from_parts(
            MachineTranslationConfig {
                service_url: Some("http://user:pass@machine-translation:8092".to_string()),
            },
            Some("0123456789abcdef0123456789abcdef".to_string()),
            true,
        );
        assert_eq!(bad_url.capability().status, "blocked");
        assert_eq!(
            bad_url.capability().reason_code,
            "invalid_translation_service_url"
        );
    }

    #[test]
    fn unprocessable_error_codes_and_circuit_breaker_work() {
        assert!(matches!(
            map_unprocessable_body(br#"{"detail":{"code":"too_large"}}"#),
            MachineTranslationError::TooLarge
        ));
        assert!(matches!(
            map_unprocessable_body(br#"{"detail":{"code":"empty_text"}}"#),
            MachineTranslationError::EmptyText
        ));
        assert!(matches!(
            map_unprocessable_body(br#"{"detail":{"code":"same_language"}}"#),
            MachineTranslationError::UnsupportedLanguage
        ));

        let mut breaker = CircuitBreaker::default();
        let now = Instant::now();
        for _ in 0..CIRCUIT_BREAKER_FAILURE_THRESHOLD {
            breaker.record_failure(now);
        }
        assert!(breaker.is_open(now + Duration::from_secs(1)));
        assert!(!breaker.is_open(now + CIRCUIT_BREAKER_COOLDOWN + Duration::from_secs(1)));
    }

    #[tokio::test]
    async fn unavailable_translator_rejects_without_network() {
        let translator =
            MachineTranslator::from_parts(MachineTranslationConfig::default(), None, false);
        let error = translator
            .translate("Befund", Some("de"), "ru")
            .await
            .unwrap_err();
        assert!(matches!(error, MachineTranslationError::Unavailable));

        let batch_err = translator
            .translate_batch(&["Befund".to_string()], Some("de"), "ru")
            .await
            .unwrap_err();
        assert!(matches!(batch_err, MachineTranslationError::Unavailable));
    }

    #[test]
    fn batch_response_parses_items_and_filters_empty_text() {
        let parsed = parse_batch_response(
            r#"{"translations":[{"source":"Befund","text":" Заключение ","detected_source_language":"de"},{"source":"Русский","text":"   ","detected_source_language":"ru"}],"failed":0}"#
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(parsed.failed, 0);
        assert_eq!(parsed.translations.len(), 2);
        assert_eq!(parsed.translations[0].text.as_deref(), Some("Заключение"));
        assert_eq!(
            parsed.translations[0].detected_source_language.as_deref(),
            Some("de")
        );
        assert_eq!(parsed.translations[1].text, None);
    }

    #[tokio::test]
    async fn empty_batch_returns_immediately_without_network() {
        let translator = MachineTranslator::from_parts(
            MachineTranslationConfig {
                service_url: Some("http://127.0.0.1:1".to_string()),
            },
            None,
            false,
        );
        let batch = translator.translate_batch(&[], None, "ru").await.unwrap();
        assert!(batch.translations.is_empty());
        assert_eq!(batch.failed, 0);
    }
}
