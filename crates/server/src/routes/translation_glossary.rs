//! Admin-managed medical translation glossary overrides.
//!
//! Staff (CEO, Patient Manager, Teamlead Interpreter, IT Admin) maintain
//! custom terms, abbreviations, headings, and source rewrites that take
//! precedence over the bundled static MT rules (`rules/mt_glossary.json`).
//! Any write invalidates the in-memory screen translation cache so updates
//! apply immediately to new translations.

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use gmed_domain::access::capabilities::Capability;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    audit, auth::middleware::AuthUser, services::machine_translation::GlossaryOverrideEntry,
    state::AppState,
};

const READ_CAPABILITIES: &[Capability] =
    &[Capability::PatientsMedicalView, Capability::AdminSettings];

const WRITE_CAPABILITIES: &[Capability] = &[
    Capability::DocumentsTranslate,
    Capability::InterpretersManage,
    Capability::AdminSettings,
];

pub(crate) const ALLOWED_ENTRY_KINDS: &[&str] = &["term", "abbreviation", "heading", "rewrite"];
pub(crate) const ALLOWED_LANGUAGES: &[&str] = &["de", "ru", "uk", "en", "es"];
const MAX_SOURCE_TEXT_CHARS: usize = 256;
const MAX_TARGET_TEXT_CHARS: usize = 512;
const MAX_NOTES_CHARS: usize = 500;
const MAX_ACTIVE_GLOSSARY_ENTRIES: i64 = 500;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/translation-glossary",
            get(list_glossary_terms).post(create_glossary_term),
        )
        .route(
            "/translation-glossary/{id}/update",
            post(update_glossary_term),
        )
        .route("/translation-glossary/{id}", delete(delete_glossary_term))
}

#[derive(Debug, Deserialize, Default)]
struct ListGlossaryQuery {
    entry_kind: Option<String>,
    source_language: Option<String>,
    target_language: Option<String>,
    is_active: Option<bool>,
    search: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateGlossaryRequest {
    entry_kind: String,
    #[serde(default)]
    source_language: Option<String>,
    #[serde(default)]
    target_language: Option<String>,
    source_text: String,
    target_text: String,
    #[serde(default)]
    case_sensitive: bool,
    #[serde(default = "default_true")]
    is_active: bool,
    #[serde(default)]
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UpdateGlossaryRequest {
    #[serde(default)]
    entry_kind: Option<String>,
    #[serde(default)]
    source_language: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    target_language: Option<Option<String>>,
    #[serde(default)]
    source_text: Option<String>,
    #[serde(default)]
    target_text: Option<String>,
    #[serde(default)]
    case_sensitive: Option<bool>,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    notes: Option<Option<String>>,
}

fn default_true() -> bool {
    true
}

fn deserialize_double_option<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ValidatedGlossaryEntry {
    entry_kind: &'static str,
    source_language: &'static str,
    target_language: Option<&'static str>,
    source_text: String,
    target_text: String,
    case_sensitive: bool,
    is_active: bool,
    notes: Option<String>,
}

fn normalize_kind(raw: &str) -> Result<&'static str, &'static str> {
    let lowered = raw.trim().to_ascii_lowercase();
    ALLOWED_ENTRY_KINDS
        .iter()
        .copied()
        .find(|candidate| *candidate == lowered)
        .ok_or("entry_kind must be term, abbreviation, heading or rewrite")
}

fn normalize_lang(raw: &str, field_error: &'static str) -> Result<&'static str, &'static str> {
    let lowered = raw.trim().to_ascii_lowercase();
    ALLOWED_LANGUAGES
        .iter()
        .copied()
        .find(|candidate| *candidate == lowered)
        .ok_or(field_error)
}

#[allow(clippy::too_many_arguments)]
fn validate_glossary_entry(
    entry_kind: &str,
    source_language: Option<&str>,
    target_language: Option<&str>,
    source_text: &str,
    target_text: &str,
    case_sensitive: bool,
    is_active: bool,
    notes: Option<&str>,
) -> Result<ValidatedGlossaryEntry, &'static str> {
    let kind = normalize_kind(entry_kind)?;
    let source_lang = match source_language
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => normalize_lang(value, "source_language must be de, ru, uk, en or es")?,
        None => "de",
    };
    let target_lang = match target_language
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(normalize_lang(
            value,
            "target_language must be de, ru, uk, en or es",
        )?),
        None => None,
    };
    if matches!(kind, "term" | "heading") {
        let Some(target) = target_lang else {
            return Err("target_language is required for term and heading entries");
        };
        if target == source_lang {
            return Err("target_language must differ from source_language");
        }
    }

    let source_trimmed = source_text.trim();
    let source_chars = source_trimmed.chars().count();
    if source_chars == 0 || source_chars > MAX_SOURCE_TEXT_CHARS {
        return Err("source_text must be between 1 and 256 characters");
    }
    let target_trimmed = target_text.trim();
    let target_chars = target_trimmed.chars().count();
    if target_chars == 0 || target_chars > MAX_TARGET_TEXT_CHARS {
        return Err("target_text must be between 1 and 512 characters");
    }
    let clean_notes = match notes.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            if value.chars().count() > MAX_NOTES_CHARS {
                return Err("notes must be at most 500 characters");
            }
            Some(value.to_string())
        }
        None => None,
    };

    Ok(ValidatedGlossaryEntry {
        entry_kind: kind,
        source_language: source_lang,
        target_language: target_lang,
        source_text: source_trimmed.to_string(),
        target_text: target_trimmed.to_string(),
        case_sensitive,
        is_active,
        notes: clean_notes,
    })
}

fn err(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": code,
            "code": code,
            "message": message,
        })),
    )
        .into_response()
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|db| db.code())
        .as_deref()
        == Some("23505")
}

fn serialize_row(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "entry_kind": row.get::<String, _>("entry_kind"),
        "source_language": row.get::<String, _>("source_language"),
        "target_language": row.get::<Option<String>, _>("target_language"),
        "source_text": row.get::<String, _>("source_text"),
        "target_text": row.get::<String, _>("target_text"),
        "case_sensitive": row.get::<bool, _>("case_sensitive"),
        "is_active": row.get::<bool, _>("is_active"),
        "notes": row.get::<Option<String>, _>("notes"),
        "created_by": row.get::<Option<Uuid>, _>("created_by"),
        "updated_by": row.get::<Option<Uuid>, _>("updated_by"),
        "created_at": row.get::<DateTime<Utc>, _>("created_at"),
        "updated_at": row.get::<DateTime<Utc>, _>("updated_at"),
    })
}

/// Loads all active staff-managed glossary overrides, longest `source_text`
/// first so multi-word phrases win over shorter substrings. Returns an empty
/// vector on database errors so translation never breaks if the table is
/// temporarily unavailable.
pub(crate) async fn load_active_glossary_entries(pool: &PgPool) -> Vec<GlossaryOverrideEntry> {
    let rows = match sqlx::query(
        r#"SELECT entry_kind, source_language, target_language,
                  source_text, target_text, case_sensitive
           FROM translation_glossary_terms
           WHERE is_active = true
           ORDER BY length(source_text) DESC, created_at ASC, id ASC
           LIMIT $1"#,
    )
    .bind(MAX_ACTIVE_GLOSSARY_ENTRIES)
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(error = %error, "load active translation glossary entries");
            return Vec::new();
        }
    };

    rows.into_iter()
        .map(|row| GlossaryOverrideEntry {
            entry_kind: row.get("entry_kind"),
            source_language: row.get("source_language"),
            target_language: row.get("target_language"),
            source_text: row.get("source_text"),
            target_text: row.get("target_text"),
            case_sensitive: row.get("case_sensitive"),
        })
        .collect()
}

async fn list_glossary_terms(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListGlossaryQuery>,
) -> Response {
    if let Err(resp) = auth.require_any_capability(READ_CAPABILITIES) {
        return resp;
    }

    let entry_kind = match query
        .entry_kind
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => match normalize_kind(raw) {
            Ok(kind) => Some(kind),
            Err(message) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_error",
                    message,
                );
            }
        },
        None => None,
    };
    let source_language = match query
        .source_language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => match normalize_lang(raw, "source_language must be de, ru, uk, en or es") {
            Ok(lang) => Some(lang),
            Err(message) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_error",
                    message,
                );
            }
        },
        None => None,
    };
    let target_language = match query
        .target_language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => match normalize_lang(raw, "target_language must be de, ru, uk, en or es") {
            Ok(lang) => Some(lang),
            Err(message) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_error",
                    message,
                );
            }
        },
        None => None,
    };
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{value}%"));

    let rows = match sqlx::query(
        r#"SELECT id, entry_kind, source_language, target_language,
                  source_text, target_text, case_sensitive, is_active,
                  notes, created_by, updated_by, created_at, updated_at
           FROM translation_glossary_terms
           WHERE ($1::text IS NULL OR entry_kind = $1)
             AND ($2::text IS NULL OR source_language = $2)
             AND ($3::text IS NULL OR target_language = $3)
             AND ($4::boolean IS NULL OR is_active = $4)
             AND (
                 $5::text IS NULL
                 OR source_text ILIKE $5
                 OR target_text ILIKE $5
                 OR COALESCE(notes, '') ILIKE $5
             )
           ORDER BY is_active DESC, updated_at DESC, id DESC"#,
    )
    .bind(entry_kind)
    .bind(source_language)
    .bind(target_language)
    .bind(query.is_active)
    .bind(search.as_deref())
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "list translation glossary terms");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to load translation glossary",
            );
        }
    };

    let items: Vec<Value> = rows.iter().map(serialize_row).collect();
    let total = items.len();
    Json(json!({ "items": items, "total": total })).into_response()
}

async fn create_glossary_term(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateGlossaryRequest>,
) -> Response {
    if let Err(resp) = auth.require_any_capability(WRITE_CAPABILITIES) {
        return resp;
    }

    let validated = match validate_glossary_entry(
        &body.entry_kind,
        body.source_language.as_deref(),
        body.target_language.as_deref(),
        &body.source_text,
        &body.target_text,
        body.case_sensitive,
        body.is_active,
        body.notes.as_deref(),
    ) {
        Ok(value) => value,
        Err(message) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
                message,
            );
        }
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, "begin create translation glossary tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to create glossary entry",
            );
        }
    };

    let row = match sqlx::query(
        r#"INSERT INTO translation_glossary_terms (
               entry_kind, source_language, target_language,
               source_text, target_text, case_sensitive, is_active,
               notes, created_by, updated_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
           RETURNING id, entry_kind, source_language, target_language,
                     source_text, target_text, case_sensitive, is_active,
                     notes, created_by, updated_by, created_at, updated_at"#,
    )
    .bind(validated.entry_kind)
    .bind(validated.source_language)
    .bind(validated.target_language)
    .bind(&validated.source_text)
    .bind(&validated.target_text)
    .bind(validated.case_sensitive)
    .bind(validated.is_active)
    .bind(validated.notes.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) if is_unique_violation(&error) => {
            return err(
                StatusCode::CONFLICT,
                "translation_glossary_duplicate",
                "A glossary entry with this source text already exists for this language pair",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, "insert translation glossary term");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to create glossary entry",
            );
        }
    };

    let entry_id: Uuid = row.get("id");
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "create_translation_glossary_term",
            Some(auth.user_id),
            "translation_glossary_term",
            Some(entry_id),
            json!({
                "entry_kind": validated.entry_kind,
                "source_language": validated.source_language,
                "target_language": validated.target_language,
                "case_sensitive": validated.case_sensitive,
                "is_active": validated.is_active,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, entry_id = %entry_id, "audit create translation glossary term");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to create glossary entry",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, entry_id = %entry_id, "commit create translation glossary term");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to create glossary entry",
        );
    }

    super::text_translations::invalidate_translation_cache();
    (StatusCode::CREATED, Json(serialize_row(&row))).into_response()
}

async fn update_glossary_term(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateGlossaryRequest>,
) -> Response {
    if let Err(resp) = auth.require_any_capability(WRITE_CAPABILITIES) {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, entry_id = %id, "begin update translation glossary tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to update glossary entry",
            );
        }
    };

    let current = match sqlx::query(
        r#"SELECT entry_kind, source_language, target_language,
                  source_text, target_text, case_sensitive, is_active, notes
           FROM translation_glossary_terms
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "not_found",
                "Glossary entry not found",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, entry_id = %id, "load translation glossary term for update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to update glossary entry",
            );
        }
    };

    let next_kind = body
        .entry_kind
        .unwrap_or_else(|| current.get::<String, _>("entry_kind"));
    let next_source_lang = body
        .source_language
        .unwrap_or_else(|| current.get::<String, _>("source_language"));
    let next_target_lang = match body.target_language {
        Some(explicit) => explicit,
        None => current.get::<Option<String>, _>("target_language"),
    };
    let next_source_text = body
        .source_text
        .unwrap_or_else(|| current.get::<String, _>("source_text"));
    let next_target_text = body
        .target_text
        .unwrap_or_else(|| current.get::<String, _>("target_text"));
    let next_case_sensitive = body
        .case_sensitive
        .unwrap_or_else(|| current.get::<bool, _>("case_sensitive"));
    let next_is_active = body
        .is_active
        .unwrap_or_else(|| current.get::<bool, _>("is_active"));
    let next_notes = match body.notes {
        Some(explicit) => explicit,
        None => current.get::<Option<String>, _>("notes"),
    };

    let validated = match validate_glossary_entry(
        &next_kind,
        Some(&next_source_lang),
        next_target_lang.as_deref(),
        &next_source_text,
        &next_target_text,
        next_case_sensitive,
        next_is_active,
        next_notes.as_deref(),
    ) {
        Ok(value) => value,
        Err(message) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
                message,
            );
        }
    };

    let updated = match sqlx::query(
        r#"UPDATE translation_glossary_terms
           SET entry_kind = $2,
               source_language = $3,
               target_language = $4,
               source_text = $5,
               target_text = $6,
               case_sensitive = $7,
               is_active = $8,
               notes = $9,
               updated_by = $10
           WHERE id = $1
           RETURNING id, entry_kind, source_language, target_language,
                     source_text, target_text, case_sensitive, is_active,
                     notes, created_by, updated_by, created_at, updated_at"#,
    )
    .bind(id)
    .bind(validated.entry_kind)
    .bind(validated.source_language)
    .bind(validated.target_language)
    .bind(&validated.source_text)
    .bind(&validated.target_text)
    .bind(validated.case_sensitive)
    .bind(validated.is_active)
    .bind(validated.notes.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) if is_unique_violation(&error) => {
            return err(
                StatusCode::CONFLICT,
                "translation_glossary_duplicate",
                "A glossary entry with this source text already exists for this language pair",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, entry_id = %id, "update translation glossary term");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to update glossary entry",
            );
        }
    };

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "update_translation_glossary_term",
            Some(auth.user_id),
            "translation_glossary_term",
            Some(id),
            json!({
                "entry_kind": validated.entry_kind,
                "source_language": validated.source_language,
                "target_language": validated.target_language,
                "case_sensitive": validated.case_sensitive,
                "is_active": validated.is_active,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, entry_id = %id, "audit update translation glossary term");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to update glossary entry",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, entry_id = %id, "commit update translation glossary term");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to update glossary entry",
        );
    }

    super::text_translations::invalidate_translation_cache();
    Json(serialize_row(&updated)).into_response()
}

async fn delete_glossary_term(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(resp) = auth.require_any_capability(WRITE_CAPABILITIES) {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, entry_id = %id, "begin delete translation glossary tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to delete glossary entry",
            );
        }
    };

    let deleted = match sqlx::query(
        r#"DELETE FROM translation_glossary_terms
           WHERE id = $1
           RETURNING id, entry_kind, source_language, target_language"#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "not_found",
                "Glossary entry not found",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, entry_id = %id, "delete translation glossary term");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to delete glossary entry",
            );
        }
    };

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "delete_translation_glossary_term",
            Some(auth.user_id),
            "translation_glossary_term",
            Some(id),
            json!({
                "entry_kind": deleted.get::<String, _>("entry_kind"),
                "source_language": deleted.get::<String, _>("source_language"),
                "target_language": deleted.get::<Option<String>, _>("target_language"),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, entry_id = %id, "audit delete translation glossary term");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to delete glossary entry",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, entry_id = %id, "commit delete translation glossary term");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to delete glossary entry",
        );
    }

    super::text_translations::invalidate_translation_cache();
    Json(json!({ "ok": true })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_glossary_entry_enforces_kinds_languages_and_target_requirements() {
        let term = validate_glossary_entry(
            " TERM ",
            Some(" DE "),
            Some(" ES "),
            "  Knie-TEP  ",
            "  prótesis total de rodilla  ",
            true,
            true,
            Some("  Orthopädie "),
        )
        .unwrap();
        assert_eq!(term.entry_kind, "term");
        assert_eq!(term.source_language, "de");
        assert_eq!(term.target_language, Some("es"));
        assert_eq!(term.source_text, "Knie-TEP");
        assert_eq!(term.target_text, "prótesis total de rodilla");
        assert_eq!(term.notes.as_deref(), Some("Orthopädie"));

        // Heading requires target_language != source_language.
        assert!(
            validate_glossary_entry(
                "heading",
                Some("de"),
                None,
                "Befund",
                "Hallazgo",
                false,
                true,
                None
            )
            .is_err()
        );
        assert!(
            validate_glossary_entry(
                "term",
                Some("de"),
                Some("de"),
                "Befund",
                "Befund",
                false,
                true,
                None
            )
            .is_err()
        );

        // Abbreviations and rewrites allow NULL/empty target_language (apply to all targets).
        let abbr = validate_glossary_entry(
            "abbreviation",
            None,
            Some("  "),
            "BWS",
            "Brustwirbelsäule",
            true,
            true,
            None,
        )
        .unwrap();
        assert_eq!(abbr.source_language, "de");
        assert_eq!(abbr.target_language, None);

        let rewrite = validate_glossary_entry(
            "rewrite",
            Some("de"),
            None,
            "abgeschlagen",
            "sehr müde",
            false,
            true,
            None,
        )
        .unwrap();
        assert_eq!(rewrite.entry_kind, "rewrite");
        assert_eq!(rewrite.target_language, None);

        // Reject invalid kind, unsupported language, empty or oversized strings.
        assert!(
            validate_glossary_entry("regex", Some("de"), Some("ru"), "a", "b", false, true, None)
                .is_err()
        );
        assert!(
            validate_glossary_entry("term", Some("fr"), Some("ru"), "a", "b", false, true, None)
                .is_err()
        );
        assert!(
            validate_glossary_entry("term", Some("de"), Some("fr"), "a", "b", false, true, None)
                .is_err()
        );
        assert!(
            validate_glossary_entry(
                "term",
                Some("de"),
                Some("ru"),
                "   ",
                "b",
                false,
                true,
                None
            )
            .is_err()
        );
        assert!(
            validate_glossary_entry(
                "term",
                Some("de"),
                Some("ru"),
                &"a".repeat(MAX_SOURCE_TEXT_CHARS + 1),
                "b",
                false,
                true,
                None,
            )
            .is_err()
        );
        assert!(
            validate_glossary_entry(
                "term",
                Some("de"),
                Some("ru"),
                "a",
                "b",
                false,
                true,
                Some(&"n".repeat(MAX_NOTES_CHARS + 1)),
            )
            .is_err()
        );
    }

    #[test]
    fn glossary_capabilities_match_expected_role_matrix() {
        use gmed_domain::role::Role;

        let expected_read = [
            Role::Ceo,
            Role::CeoAssistant,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::ItAdmin,
        ];
        let expected_write = [
            Role::Ceo,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::ItAdmin,
        ];
        let all_roles = [
            Role::Ceo,
            Role::CeoAssistant,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Concierge,
            Role::Billing,
            Role::Sales,
            Role::ItAdmin,
            Role::Patient,
        ];

        for role in all_roles {
            let can_read = READ_CAPABILITIES.iter().any(|cap| role.can(*cap));
            let can_write = WRITE_CAPABILITIES.iter().any(|cap| role.can(*cap));
            assert_eq!(
                can_read,
                expected_read.contains(&role),
                "unexpected read access for {role:?}"
            );
            assert_eq!(
                can_write,
                expected_write.contains(&role),
                "unexpected write access for {role:?}"
            );
        }
    }
}
