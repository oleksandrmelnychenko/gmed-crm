use super::*;

#[derive(Deserialize, Default, Clone)]
pub(super) struct GenerateDocumentRequest {
    pub(super) template_id: String,
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) appointment_id: Option<Uuid>,
    pub(super) replace_document_id: Option<Uuid>,
    pub(super) auto_name: Option<String>,
    pub(super) status: Option<String>,
    pub(super) visibility: Option<String>,
    pub(super) klinik: Option<String>,
    pub(super) ursprung: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) document_direction: Option<String>,
    pub(super) document_variant: Option<String>,
    pub(super) document_language: Option<String>,
    pub(super) access_category: Option<String>,
    pub(super) document_date: Option<NaiveDate>,
    pub(super) source_person: Option<String>,
    pub(super) source_institution: Option<String>,
    pub(super) addressee_person: Option<String>,
    pub(super) addressee_institution: Option<String>,
    pub(super) financial_status: Option<String>,
    pub(super) payment_due_date: Option<NaiveDate>,
    pub(super) payment_date: Option<NaiveDate>,
    pub(super) payment_method: Option<String>,
    pub(super) language: Option<String>,
    pub(super) title_override: Option<String>,
    pub(super) introduction: Option<String>,
    pub(super) closing_note: Option<String>,
    pub(super) manual_text: Option<String>,
    pub(super) text_block_keys: Option<Vec<String>>,
    #[serde(default)]
    pub(super) bindings: Option<DocumentBindingOverrides>,
    #[serde(skip)]
    pub(super) source_cost_estimate_id: Option<Uuid>,
    #[serde(default)]
    pub(super) paper_form: bool,
    #[serde(skip)]
    pub(super) agency_template_docx: Option<Vec<u8>>,
    #[serde(skip)]
    pub(super) from_agency_template: bool,
    #[serde(skip)]
    pub(super) system_context: Option<Value>,
}

pub(super) struct GeneratedTemplateRenderContext<'a> {
    pub(super) state: &'a AppState,
    pub(super) auth: &'a AuthUser,
    pub(super) body: &'a GenerateDocumentRequest,
    pub(super) template: DocumentTemplateDefinition,
    pub(super) patient_id: Option<Uuid>,
    pub(super) patient_uuid: Uuid,
    pub(super) lead_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) appointment_id: Option<Uuid>,
    pub(super) language: &'static str,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
    pub(super) generated_doc_id: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) introduction: Option<String>,
    pub(super) closing_note: Option<String>,
    pub(super) text_blocks: Vec<String>,
    pub(super) manual_text: Option<&'a str>,
    pub(super) bindings: DocumentBindingOverrides,
    pub(super) intake_context: Option<&'a Value>,
    pub(super) repeat_context: Option<&'a Value>,
    pub(super) prepared_contracting: Option<ContractingDoc>,
    pub(super) order_number: Option<String>,
    pub(super) patient_pid: String,
    pub(super) patient_name: String,
    pub(super) patient_first_name: String,
    pub(super) patient_last_name: String,
    pub(super) patient_title: Option<String>,
    pub(super) patient_languages: Vec<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) patient_gender: String,
    pub(super) nationality: Option<String>,
    pub(super) residence_country: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) patient_party: DocPartyBlock,
    pub(super) consent_custody: Option<String>,
    pub(super) cost_estimate_lines: Option<CostEstimateLines>,
    pub(super) own_consent_choice: Option<crate::consent_choices::OwnConsentChoice>,
    pub(super) gwg_legal_entity_sheet: Option<gwg_legal_entity::LegalEntitySheet>,
}

pub(super) struct GeneratedTemplateRenderResult {
    pub(super) preview_html: String,
    pub(super) pdf_bytes: Vec<u8>,
    pub(super) gwg_sheet_person: Option<String>,
    pub(super) gwg_legal_entity_name: Option<String>,
    pub(super) organisation_self_disclosure: bool,
}

impl GeneratedTemplateRenderResult {
    pub(super) fn simple(preview_html: String, pdf_bytes: Vec<u8>) -> Self {
        Self {
            preview_html,
            pdf_bytes,
            gwg_sheet_person: None,
            gwg_legal_entity_name: None,
            organisation_self_disclosure: false,
        }
    }
}

pub(super) async fn generate_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(mut body): Json<GenerateDocumentRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsManage) {
        return resp;
    }
    if body
        .bindings
        .as_ref()
        .and_then(|bindings| bindings.cost_threshold.as_deref())
        .map(str::trim)
        .is_some_and(|value| {
            !value.is_empty() && crate::money::parse_non_negative_amount(value).is_none()
        })
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "cost_threshold must be a non-negative amount",
        );
    }

    if let Some(replace_document_id) = body.replace_document_id
        && let Err(response) =
            require_existing_document_upload_access(&state, &auth, replace_document_id).await
    {
        return response;
    }
    if let Some(replace_document_id) = body.replace_document_id {
        match sqlx::query_scalar::<_, bool>("SELECT document_manual_version_locked($1)")
            .bind(replace_document_id)
            .fetch_one(&state.db)
            .await
        {
            Ok(false) => {}
            Ok(true) => return document_locked_by_active_order(),
            Err(error) => {
                tracing::error!(%error, %replace_document_id, "check the order lock of a new version");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check the document",
                );
            }
        }
    }

    if let Some(agency_template_id) =
        crate::routes::document_template_imports::parse_public_id(&body.template_id)
    {
        use crate::routes::document_template_imports::TemplateSubject;
        let (resolved_patient_id, resolved_lead_id, resolved_order_id, resolved_appointment_id) =
            match validate_document_context(
                &state,
                body.patient_id,
                body.lead_id,
                body.order_id,
                body.appointment_id,
            )
            .await
            {
                Ok(value) => value,
                Err(resp) => return resp,
            };
        let subject = match (resolved_patient_id, resolved_lead_id) {
            (Some(patient_id), _) => {
                if let Err(resp) =
                    require_generated_document_patient_access(&state, &auth, patient_id).await
                {
                    return resp;
                }
                TemplateSubject::Patient(patient_id)
            }
            (None, Some(lead_id)) => TemplateSubject::Lead(lead_id),
            (None, None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Generated documents must be linked to a patient or lead",
                );
            }
        };
        let rendered = match crate::routes::document_template_imports::render_for_generation(
            &state,
            agency_template_id,
            subject,
            resolved_order_id,
            resolved_appointment_id,
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        let is_blank =
            |value: &Option<String>| value.as_deref().is_none_or(|value| value.trim().is_empty());
        body.template_id = "free_text_document".to_string();
        body.ursprung = Some(format!("template:{}", rendered.public_id));
        if rendered.docx.is_some() || is_blank(&body.manual_text) {
            body.manual_text = Some(rendered.text);
        }
        body.agency_template_docx = rendered.docx;
        body.from_agency_template = true;
        if is_blank(&body.title_override) {
            body.title_override = Some(rendered.label.clone());
        }
        if is_blank(&body.language) {
            body.language = Some(rendered.language);
        }
        if is_blank(&body.auto_name) {
            body.auto_name = Some(format!(
                "{} · {} · {}",
                rendered.label,
                rendered.patient_name,
                crate::app_time::today().format("%d.%m.%Y")
            ));
        }
    }

    if let Some(provider_template_id) = parse_provider_template_public_id(body.template_id.trim()) {
        if body.lead_id.is_some() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Provider templates require a patient context",
            );
        }
        let (resolved_patient_id, _, _, _) = match validate_document_context(
            &state,
            body.patient_id,
            None,
            body.order_id,
            body.appointment_id,
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        let Some(resolved_patient_id) = resolved_patient_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Generated documents must be linked to a patient",
            );
        };
        if let Err(resp) =
            require_generated_document_patient_access(&state, &auth, resolved_patient_id).await
        {
            return resp;
        }
        let template = match load_provider_document_template(&state, provider_template_id).await {
            Ok(Some(value)) => value,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown document template",
                );
            }
            Err(resp) => return resp,
        };
        return Box::pin(generate_provider_document_from_template(
            &state, &auth, &body, template,
        ))
        .await;
    }

    let Some(template) = document_template_by_id(body.template_id.trim()) else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown document template",
        );
    };

    if template.id == "free_text_document"
        && !body
            .manual_text
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Free text document requires document text",
        );
    }

    let has_free_form_override = body
        .manual_text
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || body
            .title_override
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        || body
            .introduction
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        || body
            .closing_note
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
    if is_structured_generated_document_template(template.id) && has_free_form_override {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Structured document templates do not support free-form text overrides",
        );
    }

    let status = body
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(template.default_status);
    let visibility = body
        .visibility
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(template.default_visibility);
    if !matches!(status, "draft" | "active" | "archived") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid document status");
    }
    if parse_share_status(visibility).is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid document visibility",
        );
    }

    if body.language.as_deref().is_some()
        && normalize_document_language(body.language.as_deref()).is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown document language",
        );
    }

    let (patient_id, lead_id, order_id, appointment_id) = match validate_document_context(
        &state,
        body.patient_id,
        body.lead_id,
        body.order_id,
        body.appointment_id,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if patient_id.is_none() && lead_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Generated documents must be linked to a patient or lead",
        );
    }
    if let Some(patient_uuid) = patient_id
        && let Err(resp) =
            require_generated_document_patient_access(&state, &auth, patient_uuid).await
    {
        return resp;
    }

    if lead_id.is_some()
        && !is_lead_allowed_document_template(template.id)
        && !body.from_agency_template
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "This template is only available after patient conversion",
        );
    }
    if matches!(
        template.id,
        "payer_cost_estimate" | "cost_coverage_declaration"
    ) {
        let missing = match state.db.acquire().await {
            Ok(mut conn) => {
                crate::routes::lead_payer_package::cost_estimate_consent_missing(
                    &mut conn, lead_id, order_id,
                )
                .await
            }
            Err(error) => Err(error),
        };
        match missing {
            Ok(false) => {}
            Ok(true) => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": "cost_estimate_consent_missing",
                        "message": "The patient has not agreed that the cost estimate is passed on to the payer",
                    })),
                )
                    .into_response();
            }
            Err(error) => {
                tracing::error!(error = %error, "check the cost estimate consent");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check the cost estimate consent",
                );
            }
        }
    }
    if matches!(
        template.id,
        "framework_contract" | "single_order" | "order_cost_estimate"
    ) {
        let mut conn = match state.db.acquire().await {
            Ok(conn) => conn,
            Err(error) => {
                tracing::error!(error = %error, "acquire representative document preflight");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check representatives",
                );
            }
        };
        match crate::routes::lead_representatives::contract_subject_details_missing(
            &mut conn, lead_id, patient_id, order_id,
        )
        .await
        {
            Ok(missing) if !missing.is_empty() => {
                return crate::routes::lead_representatives::contract_details_incomplete(&missing);
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(error = %error, "preflight representative contract document");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check representatives",
                );
            }
        }
    }
    let intake_generation_guard = if let Some(id) = order_id {
        match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM order_intakes WHERE order_id=$1) OR repeat_order_document_context($1) IS NOT NULL",
        )
        .bind(id)
        .fetch_one(&state.db)
        .await
        {
            Ok(true) => Some(
                state
                    .keyed_locks
                    .lock(format!("order-intake-pdf:{id}"))
                    .await,
            ),
            Ok(false) => None,
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load order preparation",
                );
            }
        }
    } else {
        None
    };
    let _lead_form_guard = match (
        lead_id,
        body.replace_document_id,
        lead_single_form_group(template.id),
    ) {
        (Some(lead), None, Some(group)) => {
            let guard = state
                .keyed_locks
                .lock(format!("lead-form-pdf:{lead}:{}", group[0]))
                .await;
            match current_lead_form_document(&state.db, lead, group).await {
                Ok(Some(existing)) => return lead_form_version_exists(existing),
                Ok(None) => Some(guard),
                Err(_) => {
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to check existing document version",
                    );
                }
            }
        }
        _ => None,
    };
    let refreshes_order_quote = order_id.is_some()
        && matches!(template.id, "single_order" | "order_cost_estimate")
        && body
            .bindings
            .as_ref()
            .is_none_or(|bindings| bindings.service_lines.is_empty());
    if refreshes_order_quote
        && body.replace_document_id.is_none()
        && let Some(order_uuid) = order_id
        && let Err(response) = crate::routes::contracts::refresh_order_quote_for_document(
            &state,
            auth.user_id,
            order_uuid,
        )
        .await
    {
        return response;
    }
    let mut intake_context =
        match crate::routes::order_intakes::document_context(&state, order_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    let mut repeat_context = if matches!(
        template.id,
        "single_order" | "order_cost_estimate" | "payer_cost_estimate"
    ) {
        match sqlx::query_scalar::<_, Option<Value>>("SELECT repeat_order_document_context($1)")
            .bind(order_id)
            .fetch_one(&state.db)
            .await
        {
            Ok(value) => value,
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load current repeat-order context",
                );
            }
        }
    } else {
        None
    };
    let patient_uuid = patient_id.unwrap_or_else(Uuid::nil);

    let patient_row = if let Some(patient_uuid) = patient_id {
        match sqlx::query(
            r#"SELECT patient_id, title, first_name, last_name, birth_date, gender,
                      languages, nationality, residence_country, insurance_provider,
                      email, phone_primary, address_supplement, address_street, address_city, address_zip, address_country
               FROM patients
               WHERE id = $1"#,
        )
        .bind(patient_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "load template patient context");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load patient context",
                );
            }
        }
    } else {
        let lead_uuid = lead_id.unwrap_or_else(Uuid::nil);
        match sqlx::query(
            r#"SELECT
                      'LEAD-' || upper(left(replace(id::text, '-', ''), 8)) AS patient_id,
                      NULL::text AS title,
                      first_name,
                      last_name,
                      date_of_birth AS birth_date,
                      CASE legal_sex
                          WHEN 'female' THEN 'female'
                          WHEN 'male' THEN 'male'
                          ELSE 'diverse'
                      END AS gender,
                      CASE
                          WHEN NULLIF(btrim(primary_language), '') IS NULL THEN ARRAY[]::text[]
                          ELSE ARRAY[primary_language]
                      END AS languages,
                      NULL::text AS nationality,
                      country AS residence_country,
                      insurance_provider,
                      email,
                      phone AS phone_primary,
                      address_supplement,
                      street_address AS address_street,
                      city AS address_city,
                      zip_code AS address_zip,
                      country AS address_country
               FROM leads
               WHERE id = $1 AND converted_patient_id IS NULL"#,
        )
        .bind(lead_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(e) => {
                tracing::error!(error = %e, lead_id = %lead_uuid, "load template lead context");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load lead context",
                );
            }
        }
    };

    let mut consent_custody: Option<String> = None;
    if matches!(
        template.id,
        "consent_data_release_child" | "consent_data_release_single"
    ) {
        let birth_date = patient_row
            .try_get::<Option<NaiveDate>, _>("birth_date")
            .ok()
            .flatten();
        if birth_date.is_some()
            && !crate::services::contracting_party::is_minor_on(
                birth_date,
                crate::app_time::today(),
            )
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": "child_consent_for_adult",
                    "message": "The consent forms for a child are generated only for a minor patient",
                })),
            )
                .into_response();
        }
        if let Some(lead_uuid) = lead_id {
            let custody = match state.db.acquire().await {
                Ok(mut conn) => {
                    match crate::routes::lead_representatives::load(&mut conn, lead_uuid).await {
                        Ok(loaded) => {
                            loaded.and_then(|loaded| loaded.representation.answers.custody)
                        }
                        Err(error) => {
                            tracing::error!(%error, %lead_uuid, "load custody for the consent form");
                            return err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to load the custody",
                            );
                        }
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "acquire custody for the consent form");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load the custody",
                    );
                }
            };
            consent_custody = custody.clone();
            if let Some(expected) = consent_form_for_custody(custody.as_deref())
                && expected != template.id
            {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({
                        "error": "consent_form_custody_mismatch",
                        "code": "consent_form_custody_mismatch",
                        "message": "The consent form does not match the child's custody",
                        "custody": custody,
                        "expected_template": expected,
                    })),
                )
                    .into_response();
            }
        }
    }

    let patient_pid = patient_row
        .try_get::<String, _>("patient_id")
        .unwrap_or_else(|_| "PID".to_string());
    let patient_name = format!(
        "{} {}",
        patient_row
            .try_get::<String, _>("first_name")
            .unwrap_or_default()
            .trim(),
        patient_row
            .try_get::<String, _>("last_name")
            .unwrap_or_default()
            .trim()
    )
    .trim()
    .to_string();
    let patient_title = patient_row
        .try_get::<Option<String>, _>("title")
        .unwrap_or_default();
    let patient_languages = patient_row
        .try_get::<Vec<String>, _>("languages")
        .unwrap_or_default();
    let birth_date = patient_row
        .try_get::<Option<NaiveDate>, _>("birth_date")
        .unwrap_or_default();
    let patient_gender = patient_row
        .try_get::<String, _>("gender")
        .unwrap_or_else(|_| "diverse".to_string());
    let nationality = patient_row
        .try_get::<Option<String>, _>("nationality")
        .unwrap_or_default();
    let residence_country = patient_row
        .try_get::<Option<String>, _>("residence_country")
        .unwrap_or_default();
    let insurance_provider = patient_row
        .try_get::<Option<String>, _>("insurance_provider")
        .unwrap_or_default();
    if matches!(
        template.id,
        crate::consent_choices::TEMPLATE | "confidentiality_release"
    ) && crate::routes::leads::is_minor_on(birth_date, crate::app_time::today())
    {
        return gwg_sheet_refusal(
            "minor_consent_form_required",
            "For a minor the parents or the guardian sign the child's consent form",
        );
    }
    if let Some(requested_language) = normalize_document_language(body.language.as_deref())
        && !template.languages.contains(&requested_language)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Language is not supported by the selected template",
        );
    }
    let language = if template.id == "cost_estimate" {
        resolve_cost_estimate_language(
            body.language.as_deref(),
            &patient_languages,
            residence_country.as_deref(),
            template.languages,
        )
    } else {
        resolve_document_language(
            body.language.as_deref(),
            &patient_languages,
            template.languages,
        )
    };

    if matches!(
        template.id,
        "single_order" | "order_cost_estimate" | "payer_cost_estimate"
    ) && order_id.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order context is required for this document",
        );
    }
    if template.id == "cost_coverage_declaration" && order_id.is_none() && lead_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order context is required for this document",
        );
    }

    let cost_estimate_lines = if template.id == "cost_estimate" {
        let selection = if let Some(context) = &intake_context {
            intake_documents::estimate_selection(context)
        } else {
            match load_lead_cost_estimate_catalog_selection(&state, lead_id).await {
                Ok(value) => value,
                Err(resp) => return resp,
            }
        };
        let no_bindings = DocumentBindingOverrides::default();
        match resolve_cost_estimate_lines(
            selection,
            intake_context.is_some() || lead_id.is_some(),
            body.bindings.as_ref().unwrap_or(&no_bindings),
        ) {
            Ok(lines) => Some(lines),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    } else {
        None
    };

    let prepared_contract_id = if template.id == "framework_contract" && order_id.is_some() {
        match sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT COALESCE((SELECT contract_id FROM orders WHERE id=$1),
                (SELECT id FROM framework_contracts WHERE patient_id=$2
                 ORDER BY created_at DESC,id DESC LIMIT 1))",
        )
        .bind(order_id)
        .bind(patient_uuid)
        .fetch_one(&state.db)
        .await
        {
            Ok(id) => id,
            Err(error) => {
                tracing::error!(error = %error, "load contractual party framework context");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load framework contract context",
                );
            }
        }
    } else {
        None
    };
    let prepared_contracting = if order_id.is_some()
        && matches!(
            template.id,
            "framework_contract"
                | "single_order"
                | "order_cost_estimate"
                | "payer_cost_estimate"
                | "cost_coverage_declaration"
        ) {
        match load_contracting_doc(
            &state,
            patient_uuid,
            lead_id,
            order_id,
            prepared_contract_id,
            crate::app_time::today(),
        )
        .await
        {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };
    let contracting_fingerprint = prepared_contracting
        .as_ref()
        .map(ContractingDoc::fingerprint);
    let order_payer_fingerprint = if (intake_context.is_some() || repeat_context.is_some())
        && matches!(template.id, "single_order" | "cost_coverage_declaration")
    {
        match load_invoice_payer(
            &state,
            order_id,
            patient_uuid,
            template.id == "cost_coverage_declaration",
        )
        .await
        {
            Ok(payer) => payer.as_ref().map(DocPartyBlock::payer_fingerprint),
            Err(response) => return response,
        }
    } else {
        None
    };

    if let (Some(context), true, false) = (
        intake_context.as_ref().or(repeat_context.as_ref()),
        intake_generation_guard.is_some(),
        template.id == "payer_cost_estimate",
    ) {
        let existing = sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT jsonb_build_object('ok',true,'id',id,'document_number',document_number,
                'auto_name',auto_name,'original_filename',original_filename,'mime_type',mime_type,
                'file_size',file_size,'language',document_language,'generated_template_id',generated_template_id,
                'version_number',version_number,'version_root_document_id',version_root_document_id,
                'replaces_document_id',replaces_document_id,'reused',true)
             FROM documents d WHERE order_id=$1 AND order_intake_context=$2
                AND generated_template_id=$3 AND document_language=$4
                AND status<>'archived' AND file_deleted_at IS NULL
                AND ($5::text IS NULL OR d.generated_bindings->>'_contracting_party_fingerprint'=$5)
                AND d.generated_bindings->>'_order_payer_fingerprint' IS NOT DISTINCT FROM $6::text
                AND document_terms_current(d.id) IS NOT FALSE
                -- A Kostenvoranschlag prints its quote's number: one made for
                -- an earlier quote is not handed out again (release QA 2026-11-11).
                AND ($3 <> 'order_cost_estimate'
                     OR d.generated_bindings->>'_quote_number' IS NOT DISTINCT FROM
                        (SELECT q.quote_number FROM quotes q
                         WHERE q.order_id=$1 AND q.status<>'superseded'
                         ORDER BY q.created_at DESC, q.id DESC LIMIT 1))
                AND NOT EXISTS(SELECT 1 FROM documents n WHERE n.replaces_document_id=d.id)
             ORDER BY created_at DESC,id DESC LIMIT 1")
            .bind(order_id).bind(context).bind(template.id).bind(language).bind(contracting_fingerprint.as_deref())
            .bind(order_payer_fingerprint.as_deref())
            .fetch_optional(&state.db).await;
        match existing {
            Ok(Some(document)) => return Json(document).into_response(),
            Ok(None) => {}
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check existing document version",
                );
            }
        }
    }

    let order_number = if let Some(order_uuid) = order_id {
        match sqlx::query_scalar::<_, String>("SELECT order_number FROM orders WHERE id = $1")
            .bind(order_uuid)
            .fetch_optional(&state.db)
            .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_uuid, "load template order context");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load order context",
                );
            }
        }
    } else {
        None
    };

    let replacement = if let Some(replace_document_id) = body.replace_document_id {
        match load_replacement_document_version(
            &state,
            replace_document_id,
            patient_id,
            lead_id,
            order_id,
            appointment_id,
            template.id,
            template.art,
            template.category,
            template.id == "framework_contract",
        )
        .await
        {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        }
    } else {
        None
    };
    if let Some(replaced) = replacement.as_ref() {
        match replacement_changes_nothing(&state, replaced.document_id, &body, language).await {
            Ok(false) => {}
            Ok(true) => {
                return crate::routes::contracts::coded_err(
                    StatusCode::CONFLICT,
                    "no_changes",
                    "Nothing changed since the current version",
                );
            }
            Err(error) => {
                tracing::error!(%error, document_id = %replaced.document_id, "compare the replaced version");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check existing document version",
                );
            }
        }
    }
    if refreshes_order_quote
        && replacement.is_some()
        && let Some(order_uuid) = order_id
    {
        if let Err(response) = crate::routes::contracts::refresh_order_quote_for_document(
            &state,
            auth.user_id,
            order_uuid,
        )
        .await
        {
            return response;
        }
        if intake_context.is_some() {
            intake_context =
                match crate::routes::order_intakes::document_context(&state, order_id).await {
                    Ok(value) => value,
                    Err(response) => return response,
                };
        }
        if repeat_context.is_some() {
            repeat_context = match sqlx::query_scalar::<_, Option<Value>>(
                "SELECT repeat_order_document_context($1)",
            )
            .bind(order_id)
            .fetch_one(&state.db)
            .await
            {
                Ok(value) => value,
                Err(_) => {
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load current repeat-order context",
                    );
                }
            };
        }
    }

    let requested_block_keys = body.text_block_keys.clone().unwrap_or_default();
    let mut text_blocks = Vec::new();
    for key in requested_block_keys {
        if !template
            .text_block_keys
            .iter()
            .any(|allowed| *allowed == key)
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Template contains an unsupported text block key",
            );
        }
        let Some(block) = document_text_block_by_key(&key) else {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown text block key");
        };
        let block_language = if template.id == "treatment_plan" {
            treatment_plan_second_language(language, &patient_languages)
                .unwrap_or_else(|| language.to_string())
        } else {
            language.to_string()
        };
        text_blocks.push(translated_text_block_body(block, &block_language).to_string());
    }

    let generated_at = chrono::Utc::now();
    let generated_document_id = Uuid::new_v4();
    let generated_document_number = if template.id == "cost_estimate" {
        let sequence = match sqlx::query_scalar::<_, i64>(
            "SELECT nextval('cost_estimate_document_number_seq')",
        )
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, "allocate preliminary cost estimate number");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to allocate document number",
                );
            }
        };
        generated_cost_estimate_document_number(generated_at, sequence)
    } else if uses_business_document_number(template.id) {
        generated_document_public_id(generated_document_id)
    } else {
        match allocate_generated_document_number(&state, template.id, replacement.as_ref()).await {
            Ok(number) => number,
            Err(response) => return response,
        }
    };
    let generated_doc_id = generated_document_number.clone();
    let auto_name = body
        .auto_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            default_generated_document_name(template, &patient_name, generated_at, language)
        });
    let title_override = body
        .title_override
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let introduction = body
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let closing_note = body
        .closing_note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);

    let mut bindings = body.bindings.clone().unwrap_or_default();
    if let Some(context) = &repeat_context {
        if body
            .manual_text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty())
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Edit the repeat order before generating its documents",
            );
        }
        bindings = intake_documents::repeat_bindings(context, template.id);
    }
    if let Some(context) = &intake_context {
        if body
            .manual_text
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Edit order preparation before generating its documents",
            );
        }
        bindings = DocumentBindingOverrides::default();
        let data = &context["data"];
        bindings.period_from = data["date_from"]
            .as_str()
            .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok());
        bindings.period_to = data["date_to"]
            .as_str()
            .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok());
        bindings.examination_purpose = data["needs_description"].as_str().map(str::to_owned);
        intake_documents::apply(&mut bindings, data, template.id);
        if template.id == "enhanced_due_diligence" {
            let f = &data["facts"];
            let review = &data["aml_review"];
            let existing = &context["aml"];
            bindings.aml_enhanced_due_diligence = Some(AmlEnhancedDueDiligenceBindings {
                internal_risk_analysis: existing["internalRiskAnalysis"] == true,
                high_risk_country_transaction: existing["highRiskCountryTransaction"] == true,
                high_risk_country_resident: existing["highRiskCountryResident"] == true,
                unusual_complex_or_large: existing["unusualComplexOrLarge"] == true,
                unusual_pattern: existing["unusualPattern"] == true,
                no_lawful_purpose: existing["noLawfulPurpose"] == true,
                individual_review: true,
                pep_contract_partner: f["pep_contract_partner"] == true,
                pep_beneficial_owner: f["pep_beneficial_owner"] == true,
                pep_office_function: f["pep_office"].as_str().map(str::to_owned),
                pep_asset_origin: f["pep_asset_origin"].as_str().map(str::to_owned),
                risk_reason: review["risk_reason"].as_str().map(str::to_owned),
                manager_approval_name: review["manager_approval_name"].as_str().map(str::to_owned),
                continuous_monitoring: review["continuous_monitoring"].as_str().map(str::to_owned),
                reviewer_name: review["reviewer_name"].as_str().map(str::to_owned),
                review_date: review["review_date"]
                    .as_str()
                    .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok()),
                ..Default::default()
            });
        }
    }
    for line in &mut bindings.service_lines {
        if let Some(items) = line.description_items.take() {
            line.description_items = match crate::service_description::normalize_items(items) {
                Ok(items) => Some(items),
                Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
            };
        }
        if let Err(message) = line.discounted_texts() {
            return err(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
    }
    let own_consent_choice = if crate::consent_choices::needs_own_choice(Some(template.id)) {
        let subject_email = patient_row
            .try_get::<Option<String>, _>("email")
            .ok()
            .flatten();
        let loaded = match crate::consent_choices::current_for(&state.db, lead_id, patient_id).await
        {
            Ok(Some(mut choice)) => crate::consent_choices::describe_chooser(
                &state.db,
                &mut choice,
                &patient_name,
                subject_email.as_deref(),
            )
            .await
            .map(|()| Some(choice)),
            other => other,
        };
        match loaded {
            Ok(choice) => choice,
            Err(error) => {
                tracing::error!(error = %error, ?patient_id, ?lead_id, "load the own consent choice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load the consent choice",
                );
            }
        }
    } else {
        None
    };
    let child_consent_form = crate::consent_choices::is_child_form(Some(template.id));
    if own_consent_choice.is_none()
        && (template.id == "privacy_consents" || child_consent_form)
        && bindings
            .extra_release_recipients
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        let stored_contacts = if let Some(lead_uuid) = lead_id {
            sqlx::query_scalar::<_, Value>("SELECT trusted_contacts FROM leads WHERE id = $1")
                .bind(lead_uuid)
                .fetch_optional(&state.db)
                .await
        } else if let Some(patient_uuid) = patient_id {
            sqlx::query_scalar::<_, Value>(
                "SELECT COALESCE(intake_profile -> 'trusted_contacts', '[]'::jsonb) FROM patients WHERE id = $1",
            )
            .bind(patient_uuid)
            .fetch_optional(&state.db)
            .await
        } else {
            Ok(None)
        };
        match stored_contacts {
            Ok(Some(contacts)) => {
                let contacts = if child_consent_form {
                    Value::Array(
                        contacts
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|contact| {
                                !crate::routes::leads::is_parent_or_guardian_relation(
                                    contact.get("relation").and_then(Value::as_str),
                                )
                            })
                            .cloned()
                            .collect(),
                    )
                } else {
                    contacts
                };
                bindings.extra_release_recipients = trusted_contact_recipients_binding(&contacts);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, ?patient_id, ?lead_id, "load trusted contacts for generated document");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load trusted contacts",
                );
            }
        }
    }
    if own_consent_choice.is_some() {
        bindings.extra_release_recipients = None;
    }
    if template.id == "enhanced_due_diligence"
        && let Some(aml) = bindings.aml_enhanced_due_diligence.as_mut()
        && let Err(response) = resolve_aml_asset_origin_evidence(
            &state,
            &mut aml.asset_origin_evidence,
            patient_id,
            lead_id,
        )
        .await
    {
        return response;
    }
    if template.id == "enhanced_due_diligence"
        && let Some(aml) = bindings.aml_enhanced_due_diligence.as_mut()
    {
        let funds = match state.db.acquire().await {
            Ok(mut conn) => match (lead_id, patient_id) {
                (Some(lead_uuid), _) => {
                    crate::routes::lead_funds::load_lead_funds(&mut conn, lead_uuid).await
                }
                (None, Some(patient_uuid)) => {
                    crate::routes::lead_funds::load_patient_funds(&mut conn, patient_uuid).await
                }
                (None, None) => Ok(None),
            },
            Err(error) => Err(error),
        };
        match funds {
            Ok(Some(funds)) => aml.asset_origin = funds.asset_origin_line(),
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, ?patient_id, ?lead_id, "load the source of funds");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load the source of funds",
                );
            }
        }
    }
    let mut generated_bindings_snapshot = generated_binding_snapshot(&bindings);
    if let Some(fingerprint) = contracting_fingerprint {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))["_contracting_party_fingerprint"] =
            json!(fingerprint);
    }
    if let Some(fingerprint) = order_payer_fingerprint {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))["_order_payer_fingerprint"] =
            json!(fingerprint);
    }
    if let Some(context) = intake_context.as_ref().or(repeat_context.as_ref()) {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))["_order_intake_context"] =
            context.clone();
    }
    if let Some(choice) = own_consent_choice.as_ref() {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))
            [crate::consent_choices::BINDING_KEY] = choice.binding();
    }
    let manual_text = match normalize_generated_manual_text(body.manual_text.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let patient_party = DocPartyBlock {
        name: patient_name.clone(),
        title: patient_title.clone(),
        salutation: doc_salutation(&patient_gender),
        first_name: patient_row
            .try_get::<String, _>("first_name")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()),
        last_name: patient_row
            .try_get::<String, _>("last_name")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()),
        birth_date,
        address_supplement: bindings.party_address_supplement.clone().or_else(|| {
            patient_row
                .try_get::<Option<String>, _>("address_supplement")
                .ok()
                .flatten()
        }),
        street: bindings.party_street.clone().or_else(|| {
            patient_row
                .try_get::<Option<String>, _>("address_street")
                .ok()
                .flatten()
        }),
        zip: bindings.party_zip.clone().or_else(|| {
            patient_row
                .try_get::<Option<String>, _>("address_zip")
                .ok()
                .flatten()
        }),
        city: bindings.party_city.clone().or_else(|| {
            patient_row
                .try_get::<Option<String>, _>("address_city")
                .ok()
                .flatten()
        }),
        country: bindings.party_country.clone().or_else(|| {
            patient_row
                .try_get::<Option<String>, _>("address_country")
                .ok()
                .flatten()
        }),
        email: bindings.party_email.clone().or_else(|| {
            patient_row
                .try_get::<Option<String>, _>("email")
                .ok()
                .flatten()
        }),
        phone: bindings.party_phone.clone().or_else(|| {
            patient_row
                .try_get::<Option<String>, _>("phone_primary")
                .ok()
                .flatten()
        }),
    };

    let template_match_id = if manual_text.is_some() {
        "__manual_generated_text"
    } else {
        template.id
    };
    let gwg_legal_entity_sheet = match lead_id {
        Some(lead_uuid)
            if template_match_id == "gwg_identification"
                && matches!(
                    GwgSheetSubject::parse(
                        bindings
                            .gwg_identification
                            .as_ref()
                            .and_then(|binding| binding.subject.as_deref()),
                    ),
                    Ok(GwgSheetSubject::Payer)
                ) =>
        {
            match gwg_legal_entity::load_for_generation(&state, lead_uuid, auth.user_id).await {
                Ok(sheet) => sheet,
                Err(resp) => return resp,
            }
        }
        _ => None,
    };
    let patient_first_name = patient_row
        .try_get::<String, _>("first_name")
        .unwrap_or_default();
    let patient_last_name = patient_row
        .try_get::<String, _>("last_name")
        .unwrap_or_default();
    let render_ctx = GeneratedTemplateRenderContext {
        state: &state,
        auth: &auth,
        body: &body,
        template,
        patient_id,
        patient_uuid,
        lead_id,
        order_id,
        appointment_id,
        language,
        generated_at,
        generated_doc_id,
        auto_name: auto_name.clone(),
        title_override,
        introduction,
        closing_note,
        text_blocks,
        manual_text: manual_text.as_deref(),
        bindings,
        intake_context: intake_context.as_ref(),
        repeat_context: repeat_context.as_ref(),
        prepared_contracting,
        order_number,
        patient_pid,
        patient_name: patient_name.clone(),
        patient_first_name,
        patient_last_name,
        patient_title,
        patient_languages,
        birth_date,
        patient_gender,
        nationality,
        residence_country,
        insurance_provider,
        patient_party,
        consent_custody,
        cost_estimate_lines,
        own_consent_choice,
        gwg_legal_entity_sheet,
    };
    let render_result = match template_match_id {
        "__manual_generated_text"
        | "treatment_plan"
        | "medication_summary"
        | "visa_invitation_letter"
        | "patient_sticker_compact"
        | "patient_sticker_standard"
        | "patient_sticker_sheet"
        | "appointment_confirmation" => {
            Box::pin(render_clinical_generated_template(
                render_ctx,
                template_match_id,
            ))
            .await
        }
        "framework_contract"
        | "single_order"
        | "order_cost_estimate"
        | "payer_cost_estimate"
        | "cost_coverage_declaration"
        | "cost_estimate" => {
            Box::pin(render_order_generated_template(
                render_ctx,
                template_match_id,
                &mut generated_bindings_snapshot,
            ))
            .await
        }
        "confidentiality_release"
        | "privacy_consents"
        | "privacy_information"
        | "enhanced_due_diligence"
        | "gwg_identification"
        | "lead_self_disclosure"
        | "payer_self_disclosure"
        | "patient_payer_statement"
        | "consent_data_release_child"
        | "consent_data_release_single" => {
            Box::pin(render_lead_generated_template(
                render_ctx,
                template_match_id,
                &mut generated_bindings_snapshot,
            ))
            .await
        }
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown document template",
        )),
    };
    let GeneratedTemplateRenderResult {
        preview_html,
        pdf_bytes,
        gwg_sheet_person,
        gwg_legal_entity_name,
        organisation_self_disclosure,
    } = match render_result {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let auto_name = match (
        gwg_legal_entity_name.filter(|name| !name.is_empty()),
        gwg_sheet_person.filter(|person| !person.is_empty()),
    ) {
        (Some(organisation), _) => gwg_legal_entity::document_name(&organisation, generated_at),
        (None, Some(person)) => {
            default_generated_document_name(template, &person, generated_at, language)
        }
        (None, None) if organisation_self_disclosure => auto_name.replace(
            "Selbstauskunft der zahlenden Person",
            "Selbstauskunft der zahlenden Organisation",
        ),
        (None, None) => auto_name,
    };
    let original_filename = generated_document_file_name(&auto_name, template.file_extension);
    let ursprung = body
        .ursprung
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("template:{}", template.id));
    let metadata = match normalize_generate_document_metadata(&body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let persist_input = NewStoredDocument {
        medical_specialty: None,
        document_id: Some(generated_document_id),
        document_number: (!uses_business_document_number(template.id))
            .then_some(generated_document_number.as_str()),
        patient_id,
        lead_id,
        order_id,
        appointment_id,
        auto_name: &auto_name,
        original_filename: &original_filename,
        art: template.art,
        category: Some(template.category),
        status,
        visibility,
        is_medical: template.is_medical,
        mime_type: template.mime_type,
        klinik: body
            .klinik
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
        ursprung: Some(ursprung.as_str()),
        notes: body
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
        document_direction: metadata.document_direction.as_deref().or(Some(
            infer_document_direction(Some(template.id), Some(ursprung.as_str())),
        )),
        document_variant: metadata.document_variant.as_deref().or(Some("original")),
        document_language: metadata.document_language.as_deref().or(Some(language)),
        access_category: metadata.access_category.as_deref().or(Some(
            infer_document_access_category(
                Some(template.category),
                template.art,
                template.is_medical,
                visibility,
            ),
        )),
        document_date: metadata
            .document_date
            .or_else(|| Some(crate::app_time::today())),
        source_person: metadata.source_person.as_deref(),
        source_institution: metadata.source_institution.as_deref().or(body
            .klinik
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())),
        addressee_person: metadata
            .addressee_person
            .as_deref()
            .or(Some(patient_name.as_str())),
        addressee_institution: metadata.addressee_institution.as_deref(),
        financial_status: metadata.financial_status.as_deref(),
        payment_due_date: metadata.payment_due_date,
        payment_date: metadata.payment_date,
        payment_method: metadata.payment_method.as_deref(),
        generated_template_id: Some(template.id),
        generated_bindings: generated_bindings_snapshot.as_ref(),
        generated_manual_text: manual_text.as_deref(),
        version_root_document_id: replacement
            .as_ref()
            .map(|value| value.version_root_document_id),
        replaces_document_id: replacement.as_ref().map(|value| value.document_id),
        version_number: replacement
            .as_ref()
            .map(|value| value.version_number + 1)
            .unwrap_or(1),
        uploaded_by: auth.user_id,
    };

    if intake_context.is_some() {
        match crate::routes::order_intakes::document_context(&state, order_id).await {
            Ok(current) if current == intake_context => {}
            Ok(_) => {
                return err(
                    StatusCode::CONFLICT,
                    "Order changed during document generation. Generate a new version.",
                );
            }
            Err(response) => return response,
        }
    }
    if let Some(expected) = &repeat_context {
        let current =
            sqlx::query_scalar::<_, Option<Value>>("SELECT repeat_order_document_context($1)")
                .bind(order_id)
                .fetch_one(&state.db)
                .await;
        match current {
            Ok(Some(current)) if &current == expected => {}
            Ok(_) => {
                return err(
                    StatusCode::CONFLICT,
                    "Order changed during document generation. Generate a new version.",
                );
            }
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to verify repeat-order context",
                );
            }
        }
    }
    let (document_id, file_size, original_filename, storage_key) =
        match persist_document_file(&state, &pdf_bytes, &persist_input).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let stored_document_number = match sqlx::query_scalar::<_, String>(
        "SELECT document_number FROM documents WHERE id = $1",
    )
    .bind(document_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(error = %error, document_id = %document_id, "load generated document number");
            generated_document_number.clone()
        }
    };
    best_effort_extract_document_text_and_store(
        &state,
        document_id,
        Some(original_filename.as_str()),
        Some(template.mime_type),
        storage_key.as_str(),
        auth.user_id,
    )
    .await;

    if let Some(replaced) = replacement.as_ref() {
        if let Err(e) = sqlx::query(
            r#"UPDATE documents
               SET status = 'archived'
               WHERE id = $1"#,
        )
        .bind(replaced.document_id)
        .execute(&state.db)
        .await
        {
            tracing::error!(error = %e, replaced_document_id = %replaced.document_id, "archive replaced document");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to archive replaced document",
            );
        }

        if let Err(e) = sqlx::query(
            r#"UPDATE document_shares
               SET revoked_at = now()
               WHERE document_id = $1
                 AND channel = 'patient_portal'
                 AND revoked_at IS NULL"#,
        )
        .bind(replaced.document_id)
        .execute(&state.db)
        .await
        {
            tracing::error!(error = %e, replaced_document_id = %replaced.document_id, "revoke superseded portal releases");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to finalize replaced document version",
            );
        }
    }

    let system_context = body.system_context.clone();
    let audit_actor = if system_context.is_some() {
        None
    } else {
        Some(auth.user_id)
    };
    state.audit_sender.try_send(audit::domain_event(
        "generate_document_from_template",
        audit_actor,
        "document",
        Some(document_id),
        json!({
            "template_id": template.id,
            "patient_id": patient_id,
            "lead_id": lead_id,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "language": language,
            "replace_document_id": replacement.as_ref().map(|value| value.document_id),
            "version_number": persist_input.version_number,
            "system": system_context,
        }),
    ));

    crate::realtime::publish_document_event(
        &state,
        audit_actor,
        "document.generated",
        document_id,
        json!({
            "template_id": template.id,
            "patient_id": patient_id,
            "lead_id": lead_id,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "language": language,
            "replace_document_id": replacement.as_ref().map(|value| value.document_id),
            "version_number": persist_input.version_number,
        }),
    )
    .await;

    let signature_details = if template.id == "gwg_identification" {
        match gwg_sheet_signature_details(&state, document_id, lead_id, patient_id, order_id).await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(%error, %document_id, "check the GwG sheet's signature details");
                Value::Null
            }
        }
    } else {
        Value::Null
    };

    Json(json!({
        "ok": true,
        "id": document_id,
        "document_number": stored_document_number,
        "auto_name": auto_name,
        "original_filename": original_filename,
        "mime_type": template.mime_type,
        "file_size": file_size,
        "language": language,
        "generated_template_id": template.id,
        "signature_details": signature_details,
        "version_number": persist_input.version_number,
        "version_root_document_id": replacement
            .as_ref()
            .map(|value| value.version_root_document_id)
            .unwrap_or(document_id),
        "replaces_document_id": replacement.as_ref().map(|value| value.document_id),
        "preview_html": preview_html,
    }))
    .into_response()
}
