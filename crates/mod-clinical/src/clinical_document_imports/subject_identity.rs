use super::*;

pub(super) const IMPORT_ROLES: &[Role] = &[Role::Ceo, Role::PatientManager];

pub(super) const IMPORT_READ_ROLES: &[Role] =
    &[Role::Ceo, Role::PatientManager, Role::CeoAssistant];

pub(super) const UNSUPPORTED_IMPORT_FILE: &str =
    "Clinical import supports only PDF, PNG, and JPEG documents";

pub(super) const MAX_IMPORT_FILE_BYTES: usize = 25 * 1024 * 1024;

pub(super) fn validate_clinical_import_file(
    original_filename: Option<&str>,
    mime_type: Option<&str>,
    data: &[u8],
) -> Result<(), &'static str> {
    let mime_type = mime_type
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        mime_type.as_str(),
        "application/pdf" | "image/png" | "image/jpeg"
    ) {
        return Err(UNSUPPORTED_IMPORT_FILE);
    }

    let validated_mime =
        validate_upload_magic_bytes(original_filename, Some(mime_type.as_str()), data)?
            .ok_or(UNSUPPORTED_IMPORT_FILE)?;
    if matches!(
        validated_mime.as_str(),
        "application/pdf" | "image/png" | "image/jpeg"
    ) {
        Ok(())
    } else {
        Err(UNSUPPORTED_IMPORT_FILE)
    }
}

#[derive(Deserialize)]
pub(super) struct CreateImportRequest {
    pub(super) document_id: Uuid,
}

#[derive(Deserialize)]
pub(super) struct CompleteImportRequest {
    pub(super) reviewed_draft: Value,
}

#[derive(Deserialize)]
pub(super) struct PrepareImportRequest {
    pub(super) reviewed_draft: Value,
    #[serde(default)]
    pub(super) source_country: Option<String>,
    #[serde(default)]
    pub(super) patient_identity_confirmed: bool,
    pub(super) candidate_payloads: Value,
}

#[derive(Deserialize)]
pub(super) struct ParsedDocumentSubject {
    pub(super) status: String,
    pub(super) conflict: bool,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) birth_date: Option<String>,
    pub(super) patient_identifier: Option<String>,
    pub(super) patient_identifier_namespace: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SubjectIdentityDecision {
    Missing,
    Matched,
    MatchedGermanVariant,
    NameConfirmationRequired,
    ConfirmedNameMismatch,
    ProfileIncomplete,
    ConfirmedProfileIncomplete,
    HardMismatch,
    ConfirmationWithoutSubject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IdentityNameMatch {
    Unavailable,
    Exact,
    GermanVariant,
    Mismatch,
}

pub(super) fn is_identity_title_token(value: &str) -> bool {
    matches!(
        value,
        "dr" | "dent"
            | "dipl"
            | "doktor"
            | "frau"
            | "fraulein"
            | "fräulein"
            | "habil"
            | "herr"
            | "herrn"
            | "med"
            | "md"
            | "nat"
            | "patient"
            | "patientin"
            | "phd"
            | "prof"
            | "professor"
            | "rer"
    )
}

pub(super) fn normalize_identity_name(value: &str, nfkc: impl Fn(&str) -> String) -> String {
    let lowered = nfkc(value).to_lowercase();
    let normalized_punctuation = lowered
        .chars()
        .map(|character| match character {
            '\u{2018}' | '\u{2019}' | '\u{02bc}' | '\'' | '`' | '´' | '.' | ',' | '_' | '-'
            | '/' => ' ',
            _ => character,
        })
        .collect::<String>();
    let mut tokens = normalized_punctuation.split_whitespace().peekable();
    while tokens
        .peek()
        .is_some_and(|token| is_identity_title_token(token))
    {
        tokens.next();
    }
    tokens.collect::<Vec<_>>().join(" ")
}

pub(super) fn german_canonical_identity_name(value: &str, nfkc: impl Fn(&str) -> String) -> String {
    normalize_identity_name(value, nfkc)
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss")
}

pub(super) fn compare_identity_name_part(
    subject: Option<&str>,
    patient: &str,
    nfkc: impl Fn(&str) -> String + Copy,
) -> IdentityNameMatch {
    let subject = subject
        .map(|value| normalize_identity_name(value, nfkc))
        .unwrap_or_default();
    let patient = normalize_identity_name(patient, nfkc);
    if subject.is_empty() || patient.is_empty() {
        return IdentityNameMatch::Unavailable;
    }
    if subject == patient {
        return IdentityNameMatch::Exact;
    }
    if german_canonical_identity_name(&subject, nfkc)
        == german_canonical_identity_name(&patient, nfkc)
    {
        return IdentityNameMatch::GermanVariant;
    }
    IdentityNameMatch::Mismatch
}

pub(super) fn compare_identity_names(
    subject_first_name: Option<&str>,
    subject_last_name: Option<&str>,
    patient_first_name: &str,
    patient_last_name: &str,
    nfkc: impl Fn(&str) -> String + Copy,
) -> IdentityNameMatch {
    let first = compare_identity_name_part(subject_first_name, patient_first_name, nfkc);
    let last = compare_identity_name_part(subject_last_name, patient_last_name, nfkc);
    let has_both_names = subject_first_name
        .is_some_and(|value| !normalize_identity_name(value, nfkc).is_empty())
        && subject_last_name.is_some_and(|value| !normalize_identity_name(value, nfkc).is_empty())
        && !normalize_identity_name(patient_first_name, nfkc).is_empty()
        && !normalize_identity_name(patient_last_name, nfkc).is_empty();

    if has_both_names
        && (matches!(first, IdentityNameMatch::Mismatch)
            || matches!(last, IdentityNameMatch::Mismatch))
    {
        let swapped_first = compare_identity_name_part(subject_first_name, patient_last_name, nfkc);
        let swapped_last = compare_identity_name_part(subject_last_name, patient_first_name, nfkc);
        if matches!(
            swapped_first,
            IdentityNameMatch::Exact | IdentityNameMatch::GermanVariant
        ) && matches!(
            swapped_last,
            IdentityNameMatch::Exact | IdentityNameMatch::GermanVariant
        ) {
            return IdentityNameMatch::GermanVariant;
        }
    }

    if matches!(first, IdentityNameMatch::Mismatch) || matches!(last, IdentityNameMatch::Mismatch) {
        IdentityNameMatch::Mismatch
    } else if matches!(first, IdentityNameMatch::GermanVariant)
        || matches!(last, IdentityNameMatch::GermanVariant)
    {
        IdentityNameMatch::GermanVariant
    } else if matches!(first, IdentityNameMatch::Exact) && matches!(last, IdentityNameMatch::Exact)
    {
        IdentityNameMatch::Exact
    } else {
        IdentityNameMatch::Unavailable
    }
}

pub(super) fn patient_identity_name_is_placeholder(
    first_name: &str,
    last_name: &str,
    nfkc: impl Fn(&str) -> String + Copy,
) -> bool {
    let first_name = normalize_identity_name(first_name, nfkc).replace(' ', "");
    let last_name = normalize_identity_name(last_name, nfkc).replace(' ', "");
    if first_name.is_empty() || last_name.is_empty() {
        return true;
    }
    first_name.len() >= 4
        && last_name.len() >= 4
        && first_name
            .chars()
            .all(|character| character.is_ascii_digit())
        && last_name
            .chars()
            .all(|character| character.is_ascii_digit())
}

pub(super) fn normalize_patient_identifier(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
pub(super) fn evaluate_document_subject_identity(
    stored_draft: &Value,
    patient_first_name: &str,
    patient_last_name: &str,
    patient_birth_date: chrono::NaiveDate,
    patient_identifier: &str,
    patient_identity_confirmed: bool,
) -> SubjectIdentityDecision {
    evaluate_document_subject_identity_with_nfkc(
        stored_draft,
        patient_first_name,
        patient_last_name,
        patient_birth_date,
        patient_identifier,
        patient_identity_confirmed,
        str::to_string,
    )
}

pub(super) fn evaluate_document_subject_identity_with_nfkc(
    stored_draft: &Value,
    patient_first_name: &str,
    patient_last_name: &str,
    patient_birth_date: chrono::NaiveDate,
    patient_identifier: &str,
    patient_identity_confirmed: bool,
    nfkc: impl Fn(&str) -> String + Copy,
) -> SubjectIdentityDecision {
    let patient_profile_incomplete =
        patient_identity_name_is_placeholder(patient_first_name, patient_last_name, nfkc);
    let Some(subject_value) = stored_draft.get("subject") else {
        return if patient_identity_confirmed {
            if patient_profile_incomplete {
                SubjectIdentityDecision::ConfirmedProfileIncomplete
            } else {
                SubjectIdentityDecision::ConfirmationWithoutSubject
            }
        } else if patient_profile_incomplete {
            SubjectIdentityDecision::ProfileIncomplete
        } else {
            SubjectIdentityDecision::Missing
        };
    };
    if subject_value.is_null() {
        return if patient_identity_confirmed {
            if patient_profile_incomplete {
                SubjectIdentityDecision::ConfirmedProfileIncomplete
            } else {
                SubjectIdentityDecision::ConfirmationWithoutSubject
            }
        } else if patient_profile_incomplete {
            SubjectIdentityDecision::ProfileIncomplete
        } else {
            SubjectIdentityDecision::Missing
        };
    }
    let Ok(subject) = serde_json::from_value::<ParsedDocumentSubject>(subject_value.clone()) else {
        return SubjectIdentityDecision::HardMismatch;
    };
    if subject.conflict || subject.status != "extracted" {
        return SubjectIdentityDecision::HardMismatch;
    }
    let subject_birth_date = subject
        .birth_date
        .as_deref()
        .filter(|value| !value.trim().is_empty());
    if let Some(birth_date) = subject_birth_date {
        let Ok(birth_date) = chrono::NaiveDate::parse_from_str(birth_date, "%Y-%m-%d") else {
            return SubjectIdentityDecision::HardMismatch;
        };
        if birth_date != patient_birth_date {
            return SubjectIdentityDecision::HardMismatch;
        }
    }
    let subject_identifier = subject
        .patient_identifier
        .as_deref()
        .filter(|value| !value.trim().is_empty());
    let identifier_namespace = subject
        .patient_identifier_namespace
        .as_deref()
        .unwrap_or("source_document");
    if subject_identifier.is_some()
        && !matches!(identifier_namespace, "source_document" | "gmed_patient_id")
    {
        return SubjectIdentityDecision::HardMismatch;
    }
    let identifier_mismatch = subject_identifier.is_some_and(|value| {
        normalize_patient_identifier(value) != normalize_patient_identifier(patient_identifier)
    });
    if identifier_namespace == "gmed_patient_id" && identifier_mismatch {
        return SubjectIdentityDecision::HardMismatch;
    }
    let subject_first_name = subject
        .first_name
        .as_deref()
        .filter(|value| !value.trim().is_empty());
    let subject_last_name = subject
        .last_name
        .as_deref()
        .filter(|value| !value.trim().is_empty());
    let name_match = compare_identity_names(
        subject_first_name,
        subject_last_name,
        patient_first_name,
        patient_last_name,
        nfkc,
    );
    if patient_profile_incomplete {
        return if patient_identity_confirmed {
            SubjectIdentityDecision::ConfirmedProfileIncomplete
        } else {
            SubjectIdentityDecision::ProfileIncomplete
        };
    }
    if matches!(name_match, IdentityNameMatch::Mismatch) {
        if patient_identity_confirmed {
            SubjectIdentityDecision::ConfirmedNameMismatch
        } else {
            SubjectIdentityDecision::NameConfirmationRequired
        }
    } else if matches!(name_match, IdentityNameMatch::GermanVariant) {
        SubjectIdentityDecision::MatchedGermanVariant
    } else if subject_birth_date.is_some()
        || (identifier_namespace == "gmed_patient_id" && subject_identifier.is_some())
        || matches!(name_match, IdentityNameMatch::Exact)
    {
        SubjectIdentityDecision::Matched
    } else if patient_identity_confirmed {
        SubjectIdentityDecision::ConfirmationWithoutSubject
    } else {
        SubjectIdentityDecision::Missing
    }
}

pub(super) async fn ensure_access<D: ClinicalDocumentImportsDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    auth.require_any_role(IMPORT_READ_ROLES)?;
    match deps.has_patient_access(state, auth, patient_id).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(response) => Err(response),
    }
}

pub(super) async fn ensure_write_access<D: ClinicalDocumentImportsDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    auth.require_any_role(IMPORT_ROLES)?;
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    match deps.has_patient_edit_access(state, auth, patient_id).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(response) => Err(response),
    }
}

pub(super) async fn ensure_document_access<D: ClinicalDocumentImportsDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    require_use: bool,
) -> Result<(), axum::response::Response> {
    let allowed = if require_use {
        deps.current_user_can_use_document(state, auth, document_id)
            .await?
    } else {
        deps.current_user_can_view_document(state, auth, document_id)
            .await?
    };
    if allowed {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AbandonImportRequest {
    pub(super) reason: String,
}

pub(super) async fn fetch_import(
    state: &AppState,
    patient_id: Uuid,
    import_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "{} WHERE i.id = $1 AND i.patient_id = $2 AND i.deleted_at IS NULL",
        import_select()
    )))
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, import_id = %import_id, "load clinical document import");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load import")
    })
}

pub(super) fn import_select() -> &'static str {
    r#"SELECT i.id, i.patient_id, i.document_id, i.status, i.document_type,
              i.source_language, i.parser_version, i.draft, i.reviewed_draft,
              i.prepared_source_country, i.prepared_patient_identity_confirmed,
              i.prepared_identity_gate_version, i.prepared_at,
              i.applied_counts, i.error_message, i.worker_id, i.requested_by, i.reviewed_by,
              i.applied_by, i.locked_at, i.completed_at, i.applied_at,
              i.created_at, i.updated_at, i.force_reextract, i.replaces_import_id,
              i.attempts, i.abandoned_at, i.abandon_reason,
              COALESCE(NULLIF(BTRIM(d.auto_name), ''), d.original_filename) AS document_name, d.mime_type
       FROM clinical_document_imports i
       JOIN documents d ON d.id = i.document_id"#
}

pub(super) fn import_list_select() -> &'static str {
    r#"SELECT i.id, i.patient_id, i.document_id, i.status, i.document_type,
              i.source_language, i.parser_version, i.applied_counts, i.error_message,
              i.prepared_source_country, i.prepared_patient_identity_confirmed,
              i.prepared_identity_gate_version, i.prepared_at,
              i.completed_at, i.applied_at, i.created_at, i.updated_at,
              i.force_reextract, i.replaces_import_id,
              i.attempts, i.abandoned_at, i.abandon_reason,
              COALESCE(jsonb_array_length(i.draft->'candidates'), 0)::bigint AS candidate_count,
              COALESCE(NULLIF(BTRIM(d.auto_name), ''), d.original_filename) AS document_name, d.mime_type
       FROM clinical_document_imports i
       JOIN documents d ON d.id = i.document_id"#
}

pub(super) fn import_summary_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "patient_id": row.get::<Uuid, _>("patient_id"),
        "document_id": row.get::<Uuid, _>("document_id"),
        "document_name": row.try_get::<String, _>("document_name").ok(),
        "mime_type": row.try_get::<String, _>("mime_type").ok(),
        "status": row.get::<String, _>("status"),
        "document_type": row.get::<Option<String>, _>("document_type"),
        "source_language": row.get::<Option<String>, _>("source_language"),
        "parser_version": row.get::<Option<String>, _>("parser_version"),
        "candidate_count": row.get::<i64, _>("candidate_count"),
        "prepared_source_country": row.get::<Option<String>, _>("prepared_source_country"),
        "prepared_patient_identity_confirmed": row.get::<bool, _>("prepared_patient_identity_confirmed"),
        "prepared_identity_gate_version": row.get::<i16, _>("prepared_identity_gate_version"),
        "prepared_at": row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepared_at"),
        "applied_counts": row.get::<Value, _>("applied_counts"),
        "error_message": row.get::<Option<String>, _>("error_message"),
        "completed_at": row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at"),
        "applied_at": row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("applied_at"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
        "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at"),
        "force_reextract": row.try_get::<bool, _>("force_reextract").unwrap_or(false),
        "replaces_import_id": row.try_get::<Option<Uuid>, _>("replaces_import_id").unwrap_or_default(),
        "attempts": row.try_get::<i32, _>("attempts").unwrap_or(0),
        "abandoned_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("abandoned_at").unwrap_or_default(),
        "abandon_reason": row.try_get::<Option<String>, _>("abandon_reason").unwrap_or_default(),
    })
}

pub(super) fn import_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "patient_id": row.get::<Uuid, _>("patient_id"),
        "document_id": row.get::<Uuid, _>("document_id"),
        "document_name": row.try_get::<String, _>("document_name").ok(),
        "mime_type": row.try_get::<String, _>("mime_type").ok(),
        "status": row.get::<String, _>("status"),
        "document_type": row.get::<Option<String>, _>("document_type"),
        "source_language": row.get::<Option<String>, _>("source_language"),
        "parser_version": row.get::<Option<String>, _>("parser_version"),
        "draft": row.get::<Value, _>("draft"),
        "reviewed_draft": row.get::<Option<Value>, _>("reviewed_draft"),
        "prepared_source_country": row.try_get::<Option<String>, _>("prepared_source_country").unwrap_or_default(),
        "prepared_patient_identity_confirmed": row.try_get::<bool, _>("prepared_patient_identity_confirmed").unwrap_or(false),
        "prepared_identity_gate_version": row.try_get::<i16, _>("prepared_identity_gate_version").unwrap_or(0),
        "prepared_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepared_at").unwrap_or_default(),
        "applied_counts": row.get::<Value, _>("applied_counts"),
        "error_message": row.get::<Option<String>, _>("error_message"),
        "requested_by": row.get::<Uuid, _>("requested_by"),
        "reviewed_by": row.get::<Option<Uuid>, _>("reviewed_by"),
        "applied_by": row.get::<Option<Uuid>, _>("applied_by"),
        "locked_at": row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("locked_at"),
        "completed_at": row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at"),
        "applied_at": row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("applied_at"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
        "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at"),
        "force_reextract": row.try_get::<bool, _>("force_reextract").unwrap_or(false),
        "replaces_import_id": row.try_get::<Option<Uuid>, _>("replaces_import_id").unwrap_or_default(),
        "attempts": row.try_get::<i32, _>("attempts").unwrap_or(0),
        "abandoned_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("abandoned_at").unwrap_or_default(),
        "abandon_reason": row.try_get::<Option<String>, _>("abandon_reason").unwrap_or_default(),
    })
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(json!({ "error": message }))).into_response()
}
