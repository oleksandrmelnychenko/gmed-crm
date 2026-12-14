use super::*;

#[derive(Deserialize)]
pub(super) struct ListInterpreterProfilesQuery {
    pub(super) status: Option<String>,
    pub(super) contract_type: Option<String>,
    pub(super) search: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateStandaloneInterpreterProfile {
    pub(super) name: String,
    pub(super) email: Option<String>,
    pub(super) profile: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct ReplaceInterpreterLanguages {
    pub(super) languages: Vec<InterpreterLanguageInput>,
}

#[derive(Deserialize)]
pub(super) struct InterpreterLanguageInput {
    #[serde(alias = "languageCode")]
    pub(super) language_code: String,
    #[serde(alias = "languageLabel")]
    pub(super) language_label: Option<String>,
    pub(super) proficiency: Option<String>,
    #[serde(alias = "cefrLevel", alias = "level")]
    pub(super) cefr_level: Option<String>,
    pub(super) specialization: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InterpreterProfileKind {
    User,
    Standalone,
}

pub(super) fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value
        .map(|raw| raw.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_optional_query_enum(
    value: Option<String>,
    allowed: &[&str],
    error_message: &str,
) -> Result<Option<String>, axum::response::Response> {
    let Some(value) = normalize_optional_text(value) else {
        return Ok(None);
    };
    if allowed.contains(&value.as_str()) {
        Ok(Some(value))
    } else {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, error_message))
    }
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(super) fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}
