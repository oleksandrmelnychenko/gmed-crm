use super::*;

pub(super) fn normalize_document_language(value: Option<&str>) -> Option<&'static str> {
    match value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("de") | Some("de-de") | Some("de_at") | Some("de-at") | Some("de_ch")
        | Some("de-ch") => Some("de"),
        Some("uk") | Some("uk-ua") | Some("ua") | Some("ukrainian") => Some("uk"),
        Some("en") | Some("en-gb") | Some("en-us") | Some("english") => Some("en"),
        Some("es") | Some("es-es") | Some("es_es") | Some("spanish") | Some("spanisch") => {
            Some("es")
        }
        Some("ru") | Some("ru-ru") | Some("russian") => Some("ru"),
        Some("de-ru") | Some("de_ru") => Some("de-ru"),
        _ => None,
    }
}

pub(super) const ISO_639_1_LANGUAGE_CODES: &[&str] = &[
    "aa", "ab", "ae", "af", "ak", "am", "an", "ar", "as", "av", "ay", "az", "ba", "be", "bg", "bh",
    "bi", "bm", "bn", "bo", "br", "bs", "ca", "ce", "ch", "co", "cr", "cs", "cu", "cv", "cy", "da",
    "de", "dv", "dz", "ee", "el", "en", "eo", "es", "et", "eu", "fa", "ff", "fi", "fj", "fo", "fr",
    "fy", "ga", "gd", "gl", "gn", "gu", "gv", "ha", "he", "hi", "ho", "hr", "ht", "hu", "hy", "hz",
    "ia", "id", "ie", "ig", "ii", "ik", "io", "is", "it", "iu", "ja", "jv", "ka", "kg", "ki", "kj",
    "kk", "kl", "km", "kn", "ko", "kr", "ks", "ku", "kv", "kw", "ky", "la", "lb", "lg", "li", "ln",
    "lo", "lt", "lu", "lv", "mg", "mh", "mi", "mk", "ml", "mn", "mr", "ms", "mt", "my", "na", "nb",
    "nd", "ne", "ng", "nl", "nn", "no", "nr", "nv", "ny", "oc", "oj", "om", "or", "os", "pa", "pi",
    "pl", "ps", "pt", "qu", "rm", "rn", "ro", "ru", "rw", "sa", "sc", "sd", "se", "sg", "si", "sk",
    "sl", "sm", "sn", "so", "sq", "sr", "ss", "st", "su", "sv", "sw", "ta", "te", "tg", "th", "ti",
    "tk", "tl", "tn", "to", "tr", "ts", "tt", "tw", "ty", "ug", "uk", "ur", "uz", "ve", "vi", "vo",
    "wa", "wo", "xh", "yi", "yo", "za", "zh", "zu",
];

pub(super) fn normalize_stored_document_language(value: Option<&str>) -> Option<String> {
    if let Some(language) = normalize_document_language(value) {
        return Some(language.to_string());
    }
    let normalized = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase)?;
    ISO_639_1_LANGUAGE_CODES
        .contains(&normalized.as_str())
        .then_some(normalized)
}

pub(super) fn normalize_translation_source_language(value: Option<&str>) -> Option<&'static str> {
    if let Some(language) = normalize_document_language(value) {
        return Some(language);
    }
    let normalized = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase)?;
    const EXTRA_SOURCE_LANGUAGES: &[&str] = &[
        "ar", "pt", "fr", "es", "it", "tr", "pl", "cs", "da", "el", "lv", "zh", "ur",
    ];
    EXTRA_SOURCE_LANGUAGES
        .iter()
        .copied()
        .find(|candidate| *candidate == normalized)
}

pub(super) fn resolve_document_language(
    requested: Option<&str>,
    patient_languages: &[String],
    supported_languages: &[&'static str],
) -> &'static str {
    if let Some(language) = normalize_document_language(requested)
        && supported_languages.contains(&language)
    {
        return language;
    }

    for patient_language in patient_languages {
        if let Some(language) = normalize_document_language(Some(patient_language.as_str()))
            && supported_languages.contains(&language)
        {
            return language;
        }
    }

    supported_languages.first().copied().unwrap_or("de")
}

pub(super) fn resolve_cost_estimate_language(
    requested: Option<&str>,
    patient_languages: &[String],
    residence_country: Option<&str>,
    supported_languages: &[&'static str],
) -> &'static str {
    if normalize_document_language(requested).is_some()
        || patient_languages
            .iter()
            .any(|language| !language.trim().is_empty())
    {
        return resolve_document_language(requested, patient_languages, supported_languages);
    }

    let country = residence_country
        .map(str::trim)
        .unwrap_or_default()
        .to_lowercase();
    if supported_languages.contains(&"ru")
        && matches!(
            country.as_str(),
            "ru" | "rus"
                | "russia"
                | "russland"
                | "russian federation"
                | "russische föderation"
                | "россия"
        )
    {
        return "ru";
    }

    supported_languages.first().copied().unwrap_or("de")
}

pub(super) fn document_template_by_id(template_id: &str) -> Option<DocumentTemplateDefinition> {
    DOCUMENT_TEMPLATES
        .iter()
        .copied()
        .find(|template| template.id == template_id)
}

pub(super) fn is_fixed_legal_document_template(template_id: &str) -> bool {
    matches!(
        template_id,
        "framework_contract"
            | "single_order"
            | "order_cost_estimate"
            | "cost_estimate"
            | "confidentiality_release"
            | "privacy_consents"
            | "privacy_information"
            | "enhanced_due_diligence"
            | "gwg_identification"
            | "lead_self_disclosure"
            | "payer_self_disclosure"
            | "patient_payer_statement"
            | "payer_cost_estimate"
    )
}

pub(super) fn is_structured_generated_document_template(template_id: &str) -> bool {
    is_fixed_legal_document_template(template_id)
        || (template_id != "free_text_document" && document_template_by_id(template_id).is_some())
}

pub(super) fn is_lead_allowed_document_template(template_id: &str) -> bool {
    matches!(
        template_id,
        "framework_contract"
            | "single_order"
            | "order_cost_estimate"
            | "cost_estimate"
            | "confidentiality_release"
            | "privacy_consents"
            | "privacy_information"
            | "enhanced_due_diligence"
            | "gwg_identification"
            | "consent_data_release_child"
            | "consent_data_release_single"
            | "cost_coverage_declaration"
            | "lead_self_disclosure"
            | "payer_self_disclosure"
            | "patient_payer_statement"
            | "payer_cost_estimate"
    )
}

pub(super) fn generated_template_id_from_source(value: Option<&str>) -> Option<String> {
    let value = value.map(str::trim).filter(|value| !value.is_empty())?;
    let value = value.strip_prefix("template:").unwrap_or(value).trim();
    if value.starts_with(PROVIDER_TEMPLATE_ID_PREFIX) || document_template_by_id(value).is_some() {
        Some(value.to_string())
    } else {
        None
    }
}

pub(super) fn row_generated_template_id(row: &sqlx::postgres::PgRow) -> Option<String> {
    row.try_get::<Option<String>, _>("generated_template_id")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            generated_template_id_from_source(
                row.try_get::<Option<String>, _>("ursprung")
                    .ok()
                    .flatten()
                    .as_deref(),
            )
        })
}

pub(super) fn provider_template_public_id(template_id: Uuid) -> String {
    format!("{PROVIDER_TEMPLATE_ID_PREFIX}{template_id}")
}

pub(super) fn parse_provider_template_public_id(template_id: &str) -> Option<Uuid> {
    template_id
        .trim()
        .strip_prefix(PROVIDER_TEMPLATE_ID_PREFIX)
        .and_then(|value| Uuid::parse_str(value).ok())
}

pub(super) fn resolve_owned_document_language(
    requested: Option<&str>,
    patient_languages: &[String],
    supported_languages: &[String],
) -> String {
    if let Some(language) = normalize_document_language(requested)
        && supported_languages
            .iter()
            .any(|supported| supported == language)
    {
        return language.to_string();
    }

    for patient_language in patient_languages {
        if let Some(language) = normalize_document_language(Some(patient_language.as_str()))
            && supported_languages
                .iter()
                .any(|supported| supported == language)
        {
            return language.to_string();
        }
    }

    supported_languages
        .first()
        .cloned()
        .unwrap_or_else(|| "de".to_string())
}

pub(super) fn document_text_block_by_key(key: &str) -> Option<TextBlockDefinition> {
    DOCUMENT_TEXT_BLOCKS
        .iter()
        .copied()
        .find(|block| block.key == key)
}

pub(super) async fn load_active_provider_document_templates(
    state: &AppState,
) -> Result<Vec<ProviderDocumentTemplate>, axum::response::Response> {
    let rows = match sqlx::query(
        r#"SELECT pt.id, pt.provider_id, provider.name AS provider_name,
                  pt.doctor_id, doctor.name AS doctor_name,
                  pt.label, pt.description, pt.art, pt.category,
                  pt.default_auto_name, pt.default_status, pt.default_visibility,
                  pt.is_medical, pt.supported_languages, pt.body_de,
                  pt.auto_send_on_confirmed_appointment
           FROM provider_templates pt
           JOIN providers provider ON provider.id = pt.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = pt.doctor_id
           WHERE pt.is_active = true
             AND COALESCE(btrim(pt.body_de), '') <> ''
           ORDER BY provider.name, pt.label"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "load provider document templates");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load provider templates",
            ));
        }
    };

    Ok(rows
        .into_iter()
        .map(provider_document_template_from_row)
        .collect())
}

pub(super) fn provider_document_template_from_row(
    row: sqlx::postgres::PgRow,
) -> ProviderDocumentTemplate {
    ProviderDocumentTemplate {
        id: row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        provider_id: row
            .try_get::<Uuid, _>("provider_id")
            .unwrap_or_else(|_| Uuid::nil()),
        provider_name: row
            .try_get::<String, _>("provider_name")
            .unwrap_or_default(),
        doctor_id: row
            .try_get::<Option<Uuid>, _>("doctor_id")
            .unwrap_or_default(),
        doctor_name: row
            .try_get::<Option<String>, _>("doctor_name")
            .unwrap_or_default(),
        label: row.try_get::<String, _>("label").unwrap_or_default(),
        description: row
            .try_get::<Option<String>, _>("description")
            .unwrap_or_default(),
        art: row.try_get::<String, _>("art").unwrap_or_default(),
        category: row.try_get::<String, _>("category").unwrap_or_default(),
        default_auto_name: row
            .try_get::<String, _>("default_auto_name")
            .unwrap_or_default(),
        default_status: row
            .try_get::<String, _>("default_status")
            .unwrap_or_else(|_| "draft".to_string()),
        default_visibility: row
            .try_get::<String, _>("default_visibility")
            .unwrap_or_else(|_| "patient_visible".to_string()),
        is_medical: row.try_get::<bool, _>("is_medical").unwrap_or(true),
        supported_languages: vec!["de".to_string()],
        body_de: row
            .try_get::<Option<String>, _>("body_de")
            .unwrap_or_default(),
    }
}

pub(super) async fn load_provider_document_templates_for_confirmed_appointment(
    state: &AppState,
    provider_id: Uuid,
    doctor_id: Option<Uuid>,
) -> Result<Vec<ProviderDocumentTemplate>, axum::response::Response> {
    let rows = match sqlx::query(
        r#"SELECT pt.id, pt.provider_id, provider.name AS provider_name,
                  pt.doctor_id, doctor.name AS doctor_name,
                  pt.label, pt.description, pt.art, pt.category,
                  pt.default_auto_name, pt.default_status, pt.default_visibility,
                  pt.is_medical, pt.supported_languages, pt.body_de,
                  pt.auto_send_on_confirmed_appointment
           FROM provider_templates pt
           JOIN providers provider ON provider.id = pt.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = pt.doctor_id
           WHERE pt.is_active = true
             AND COALESCE(btrim(pt.body_de), '') <> ''
             AND pt.auto_send_on_confirmed_appointment = true
             AND pt.provider_id = $1
             AND (pt.doctor_id IS NULL OR pt.doctor_id = $2)
           ORDER BY pt.doctor_id NULLS LAST, pt.label, pt.created_at"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(
                error = %error,
                provider_id = %provider_id,
                doctor_id = ?doctor_id,
                "load provider auto-send templates"
            );
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load provider templates",
            ));
        }
    };

    Ok(rows
        .into_iter()
        .map(provider_document_template_from_row)
        .collect())
}

pub(super) async fn load_provider_document_template(
    state: &AppState,
    template_id: Uuid,
) -> Result<Option<ProviderDocumentTemplate>, axum::response::Response> {
    let templates = load_active_provider_document_templates(state).await?;
    Ok(templates
        .into_iter()
        .find(|template| template.id == template_id))
}

pub(super) struct ProviderTemplateDeliveryRecord<'a> {
    pub(super) appointment_id: Uuid,
    pub(super) template_id: Uuid,
    pub(super) document_id: Option<Uuid>,
    pub(super) triggered_by: Uuid,
    pub(super) delivery_status: &'a str,
    pub(super) error_message: Option<&'a str>,
    pub(super) delivered_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub(super) async fn record_appointment_provider_template_delivery(
    state: &AppState,
    record: ProviderTemplateDeliveryRecord<'_>,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"INSERT INTO appointment_provider_template_deliveries (
                appointment_id, template_id, document_id, triggered_by,
                delivery_status, error_message, delivered_at
           ) VALUES ($1, $2, $3, $4, $5, $6, $7)
           ON CONFLICT (appointment_id, template_id) DO UPDATE
           SET document_id = EXCLUDED.document_id,
               triggered_by = EXCLUDED.triggered_by,
               delivery_status = EXCLUDED.delivery_status,
               error_message = EXCLUDED.error_message,
               delivered_at = EXCLUDED.delivered_at,
               updated_at = now()"#,
    )
    .bind(record.appointment_id)
    .bind(record.template_id)
    .bind(record.document_id)
    .bind(record.triggered_by)
    .bind(record.delivery_status)
    .bind(record.error_message)
    .bind(record.delivered_at)
    .execute(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(
            error = %error,
            appointment_id = %record.appointment_id,
            template_id = %record.template_id,
            delivery_status = %record.delivery_status,
            "record appointment provider template delivery"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record provider template delivery",
        )
    })?;

    Ok(())
}

pub(super) async fn claim_appointment_provider_template_delivery(
    state: &AppState,
    record: ProviderTemplateDeliveryRecord<'_>,
) -> Result<bool, axum::response::Response> {
    let claimed = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO appointment_provider_template_deliveries (
                appointment_id, template_id, document_id, triggered_by,
                delivery_status, error_message, delivered_at
           ) VALUES ($1, $2, $3, $4, $5, $6, $7)
           ON CONFLICT (appointment_id, template_id) DO NOTHING
           RETURNING id"#,
    )
    .bind(record.appointment_id)
    .bind(record.template_id)
    .bind(record.document_id)
    .bind(record.triggered_by)
    .bind(record.delivery_status)
    .bind(record.error_message)
    .bind(record.delivered_at)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(
            error = %error,
            appointment_id = %record.appointment_id,
            template_id = %record.template_id,
            delivery_status = %record.delivery_status,
            "claim appointment provider template delivery"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record provider template delivery",
        )
    })?;

    Ok(claimed.is_some())
}

pub(super) async fn find_existing_auto_preparation_document(
    state: &AppState,
    appointment_id: Uuid,
    ursprung: &str,
) -> Result<Option<Uuid>, axum::response::Response> {
    sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM documents
           WHERE appointment_id = $1
             AND ursprung = $2
             AND status <> 'archived'
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(ursprung)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, appointment_id = %appointment_id, ursprung = %ursprung, "load existing auto preparation document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to auto-send preparation documents",
        )
    })
}

pub(super) async fn find_delivered_auto_preparation_document(
    state: &AppState,
    appointment_id: Uuid,
    template_id: Uuid,
) -> Result<Option<Uuid>, axum::response::Response> {
    sqlx::query_scalar::<_, Uuid>(
        r#"SELECT document_id
           FROM appointment_provider_template_deliveries
           WHERE appointment_id = $1
             AND template_id = $2
             AND delivery_status = 'delivered'
             AND document_id IS NOT NULL
           LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(template_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, appointment_id = %appointment_id, template_id = %template_id, "load delivered auto preparation document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to auto-send preparation documents",
        )
    })
}

pub(super) async fn wait_for_delivered_auto_preparation_document(
    state: &AppState,
    appointment_id: Uuid,
    template_id: Uuid,
) -> Result<Option<Uuid>, axum::response::Response> {
    for attempt in 0..80 {
        if let Some(document_id) =
            find_delivered_auto_preparation_document(state, appointment_id, template_id).await?
        {
            return Ok(Some(document_id));
        }

        if attempt < 79 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
    }

    Ok(None)
}

pub(super) fn translated_text_block_body(
    block: TextBlockDefinition,
    language: &str,
) -> &'static str {
    match language {
        "uk" => block.uk,
        "en" => block.en,
        "ru" => russian_text_block_body(block.key).unwrap_or(block.de),
        _ => block.de,
    }
}

pub(super) fn russian_text_block_body(key: &str) -> Option<&'static str> {
    Some(match key {
        "fasting" => {
            "Внимание: пожалуйста, приходите натощак — не ешьте и не пейте перед приёмом, если клиника не дала других указаний."
        }
        "bring_documents" => {
            "Пожалуйста, возьмите с собой паспорт, имеющиеся заключения, список лекарств, а также оригиналы подтверждения покрытия расходов или оплаты."
        }
        "morning_medication" => {
            "Если по утрам вы регулярно принимаете лекарства, пожалуйста, заранее согласуйте их приём с лечащим врачом или нашей командой."
        }
        "payment_clearance" => {
            "Перед приёмом мы ещё раз проверим подтверждение покрытия расходов или поступление необходимой предоплаты."
        }
        "interpreter_briefing" => {
            "Если на приёме предусмотрено языковое сопровождение, переводчик или координатор отдельно проинструктирует вас перед приёмом."
        }
        _ => return None,
    })
}

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::formatting::{
    TREATMENT_PLAN_CONCIERGE_KINDS, format_localized_date, format_medication_dose,
    grouped_treatment_plan_appointments, humanize_contract_condition_key, localized_weekday,
    medication_heading, medication_type_rank, normalized_medication_type,
    parse_contract_conditions, parse_quote_line_items, short_weekday, translated_label,
    treatment_plan_concierge_kind, treatment_plan_concierge_line, treatment_plan_day_heading,
    treatment_plan_day_notes, treatment_plan_default_visit_kind, treatment_plan_label,
    treatment_plan_line_language, treatment_plan_line_text, treatment_plan_line_uses_title,
    treatment_plan_machine_translation_note, treatment_plan_neutral_visit,
    treatment_plan_printed_line, treatment_plan_second_language, treatment_plan_time,
    treatment_plan_title, treatment_plan_title_is_printable, treatment_plan_until,
    treatment_plan_visit_kind,
};

pub(super) fn patient_sticker_format_for_template(template_id: &str) -> Option<PatientLabelFormat> {
    let format_id = match template_id {
        "patient_sticker_compact" => "compact-90x48",
        "patient_sticker_standard" => "standard-105x74",
        "patient_sticker_sheet" => "sheet-70x37",
        _ => return None,
    };

    PATIENT_LABEL_FORMATS
        .iter()
        .copied()
        .find(|format| format.id == format_id)
}

pub(super) async fn list_document_templates(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::CeoAssistant, Role::PatientManager])
    {
        return resp;
    }

    let provider_templates = match load_active_provider_document_templates(&state).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut templates = DOCUMENT_TEMPLATES
        .iter()
        .map(|template| {
            json!({
                "id": template.id,
                "template_kind": "builtin",
                "lead_only": LEAD_ONLY_DOCUMENT_TEMPLATES.contains(&template.id),
                "label": template.label,
                "description": template.description,
                "art": template.art,
                "category": template.category,
                "default_auto_name": template.default_auto_name,
                "default_status": template.default_status,
                "default_visibility": template.default_visibility,
                "is_medical": template.is_medical,
                "supported_languages": template.languages,
                "text_block_keys": template.text_block_keys,
            })
        })
        .collect::<Vec<_>>();
    templates.extend(provider_templates.into_iter().map(|template| {
        json!({
            "id": provider_template_public_id(template.id),
            "template_kind": "provider",
            "lead_only": false,
            "provider_id": template.provider_id,
            "provider_name": template.provider_name,
            "doctor_id": template.doctor_id,
            "doctor_name": template.doctor_name,
            "label": template.label,
            "description": template.description,
            "art": template.art,
            "category": template.category,
            "default_auto_name": template.default_auto_name,
            "default_status": template.default_status,
            "default_visibility": template.default_visibility,
            "is_medical": template.is_medical,
            "supported_languages": template.supported_languages,
            "text_block_keys": Vec::<String>::new(),
        })
    }));
    match crate::routes::document_template_imports::catalog_entries(&state).await {
        Ok(entries) => templates.extend(entries),
        Err(error) => {
            tracing::error!(error = %error, "load agency document templates");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load document templates",
            );
        }
    }

    Json(json!({
        "templates": templates,
        "text_blocks": DOCUMENT_TEXT_BLOCKS.iter().map(|block| {
            json!({
                "key": block.key,
                "label": block.label,
                "description": block.description,
            })
        }).collect::<Vec<_>>(),
    }))
    .into_response()
}

#[cfg(test)]
mod stored_document_language_tests {
    use super::{normalize_document_language, normalize_stored_document_language};

    #[test]
    fn uploaded_documents_take_any_iso_language_generated_ones_do_not() {
        assert_eq!(
            normalize_stored_document_language(Some(" PL ")).as_deref(),
            Some("pl")
        );
        assert_eq!(
            normalize_stored_document_language(Some("ja")).as_deref(),
            Some("ja")
        );
        assert_eq!(
            normalize_stored_document_language(Some("de-DE")).as_deref(),
            Some("de")
        );
        assert_eq!(normalize_stored_document_language(Some("xx")), None);
        assert_eq!(normalize_stored_document_language(Some("")), None);
        assert_eq!(normalize_document_language(Some("ja")), None);
    }
}
