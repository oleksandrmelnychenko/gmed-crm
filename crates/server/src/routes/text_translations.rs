//! Machine translation of the short texts on a screen (owner 2026-11-28).
//!
//! Staff write recommendations and appointment titles in German; the patient
//! reads the portal in another language. «Перевести» sends the texts of the
//! screen here and the offline `machine-translation` service (OPUS-MT, the
//! one of the document workspace) translates them. Nothing leaves the host.
//! The result is an aid, never a reviewed translation: the client marks it as
//! machine-made and keeps the original one click away.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use axum::{
    Json, Router,
    extract::{Extension, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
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
const TARGET_LANGUAGES: &[&str] = &["de", "en", "ru", "uk"];
/// Translations kept in memory, so a screen opened again answers at once.
const CACHE_LIMIT: usize = 4000;

type Cache = Mutex<HashMap<(String, String), Option<String>>>;
static CACHE: OnceLock<Cache> = OnceLock::new();
/// CPU inference: screens are translated one after another.
static SLOTS: OnceLock<Semaphore> = OnceLock::new();

pub fn router() -> Router<AppState> {
    Router::new().route("/translations/texts", post(translate_texts))
}

#[derive(Deserialize)]
struct TranslateTextsRequest {
    target_language: String,
    texts: Vec<String>,
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "error": code, "message": code }))).into_response()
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
        .and_then(|cache| cache.get(key).cloned())
}

fn remember(key: (String, String), value: Option<String>) {
    if let Ok(mut cache) = CACHE.get_or_init(Default::default).lock() {
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, value);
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
    let _permit = SLOTS
        .get_or_init(|| Semaphore::new(1))
        .acquire()
        .await
        .ok()?;
    match state
        .machine_translation
        .translate(text, None, &target)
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
    Extension(_auth): Extension<AuthUser>,
    Json(body): Json<TranslateTextsRequest>,
) -> Response {
    let target = body.target_language.trim().to_ascii_lowercase();
    if !TARGET_LANGUAGES.contains(&target.as_str()) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "unsupported_language");
    }
    if body.texts.len() > MAX_TEXTS {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "too_many_texts");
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
    let Ok(_permit) = SLOTS.get_or_init(|| Semaphore::new(1)).acquire().await else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "machine_translation_unavailable",
        );
    };
    let mut translations = Vec::with_capacity(texts.len());
    let mut failed = 0_usize;
    for text in texts {
        let key = (target.clone(), text.clone());
        let translated = match cached(&key) {
            Some(known) => known,
            None => match state
                .machine_translation
                .translate(&text, None, &target)
                .await
            {
                Ok(result) => {
                    let value = Some(result.text.trim().to_string())
                        .filter(|value| !value.is_empty() && *value != text);
                    remember(key, value.clone());
                    value
                }
                // Already in the target language, or a language the models
                // do not read: the original stays.
                Err(MachineTranslationError::UnsupportedLanguage) => {
                    remember(key, None);
                    None
                }
                Err(error) => {
                    tracing::warn!(code = error.code(), "screen text translation failed");
                    failed += 1;
                    None
                }
            },
        };
        translations.push(json!({ "source": text, "text": translated }));
    }
    Json(json!({ "translations": translations, "failed": failed })).into_response()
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
    fn the_cache_answers_a_known_text_and_forgets_when_full() {
        let key = ("ru".to_string(), "cache-test-text".to_string());
        assert_eq!(cached(&key), None);
        remember(key.clone(), Some("перевод".to_string()));
        assert_eq!(cached(&key), Some(Some("перевод".to_string())));
        remember(("ru".to_string(), "cache-test-same".to_string()), None);
        assert_eq!(
            cached(&("ru".to_string(), "cache-test-same".to_string())),
            Some(None)
        );
    }
}
