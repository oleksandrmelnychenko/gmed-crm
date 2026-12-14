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

pub(super) fn translated_label(language: &str, key: &str) -> &'static str {
    match (language, key) {
        ("uk", "framework_contract_title") => "Рамковий договір для",
        ("uk", "visa_invitation_title") => "Лист-запрошення для візи для",
        ("uk", "contract_data_heading") => "Договірні реквізити",
        ("uk", "contract_terms_heading") => "Стандартні умови",
        ("uk", "contract_conditions_heading") => "Додаткові умови",
        ("uk", "quote_heading") => "Комерційний контекст",
        ("uk", "services_heading") => "Погоджені позиції",
        ("uk", "contract_number") => "Номер договору",
        ("uk", "contract_status") => "Статус договору",
        ("uk", "valid_from") => "Набрав чинності",
        ("uk", "signed_at") => "Підписано",
        ("uk", "quote_number") => "Кошторис",
        ("uk", "quote_valid_until") => "Діє до",
        ("uk", "total_net") => "Нетто",
        ("uk", "total_vat") => "ПДВ",
        ("uk", "total_gross") => "Брутто",
        ("uk", "service_quantity") => "Кількість",
        ("uk", "service_unit_price") => "Ціна за одиницю",
        ("uk", "service_total") => "Разом",
        ("uk", "no_services") => "Для вибраного контексту ще немає комерційних позицій.",
        ("ru", "no_services") => "Медицинские услуги ещё не добавлены.",
        ("de-ru", "no_services") => {
            "Noch keine medizinischen Leistungen / Медицинские услуги ещё не добавлены."
        }
        ("uk", "sticker_title") => "Пацієнтський стікер",
        ("uk", "sticker_dob") => "Дата народження",
        ("uk", "sticker_country") => "Країна",
        ("uk", "sticker_insurance") => "Страховик",
        ("uk", "sticker_generated") => "Згенеровано",
        ("uk", "medication_title") => "Зведений медикаментозний план для",
        ("uk", "medication_heading") => "Поточні медикаменти",
        ("uk", "medication_permanent") => "Постійні медикаменти",
        ("uk", "medication_temporary") => "Тимчасові медикаменти",
        ("uk", "medication_name") => "Препарат",
        ("uk", "ingredient") => "Діюча речовина",
        ("uk", "dose") => "Доза",
        ("uk", "schedule") => "Схема прийому",
        ("uk", "dosage_form") => "Форма",
        ("uk", "prescribed_by") => "Призначив",
        ("uk", "medication_reason") => "Показання",
        ("uk", "since") => "З",
        ("uk", "expiry_date") => "До",
        ("uk", "source_case") => "Джерело",
        ("uk", "medication_note") => "Примітка",
        ("uk", "medication_scope_active") => "Включено всі активні кейси пацієнта.",
        ("uk", "medication_scope_latest") => {
            "Активних кейсів не знайдено, використано останній кейс пацієнта."
        }
        ("uk", "medication_scope_patient") => "Джерело: медикаційний план пацієнта.",
        ("uk", "medication_source_patient") => "Карта пацієнта",
        ("uk", "document_title") => "План обстеження та лікування для",
        ("uk", "created_on") => "Дата створення",
        ("uk", "patient_id") => "ID пацієнта",
        ("uk", "birth_date") => "Дата народження",
        ("uk", "order_number") => "Замовлення",
        ("uk", "nationality") => "Громадянство",
        ("uk", "citizenship") => "Громадянство",
        ("uk", "residence_country") => "Країна проживання",
        ("uk", "appointment") => "Візит",
        ("uk", "intro_heading") => "Короткий вступ",
        ("uk", "program_heading") => "Програма по днях",
        ("uk", "notes_heading") => "Важливі вказівки",
        ("uk", "appointment_notes") => "Коментар до візиту",
        ("uk", "treatment_plan_note") => "Нотатка планування",
        ("uk", "generated_footer") => "Згенеровано",
        ("uk", "provider") => "Провайдер",
        ("uk", "doctor") => "Лікар",
        ("uk", "location") => "Місце",
        ("uk", "category") => "Категорія",
        ("uk", "no_items") => "Для вибраного контексту ще немає термінів.",
        ("uk", "no_medications") => "У вибраному контексті ще немає медикаментів.",
        ("uk", "draft_badge") => "Робочий документ",
        ("en", "framework_contract_title") => "Framework contract for",
        ("en", "visa_invitation_title") => "Visa invitation letter for",
        ("en", "contract_data_heading") => "Contract details",
        ("en", "contract_terms_heading") => "Standard clauses",
        ("en", "contract_conditions_heading") => "Additional conditions",
        ("en", "quote_heading") => "Commercial context",
        ("en", "services_heading") => "Agreed positions",
        ("en", "contract_number") => "Contract number",
        ("en", "contract_status") => "Contract status",
        ("en", "valid_from") => "In force since",
        ("en", "signed_at") => "Signed at",
        ("en", "quote_number") => "Quote",
        ("en", "quote_valid_until") => "Valid until",
        ("en", "total_net") => "Net",
        ("en", "total_vat") => "VAT",
        ("en", "total_gross") => "Gross",
        ("en", "service_quantity") => "Quantity",
        ("en", "service_unit_price") => "Unit price",
        ("en", "service_total") => "Total",
        ("en", "no_services") => {
            "No commercial line items are available for the selected context yet."
        }
        ("en", "sticker_title") => "Patient sticker",
        ("en", "sticker_dob") => "DOB",
        ("en", "sticker_country") => "Country",
        ("en", "sticker_insurance") => "Insurance",
        ("en", "sticker_generated") => "Generated",
        ("en", "medication_title") => "Medication summary for",
        ("en", "medication_heading") => "Current medication",
        ("en", "medication_permanent") => "Permanent medication",
        ("en", "medication_temporary") => "Temporary medication",
        ("en", "medication_name") => "Medication",
        ("en", "ingredient") => "Ingredient",
        ("en", "dose") => "Dose",
        ("en", "schedule") => "Schedule",
        ("en", "dosage_form") => "Form",
        ("en", "prescribed_by") => "Prescribed by",
        ("en", "medication_reason") => "Reason",
        ("en", "since") => "Since",
        ("en", "expiry_date") => "Until",
        ("en", "source_case") => "Source",
        ("en", "medication_note") => "Note",
        ("en", "medication_scope_active") => "Includes all active patient cases.",
        ("en", "medication_scope_latest") => {
            "No active case was found, so the latest patient case was used."
        }
        ("en", "medication_scope_patient") => "Source: the patient's medication plan.",
        ("en", "medication_source_patient") => "Patient record",
        ("en", "document_title") => "Treatment plan for",
        ("en", "created_on") => "Created on",
        ("en", "patient_id") => "Patient ID",
        ("en", "birth_date") => "Date of birth",
        ("en", "order_number") => "Order",
        ("en", "nationality") => "Nationality",
        ("en", "citizenship") => "Citizenship",
        ("en", "residence_country") => "Country of residence",
        ("en", "appointment") => "Appointment",
        ("en", "intro_heading") => "Introduction",
        ("en", "program_heading") => "Schedule by day",
        ("en", "notes_heading") => "Important notes",
        ("en", "appointment_notes") => "Visit note",
        ("en", "treatment_plan_note") => "Planning note",
        ("en", "generated_footer") => "Generated",
        ("en", "provider") => "Provider",
        ("en", "doctor") => "Doctor",
        ("en", "location") => "Location",
        ("en", "category") => "Category",
        ("en", "no_items") => "No appointments are available for the selected context yet.",
        ("en", "no_medications") => "No medication is available for the selected context yet.",
        ("en", "draft_badge") => "Working document",
        (_, "framework_contract_title") => "Rahmenvertrag für",
        (_, "visa_invitation_title") => "Einladungsschreiben (Visum) für",
        (_, "contract_data_heading") => "Vertragsdaten",
        (_, "contract_terms_heading") => "Standardklauseln",
        (_, "contract_conditions_heading") => "Zusätzliche Bedingungen",
        (_, "quote_heading") => "Kaufmännischer Kontext",
        (_, "services_heading") => "Vereinbarte Positionen",
        (_, "contract_number") => "Vertragsnummer",
        (_, "contract_status") => "Vertragsstatus",
        (_, "valid_from") => "In Kraft seit",
        (_, "signed_at") => "Unterzeichnet am",
        (_, "quote_number") => "Kostenvoranschlag",
        (_, "quote_valid_until") => "Gültig bis",
        (_, "total_net") => "Netto",
        (_, "total_vat") => "MwSt.",
        (_, "total_gross") => "Brutto",
        (_, "service_quantity") => "Menge",
        (_, "service_unit_price") => "Einzelpreis",
        (_, "service_total") => "Gesamt",
        (_, "no_services") => {
            "Für den gewählten Kontext liegen noch keine kaufmännischen Positionen vor."
        }
        (_, "sticker_title") => "Patientenaufkleber",
        (_, "sticker_dob") => "Geburtsdatum",
        (_, "sticker_country") => "Land",
        (_, "sticker_insurance") => "Versicherer",
        (_, "sticker_generated") => "Erstellt",
        (_, "medication_title") => "Medikamentenübersicht für",
        (_, "medication_heading") => "Aktuelle Medikation",
        (_, "medication_permanent") => "Dauermedikation",
        (_, "medication_temporary") => "Temporäre Medikation",
        (_, "medication_name") => "Medikament",
        (_, "ingredient") => "ACT-Bedeutung",
        (_, "dose") => "Dosis",
        (_, "schedule") => "Einnahmeschema",
        (_, "dosage_form") => "Darreichungsform",
        (_, "prescribed_by") => "Verordnet von",
        (_, "medication_reason") => "Indikation",
        (_, "since") => "Seit",
        (_, "expiry_date") => "Bis",
        (_, "source_case") => "Quelle",
        (_, "medication_note") => "Anmerkung",
        (_, "medication_scope_active") => {
            "Alle aktiven Patientencases sind in dieser Zusammenfassung enthalten."
        }
        (_, "medication_scope_latest") => {
            "Kein aktives Case gefunden, daher wurde das zuletzt erfasste Patientencase verwendet."
        }
        (_, "medication_scope_patient") => "Quelle: Medikationsplan der Patientenakte.",
        (_, "medication_source_patient") => "Patientenakte",
        (_, "document_title") => "Behandlungsplan für",
        (_, "created_on") => "Datum",
        (_, "patient_id") => "Patienten-ID",
        (_, "birth_date") => "Geburtsdatum",
        (_, "order_number") => "Auftrag",
        (_, "nationality") => "Nationalität",
        (_, "citizenship") => "Staatsangehörigkeit",
        (_, "residence_country") => "Wohnsitzland",
        (_, "appointment") => "Termin",
        (_, "intro_heading") => "Einleitung",
        (_, "program_heading") => "Programm nach Tagen",
        (_, "notes_heading") => "Wichtige Hinweise",
        (_, "appointment_notes") => "Terminnotiz",
        (_, "treatment_plan_note") => "Planungsnotiz",
        (_, "generated_footer") => "Erstellt",
        (_, "provider") => "Leistungserbringer",
        (_, "doctor") => "Arzt",
        (_, "location") => "Ort",
        (_, "category") => "Kategorie",
        (_, "no_items") => "Für den gewählten Kontext liegen noch keine Termine vor.",
        (_, "no_medications") => "Für den gewählten Kontext liegt noch keine Medikation vor.",
        _ => "Arbeitsdokument",
    }
}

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

pub(super) fn humanize_contract_condition_key(key: &str) -> String {
    key.split('_')
        .filter(|part| !part.trim().is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut value = first.to_uppercase().collect::<String>();
                    value.push_str(chars.as_str());
                    value
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn parse_contract_conditions(value: &Value) -> Vec<(String, String)> {
    let Some(object) = value.as_object() else {
        return Vec::new();
    };

    object
        .iter()
        .filter_map(|(key, value)| {
            let rendered = match value {
                Value::Null => None,
                Value::Bool(value) => Some(value.to_string()),
                Value::Number(value) => Some(value.to_string()),
                Value::String(value) => Some(value.trim().to_string()),
                Value::Array(items) => {
                    let joined = items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::trim))
                        .filter(|item| !item.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if joined.is_empty() {
                        None
                    } else {
                        Some(joined)
                    }
                }
                Value::Object(_) => Some(value.to_string()),
            }?;

            if rendered.is_empty() {
                None
            } else {
                Some((humanize_contract_condition_key(key), rendered))
            }
        })
        .collect()
}

pub(super) fn parse_quote_line_items(value: &Value) -> Vec<GeneratedContractLineItem> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let mut item = item.clone();
            crate::order_document_texts::germanize_legacy_catalog_line(&mut item);
            let object = item.as_object()?;
            let description = object
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string();
            if description.is_empty() {
                return None;
            }
            Some(GeneratedContractLineItem {
                description_items: object
                    .get("description_items")
                    .and_then(|value| serde_json::from_value(value.clone()).ok()),
                localized_sections: Vec::new(),
                description,
                quantity: quantity_text_de(
                    object
                        .get("quantity")
                        .and_then(Value::as_str)
                        .unwrap_or("1"),
                ),
                unit_price: match (
                    money::json_discount_percent(&item),
                    object
                        .get("unit_price")
                        .and_then(Value::as_str)
                        .and_then(parse_eur_decimal),
                ) {
                    (discount, Some(price)) if discount > Decimal::ZERO => {
                        crate::order_document_texts::discounted_line_price_label_de(
                            price,
                            "EUR",
                            "",
                            discount,
                            object
                                .get("quantity")
                                .and_then(Value::as_str)
                                .and_then(|text| text.trim().parse::<Decimal>().ok()),
                        )
                    }
                    _ => object
                        .get("unit_price")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                },
                line_gross: object
                    .get("line_net")
                    .or_else(|| object.get("line_gross"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                vat_rate: object
                    .get("vat_rate")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                is_cost_passthrough: crate::money::json_line_pass_through(&object),
                notes: object
                    .get("notes")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                tax_profile_id: object
                    .get("tax_profile_id")
                    .and_then(Value::as_str)
                    .and_then(|id| Uuid::parse_str(id).ok()),
                vat_category: object
                    .get("vat_category")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                exemption_reason: None,
            })
        })
        .collect()
}

pub(super) fn treatment_plan_visit_kind(
    language: &str,
    category: Option<&str>,
) -> Option<&'static str> {
    let category = category?.trim().to_ascii_lowercase();
    let kind = match (category.as_str(), language) {
        ("consultation", "ru") => "Консультация",
        ("consultation", "uk") => "Консультація",
        ("consultation", "en") => "Consultation",
        ("consultation", _) => "Beratung",
        ("examination", "ru") => "Обследование",
        ("examination", "uk") => "Обстеження",
        ("examination", "en") => "Examination",
        ("examination", _) => "Untersuchung",
        ("screening", "ru") => "Профилактическое обследование",
        ("screening", "uk") => "Профілактичне обстеження",
        ("screening", "en") => "Check-up",
        ("screening", _) => "Vorsorgeuntersuchung",
        ("diagnostics" | "imaging", "ru") => "Диагностика",
        ("diagnostics" | "imaging", "uk") => "Діагностика",
        ("diagnostics" | "imaging", "en") => "Diagnostics",
        ("diagnostics" | "imaging", _) => "Diagnostik",
        ("treatment", "ru") => "Лечение",
        ("treatment", "uk") => "Лікування",
        ("treatment", "en") => "Treatment",
        ("treatment", _) => "Behandlung",
        ("surgery", "ru") => "Операция",
        ("surgery", "uk") => "Операція",
        ("surgery", "en") => "Surgery",
        ("surgery", _) => "Operation",
        ("followup" | "follow_up", "ru") => "Контрольный осмотр",
        ("followup" | "follow_up", "uk") => "Контрольний огляд",
        ("followup" | "follow_up", "en") => "Follow-up visit",
        ("followup" | "follow_up", _) => "Kontrolluntersuchung",
        _ => return None,
    };
    Some(kind)
}

pub(super) fn treatment_plan_default_visit_kind(language: &str) -> &'static str {
    match language {
        "ru" => "Обследование и консультация",
        "uk" => "Обстеження та консультація",
        "en" => "Examination and consultation",
        _ => "Untersuchung und Beratung",
    }
}

pub(super) fn treatment_plan_neutral_visit(language: &str) -> &'static str {
    match language {
        "ru" => "Приём у врача",
        "uk" => "Прийом у лікаря",
        "en" => "Medical appointment",
        _ => "Ärztlicher Termin",
    }
}

pub(super) fn treatment_plan_concierge_line(language: &str, service_kind: &str) -> &'static str {
    match (service_kind, language) {
        ("transfer", "ru") => "Трансфер",
        ("transfer", "uk") => "Трансфер",
        ("transfer", _) => "Transfer",
        ("vip_terminal", "ru") => "VIP-сервис в аэропорту",
        ("vip_terminal", "uk") => "VIP-сервіс в аеропорту",
        ("vip_terminal", "en") => "VIP airport service",
        ("vip_terminal", _) => "VIP-Service am Flughafen",
        (_, "ru") => "Встреча",
        (_, "uk") => "Зустріч",
        (_, "en") => "Meeting",
        _ => "Treffen",
    }
}

pub(super) const TREATMENT_PLAN_CONCIERGE_KINDS: [&str; 4] = [
    "transfer",
    "chauffeur",
    "vip_terminal",
    "translation_support",
];

pub(super) fn treatment_plan_concierge_kind(service_kind: &str) -> Option<&'static str> {
    TREATMENT_PLAN_CONCIERGE_KINDS
        .iter()
        .copied()
        .find(|kind| *kind == service_kind)
}

pub(super) fn treatment_plan_title_is_printable(title: &str, private_names: &[String]) -> bool {
    let title = title.trim();
    if title.is_empty() {
        return false;
    }
    let lowered = title.to_lowercase();
    const PERSON_PREFIXES: [&str; 12] = [
        "herr ",
        "frau ",
        "dr.",
        "dr ",
        "prof.",
        "prof ",
        "mr ",
        "mr.",
        "mrs ",
        "ms ",
        "г-н",
        "доктор",
    ];
    if PERSON_PREFIXES
        .iter()
        .any(|prefix| lowered.starts_with(prefix))
    {
        return false;
    }
    let words: Vec<&str> = lowered
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    !private_names.iter().any(|name| {
        let name = name.trim().to_lowercase();
        if name.chars().count() < 3 {
            return false;
        }
        if name.contains(' ') || name.contains('-') {
            lowered.contains(&name)
        } else {
            words.contains(&name.as_str())
        }
    })
}

pub(super) fn treatment_plan_line_uses_title(item: &GeneratedAppointmentLine) -> bool {
    if item
        .patient_plan_text
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
    {
        return false;
    }
    match item.kind {
        TreatmentPlanLineKind::ConciergeService(_) => false,
        TreatmentPlanLineKind::OtherAppointment => {
            treatment_plan_title_is_printable(&item.title, &item.private_names)
        }
        TreatmentPlanLineKind::MedicalVisit => {
            let has_specialization = item
                .specialization
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty());
            !has_specialization
                && treatment_plan_title_is_printable(&item.title, &item.private_names)
        }
    }
}

pub(super) fn treatment_plan_line_text(item: &GeneratedAppointmentLine, language: &str) -> String {
    if let Some(text) = item
        .patient_plan_text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return text.to_string();
    }
    match item.kind {
        TreatmentPlanLineKind::ConciergeService(service_kind) => {
            treatment_plan_concierge_line(language, service_kind).to_string()
        }
        TreatmentPlanLineKind::OtherAppointment
            if treatment_plan_title_is_printable(&item.title, &item.private_names) =>
        {
            item.title.trim().to_string()
        }
        TreatmentPlanLineKind::OtherAppointment => {
            treatment_plan_concierge_line(language, "meeting").to_string()
        }
        TreatmentPlanLineKind::MedicalVisit => {
            let specialization = item
                .specialization
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let kind = treatment_plan_visit_kind(language, item.category.as_deref());
            match (kind, specialization) {
                (Some(kind), Some(specialization)) => format!("{kind} – {specialization}"),
                (None, Some(specialization)) => format!(
                    "{} – {specialization}",
                    treatment_plan_default_visit_kind(language)
                ),
                _ if treatment_plan_title_is_printable(&item.title, &item.private_names) => {
                    item.title.trim().to_string()
                }
                (Some(kind), None) => kind.to_string(),
                (None, None) => treatment_plan_neutral_visit(language).to_string(),
            }
        }
    }
}

pub(super) fn short_weekday(language: &str, weekday: Weekday) -> &'static str {
    match (language, weekday) {
        ("ru", Weekday::Mon) => "Пн.",
        ("ru", Weekday::Tue) => "Вт.",
        ("ru", Weekday::Wed) => "Ср.",
        ("ru", Weekday::Thu) => "Чт.",
        ("ru", Weekday::Fri) => "Пт.",
        ("ru", Weekday::Sat) => "Сб.",
        ("ru", Weekday::Sun) => "Вс.",
        ("uk", Weekday::Mon) => "Пн.",
        ("uk", Weekday::Tue) => "Вт.",
        ("uk", Weekday::Wed) => "Ср.",
        ("uk", Weekday::Thu) => "Чт.",
        ("uk", Weekday::Fri) => "Пт.",
        ("uk", Weekday::Sat) => "Сб.",
        ("uk", Weekday::Sun) => "Нд.",
        ("en", Weekday::Mon) => "Mon.",
        ("en", Weekday::Tue) => "Tue.",
        ("en", Weekday::Wed) => "Wed.",
        ("en", Weekday::Thu) => "Thu.",
        ("en", Weekday::Fri) => "Fri.",
        ("en", Weekday::Sat) => "Sat.",
        ("en", Weekday::Sun) => "Sun.",
        (_, Weekday::Mon) => "Mo.",
        (_, Weekday::Tue) => "Di.",
        (_, Weekday::Wed) => "Mi.",
        (_, Weekday::Thu) => "Do.",
        (_, Weekday::Fri) => "Fr.",
        (_, Weekday::Sat) => "Sa.",
        (_, Weekday::Sun) => "So.",
    }
}

pub(super) fn treatment_plan_day_heading(
    date: NaiveDate,
    language: &str,
    second_language: Option<&str>,
) -> String {
    let mut weekdays = vec![short_weekday("de", date.weekday())];
    for extra in [Some(language), second_language].into_iter().flatten() {
        let label = short_weekday(extra, date.weekday());
        if !weekdays.contains(&label) {
            weekdays.push(label);
        }
    }
    let weekdays = weekdays
        .iter()
        .enumerate()
        .map(|(index, label)| {
            if index + 1 < weekdays.len() {
                label.trim_end_matches('.')
            } else {
                *label
            }
        })
        .collect::<Vec<_>>()
        .join("./");
    format!("{weekdays}, {}", date.format("%d.%m.%Y"))
}

pub(super) fn treatment_plan_day_notes(items: &[&GeneratedAppointmentLine]) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    for item in items {
        if let Some(note) = item
            .patient_preparation_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            && !notes.iter().any(|known| known == note)
        {
            notes.push(note.to_string());
        }
    }
    notes
}

pub(super) fn treatment_plan_time(item: &GeneratedAppointmentLine) -> String {
    item.time_start
        .map(|value| value.format("%H:%M").to_string())
        .unwrap_or_default()
}

pub(super) fn treatment_plan_until(
    item: &GeneratedAppointmentLine,
    second_language: Option<&str>,
) -> Option<String> {
    let end_date = item.end_date.filter(|end| *end > item.date)?;
    let word = match second_language {
        Some("ru" | "uk") => "bis/до",
        Some("en") => "bis/until",
        _ => "bis",
    };
    let day = end_date.format("%d.%m.%Y");
    Some(match item.time_end {
        Some(time) => format!("{word} {day} {}", time.format("%H:%M")),
        None => format!("{word} {day}"),
    })
}

pub(super) fn treatment_plan_printed_line(
    item: &GeneratedAppointmentLine,
    context: &GeneratedTreatmentPlanContext,
) -> String {
    let line = treatment_plan_line_text(item, treatment_plan_line_language(context));
    match treatment_plan_until(item, context.weekday_second_language.as_deref()) {
        Some(until) => format!("{line} ({until})"),
        None => line,
    }
}

pub(super) fn treatment_plan_second_language(
    document_language: &str,
    patient_languages: &[String],
) -> Option<String> {
    let languages = patient_languages
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .collect::<Vec<_>>();
    if languages.iter().any(|value| value == document_language) {
        return None;
    }
    languages
        .into_iter()
        .find(|value| matches!(value.as_str(), "ru" | "uk" | "en"))
}

pub(super) fn treatment_plan_line_language(context: &GeneratedTreatmentPlanContext) -> &str {
    context
        .weekday_second_language
        .as_deref()
        .unwrap_or(&context.language)
}

pub(super) fn treatment_plan_machine_translation_note(
    second_language: Option<&str>,
) -> &'static str {
    match second_language {
        Some("ru") => "Часть текста переведена автоматически.",
        Some("uk") => "Частину тексту перекладено автоматично.",
        Some("en") => "Part of the text was translated automatically.",
        Some("es") => "Parte del texto fue traducida automáticamente.",
        _ => "Ein Teil des Textes wurde maschinell übersetzt.",
    }
}

pub(super) fn treatment_plan_title(second_language: Option<&str>) -> &'static str {
    match second_language {
        Some("ru") => "Untersuchungsplan / Программа медицинских обследований",
        Some("uk") => "Untersuchungsplan / Програма медичних обстежень",
        Some("en") => "Untersuchungsplan / Medical examination programme",
        Some("es") => "Untersuchungsplan / Plan de exámenes médicos",
        _ => "Untersuchungsplan",
    }
}

pub(super) fn treatment_plan_label(key: &str, second_language: Option<&str>) -> String {
    let german = match key {
        "patient" => "Patient",
        "birth_date" => "Geb. am",
        "date" => "Datum",
        _ => "Wichtige Hinweise",
    };
    let second = match (key, second_language) {
        ("patient", Some("ru")) => "Пациент",
        ("patient", Some("uk")) => "Пацієнт",
        ("birth_date", Some("ru")) => "дата рождения",
        ("birth_date", Some("uk")) => "дата народження",
        ("birth_date", Some("en")) => "date of birth",
        ("date", Some("ru" | "uk")) => "дата",
        ("date", Some("en")) => "date",
        ("notes", Some("ru")) => "Важные указания",
        ("notes", Some("uk")) => "Важливі вказівки",
        ("notes", Some("en")) => "Important notes",
        _ => return german.to_string(),
    };
    format!("{german}/{second}")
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

#[cfg(test)]
mod treatment_plan_line_tests {
    use super::{
        GeneratedAppointmentLine, TreatmentPlanLineKind, treatment_plan_day_heading,
        treatment_plan_day_notes, treatment_plan_line_text, treatment_plan_second_language,
        treatment_plan_title_is_printable, treatment_plan_until,
    };
    use chrono::{NaiveDate, NaiveTime};

    fn visit(title: &str) -> GeneratedAppointmentLine {
        GeneratedAppointmentLine {
            date: NaiveDate::from_ymd_opt(2026, 4, 20).unwrap(),
            time_start: NaiveTime::from_hms_opt(10, 0, 0),
            end_date: None,
            time_end: None,
            kind: TreatmentPlanLineKind::MedicalVisit,
            title: title.to_string(),
            category: None,
            specialization: None,
            patient_plan_text: None,
            patient_preparation_note: None,
            private_names: vec![
                "Herr Ulrich Hölzenbein".to_string(),
                "Hölzenbein".to_string(),
                "Klinik am See".to_string(),
            ],
        }
    }

    #[test]
    fn a_visit_over_several_days_says_until_when_it_lasts() {
        let mut item = visit("Operation");
        assert_eq!(treatment_plan_until(&item, Some("ru")), None);
        item.end_date = Some(item.date);
        assert_eq!(treatment_plan_until(&item, Some("ru")), None);

        item.time_start = NaiveTime::from_hms_opt(20, 0, 0);
        item.end_date = NaiveDate::from_ymd_opt(2026, 4, 21);
        item.time_end = NaiveTime::from_hms_opt(10, 0, 0);
        assert_eq!(
            treatment_plan_until(&item, Some("ru")).as_deref(),
            Some("bis/до 21.04.2026 10:00")
        );
        assert_eq!(
            treatment_plan_until(&item, Some("uk")).as_deref(),
            Some("bis/до 21.04.2026 10:00")
        );
        assert_eq!(
            treatment_plan_until(&item, Some("en")).as_deref(),
            Some("bis/until 21.04.2026 10:00")
        );
        assert_eq!(
            treatment_plan_until(&item, None).as_deref(),
            Some("bis 21.04.2026 10:00")
        );
        item.time_start = None;
        item.time_end = None;
        assert_eq!(
            treatment_plan_until(&item, None).as_deref(),
            Some("bis 21.04.2026")
        );
    }

    #[test]
    fn a_title_naming_the_doctor_or_the_clinic_is_never_printed() {
        let names = visit("").private_names;
        assert!(!treatment_plan_title_is_printable(
            "Herr Ulrich Hölzenbein",
            &names
        ));
        assert!(!treatment_plan_title_is_printable(
            "Termin Hölzenbein",
            &names
        ));
        assert!(!treatment_plan_title_is_printable("Dr. Muster", &names));
        assert!(!treatment_plan_title_is_printable(
            "Vorgespräch Klinik am See",
            &names
        ));
        assert!(!treatment_plan_title_is_printable("  ", &names));
        assert!(treatment_plan_title_is_printable("Belastungs-EKG", &names));
    }

    #[test]
    fn a_medical_visit_is_named_by_its_specialization_never_by_the_doctor() {
        let mut item = visit("Herr Ulrich Hölzenbein");
        item.specialization = Some("Kardiologie".to_string());
        assert_eq!(
            treatment_plan_line_text(&item, "de"),
            "Untersuchung und Beratung – Kardiologie"
        );
        item.category = Some("consultation".to_string());
        assert_eq!(
            treatment_plan_line_text(&item, "de"),
            "Beratung – Kardiologie"
        );
        assert_eq!(
            treatment_plan_line_text(&item, "ru"),
            "Консультация – Kardiologie"
        );

        item.specialization = None;
        assert_eq!(treatment_plan_line_text(&item, "de"), "Beratung");
        item.category = None;
        assert_eq!(treatment_plan_line_text(&item, "de"), "Ärztlicher Termin");
        item.title = "Belastungs-EKG".to_string();
        assert_eq!(treatment_plan_line_text(&item, "de"), "Belastungs-EKG");

        item.patient_plan_text = Some("Предоперационное обследование кардиолога (ЭКГ)".to_string());
        assert_eq!(
            treatment_plan_line_text(&item, "de"),
            "Предоперационное обследование кардиолога (ЭКГ)"
        );
    }

    #[test]
    fn title_is_not_translated_when_overridden_by_patient_text_or_specialization() {
        let mut item = visit("Belastungs-EKG");
        assert!(super::treatment_plan_line_uses_title(&item));

        item.specialization = Some("Kardiologie".to_string());
        assert!(!super::treatment_plan_line_uses_title(&item));

        item.specialization = None;
        item.patient_plan_text = Some("ЭКГ с нагрузкой".to_string());
        assert!(!super::treatment_plan_line_uses_title(&item));

        item.patient_plan_text = None;
        item.kind = TreatmentPlanLineKind::ConciergeService("transfer");
        assert!(!super::treatment_plan_line_uses_title(&item));

        item.kind = TreatmentPlanLineKind::OtherAppointment;
        assert!(super::treatment_plan_line_uses_title(&item));
    }

    #[test]
    fn concierge_services_and_other_appointments_name_no_person() {
        let mut item = visit("");
        item.kind = TreatmentPlanLineKind::ConciergeService("chauffeur");
        assert_eq!(treatment_plan_line_text(&item, "ru"), "Встреча");
        assert_eq!(treatment_plan_line_text(&item, "de"), "Treffen");
        item.kind = TreatmentPlanLineKind::ConciergeService("transfer");
        assert_eq!(treatment_plan_line_text(&item, "de"), "Transfer");
        item.kind = TreatmentPlanLineKind::OtherAppointment;
        item.title = "Reisebriefing".to_string();
        assert_eq!(treatment_plan_line_text(&item, "de"), "Reisebriefing");
        item.title = "Herr Ulrich Hölzenbein".to_string();
        assert_eq!(treatment_plan_line_text(&item, "de"), "Treffen");
    }

    #[test]
    fn the_day_heading_names_the_weekday_in_german_and_in_the_patients_language() {
        let monday = NaiveDate::from_ymd_opt(2026, 4, 20).unwrap();
        assert_eq!(
            treatment_plan_day_heading(monday, "de", None),
            "Mo., 20.04.2026"
        );
        assert_eq!(
            treatment_plan_day_heading(monday, "de", Some("ru")),
            "Mo./Пн., 20.04.2026"
        );
        assert_eq!(
            treatment_plan_day_heading(monday, "ru", None),
            "Mo./Пн., 20.04.2026"
        );
        assert_eq!(
            treatment_plan_second_language("de", &["uk".to_string(), "en".to_string()]),
            Some("uk".to_string())
        );
        assert_eq!(
            treatment_plan_second_language("de", &["ar".to_string(), "en".to_string()]),
            Some("en".to_string())
        );
        assert_eq!(
            treatment_plan_second_language("de", &["de".to_string(), "en".to_string()]),
            None
        );
    }

    #[test]
    fn the_preparation_notes_of_a_day_are_printed_once() {
        let mut first = visit("");
        first.patient_preparation_note = Some("Пожалуйста, не завтракайте!".to_string());
        let mut second = visit("");
        second.patient_preparation_note = Some(" Пожалуйста, не завтракайте! ".to_string());
        let third = visit("");
        assert_eq!(
            treatment_plan_day_notes(&[&first, &second, &third]),
            vec!["Пожалуйста, не завтракайте!".to_string()]
        );
    }
}

pub(super) fn localized_weekday(language: &str, weekday: Weekday) -> &'static str {
    match (language, weekday) {
        ("uk", Weekday::Mon) => "Понеділок",
        ("uk", Weekday::Tue) => "Вівторок",
        ("uk", Weekday::Wed) => "Середа",
        ("uk", Weekday::Thu) => "Четвер",
        ("uk", Weekday::Fri) => "П’ятниця",
        ("uk", Weekday::Sat) => "Субота",
        ("uk", Weekday::Sun) => "Неділя",
        ("en", Weekday::Mon) => "Monday",
        ("en", Weekday::Tue) => "Tuesday",
        ("en", Weekday::Wed) => "Wednesday",
        ("en", Weekday::Thu) => "Thursday",
        ("en", Weekday::Fri) => "Friday",
        ("en", Weekday::Sat) => "Saturday",
        ("en", Weekday::Sun) => "Sunday",
        (_, Weekday::Mon) => "Montag",
        (_, Weekday::Tue) => "Dienstag",
        (_, Weekday::Wed) => "Mittwoch",
        (_, Weekday::Thu) => "Donnerstag",
        (_, Weekday::Fri) => "Freitag",
        (_, Weekday::Sat) => "Samstag",
        (_, Weekday::Sun) => "Sonntag",
    }
}

pub(super) fn format_localized_date(date: NaiveDate, language: &str) -> String {
    match language {
        "uk" | "en" => format!(
            "{}, {}",
            localized_weekday(language, date.weekday()),
            date.format("%d.%m.%Y")
        ),
        _ => format!(
            "{}, den {}",
            localized_weekday(language, date.weekday()),
            date.format("%d.%m.%Y")
        ),
    }
}

pub(super) fn format_medication_dose(item: &GeneratedMedicationLine) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(dose) = item
        .dose
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(dose.to_string());
    }
    if let Some(unit) = item
        .dose_unit
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(unit.to_string());
    }
    if let Some(extra_unit) = item
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(extra_unit.to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

pub(super) fn normalized_medication_type(value: &str) -> &str {
    match value {
        "temporary" => "temporary",
        _ => "permanent",
    }
}

pub(super) fn medication_type_rank(value: &str) -> i32 {
    match normalized_medication_type(value) {
        "permanent" => 0,
        _ => 1,
    }
}

pub(super) fn medication_heading(language: &str, medication_type: &str) -> &'static str {
    match normalized_medication_type(medication_type) {
        "temporary" => translated_label(language, "medication_temporary"),
        _ => translated_label(language, "medication_permanent"),
    }
}

pub(super) fn grouped_treatment_plan_appointments(
    context: &GeneratedTreatmentPlanContext,
) -> BTreeMap<NaiveDate, Vec<&GeneratedAppointmentLine>> {
    let mut appointments_by_day: BTreeMap<NaiveDate, Vec<&GeneratedAppointmentLine>> =
        BTreeMap::new();
    for appointment in &context.appointments {
        appointments_by_day
            .entry(appointment.date)
            .or_default()
            .push(appointment);
    }
    appointments_by_day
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
