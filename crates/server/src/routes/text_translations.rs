//! Machine translation of the short texts on a screen (owner 2026-11-28).
//!
//! Staff write recommendations and appointment titles in German; the patient
//! reads the portal in another language. «Перевести» sends the texts of the
//! screen here and the offline `machine-translation` service (OPUS-MT, the
//! one of the document workspace) translates them. Nothing leaves the host.
//! The result is an aid, never a reviewed translation: the client marks it as
//! machine-made and keeps the original one click away.

use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use gmed_domain::role::Role;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Semaphore;

use crate::{
    auth::middleware::AuthUser, services::machine_translation::MachineTranslationError,
    state::AppState,
};

/// Texts of one screen.
const MAX_TEXTS: usize = 60;
/// A longer text is a document, not a label: it is left untranslated here.
const MAX_TEXT_CHARS: usize = 2000;
/// Total character budget per request to bound CPU inference work.
const MAX_TOTAL_CHARS_STAFF: usize = 24_000;
const MAX_TOTAL_CHARS_PORTAL: usize = 12_000;
/// Sliding-window rate limits for `POST /translations/texts`.
const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(60);
const RATE_LIMIT_STAFF_USER_PER_MIN: usize = 30;
const RATE_LIMIT_STAFF_IP_PER_MIN: usize = 60;
const RATE_LIMIT_PORTAL_USER_PER_MIN: usize = 12;
const RATE_LIMIT_PORTAL_IP_PER_MIN: usize = 20;
const RATE_LIMIT_MAX_BUCKETS: usize = 4096;
const TARGET_LANGUAGES: &[&str] = &["de", "en", "es", "ru", "uk"];
/// Short-lived, byte-bounded in-memory cache so repeated screen renders answer
/// promptly without letting clinical strings linger indefinitely in RAM.
const CACHE_LIMIT: usize = 4000;
const CACHE_MAX_BYTES: usize = 4 * 1024 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const DOCUMENT_SLOT_WAIT: Duration = Duration::from_secs(5);
const SCREEN_SLOT_WAIT: Duration = Duration::from_secs(10);
const SCREEN_REQUEST_DEADLINE: Duration = Duration::from_secs(90);

#[derive(Clone)]
struct CacheEntry {
    value: Option<String>,
    expires_at: Instant,
    approx_bytes: usize,
}

#[derive(Default)]
struct TranslationCache {
    entries: HashMap<(String, String), CacheEntry>,
    total_bytes: usize,
}

impl TranslationCache {
    fn purge_expired(&mut self, now: Instant) {
        let mut removed_bytes = 0_usize;
        self.entries.retain(|_, entry| {
            let keep = now < entry.expires_at;
            if !keep {
                removed_bytes = removed_bytes.saturating_add(entry.approx_bytes);
            }
            keep
        });
        self.total_bytes = self.total_bytes.saturating_sub(removed_bytes);
    }

    fn get(&mut self, key: &(String, String), now: Instant) -> Option<Option<String>> {
        let expired = {
            let entry = self.entries.get(key)?;
            if now < entry.expires_at {
                return Some(entry.value.clone());
            }
            true
        };
        if expired && let Some(removed) = self.entries.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
        }
        None
    }

    fn insert(&mut self, key: (String, String), value: Option<String>, now: Instant) {
        let approx_bytes = key.0.len() + key.1.len() + value.as_ref().map_or(0, String::len) + 64;
        if approx_bytes > CACHE_MAX_BYTES {
            return;
        }
        if self.entries.len() >= CACHE_LIMIT
            || self.total_bytes.saturating_add(approx_bytes) > CACHE_MAX_BYTES
        {
            self.purge_expired(now);
        }
        if self.entries.len() >= CACHE_LIMIT
            || self.total_bytes.saturating_add(approx_bytes) > CACHE_MAX_BYTES
        {
            self.entries.clear();
            self.total_bytes = 0;
        }
        if let Some(previous) = self.entries.insert(
            key,
            CacheEntry {
                value,
                expires_at: now + CACHE_TTL,
                approx_bytes,
            },
        ) {
            self.total_bytes = self.total_bytes.saturating_sub(previous.approx_bytes);
        }
        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
    }
}

type Cache = Mutex<TranslationCache>;
type RateLimitBuckets = Mutex<HashMap<String, VecDeque<Instant>>>;
static CACHE: OnceLock<Cache> = OnceLock::new();
static RATE_LIMITS: OnceLock<RateLimitBuckets> = OnceLock::new();
/// CPU inference slots kept separate so portal screen translations cannot
/// starve staff document (`treatment_plan` PDF) or staff screen translations.
static DOCUMENT_SLOTS: OnceLock<Semaphore> = OnceLock::new();
static SCREEN_STAFF_SLOTS: OnceLock<Semaphore> = OnceLock::new();
static SCREEN_PORTAL_SLOTS: OnceLock<Semaphore> = OnceLock::new();

pub fn router() -> Router<AppState> {
    Router::new().route("/translations/texts", post(translate_texts))
}

#[derive(Deserialize)]
struct TranslateTextsRequest {
    target_language: String,
    texts: Vec<String>,
}

fn no_store_headers() -> [(header::HeaderName, &'static str); 3] {
    [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::PRAGMA, "no-cache"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ]
}

fn error(status: StatusCode, code: &str) -> Response {
    (
        status,
        no_store_headers(),
        Json(json!({ "error": code, "message": code })),
    )
        .into_response()
}

fn check_rate_limit(key: &str, max_requests: usize, now: Instant) -> bool {
    let Ok(mut buckets) = RATE_LIMITS.get_or_init(Default::default).lock() else {
        return true;
    };
    if buckets.len() >= RATE_LIMIT_MAX_BUCKETS {
        buckets.retain(|_, entries| {
            entries.retain(|ts| now.duration_since(*ts) < RATE_LIMIT_WINDOW);
            !entries.is_empty()
        });
    }
    let entries = buckets.entry(key.to_string()).or_default();
    while entries
        .front()
        .is_some_and(|ts| now.duration_since(*ts) >= RATE_LIMIT_WINDOW)
    {
        entries.pop_front();
    }
    if entries.len() >= max_requests {
        return false;
    }
    entries.push_back(now);
    true
}

/// The distinct texts worth sending, trimmed, in their first order.
fn distinct_texts(texts: &[String]) -> Vec<String> {
    let mut seen = Vec::<String>::new();
    for text in texts {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS {
            continue;
        }
        if !seen.iter().any(|known| known == text) {
            seen.push(text.to_string());
        }
    }
    seen
}

fn cached(key: &(String, String)) -> Option<Option<String>> {
    CACHE
        .get_or_init(Default::default)
        .lock()
        .ok()
        .and_then(|mut cache| cache.get(key, Instant::now()))
}

fn remember(key: (String, String), value: Option<String>) {
    if let Ok(mut cache) = CACHE.get_or_init(Default::default).lock() {
        cache.insert(key, value, Instant::now());
    }
}

/// Drops cached screen translations after staff modifies the dynamic glossary
/// so updated rules take effect immediately on the next request.
pub(crate) fn invalidate_translation_cache() {
    if let Ok(mut cache) = CACHE.get_or_init(Default::default).lock() {
        cache.entries.clear();
        cache.total_bytes = 0;
    }
}

/// One short staff-written text in the target language, for a document the
/// server writes itself (the patient's programme of examinations). `None`
/// when the service is off, the text already is in that language, is no
/// label, or could not be translated: the caller keeps the original.
pub(crate) async fn translate_short_text(
    state: &AppState,
    text: &str,
    target_language: &str,
) -> Option<String> {
    let target = target_language.trim().to_ascii_lowercase();
    let text = text.trim();
    if !TARGET_LANGUAGES.contains(&target.as_str())
        || text.is_empty()
        || text.chars().count() > MAX_TEXT_CHARS
        || !state
            .machine_translation
            .capability()
            .external_calls_enabled
    {
        return None;
    }
    let key = (target.clone(), text.to_string());
    if let Some(known) = cached(&key) {
        return known;
    }
    let _permit = tokio::time::timeout(
        DOCUMENT_SLOT_WAIT,
        DOCUMENT_SLOTS.get_or_init(|| Semaphore::new(1)).acquire(),
    )
    .await
    .ok()?
    .ok()?;
    let glossary = super::translation_glossary::load_active_glossary_entries(&state.db).await;
    match state
        .machine_translation
        .translate_protected_with_glossary(text, None, &target, &[], &glossary)
        .await
    {
        Ok(result) => {
            let value = Some(result.text.trim().to_string())
                .filter(|value| !value.is_empty() && value != text);
            remember(key, value.clone());
            value
        }
        Err(MachineTranslationError::UnsupportedLanguage) => {
            remember(key, None);
            None
        }
        Err(error) => {
            tracing::warn!(code = error.code(), "document text translation failed");
            None
        }
    }
}

/// `POST /translations/texts`: every signed-in user, patients included. The
/// answer lists each distinct text with its translation, or `null` when the
/// text already is in the target language or could not be translated.
async fn translate_texts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Json(body): Json<TranslateTextsRequest>,
) -> Response {
    let is_portal = auth.role == Role::Patient;
    let now = Instant::now();
    let user_limit = if is_portal {
        RATE_LIMIT_PORTAL_USER_PER_MIN
    } else {
        RATE_LIMIT_STAFF_USER_PER_MIN
    };
    if !check_rate_limit(&format!("user:{}", auth.user_id), user_limit, now) {
        return error(StatusCode::TOO_MANY_REQUESTS, "rate_limit_exceeded");
    }
    let client_ip =
        crate::rate_limit::effective_client_ip(&headers, peer.map(|Extension(c)| c.0.ip()));
    if let Some(ip) = client_ip {
        let ip_limit = if is_portal {
            RATE_LIMIT_PORTAL_IP_PER_MIN
        } else {
            RATE_LIMIT_STAFF_IP_PER_MIN
        };
        if !check_rate_limit(
            &format!(
                "ip:{}:{}",
                if is_portal { "portal" } else { "staff" },
                ip.to_canonical()
            ),
            ip_limit,
            now,
        ) {
            return error(StatusCode::TOO_MANY_REQUESTS, "rate_limit_exceeded");
        }
    }

    let target = body.target_language.trim().to_ascii_lowercase();
    if !TARGET_LANGUAGES.contains(&target.as_str()) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "unsupported_language");
    }
    if body.texts.len() > MAX_TEXTS {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "too_many_texts");
    }
    let char_budget = if is_portal {
        MAX_TOTAL_CHARS_PORTAL
    } else {
        MAX_TOTAL_CHARS_STAFF
    };
    let raw_total_chars: usize = body
        .texts
        .iter()
        .map(|text| text.trim().chars().count())
        .sum();
    if raw_total_chars > char_budget {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "text_budget_exceeded");
    }
    if !state
        .machine_translation
        .capability()
        .external_calls_enabled
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "machine_translation_unavailable",
        );
    }

    let texts = distinct_texts(&body.texts);
    let slot_pool = if is_portal {
        &SCREEN_PORTAL_SLOTS
    } else {
        &SCREEN_STAFF_SLOTS
    };
    let _permit = match tokio::time::timeout(
        SCREEN_SLOT_WAIT,
        slot_pool.get_or_init(|| Semaphore::new(1)).acquire(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        Ok(Err(_)) => {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "machine_translation_unavailable",
            );
        }
        Err(_) => {
            return error(StatusCode::TOO_MANY_REQUESTS, "machine_translation_busy");
        }
    };
    let deadline = tokio::time::Instant::now() + SCREEN_REQUEST_DEADLINE;
    let mut resolved = HashMap::<String, Option<String>>::with_capacity(texts.len());
    let mut uncached = Vec::<String>::new();
    for text in &texts {
        let key = (target.clone(), text.clone());
        match cached(&key) {
            Some(known) => {
                resolved.insert(text.clone(), known);
            }
            None => uncached.push(text.clone()),
        }
    }

    let mut failed = 0_usize;
    if !uncached.is_empty() {
        let glossary = super::translation_glossary::load_active_glossary_entries(&state.db).await;
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let batch_outcome = if remaining.is_zero() {
            Err(MachineTranslationError::Timeout)
        } else {
            match tokio::time::timeout(
                remaining,
                state
                    .machine_translation
                    .translate_batch_with_glossary(&uncached, None, &target, &glossary),
            )
            .await
            {
                Ok(result) => result,
                Err(_) => Err(MachineTranslationError::Timeout),
            }
        };

        match batch_outcome {
            Ok(batch) => {
                failed = batch.failed;
                let batch_clean = batch.failed == 0;
                for item in batch.translations {
                    let value = item
                        .text
                        .filter(|value| !value.is_empty() && value != &item.source);
                    if value.is_some() || batch_clean {
                        remember((target.clone(), item.source.clone()), value.clone());
                    }
                    resolved.insert(item.source, value);
                }
            }
            // Rolling-upgrade fallback: older MT images only expose `/v1/translate`.
            Err(MachineTranslationError::UpstreamStatus(404)) => {
                for text in uncached {
                    let key = (target.clone(), text.clone());
                    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                    let translated = if remaining.is_zero() {
                        failed += 1;
                        None
                    } else {
                        match tokio::time::timeout(
                            remaining,
                            state.machine_translation.translate_protected_with_glossary(
                                &text,
                                None,
                                &target,
                                &[],
                                &glossary,
                            ),
                        )
                        .await
                        {
                            Ok(Ok(result)) => {
                                let value = Some(result.text.trim().to_string())
                                    .filter(|value| !value.is_empty() && *value != text);
                                remember(key, value.clone());
                                value
                            }
                            Ok(Err(MachineTranslationError::UnsupportedLanguage)) => {
                                remember(key, None);
                                None
                            }
                            Ok(Err(error)) => {
                                tracing::warn!(
                                    code = error.code(),
                                    "screen text translation failed"
                                );
                                failed += 1;
                                None
                            }
                            Err(_) => {
                                tracing::warn!("screen text translation request deadline exceeded");
                                failed += 1;
                                None
                            }
                        }
                    };
                    resolved.insert(text, translated);
                }
            }
            Err(error) => {
                tracing::warn!(code = error.code(), "screen batch translation failed");
                failed = uncached.len();
            }
        }
    }

    let translations: Vec<_> = texts
        .into_iter()
        .map(|text| {
            let translated = resolved.remove(&text).flatten();
            json!({ "source": text, "text": translated })
        })
        .collect();
    (
        no_store_headers(),
        Json(json!({ "translations": translations, "failed": failed })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_texts_trim_dedupe_and_drop_what_is_no_label() {
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        let texts = [
            "  Fadenzug 20 Tage postoperativ ".to_string(),
            String::new(),
            "Fadenzug 20 Tage postoperativ".to_string(),
            long,
            "Knie Röntgen links".to_string(),
        ];
        assert_eq!(
            distinct_texts(&texts),
            vec![
                "Fadenzug 20 Tage postoperativ".to_string(),
                "Knie Röntgen links".to_string()
            ]
        );
    }

    #[test]
    fn the_cache_answers_a_known_text_and_evicts_expired_entries() {
        let mut local = TranslationCache::default();
        let now = Instant::now();
        let key = ("ru".to_string(), "cache-test-text".to_string());
        assert_eq!(local.get(&key, now), None);
        local.insert(key.clone(), Some("перевод".to_string()), now);
        assert_eq!(local.get(&key, now), Some(Some("перевод".to_string())));
        assert_eq!(
            local.get(&key, now + CACHE_TTL + Duration::from_secs(1)),
            None
        );
        assert_eq!(local.total_bytes, 0);

        let same_key = ("ru".to_string(), "cache-test-same".to_string());
        local.insert(same_key.clone(), None, now);
        assert_eq!(local.get(&same_key, now), Some(None));
    }

    #[test]
    fn spanish_is_supported_and_cache_invalidation_clears_entries() {
        assert!(TARGET_LANGUAGES.contains(&"es"));
        let key = ("es".to_string(), "invalidate-cache-probe".to_string());
        remember(key.clone(), Some("hallazgo".to_string()));
        assert_eq!(cached(&key), Some(Some("hallazgo".to_string())));
        invalidate_translation_cache();
        assert_eq!(cached(&key), None);
    }
}
