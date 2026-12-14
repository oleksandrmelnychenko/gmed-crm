use super::*;

pub(super) const MAX_DOCUMENT_TRANSLATION_TEXT_CHARS: usize = 300_000;

pub(super) async fn authorize_document_translation(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
) -> Result<sqlx::postgres::PgRow, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ])?;
    let (assignment_set, row) = tokio::try_join!(
        load_assignment_set(state, auth),
        fetch_document_row(state, document_id, auth.user_id),
    )?;
    let row = row.ok_or_else(|| err(StatusCode::NOT_FOUND, "Document not found"))?;
    let baseline_view = can_view_document_row(auth, &row, &assignment_set);
    let (can_view, can_use) = tokio::try_join!(
        document_row_capability_allowed(state, auth, &row, AccessCapability::View, baseline_view),
        document_row_capability_allowed(state, auth, &row, AccessCapability::Use, baseline_view),
    )?;
    if !can_view || !can_use {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(row)
}

pub(super) fn document_translation_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "document_id": row.try_get::<Uuid, _>("document_id").unwrap_or_else(|_| Uuid::nil()),
        "source_language": row.try_get::<Option<String>, _>("source_language").unwrap_or_default(),
        "target_language": row.try_get::<String, _>("target_language").unwrap_or_default(),
        "provider": row.try_get::<String, _>("provider").unwrap_or_default(),
        "translated_text": row.try_get::<String, _>("translated_text").unwrap_or_default(),
        "characters": row.try_get::<i32, _>("characters").unwrap_or_default(),
        "translated_document_id": row.try_get::<Option<Uuid>, _>("translated_document_id").unwrap_or_default(),
        "translated_document_name": row.try_get::<Option<String>, _>("translated_document_name").unwrap_or_default(),
        "created_by": row.try_get::<Uuid, _>("created_by").unwrap_or_else(|_| Uuid::nil()),
        "created_by_name": row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").unwrap_or_else(|_| chrono::Utc::now()),
    })
}

pub(super) const DOCUMENT_TRANSLATION_SELECT: &str = r#"SELECT dt.id, dt.document_id, dt.source_language, dt.target_language, dt.provider,
              dt.translated_text, dt.characters, dt.translated_document_id, dt.created_by, dt.created_at,
              translated_document.auto_name AS translated_document_name,
              creator.name AS created_by_name
       FROM document_translations dt
       LEFT JOIN documents translated_document ON translated_document.id = dt.translated_document_id
       LEFT JOIN users creator ON creator.id = dt.created_by"#;

pub(super) async fn list_document_translations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = authorize_document_translation(&state, &auth, id).await {
        return resp;
    }
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{DOCUMENT_TRANSLATION_SELECT}\n       WHERE dt.document_id = $1\n       ORDER BY dt.created_at DESC\n       LIMIT 200"
    )))
    .bind(id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "list document translations");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load document translations",
            );
        }
    };
    Json(
        rows.iter()
            .map(document_translation_json)
            .collect::<Vec<_>>(),
    )
    .into_response()
}

pub(super) async fn document_translation_source_text(
    state: &AppState,
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
) -> Result<String, axum::response::Response> {
    if let Some(text) = row
        .try_get::<Option<String>, _>("generated_manual_text")
        .unwrap_or_default()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        return Ok(text);
    }
    let stored = row
        .try_get::<Option<String>, _>("extracted_text")
        .unwrap_or_default()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let status = row
        .try_get::<String, _>("text_extraction_status")
        .unwrap_or_else(|_| "not_started".to_string());
    if status == "completed"
        && let Some(text) = stored
    {
        return Ok(text);
    }
    let document_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
    let Some(storage_key) = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document file is not available for text extraction",
        ));
    };
    let result = extract_document_text_and_store(
        state,
        document_id,
        row.try_get::<Option<String>, _>("original_filename")
            .unwrap_or_default()
            .as_deref(),
        row.try_get::<Option<String>, _>("mime_type")
            .unwrap_or_default()
            .as_deref(),
        storage_key.as_str(),
        auth.user_id,
    )
    .await?;
    match result {
        DocumentTextExtractionResult::Completed { extracted_text, .. }
            if !extracted_text.trim().is_empty() =>
        {
            Ok(extracted_text.trim().to_string())
        }
        DocumentTextExtractionResult::Completed { .. } => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The document contains no recognizable text to translate",
        )),
        DocumentTextExtractionResult::Unsupported { message, .. }
        | DocumentTextExtractionResult::Failed { message, .. } => {
            Err(err(StatusCode::UNPROCESSABLE_ENTITY, message))
        }
    }
}

pub(super) async fn document_translation_protected_terms(
    state: &AppState,
    document_id: Uuid,
) -> Vec<String> {
    let rows = sqlx::query_scalar::<_, Option<String>>(
        r#"WITH d AS (SELECT patient_id, lead_id FROM documents WHERE id = $1)
           SELECT unnest(ARRAY[
                      p.first_name, p.last_name, concat_ws(' ', p.first_name, p.last_name),
                      p.address_supplement, p.address_street, p.address_city, concat_ws(' ', p.address_zip, p.address_city),
                      p.email
                  ])
           FROM d JOIN patients p ON p.id = d.patient_id
           UNION ALL
           SELECT unnest(ARRAY[
                      l.first_name, l.last_name, concat_ws(' ', l.first_name, l.last_name),
                      l.address_supplement, l.street_address, l.city, concat_ws(' ', l.zip_code, l.city), l.email
                  ])
           FROM d JOIN leads l ON l.id = d.lead_id
           UNION ALL
           SELECT value #>> '{}'
           FROM system_settings
           WHERE key IN ('agency_name', 'agency_care_of', 'agency_address')"#,
    )
    .bind(document_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_else(|error| {
        tracing::warn!(error = %error, document_id = %document_id, "load protected translation terms");
        Vec::new()
    });
    crate::services::machine_translation::normalize_protected_terms(rows.into_iter().flatten())
}

pub(super) async fn preview_document_translation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<PreviewDocumentTranslation>,
) -> axum::response::Response {
    use crate::services::machine_translation::{
        MAX_SOURCE_CHARS, MachineTranslationError, normalize_language,
    };

    let row = match authorize_document_translation(&state, &auth, id).await {
        Ok(row) => row,
        Err(resp) => return resp,
    };
    if !check_document_mt_rate_limit(auth.user_id) {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many machine translation draft requests; try again shortly",
        );
    }
    let capability = state.machine_translation.capability();
    if !capability.external_calls_enabled {
        return err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Machine translation is not configured on this server",
        );
    }
    let Ok(target_language) = normalize_language(&body.target_language) else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Machine translation does not support the requested language",
        );
    };
    let source_language = match body
        .source_language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(normalize_language)
    {
        None => None,
        Some(Ok(language)) => Some(language),
        Some(Err(_)) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Machine translation does not support the selected source language",
            );
        }
    };
    if source_language == Some(target_language) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Source and target language must differ",
        );
    }
    let source_text = match document_translation_source_text(&state, &auth, &row).await {
        Ok(text) => text,
        Err(resp) => return resp,
    };
    if source_text.chars().count() > MAX_SOURCE_CHARS {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Source text is too long for a machine translation draft",
        );
    }

    let _mt_permit = match tokio::time::timeout(
        DOCUMENT_MT_SLOT_WAIT,
        DOCUMENT_MT_SLOTS
            .get_or_init(|| tokio::sync::Semaphore::new(2))
            .acquire(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        Ok(Err(_)) => {
            return err(
                StatusCode::SERVICE_UNAVAILABLE,
                "Machine translation is unavailable on this server",
            );
        }
        Err(_) => {
            return err(
                StatusCode::TOO_MANY_REQUESTS,
                "The machine translation service is busy; try again later",
            );
        }
    };

    let protected = document_translation_protected_terms(&state, id).await;
    let glossary =
        crate::routes::translation_glossary::load_active_glossary_entries(&state.db).await;
    let translation = match state
        .machine_translation
        .translate_protected_with_glossary(
            &source_text,
            source_language,
            target_language,
            &protected,
            &glossary,
        )
        .await
    {
        Ok(translation) => translation,
        Err(error) => {
            tracing::warn!(
                document_id = %id,
                error_code = error.code(),
                "document machine translation failed"
            );
            let (status, message) = match error {
                MachineTranslationError::UnsupportedLanguage => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Machine translation does not support this language pair",
                ),
                MachineTranslationError::EmptyText | MachineTranslationError::TooLarge => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "The document text cannot be sent for machine translation",
                ),
                MachineTranslationError::Busy | MachineTranslationError::UpstreamStatus(429) => (
                    StatusCode::TOO_MANY_REQUESTS,
                    "The machine translation service is busy; try again later",
                ),
                MachineTranslationError::Timeout | MachineTranslationError::UpstreamStatus(504) => {
                    (
                        StatusCode::GATEWAY_TIMEOUT,
                        "The machine translation request timed out; try again or split the text",
                    )
                }
                MachineTranslationError::UpstreamStatus(503) => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "The machine translation service is busy; try again later",
                ),
                MachineTranslationError::Unavailable => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Machine translation is not configured on this server",
                ),
                _ => (
                    StatusCode::BAD_GATEWAY,
                    "The machine translation provider did not return a draft",
                ),
            };
            return err(status, message);
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "preview_document_translation",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "provider": capability.provider,
            "source_language": source_language,
            "detected_source_language": translation.detected_source_language.clone(),
            "target_language": target_language,
            "characters": translation.characters,
        }),
    ));

    (
        mt_no_store_headers(),
        Json(json!({
            "provider": capability.provider,
            "source_language": source_language,
            "detected_source_language": translation.detected_source_language,
            "target_language": target_language,
            "characters": translation.characters,
            "source_text": source_text,
            "translated_text": translation.text,
        })),
    )
        .into_response()
}

pub(super) async fn create_document_translation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateDocumentTranslation>,
) -> axum::response::Response {
    let row = match authorize_document_translation(&state, &auth, id).await {
        Ok(row) => row,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_document_export_access(&state, &auth, &row).await {
        return resp;
    }
    let Some(target_language) = normalize_translation_source_language(Some(&body.target_language))
        .filter(|language| *language != "de-ru")
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown translation target language",
        );
    };
    let source_language = match body
        .source_language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(value) => match normalize_translation_source_language(Some(value)) {
            Some(language) => Some(language),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown translation source language",
                );
            }
        },
    };
    let translated_text = body.translated_text.trim().to_string();
    if translated_text.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Translated text is required",
        );
    }
    if translated_text.chars().count() > MAX_DOCUMENT_TRANSLATION_TEXT_CHARS {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Translated text is too long",
        );
    }
    let source_text = body
        .source_text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if source_text
        .as_ref()
        .is_some_and(|value| value.chars().count() > MAX_DOCUMENT_TRANSLATION_TEXT_CHARS)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Source text is too long");
    }
    let provider = match body.provider.as_deref().map(str::trim) {
        None | Some("") | Some("manual") => "manual",
        Some("local") => "local",
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unknown translation provider",
            );
        }
    };
    let characters = i32::try_from(
        source_text
            .as_deref()
            .map(|value| value.chars().count())
            .unwrap_or(0),
    )
    .unwrap_or(i32::MAX);
    if let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        && let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
            &state,
            patient_id,
            "filing the translated document",
        )
        .await
    {
        return resp;
    }

    let translation_id: Uuid = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO document_translations (
                document_id, source_language, target_language, provider,
                source_text, translated_text, characters, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(id)
    .bind(source_language)
    .bind(target_language)
    .bind(provider)
    .bind(source_text.as_deref())
    .bind(translated_text.as_str())
    .bind(characters)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(translation_id) => translation_id,
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "create document translation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save document translation",
            );
        }
    };

    let translated_document_id = match create_translated_document_from_translation(
        &state,
        auth.user_id,
        translation_id,
        &row,
        source_language,
        target_language,
        provider,
        translated_text.as_str(),
        source_text.as_deref(),
        body.auto_name.as_deref(),
    )
    .await
    {
        Ok(document_id) => document_id,
        Err(resp) => return resp,
    };
    if let Err(e) =
        sqlx::query("UPDATE document_translations SET translated_document_id = $2 WHERE id = $1")
            .bind(translation_id)
            .bind(translated_document_id)
            .execute(&state.db)
            .await
    {
        tracing::error!(error = %e, translation_id = %translation_id, "link translated document");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link the translated document",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "create_document_translation",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "translation_id": translation_id,
            "provider": provider,
            "source_language": source_language,
            "target_language": target_language,
            "translated_document_id": translated_document_id,
        }),
    ));

    let response_row = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{DOCUMENT_TRANSLATION_SELECT}\n       WHERE dt.id = $1"
    )))
    .bind(translation_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, translation_id = %translation_id, "reload document translation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load document translation",
            );
        }
    };
    Json(document_translation_json(&response_row)).into_response()
}

pub(super) fn translation_language_name(language: Option<&str>, in_language: &str) -> &'static str {
    match (in_language, language) {
        ("ru", Some("de")) => "немецкого",
        ("ru", Some("ru")) => "русского",
        ("ru", Some("uk")) => "украинского",
        ("ru", Some("en")) => "английского",
        ("ru", _) => "исходного языка",
        ("uk", Some("de")) => "німецької",
        ("uk", Some("ru")) => "російської",
        ("uk", Some("uk")) => "української",
        ("uk", Some("en")) => "англійської",
        ("uk", _) => "мови оригіналу",
        ("en", Some("de")) => "German",
        ("en", Some("ru")) => "Russian",
        ("en", Some("uk")) => "Ukrainian",
        ("en", Some("en")) => "English",
        ("en", _) => "the source language",
        (_, Some("de")) => "Deutsch",
        (_, Some("ru")) => "Russisch",
        (_, Some("uk")) => "Ukrainisch",
        (_, Some("en")) => "Englisch",
        (_, _) => "Ausgangssprache",
    }
}

pub(super) fn translation_pdf_heading(
    source_language: Option<&str>,
    target_language: &str,
) -> String {
    match target_language {
        "ru" => format!(
            "Перевод с {} на русский",
            translation_language_name(source_language, "ru")
        ),
        "uk" => format!(
            "Переклад з {} на українську",
            translation_language_name(source_language, "uk")
        ),
        "en" => format!(
            "Translation from {} into English",
            translation_language_name(source_language, "en")
        ),
        _ => format!(
            "Übersetzung aus {} ins Deutsche",
            match translation_language_name(source_language, "de") {
                "Deutsch" => "dem Deutschen",
                "Russisch" => "dem Russischen",
                "Ukrainisch" => "dem Ukrainischen",
                "Englisch" => "dem Englischen",
                _ => "der Ausgangssprache",
            }
        ),
    }
}

pub(super) fn translation_source_label(target_language: &str) -> &'static str {
    match target_language {
        "ru" => "Исходный документ",
        "uk" => "Вихідний документ",
        "en" => "Source document",
        _ => "Quelldokument",
    }
}

pub(super) struct TranslationPdfContent<'a> {
    pub(super) source_language: Option<&'a str>,
    pub(super) target_language: &'a str,
    pub(super) source_name: &'a str,
    pub(super) translated_text: &'a str,
    pub(super) original_text: Option<&'a str>,
    pub(super) provider: &'a str,
}

pub(super) fn translation_note(target_language: &str, provider: &str) -> &'static str {
    match (target_language, provider) {
        ("ru", "local") => {
            "Машинный перевод (локальная модель), проверенный сотрудником. При расхождениях приоритет имеет оригинал документа, приведённый ниже."
        }
        ("ru", _) => {
            "Перевод выполнен сотрудником. При расхождениях приоритет имеет оригинал документа, приведённый ниже."
        }
        ("uk", "local") => {
            "Машинний переклад (локальна модель), перевірений співробітником. У разі розбіжностей пріоритет має оригінал документа, наведений нижче."
        }
        ("uk", _) => {
            "Переклад виконано співробітником. У разі розбіжностей пріоритет має оригінал документа, наведений нижче."
        }
        ("en", "local") => {
            "Machine translation (local model) reviewed by a staff member. In case of discrepancies the original document below prevails."
        }
        ("en", _) => {
            "Translation prepared by a staff member. In case of discrepancies the original document below prevails."
        }
        (_, "local") => {
            "Maschinelle Übersetzung (lokales Modell), von einem Mitarbeiter geprüft. Bei Abweichungen gilt das nachstehende Originaldokument."
        }
        (_, _) => {
            "Übersetzung durch einen Mitarbeiter. Bei Abweichungen gilt das nachstehende Originaldokument."
        }
    }
}

pub(super) fn translation_original_heading(
    target_language: &str,
    source_language: Option<&str>,
) -> String {
    let label = match target_language {
        "ru" => "Оригинал документа",
        "uk" => "Оригінал документа",
        "en" => "Original document",
        _ => "Originaldokument",
    };
    match source_language {
        Some(code) => format!("{label} ({})", code.to_uppercase()),
        None => label.to_string(),
    }
}

pub(super) fn translation_rule(layout: &mut TreatmentPlanPdfLayout) {
    layout.ensure_space(1.0);
    append_pdf_filled_rect(
        &mut layout.page_ops,
        PDF_LEFT_MARGIN_MM,
        layout.y_mm,
        PDF_CONTENT_WIDTH_MM,
        0.3,
        treatment_plan_pdf_color(TreatmentPlanPdfColor::Muted),
    );
    layout.y_mm -= 1.0;
}

pub(super) fn build_translation_document_pdf(
    agency: &AgencyContractSettings,
    content: &TranslationPdfContent<'_>,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let heading = translation_pdf_heading(content.source_language, content.target_language);
    layout.text_block_centered(&heading, 16.0, true, TreatmentPlanPdfColor::Body, 0.0, 4.0);
    admin_block(
        &mut layout,
        &format!(
            "{}: {}",
            translation_source_label(content.target_language),
            content.source_name
        ),
        0.0,
        1.0,
    );
    layout.text_block(
        translation_note(content.target_language, content.provider),
        9.5,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        1.0,
        0.0,
    );
    layout.spacer(2.0);
    translation_rule(&mut layout);
    layout.spacer(4.0);
    render_translation_markup(&mut layout, content.translated_text);
    if let Some(original) = content
        .original_text
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.page_break();
        layout.text_block_centered(
            &translation_original_heading(content.target_language, content.source_language),
            14.0,
            true,
            TreatmentPlanPdfColor::Body,
            0.0,
            4.0,
        );
        for line in generated_manual_text_paragraphs(original) {
            if line.trim().is_empty() {
                layout.spacer(3.0);
            } else {
                admin_block(&mut layout, line.trim(), 0.0, 1.0);
            }
        }
    }
    Ok(finalize_admin_pdf(document, layout))
}

pub(super) async fn load_source_pdf_bytes(row: &sqlx::postgres::PgRow) -> Option<Vec<u8>> {
    let mime = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()?;
    if mime.split(';').next().unwrap_or_default().trim() != "application/pdf" {
        return None;
    }
    let storage_key = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()?;
    let document_id = row.try_get::<Uuid, _>("id").ok()?;
    let original_filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default();
    let auto_name = row
        .try_get::<Option<String>, _>("auto_name")
        .unwrap_or_default();
    read_document_storage_bytes(
        document_id,
        &storage_key,
        Some(mime.as_str()),
        original_filename.as_deref(),
        auto_name.as_deref(),
    )
    .await
    .ok()
    .filter(|bytes| bytes.starts_with(b"%PDF"))
}

pub(super) async fn attach_original_pdf(
    translation_pdf: Vec<u8>,
    original_pdf: Option<Vec<u8>>,
    translation_id: Uuid,
) -> Result<Vec<u8>, axum::response::Response> {
    let Some(original) = original_pdf else {
        return Ok(translation_pdf);
    };
    match tokio::task::spawn_blocking(move || {
        crate::document_signatures::package::merge_signing_pdfs(
            &translation_pdf,
            &[original.as_slice()],
        )
    })
    .await
    {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(_)) => {
            tracing::error!(translation_id = %translation_id, "append original PDF to translation");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to append the original document to the translation",
            ))
        }
        Err(error) => {
            tracing::error!(error = %error, translation_id = %translation_id, "append original PDF to translation task");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to append the original document to the translation",
            ))
        }
    }
}

pub(super) async fn build_translation_pdf(
    state: &AppState,
    translation_id: Uuid,
    content: &TranslationPdfContent<'_>,
) -> Result<Vec<u8>, axum::response::Response> {
    let agency = load_agency_contract_settings(state).await?;
    let document_reference = format!("TR-{}", translation_id.simple());
    let source_language = content.source_language.map(ToOwned::to_owned);
    let target_language = content.target_language.to_string();
    let source_name = content.source_name.to_string();
    let translated_text = content.translated_text.to_string();
    let original_text = content.original_text.map(ToOwned::to_owned);
    let provider = content.provider.to_string();
    spawn_pdf_build("translation_document", move || {
        build_translation_document_pdf(
            &agency,
            &TranslationPdfContent {
                source_language: source_language.as_deref(),
                target_language: &target_language,
                source_name: &source_name,
                translated_text: &translated_text,
                original_text: original_text.as_deref(),
                provider: &provider,
            },
            &document_reference,
        )
    })
    .await
    .map_err(|message| {
        tracing::error!(translation_id = %translation_id, "build translated document PDF");
        err(StatusCode::INTERNAL_SERVER_ERROR, message)
    })
}

#[derive(Deserialize, Default)]
pub(super) struct RenderDocumentTranslationPdf {
    #[serde(default)]
    pub(super) translated_text: Option<String>,
}

pub(super) async fn render_document_translation_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<RenderDocumentTranslationPdf>,
) -> axum::response::Response {
    let edited_text = body
        .translated_text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if edited_text
        .as_ref()
        .is_some_and(|value| value.chars().count() > MAX_DOCUMENT_TRANSLATION_TEXT_CHARS)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Translated text is too long",
        );
    }
    let translation_row = match sqlx::query(
        r#"SELECT dt.id, dt.document_id, dt.source_language, dt.target_language,
                  dt.source_text, dt.provider
           FROM document_translations dt
           WHERE dt.translated_document_id = $1"#,
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "This document is not a saved translation",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "load document translation for PDF");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load document translation",
            );
        }
    };
    let translation_id = translation_row
        .try_get::<Uuid, _>("id")
        .unwrap_or_else(|_| Uuid::nil());
    let source_document_id = translation_row
        .try_get::<Uuid, _>("document_id")
        .unwrap_or_else(|_| Uuid::nil());
    let source_language = translation_row
        .try_get::<Option<String>, _>("source_language")
        .unwrap_or_default();
    let target_language = translation_row
        .try_get::<String, _>("target_language")
        .unwrap_or_else(|_| "de".to_string());
    let stored_source_text = translation_row
        .try_get::<Option<String>, _>("source_text")
        .unwrap_or_default();
    let provider = translation_row
        .try_get::<String, _>("provider")
        .unwrap_or_else(|_| "manual".to_string());

    let source_row = match authorize_document_translation(&state, &auth, source_document_id).await {
        Ok(row) => row,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_document_export_access(&state, &auth, &source_row).await {
        return resp;
    }
    let translated_row = match fetch_document_row(&state, id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    let source_patient_id = source_row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let translated_patient_id = translated_row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    for locked_patient in [source_patient_id, translated_patient_id]
        .into_iter()
        .flatten()
    {
        if let Err(resp) = crate::routes::patients::ensure_patient_processing_not_restricted(
            &state,
            locked_patient,
        )
        .await
        {
            return resp;
        }
    }
    if edited_text.is_none()
        && translated_row
            .try_get::<Option<String>, _>("mime_type")
            .unwrap_or_default()
            .as_deref()
            == Some("application/pdf")
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "This translation is already a PDF document",
        );
    }
    let text = match edited_text {
        Some(text) => text,
        None => match document_translation_source_text(&state, &auth, &translated_row).await {
            Ok(text) => text,
            Err(resp) => return resp,
        },
    };
    let source_auto_name = source_row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "Document".to_string());
    let original_text = match stored_source_text {
        Some(value) if !value.trim().is_empty() => Some(value),
        _ => source_row
            .try_get::<Option<String>, _>("extracted_text")
            .unwrap_or_default()
            .filter(|value| !value.trim().is_empty()),
    };
    let title = translation_pdf_heading(source_language.as_deref(), &target_language);
    let original_pdf = load_source_pdf_bytes(&source_row).await;
    let cover = match build_translation_pdf(
        &state,
        translation_id,
        &TranslationPdfContent {
            source_language: source_language.as_deref(),
            target_language: &target_language,
            source_name: &source_auto_name,
            translated_text: &text,
            original_text: if original_pdf.is_some() {
                None
            } else {
                original_text.as_deref()
            },
            provider: &provider,
        },
    )
    .await
    {
        Ok(bytes) => bytes,
        Err(resp) => return resp,
    };
    let data = match attach_original_pdf(cover, original_pdf, translation_id).await {
        Ok(bytes) => bytes,
        Err(resp) => return resp,
    };

    let version_root_document_id = translated_row
        .try_get::<Option<Uuid>, _>("version_root_document_id")
        .unwrap_or_default()
        .or(Some(id));
    let version_number = translated_row
        .try_get::<i32, _>("version_number")
        .unwrap_or(1)
        + 1;
    let patient_id = translated_row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = translated_row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default()
        .or_else(|| {
            source_row
                .try_get::<Option<Uuid>, _>("lead_id")
                .unwrap_or_default()
        });
    let is_medical = translated_row
        .try_get::<bool, _>("is_medical")
        .unwrap_or(false);
    let auto_name = translated_row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| title.clone());
    let original_filename = generated_document_file_name(&auto_name, "pdf");
    let notes = format!(
        "Translation {} -> {} of document {} (PDF rendered from text)",
        source_language.as_deref().unwrap_or("auto"),
        target_language,
        source_document_id
    );
    let persist_input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id,
        lead_id,
        order_id: translated_row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        appointment_id: translated_row
            .try_get::<Option<Uuid>, _>("appointment_id")
            .unwrap_or_default(),
        auto_name: auto_name.as_str(),
        original_filename: original_filename.as_str(),
        art: "translated_document",
        category: Some("translation"),
        status: "active",
        visibility: "internal",
        is_medical,
        mime_type: "application/pdf",
        klinik: None,
        ursprung: Some("document_translation"),
        notes: Some(notes.as_str()),
        document_direction: Some("outgoing"),
        document_variant: Some("translation"),
        document_language: Some(target_language.as_str()),
        access_category: Some(infer_document_access_category(
            Some("translation"),
            "translated_document",
            is_medical,
            "internal",
        )),
        document_date: Some(crate::app_time::today()),
        source_person: Some("document_translation"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: None,
        financial_status: None,
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: Some(text.as_str()),
        version_root_document_id,
        replaces_document_id: Some(id),
        version_number,
        uploaded_by: auth.user_id,
    };
    let (document_id, _file_size, stored_filename, storage_key) =
        match persist_document_file(&state, &data, &persist_input).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    best_effort_extract_document_text_and_store(
        &state,
        document_id,
        Some(stored_filename.as_str()),
        Some("application/pdf"),
        storage_key.as_str(),
        auth.user_id,
    )
    .await;
    if let Err(e) = move_portal_release_to_version(&state.db, id, document_id).await {
        tracing::error!(error = %e, translation_id = %translation_id, "move the translation's portal release");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link the translated document",
        );
    }
    if let Err(e) = sqlx::query(
        "UPDATE document_translations SET translated_document_id = $2, translated_text = $3 WHERE id = $1",
    )
    .bind(translation_id)
    .bind(document_id)
    .bind(text.as_str())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, translation_id = %translation_id, "relink translated PDF document");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link the translated document",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "render_document_translation_pdf",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "translation_id": translation_id,
            "source_document_id": source_document_id,
            "replaces_document_id": id,
            "target_language": target_language,
        }),
    ));
    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.translation_document_created",
        document_id,
        json!({
            "translation_id": translation_id,
            "source_document_id": source_document_id,
            "patient_id": patient_id,
            "lead_id": lead_id,
            "category": "translation",
        }),
    )
    .await;

    Json(json!({
        "id": document_id,
        "translation_id": translation_id,
        "replaces_document_id": id,
        "auto_name": auto_name,
        "original_filename": original_filename,
    }))
    .into_response()
}

pub(super) fn translated_document_default_name(language: &str, source_auto_name: &str) -> String {
    let code = language.trim().to_lowercase();
    let word = match code.as_str() {
        "ru" => "Перевод",
        "uk" => "Переклад",
        "de" => "Übersetzung",
        _ => "Translation",
    };
    format!("{word} {} - {source_auto_name}", code.to_uppercase())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn create_translated_document_from_translation(
    state: &AppState,
    actor_user_id: Uuid,
    translation_id: Uuid,
    source_document_row: &sqlx::postgres::PgRow,
    source_language: Option<&str>,
    target_language: &str,
    provider: &str,
    translated_text: &str,
    source_text: Option<&str>,
    auto_name_override: Option<&str>,
) -> Result<Uuid, axum::response::Response> {
    let source_document_id = source_document_row
        .try_get::<Uuid, _>("id")
        .unwrap_or_else(|_| Uuid::nil());
    let patient_id = source_document_row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = source_document_row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    let order_id = source_document_row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let appointment_id = source_document_row
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default();
    let source_auto_name = source_document_row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "Document".to_string());
    let is_medical = source_document_row
        .try_get::<bool, _>("is_medical")
        .unwrap_or(false);
    let auto_name = auto_name_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| translated_document_default_name(target_language, &source_auto_name));
    let original_filename = generated_document_file_name(&auto_name, "pdf");
    let original_pdf = load_source_pdf_bytes(source_document_row).await;
    let cover = build_translation_pdf(
        state,
        translation_id,
        &TranslationPdfContent {
            source_language,
            target_language,
            source_name: source_auto_name.as_str(),
            translated_text,
            original_text: if original_pdf.is_some() {
                None
            } else {
                source_text
            },
            provider,
        },
    )
    .await?;
    let data = attach_original_pdf(cover, original_pdf, translation_id).await?;
    let notes = format!(
        "Translation {} -> {} of document {} ({})",
        source_language.unwrap_or("auto"),
        target_language,
        source_document_id,
        provider
    );
    let persist_input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id,
        lead_id,
        order_id,
        appointment_id,
        auto_name: auto_name.as_str(),
        original_filename: original_filename.as_str(),
        art: "translated_document",
        category: Some("translation"),
        status: "active",
        visibility: "internal",
        is_medical,
        mime_type: "application/pdf",
        klinik: None,
        ursprung: Some("document_translation"),
        notes: Some(notes.as_str()),
        document_direction: Some("outgoing"),
        document_variant: Some("translation"),
        document_language: Some(target_language),
        access_category: Some(infer_document_access_category(
            Some("translation"),
            "translated_document",
            is_medical,
            "internal",
        )),
        document_date: Some(crate::app_time::today()),
        source_person: Some("document_translation"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: None,
        financial_status: None,
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: Some(translated_text),
        version_root_document_id: None,
        replaces_document_id: None,
        version_number: 1,
        uploaded_by: actor_user_id,
    };

    let (document_id, _file_size, stored_filename, storage_key) =
        persist_document_file(state, &data, &persist_input).await?;
    best_effort_extract_document_text_and_store(
        state,
        document_id,
        Some(stored_filename.as_str()),
        Some("application/pdf"),
        storage_key.as_str(),
        actor_user_id,
    )
    .await;

    crate::realtime::publish_document_event(
        state,
        Some(actor_user_id),
        "document.translation_document_created",
        document_id,
        json!({
            "translation_id": translation_id,
            "source_document_id": source_document_id,
            "patient_id": patient_id,
            "lead_id": lead_id,
            "category": "translation",
        }),
    )
    .await;

    Ok(document_id)
}

pub(super) async fn validate_translation_assignee(
    state: &AppState,
    user_id: Uuid,
) -> Result<(), axum::response::Response> {
    let allowed = sqlx::query_scalar::<_, bool>(
        sqlx::AssertSqlSafe(format!(
            r#"SELECT EXISTS(
                  SELECT 1
                  FROM users u
                  WHERE u.id = $1
                    AND u.is_active = true
                    AND u.role IN ('ceo', 'patient_manager', 'teamlead_interpreter', 'interpreter', 'concierge')
                    -- blocked, terminated or AVV-less interpreters take no new work
                    AND {}
               )"#,
            crate::services::assignment_eligibility::INTERPRETER_ASSIGNABLE_SQL
        )),
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "validate translation assignee");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate translation assignee",
        )
    })?;

    if allowed {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Translation assignee must be an active document staff member",
        ))
    }
}

pub(super) async fn create_translated_document_from_request(
    state: &AppState,
    actor_user_id: Uuid,
    request_id: Uuid,
    source_document_row: &sqlx::postgres::PgRow,
    requested_language: &str,
    translated_text: &str,
    auto_name_override: Option<&str>,
    request_source: &str,
    previous_version_id: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    let translated_text = translated_text.trim();
    if translated_text.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Translated document creation requires translated text",
        ));
    }
    let (version_root_document_id, replaces_document_id, version_number) = match previous_version_id
    {
        Some(previous_id) => {
            let previous = sqlx::query(
                    r#"SELECT COALESCE(version_root_document_id, id) AS root_id,
                              COALESCE(
                                  (SELECT max(dv.version_number)
                                   FROM documents dv
                                   WHERE dv.version_root_document_id = COALESCE(documents.version_root_document_id, documents.id)),
                                  version_number
                              ) AS latest_version
                       FROM documents
                       WHERE id = $1"#,
                )
                .bind(previous_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, document_id = %previous_id, "load previous translated document version");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load previous translated document",
                    )
                })?;
            match previous {
                Some(row) => (
                    row.try_get::<Option<Uuid>, _>("root_id")
                        .unwrap_or_default(),
                    Some(previous_id),
                    row.try_get::<Option<i32>, _>("latest_version")
                        .unwrap_or_default()
                        .unwrap_or(1)
                        + 1,
                ),
                None => (None, None, 1),
            }
        }
        None => (None, None, 1),
    };

    let source_document_id = source_document_row
        .try_get::<Uuid, _>("id")
        .unwrap_or_else(|_| Uuid::nil());
    let patient_id = source_document_row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = source_document_row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    let order_id = source_document_row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let appointment_id = source_document_row
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default();
    let source_auto_name = source_document_row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "Document".to_string());
    let is_medical = source_document_row
        .try_get::<bool, _>("is_medical")
        .unwrap_or(false);
    let auto_name = auto_name_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| translated_document_default_name(requested_language, &source_auto_name));
    let original_filename = generated_document_file_name(&auto_name, "txt");
    let data = translated_text.as_bytes().to_vec();
    let notes = format!("Generated from translation request {request_id}");
    let persist_input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id,
        lead_id,
        order_id,
        appointment_id,
        auto_name: auto_name.as_str(),
        original_filename: original_filename.as_str(),
        art: "translated_document",
        category: Some("translation"),
        status: "active",
        visibility: "internal",
        is_medical,
        mime_type: "text/plain",
        klinik: None,
        ursprung: Some("translation_request"),
        notes: Some(notes.as_str()),
        document_direction: Some("outgoing"),
        document_variant: Some("translation"),
        document_language: Some(requested_language),
        access_category: Some(infer_document_access_category(
            Some("translation"),
            "translated_document",
            is_medical,
            "internal",
        )),
        document_date: Some(crate::app_time::today()),
        source_person: Some("translation_request"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: None,
        financial_status: None,
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: None,
        version_root_document_id,
        replaces_document_id,
        version_number,
        uploaded_by: actor_user_id,
    };

    let (document_id, _file_size, stored_filename, storage_key) =
        persist_document_file(state, &data, &persist_input).await?;
    best_effort_extract_document_text_and_store(
        state,
        document_id,
        Some(stored_filename.as_str()),
        Some("text/plain"),
        storage_key.as_str(),
        actor_user_id,
    )
    .await;

    state.audit_sender.try_send(audit::domain_event(
        "create_translated_document_from_request",
        Some(actor_user_id),
        "document",
        Some(document_id),
        json!({
            "request_id": request_id,
            "source_document_id": source_document_id,
            "requested_language": requested_language,
            "request_source": request_source,
        }),
    ));

    crate::realtime::publish_document_event(
        state,
        Some(actor_user_id),
        "document.translation_document_created",
        document_id,
        json!({
            "request_id": request_id,
            "source_document_id": source_document_id,
            "patient_id": patient_id,
            "lead_id": lead_id,
            "category": "translation",
        }),
    )
    .await;

    if request_source == "patient_portal" {
        let _ =
            release_document_to_patient_portal_internal(state, actor_user_id, document_id, false)
                .await;
    }

    Ok(document_id)
}

#[cfg(test)]
mod translated_document_default_name_tests {
    use super::{display_document_file_name, translated_document_default_name};

    #[test]
    fn an_old_translation_file_is_named_after_its_title() {
        assert_eq!(
            display_document_file_name(
                "translation-b66a3d46bdaa4abf9d6c691ffa009f15-de.txt",
                "Übersetzung DE - Internal MRI report",
            ),
            "Übersetzung_DE_Internal_MRI_report.txt"
        );
        assert_eq!(
            display_document_file_name(
                "translation-c262d3c14f414733a0c2566d3a2798bf-ru.pdf",
                "Перевод RU - Released discharge note",
            ),
            "Перевод_RU_Released_discharge_note.pdf"
        );
        assert_eq!(
            display_document_file_name("translation-de.pdf", "Translation DE - Befund"),
            "translation-de.pdf"
        );
        assert_eq!(
            display_document_file_name("Arztbrief.pdf", "Translation DE - Befund"),
            "Arztbrief.pdf"
        );
        assert_eq!(
            display_document_file_name("translation-b66a3d46bdaa4abf9d6c691ffa009f15-de.txt", " "),
            "translation-b66a3d46bdaa4abf9d6c691ffa009f15-de.txt"
        );
    }

    #[test]
    fn names_the_translation_in_its_own_language() {
        assert_eq!(
            translated_document_default_name("ru", "Arztbrief"),
            "Перевод RU - Arztbrief"
        );
        assert_eq!(
            translated_document_default_name(" DE ", "Befund"),
            "Übersetzung DE - Befund"
        );
        assert_eq!(
            translated_document_default_name("uk", "Befund"),
            "Переклад UK - Befund"
        );
        assert_eq!(
            translated_document_default_name("en", "Befund"),
            "Translation EN - Befund"
        );
    }
}
