use super::*;

pub(super) async fn generate_provider_document_from_template_internal(
    state: &AppState,
    actor_user_id: Uuid,
    body: &GenerateDocumentRequest,
    template: ProviderDocumentTemplate,
) -> Result<GeneratedProviderDocumentResult, axum::response::Response> {
    let status = body
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(template.default_status.as_str());
    let visibility = body
        .visibility
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(template.default_visibility.as_str());
    if !matches!(status, "draft" | "active" | "archived") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid document status",
        ));
    }
    if parse_share_status(visibility).is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid document visibility",
        ));
    }
    if body.language.as_deref().is_some()
        && normalize_document_language(body.language.as_deref()).is_none()
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown document language",
        ));
    }

    let (patient_id, _lead_id, order_id, appointment_id) = match validate_document_context(
        state,
        body.patient_id,
        None,
        body.order_id,
        body.appointment_id,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let Some(patient_uuid) = patient_id else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Generated documents must be linked to a patient",
        ));
    };

    let patient_row = match sqlx::query(
        r#"SELECT patient_id, title, first_name, last_name, birth_date, languages
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Err(err(StatusCode::NOT_FOUND, "Patient not found")),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "load provider template patient context");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient context",
            ));
        }
    };

    let patient_pid = patient_row
        .try_get::<String, _>("patient_id")
        .unwrap_or_else(|_| "PID".to_string());
    let patient_first_name = patient_row
        .try_get::<String, _>("first_name")
        .unwrap_or_default();
    let patient_last_name = patient_row
        .try_get::<String, _>("last_name")
        .unwrap_or_default();
    let patient_name = format!("{patient_first_name} {patient_last_name}")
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

    if let Some(requested_language) = normalize_document_language(body.language.as_deref())
        && !template
            .supported_languages
            .iter()
            .any(|supported| supported == requested_language)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Language is not supported by the selected template",
        ));
    }

    let language = resolve_owned_document_language(
        body.language.as_deref(),
        &patient_languages,
        &template.supported_languages,
    );
    let Some(template_body) = provider_template_body_for_language(&template, &language) else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Language is not supported by the selected template",
        ));
    };
    let generated_template_id = provider_template_public_id(template.id);

    let order_number = if let Some(order_uuid) = order_id {
        match sqlx::query_scalar::<_, String>("SELECT order_number FROM orders WHERE id = $1")
            .bind(order_uuid)
            .fetch_optional(&state.db)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_uuid, "load provider template order context");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load order context",
                ));
            }
        }
    } else {
        None
    };

    let appointment_context = if let Some(appointment_uuid) = appointment_id {
        match sqlx::query(
            r#"SELECT a.provider_id, a.doctor_id, a.title, a.date, a.time_start, a.location
               FROM appointments a
               WHERE a.id = $1"#,
        )
        .bind(appointment_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => Some(row),
            Ok(None) => return Err(err(StatusCode::NOT_FOUND, "Appointment not found")),
            Err(error) => {
                tracing::error!(error = %error, appointment_id = %appointment_uuid, "load provider template appointment context");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load appointment context",
                ));
            }
        }
    } else {
        None
    };

    if let Some(appointment_row) = appointment_context.as_ref() {
        let appointment_provider_id = appointment_row
            .try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default();
        if appointment_provider_id != Some(template.provider_id) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Provider template must match the appointment provider context",
            ));
        }
        if let Some(template_doctor_id) = template.doctor_id {
            let appointment_doctor_id = appointment_row
                .try_get::<Option<Uuid>, _>("doctor_id")
                .unwrap_or_default();
            if appointment_doctor_id.is_some() && appointment_doctor_id != Some(template_doctor_id)
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Provider template doctor must match the appointment doctor context",
                ));
            }
        }
    }

    let appointment_title = appointment_context
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("title").ok().flatten());
    let appointment_date = appointment_context
        .as_ref()
        .and_then(|row| row.try_get::<Option<NaiveDate>, _>("date").ok().flatten());
    let appointment_time = appointment_context.as_ref().and_then(|row| {
        row.try_get::<Option<NaiveTime>, _>("time_start")
            .ok()
            .flatten()
    });
    let appointment_location = appointment_context
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("location").ok().flatten());

    let mut replacements = BTreeMap::new();
    replacements.insert("patient_id", patient_pid.clone());
    replacements.insert("patient_name", patient_name.clone());
    replacements.insert("patient_first_name", patient_first_name.clone());
    replacements.insert("patient_last_name", patient_last_name.clone());
    replacements.insert("patient_title", patient_title.clone().unwrap_or_default());
    replacements.insert(
        "birth_date",
        birth_date
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    replacements.insert("provider_name", template.provider_name.clone());
    replacements.insert("clinic_name", template.provider_name.clone());
    replacements.insert(
        "doctor_name",
        template.doctor_name.clone().unwrap_or_default(),
    );
    replacements.insert(
        "appointment_title",
        appointment_title.clone().unwrap_or_default(),
    );
    replacements.insert(
        "appointment_date",
        appointment_date
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    replacements.insert(
        "appointment_time",
        appointment_time
            .map(|value| value.format("%H:%M").to_string())
            .unwrap_or_default(),
    );
    replacements.insert("location", appointment_location.clone().unwrap_or_default());
    replacements.insert("order_number", order_number.clone().unwrap_or_default());
    replacements.insert("today", crate::app_time::today().to_string());

    let rendered_body = apply_provider_template_placeholders(template_body, &replacements);
    let generated_at = chrono::Utc::now();
    let generated_document_id = Uuid::new_v4();
    let replacement = if let Some(replace_document_id) = body.replace_document_id {
        match load_replacement_document_version(
            state,
            replace_document_id,
            Some(patient_uuid),
            None,
            order_id,
            appointment_id,
            &generated_template_id,
            &template.art,
            &template.category,
            false,
        )
        .await
        {
            Ok(value) => Some(value),
            Err(resp) => return Err(resp),
        }
    } else {
        None
    };
    let generated_document_number =
        allocate_generated_document_number(state, "provider_template", replacement.as_ref())
            .await?;
    let auto_name = body
        .auto_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            format!(
                "{} · {} · {}",
                template.default_auto_name,
                patient_name,
                crate::app_time::local(generated_at).format("%d.%m.%Y")
            )
        });
    let manual_text = normalize_generated_manual_text(body.manual_text.as_deref())?;

    let mut body_paragraphs = Vec::new();
    if let Some(manual_text) = manual_text.as_deref() {
        body_paragraphs.extend(generated_manual_text_paragraphs(manual_text));
    } else {
        if let Some(introduction) = body
            .introduction
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            body_paragraphs.push(introduction.to_string());
        }
        body_paragraphs.extend(provider_template_paragraphs(&rendered_body));
        if let Some(closing_note) = body
            .closing_note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            body_paragraphs.push(closing_note.to_string());
        }
    }

    let agency = load_agency_contract_settings(state).await?;

    let context = GeneratedProviderTemplateContext {
        patient_pid: patient_pid.clone(),
        patient_name: patient_name.clone(),
        patient_title: patient_title.clone(),
        birth_date,
        language: language.clone(),
        auto_name: auto_name.clone(),
        title: body
            .title_override
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| template.label.clone()),
        description: template.description.clone(),
        provider_name: template.provider_name.clone(),
        doctor_name: template.doctor_name.clone(),
        appointment_title,
        appointment_date,
        appointment_time,
        location: appointment_location,
        order_number: order_number.clone(),
        body_paragraphs,
        agency,
        generated_at,
    };

    let preview_html = build_provider_template_html(&context);
    let response_language = context.language.clone();
    let doc_number_for_pdf = generated_document_number.clone();
    let pdf_bytes = match spawn_pdf_build("provider_template", move || {
        build_provider_template_pdf(&context, &doc_number_for_pdf)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(message) => return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message)),
    };

    let original_filename = generated_document_file_name(&auto_name, "pdf");
    let ursprung = body
        .ursprung
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("template:{generated_template_id}"));
    let klinik = body
        .klinik
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| template.provider_name.clone());
    let metadata = normalize_generate_document_metadata(body)?;

    let persist_input = NewStoredDocument {
        medical_specialty: None,
        document_id: Some(generated_document_id),
        document_number: Some(generated_document_number.as_str()),
        patient_id,
        lead_id: None,
        order_id,
        appointment_id,
        auto_name: &auto_name,
        original_filename: &original_filename,
        art: &template.art,
        category: Some(template.category.as_str()),
        status,
        visibility,
        is_medical: template.is_medical,
        mime_type: "application/pdf",
        klinik: Some(klinik.as_str()),
        ursprung: Some(ursprung.as_str()),
        notes: body
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
        document_direction: metadata.document_direction.as_deref().or(Some(
            infer_document_direction(
                Some(generated_template_id.as_str()),
                Some(ursprung.as_str()),
            ),
        )),
        document_variant: metadata.document_variant.as_deref().or(Some("original")),
        document_language: metadata
            .document_language
            .as_deref()
            .or(Some(language.as_str())),
        access_category: metadata.access_category.as_deref().or(Some(
            infer_document_access_category(
                Some(template.category.as_str()),
                template.art.as_str(),
                template.is_medical,
                visibility,
            ),
        )),
        document_date: metadata
            .document_date
            .or_else(|| Some(crate::app_time::today())),
        source_person: metadata.source_person.as_deref(),
        source_institution: metadata
            .source_institution
            .as_deref()
            .or(Some(klinik.as_str())),
        addressee_person: metadata
            .addressee_person
            .as_deref()
            .or(Some(patient_name.as_str())),
        addressee_institution: metadata.addressee_institution.as_deref(),
        financial_status: metadata.financial_status.as_deref(),
        payment_due_date: metadata.payment_due_date,
        payment_date: metadata.payment_date,
        payment_method: metadata.payment_method.as_deref(),
        generated_template_id: Some(generated_template_id.as_str()),
        generated_bindings: None,
        generated_manual_text: manual_text.as_deref(),
        version_root_document_id: replacement
            .as_ref()
            .map(|value| value.version_root_document_id),
        replaces_document_id: replacement.as_ref().map(|value| value.document_id),
        version_number: replacement
            .as_ref()
            .map(|value| value.version_number + 1)
            .unwrap_or(1),
        uploaded_by: actor_user_id,
    };

    let (document_id, file_size, original_filename, storage_key) =
        match persist_document_file(state, &pdf_bytes, &persist_input).await {
            Ok(value) => value,
            Err(resp) => return Err(resp),
        };
    best_effort_extract_document_text_and_store(
        state,
        document_id,
        Some(original_filename.as_str()),
        Some("application/pdf"),
        storage_key.as_str(),
        actor_user_id,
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
            tracing::error!(error = %e, replaced_document_id = %replaced.document_id, "archive replaced provider template document");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to archive replaced document",
            ));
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
            tracing::error!(error = %e, replaced_document_id = %replaced.document_id, "revoke superseded provider template portal releases");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to finalize replaced document version",
            ));
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "generate_document_from_template",
        Some(actor_user_id),
        "document",
        Some(document_id),
        json!({
            "template_id": generated_template_id.as_str(),
            "patient_id": patient_uuid,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "language": language,
            "replace_document_id": replacement.as_ref().map(|value| value.document_id),
            "version_number": persist_input.version_number,
        }),
    ));

    Ok(GeneratedProviderDocumentResult {
        id: document_id,
        document_number: generated_document_number.clone(),
        auto_name: auto_name.clone(),
        original_filename,
        mime_type: "application/pdf",
        file_size,
        language: response_language,
        generated_template_id: generated_template_id.clone(),
        version_root_document_id: replacement
            .as_ref()
            .map(|value| value.version_root_document_id)
            .unwrap_or(document_id),
        replaces_document_id: replacement.as_ref().map(|value| value.document_id),
        version_number: persist_input.version_number,
        preview_html,
    })
}

pub(super) async fn generate_provider_document_from_template(
    state: &AppState,
    auth: &AuthUser,
    body: &GenerateDocumentRequest,
    template: ProviderDocumentTemplate,
) -> axum::response::Response {
    match generate_provider_document_from_template_internal(state, auth.user_id, body, template)
        .await
    {
        Ok(result) => Json(json!({
            "ok": true,
            "id": result.id,
            "document_number": result.document_number,
            "auto_name": result.auto_name,
            "original_filename": result.original_filename,
            "mime_type": result.mime_type,
            "file_size": result.file_size,
            "language": result.language,
            "generated_template_id": result.generated_template_id,
            "version_number": result.version_number,
            "version_root_document_id": result.version_root_document_id,
            "replaces_document_id": result.replaces_document_id,
            "preview_html": result.preview_html,
        }))
        .into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn render_clinical_generated_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    template_match_id: &str,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    match template_match_id {
        "__manual_generated_text" => Box::pin(render_manual_generated_text_template(ctx)).await,
        "treatment_plan" => Box::pin(render_treatment_plan_template(ctx)).await,
        "medication_summary" => Box::pin(render_medication_summary_template(ctx)).await,
        "visa_invitation_letter" => Box::pin(render_visa_invitation_letter_template(ctx)).await,
        "patient_sticker_compact" | "patient_sticker_standard" | "patient_sticker_sheet" => {
            Box::pin(render_patient_sticker_template(ctx)).await
        }
        "appointment_confirmation" => Box::pin(render_appointment_confirmation_template(ctx)).await,
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown document template",
        )),
    }
}

async fn render_manual_generated_text_template(
    ctx: GeneratedTemplateRenderContext<'_>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        body,
        template,
        patient_uuid,
        generated_doc_id,
        auto_name,
        title_override,
        manual_text,
        ..
    } = ctx;
    let manual_text = manual_text.expect("manual text exists for manual document branch");
    let title = title_override
        .clone()
        .unwrap_or_else(|| template.label.to_string());
    let preview = manual_generated_text_preview_html(&title, manual_text);
    let pdf_result = if template.id == "free_text_document" {
        let agency = match load_agency_contract_settings(state).await {
            Ok(value) => value,
            Err(response) => return Err(response),
        };
        if body.from_agency_template {
            match agency_template_pdf(
                &agency,
                &title,
                manual_text,
                body.agency_template_docx.as_deref(),
                &generated_doc_id,
            )
            .await
            {
                Ok(bytes) => Ok(bytes),
                Err(response) => return Err(response),
            }
        } else {
            let manual_text_owned = manual_text.to_string();
            let doc_id = generated_doc_id.clone();
            spawn_pdf_build("agency_free_text_document", move || {
                build_agency_free_text_document_pdf(&agency, &title, &manual_text_owned, &doc_id)
            })
            .await
        }
    } else {
        let auto_name_owned = auto_name.clone();
        let manual_text_owned = manual_text.to_string();
        let doc_id = generated_doc_id.clone();
        spawn_pdf_build("manual_generated_text", move || {
            build_manual_generated_text_pdf(&auto_name_owned, &title, &manual_text_owned, &doc_id)
        })
        .await
    };
    let pdf_bytes = match pdf_result {
        Ok(bytes) => bytes,
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build manual generated document PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_treatment_plan_template(
    ctx: GeneratedTemplateRenderContext<'_>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_uuid,
        order_id,
        appointment_id,
        language,
        generated_at,
        generated_doc_id,
        auto_name,
        title_override,
        introduction,
        closing_note,
        text_blocks,
        order_number,
        patient_pid,
        patient_name,
        patient_title,
        patient_languages,
        birth_date,
        ..
    } = ctx;
    let appointment_rows = match sqlx::query(
        r#"SELECT a.id, a.date, a.time_start, a.end_date, a.time_end,
                  a.title, a.category, a.appointment_type,
                  a.patient_plan_text, a.patient_preparation_note,
                  provider.name AS provider_name,
                  doctor.name AS doctor_name,
                  doctor.last_name AS doctor_last_name,
                  doctor_spec.name_de AS doctor_spec_de,
                  doctor_spec.name_en AS doctor_spec_en,
                  doctor_spec.name_ru AS doctor_spec_ru,
                  NULLIF(btrim(COALESCE(doctor.fachbereich, '')), '') AS doctor_fachbereich,
                  provider_spec.name_de AS provider_spec_de,
                  provider_spec.name_en AS provider_spec_en,
                  provider_spec.name_ru AS provider_spec_ru,
                  COALESCE(extra_private.names, ARRAY[]::text[]) AS extra_private_names
           FROM appointments a
           LEFT JOIN providers provider ON provider.id = a.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT array_agg(v) FILTER (WHERE v IS NOT NULL AND btrim(v) <> '') AS names
               FROM appointment_doctor_participants adp
               JOIN providers adp_provider ON adp_provider.id = adp.provider_id
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               CROSS JOIN LATERAL unnest(ARRAY[
                   adp_doctor.name,
                   adp_doctor.last_name,
                   adp_provider.name
               ]) AS v
               WHERE adp.appointment_id = a.id
           ) extra_private ON TRUE
           LEFT JOIN LATERAL (
               SELECT ms.name_de, ms.name_en, ms.name_ru
               FROM provider_doctor_specializations pds
               JOIN medical_specializations ms ON ms.id = pds.specialization_id
               WHERE pds.doctor_id = a.doctor_id
                 AND ms.deleted_at IS NULL
               ORDER BY pds.is_primary DESC, ms.sort_order ASC, ms.name_de ASC
               LIMIT 1
           ) doctor_spec ON TRUE
           LEFT JOIN LATERAL (
               SELECT ms.name_de, ms.name_en, ms.name_ru
               FROM provider_specializations ps
               JOIN medical_specializations ms ON ms.id = ps.specialization_id
               WHERE ps.provider_id = a.provider_id
                 AND a.doctor_id IS NULL
                 AND ps.is_primary
                 AND ms.deleted_at IS NULL
               LIMIT 1
           ) provider_spec ON TRUE
           WHERE a.patient_id = $1
             AND ($2::uuid IS NULL OR a.order_id = $2)
             AND ($3::uuid IS NULL OR a.id = $3)
             AND a.status != 'cancelled'
             AND a.appointment_type <> 'internal'
           ORDER BY a.date ASC, a.time_start ASC NULLS LAST, a.created_at ASC"#,
    )
    .bind(patient_uuid)
    .bind(order_id)
    .bind(appointment_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load template appointments");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment context",
            ));
        }
    };

    let weekday_second_language = treatment_plan_second_language(language, &patient_languages);
    let line_language = weekday_second_language.as_deref().unwrap_or(language);
    let specialization_labels = match crate::services::specialization_labels::load(&state.db).await
    {
        Ok(labels) => labels,
        Err(e) => {
            tracing::error!(error = %e, "load specialization labels for treatment plan");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment context",
            ));
        }
    };
    let localized_specialization = |row: &sqlx::postgres::PgRow, prefix: &str| {
        let column = |suffix: &str| {
            row.try_get::<Option<String>, _>(format!("{prefix}_{suffix}").as_str())
                .unwrap_or_default()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        match line_language {
            "ru" | "uk" => column("ru").or_else(|| column("de")),
            "en" => column("en").or_else(|| column("de")),
            _ => column("de"),
        }
    };
    let mut appointments = appointment_rows
        .iter()
        .map(|row| {
            let optional_text = |column: &str| {
                row.try_get::<Option<String>, _>(column)
                    .unwrap_or_default()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
            };
            let kind = match row
                .try_get::<String, _>("appointment_type")
                .unwrap_or_default()
                .as_str()
            {
                "medical" => TreatmentPlanLineKind::MedicalVisit,
                _ => TreatmentPlanLineKind::OtherAppointment,
            };
            let fachbereich = optional_text("doctor_fachbereich");
            let specialization = localized_specialization(row, "doctor_spec")
                .or_else(|| {
                    let value = fachbereich.as_deref()?;
                    specialization_labels
                        .lookup(value, line_language)
                        .or_else(|| (line_language == "de").then(|| value.to_string()))
                })
                .or_else(|| localized_specialization(row, "provider_spec"));
            let mut private_names = ["doctor_name", "doctor_last_name", "provider_name"]
                .into_iter()
                .filter_map(optional_text)
                .collect::<Vec<_>>();
            for extra in row
                .try_get::<Vec<String>, _>("extra_private_names")
                .unwrap_or_default()
            {
                let trimmed = extra.trim();
                if !trimmed.is_empty() && !private_names.iter().any(|existing| existing == trimmed)
                {
                    private_names.push(trimmed.to_string());
                }
            }
            GeneratedAppointmentLine {
                date: row
                    .try_get::<NaiveDate, _>("date")
                    .unwrap_or_else(|_| crate::app_time::today()),
                time_start: row
                    .try_get::<Option<NaiveTime>, _>("time_start")
                    .unwrap_or_default(),
                end_date: row
                    .try_get::<Option<NaiveDate>, _>("end_date")
                    .unwrap_or_default(),
                time_end: row
                    .try_get::<Option<NaiveTime>, _>("time_end")
                    .unwrap_or_default(),
                kind,
                title: row.try_get::<String, _>("title").unwrap_or_default(),
                category: optional_text("category"),
                specialization,
                patient_plan_text: optional_text("patient_plan_text"),
                patient_preparation_note: optional_text("patient_preparation_note"),
                private_names,
            }
        })
        .collect::<Vec<_>>();

    let loaded_appointment_ids: Vec<Uuid> = appointment_rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();

    let concierge_rows = match sqlx::query(
        r#"SELECT cs.service_kind, cs.starts_at, cs.ends_at
           FROM concierge_services cs
           WHERE cs.patient_id = $1
             AND cs.starts_at IS NOT NULL
             AND cs.status <> 'cancelled'
             AND cs.service_kind = ANY($4)
             AND ($2::uuid IS NULL
                  OR cs.order_id = $2
                  OR cs.appointment_id IN (SELECT id FROM appointments WHERE order_id = $2))
             AND ($3::uuid IS NULL OR cs.appointment_id = $3)
             AND (cs.appointment_id IS NULL OR NOT (cs.appointment_id = ANY($5)))
           ORDER BY cs.starts_at ASC"#,
    )
    .bind(patient_uuid)
    .bind(order_id)
    .bind(appointment_id)
    .bind(
        TREATMENT_PLAN_CONCIERGE_KINDS
            .iter()
            .map(|kind| kind.to_string())
            .collect::<Vec<_>>(),
    )
    .bind(&loaded_appointment_ids)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load template concierge services");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment context",
            ));
        }
    };
    for row in concierge_rows {
        let service_kind = row.try_get::<String, _>("service_kind").unwrap_or_default();
        let Some(service_kind) = treatment_plan_concierge_kind(&service_kind) else {
            continue;
        };
        let Ok(starts_at) = row.try_get::<chrono::DateTime<chrono::Utc>, _>("starts_at") else {
            continue;
        };
        let local = crate::app_time::local(starts_at).naive_local();
        let local_end = row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at")
            .unwrap_or_default()
            .map(|ends_at| crate::app_time::local(ends_at).naive_local());
        appointments.push(GeneratedAppointmentLine {
            date: local.date(),
            time_start: Some(local.time()),
            end_date: local_end.map(|dt| dt.date()),
            time_end: local_end.map(|dt| dt.time()),
            kind: TreatmentPlanLineKind::ConciergeService(service_kind),
            title: String::new(),
            category: None,
            specialization: None,
            patient_plan_text: None,
            patient_preparation_note: None,
            private_names: Vec::new(),
        });
    }
    if appointments.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Treatment plan template requires at least one appointment in scope",
        ));
    }
    appointments.sort_by_key(|item| (item.date, item.time_start.is_none(), item.time_start));
    let mut machine_translated = false;
    if let Some(target) = weekday_second_language.as_deref() {
        for item in &mut appointments {
            if treatment_plan_line_uses_title(item)
                && let Some(text) = crate::routes::text_translations::translate_short_text(
                    state,
                    &item.title,
                    target,
                )
                .await
            {
                item.title = text;
                machine_translated = true;
            }
            if let Some(original) = item.patient_plan_text.clone()
                && let Some(text) =
                    crate::routes::text_translations::translate_short_text(state, &original, target)
                        .await
            {
                item.patient_plan_text = Some(text);
                machine_translated = true;
            }
            if let Some(original) = item.patient_preparation_note.clone()
                && let Some(text) =
                    crate::routes::text_translations::translate_short_text(state, &original, target)
                        .await
            {
                item.patient_preparation_note = Some(text);
                machine_translated = true;
            }
        }
    }

    let treatment_plan_note: Option<String> = None;

    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(response) => return Err(response),
    };

    let context = GeneratedTreatmentPlanContext {
        patient_pid: patient_pid.clone(),
        patient_name: patient_name.clone(),
        patient_title: patient_title.clone(),
        birth_date,
        order_number,
        language: language.to_string(),
        auto_name: auto_name.clone(),
        title_override,
        introduction,
        closing_note,
        treatment_plan_note,
        weekday_second_language,
        machine_translated,
        appointments,
        text_blocks,
        agency,
        generated_at,
    };

    let preview_html = build_treatment_plan_html(&context);
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("treatment_plan", move || {
        build_treatment_plan_pdf(&context, &doc_id)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build generated PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(
        preview_html,
        pdf_bytes,
    ))
}

async fn render_medication_summary_template(
    ctx: GeneratedTemplateRenderContext<'_>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_uuid,
        language,
        generated_at,
        generated_doc_id,
        auto_name,
        title_override,
        introduction,
        closing_note,
        text_blocks,
        patient_pid,
        patient_name,
        patient_title,
        birth_date,
        ..
    } = ctx;
    let scope_note = translated_label(language, "medication_scope_patient").to_string();
    let medication_rows = match sqlx::query(
        r#"SELECT m.category, m.wirkstoff, m.handelsname, m.staerke, m.form,
                  m.einheit, m.hinweis, m.grund, m.einnahme_von,
                  NULLIF(concat_ws('-',
                      COALESCE(NULLIF(btrim(COALESCE(m.dose_morgens, '')), ''), '0'),
                      COALESCE(NULLIF(btrim(COALESCE(m.dose_mittags, '')), ''), '0'),
                      COALESCE(NULLIF(btrim(COALESCE(m.dose_abends, '')), ''), '0'),
                      COALESCE(NULLIF(btrim(COALESCE(m.dose_nachts, '')), ''), '0')
                  ), '0-0-0-0') AS schedule,
                  CASE WHEN m.einnahme_bis ~ '^\d{4}-\d{2}-\d{2}$'
                       THEN m.einnahme_bis::date END AS expiry_date,
                  d.name AS doctor_name
           FROM patient_medications m
           LEFT JOIN provider_doctors d ON d.id = m.doctor_id
           WHERE m.patient_id = $1
             AND m.status IN ('aktiv', 'pausiert')
             AND m.superseded_at IS NULL
           ORDER BY CASE m.category
               WHEN 'dauer' THEN 0
               WHEN 'besondere' THEN 1
               ELSE 2
           END, (COALESCE(m.apothekenpflichtig, false)::int + COALESCE(m.rezeptpflichtig, false)::int + COALESCE(m.btm, false)::int) DESC, m.sort_order ASC, m.created_at ASC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load medication template medications");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load medication context",
            ));
        }
    };

    let source_label = translated_label(language, "medication_source_patient").to_string();
    let mut medications = Vec::with_capacity(medication_rows.len());
    for row in medication_rows {
        let wirkstoff: String = row.try_get("wirkstoff").unwrap_or_default();
        let handelsname: String = row.try_get("handelsname").unwrap_or_default();
        let trade_name = if handelsname.trim().is_empty() {
            wirkstoff.clone()
        } else {
            handelsname.clone()
        };
        let category: String = row
            .try_get("category")
            .unwrap_or_else(|_| "dauer".to_string());
        let medication_type = if category == "dauer" {
            "permanent".to_string()
        } else {
            "temporary".to_string()
        };
        medications.push(GeneratedMedicationLine {
            trade_name,
            ingredient: Some(wirkstoff),
            dose: row
                .try_get::<Option<String>, _>("staerke")
                .unwrap_or_default(),
            dose_unit: None,
            schedule: row
                .try_get::<Option<String>, _>("schedule")
                .unwrap_or_default(),
            dosage_form: row.try_get::<Option<String>, _>("form").unwrap_or_default(),
            unit: row
                .try_get::<Option<String>, _>("einheit")
                .unwrap_or_default(),
            note: row
                .try_get::<Option<String>, _>("hinweis")
                .unwrap_or_default(),
            reason: row
                .try_get::<Option<String>, _>("grund")
                .unwrap_or_default(),
            since: row
                .try_get::<Option<String>, _>("einnahme_von")
                .unwrap_or_default(),
            expiry_date: row
                .try_get::<Option<NaiveDate>, _>("expiry_date")
                .unwrap_or_default(),
            prescribing_doctor: row
                .try_get::<Option<String>, _>("doctor_name")
                .unwrap_or_default(),
            medication_type,
            source_case_id: source_label.clone(),
            source_case_reason: None,
        });
    }

    if medications.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medication summary template requires recorded medication in scope",
        ));
    }

    medications.sort_by(|left, right| {
        medication_type_rank(&left.medication_type)
            .cmp(&medication_type_rank(&right.medication_type))
            .then_with(|| {
                left.trade_name
                    .to_lowercase()
                    .cmp(&right.trade_name.to_lowercase())
            })
            .then_with(|| {
                left.source_case_id
                    .to_lowercase()
                    .cmp(&right.source_case_id.to_lowercase())
            })
    });

    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(response) => return Err(response),
    };

    let context = GeneratedMedicationSummaryContext {
        patient_pid: patient_pid.clone(),
        patient_name: patient_name.clone(),
        patient_title: patient_title.clone(),
        birth_date,
        language: language.to_string(),
        auto_name: auto_name.clone(),
        title_override,
        introduction,
        closing_note,
        scope_note,
        medications,
        text_blocks,
        agency,
        generated_at,
    };

    let preview_html = build_medication_summary_html(&context);
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("medication_summary", move || {
        build_medication_summary_pdf(&context, &doc_id)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build generated PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(
        preview_html,
        pdf_bytes,
    ))
}

async fn render_visa_invitation_letter_template(
    ctx: GeneratedTemplateRenderContext<'_>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        body,
        template,
        patient_uuid,
        appointment_id,
        language,
        generated_at,
        generated_doc_id,
        auto_name,
        title_override,
        introduction,
        closing_note,
        bindings,
        order_number,
        patient_pid,
        patient_name,
        patient_title,
        birth_date,
        nationality,
        residence_country,
        patient_party,
        ..
    } = ctx;
    let appointment_context = if let Some(appointment_uuid) = appointment_id {
        match sqlx::query(
            r#"SELECT a.title, a.date, a.time_start, a.location,
                      provider.name AS provider_name,
                      NULLIF(concat_ws(', ', NULLIF(btrim(doctor.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name
               FROM appointments a
               LEFT JOIN providers provider ON provider.id = a.provider_id
               LEFT JOIN provider_doctors doctor ON doctor.id = a.doctor_id
               LEFT JOIN LATERAL (
                   SELECT string_agg(
                              adp_doctor.name,
                              ', '
                              ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                          ) AS additional_doctor_names
                   FROM appointment_doctor_participants adp
                   JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
                   WHERE adp.appointment_id = a.id
                     AND adp.doctor_id IS DISTINCT FROM a.doctor_id
               ) extra_doctors ON TRUE
               WHERE a.id = $1"#,
        )
        .bind(appointment_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %appointment_uuid, "load visa invitation appointment context");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load visa invitation context",
                ));
            }
        }
    } else {
        None
    };
    let (mut agency, (passport_number, passport_valid_until)) = match tokio::try_join!(
        load_agency_contract_settings(state),
        resolved_passport(state, patient_uuid, &bindings),
    ) {
        Ok(values) => values,
        Err(resp) => return Err(resp),
    };
    apply_bank_overrides(&mut agency, &bindings);
    let sign_place = bindings
        .sign_place
        .clone()
        .or_else(|| Some(agency.sign_place.clone()));
    let context = GeneratedVisaInvitationContext {
        patient_pid: patient_pid.clone(),
        patient_name: patient_name.clone(),
        patient_title: patient_title.clone(),
        patient: patient_party.clone(),
        birth_date,
        language: language.to_string(),
        auto_name: auto_name.clone(),
        title_override,
        introduction,
        closing_note,
        agency,
        nationality: german_country_names(nationality.as_deref()),
        residence_country: german_country_names(residence_country.as_deref())
            .or_else(|| german_country_names(patient_party.country.as_deref())),
        passport_number,
        passport_valid_until,
        recipient_block: bindings.recipient_block.clone(),
        clinics: bindings.clinics.clone(),
        contact_phones: bindings.contact_phones.clone(),
        sign_place,
        sign_date: bindings
            .sign_date
            .or(body.document_date)
            .or_else(|| Some(crate::app_time::date_of(generated_at))),
        provider_name: appointment_context.as_ref().and_then(|row| {
            row.try_get::<Option<String>, _>("provider_name")
                .ok()
                .flatten()
        }),
        doctor_name: appointment_context.as_ref().and_then(|row| {
            row.try_get::<Option<String>, _>("doctor_name")
                .ok()
                .flatten()
        }),
        appointment_title: appointment_context
            .as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>("title").ok().flatten()),
        appointment_date: appointment_context
            .as_ref()
            .and_then(|row| row.try_get::<Option<NaiveDate>, _>("date").ok().flatten()),
        appointment_time: appointment_context.as_ref().and_then(|row| {
            row.try_get::<Option<NaiveTime>, _>("time_start")
                .ok()
                .flatten()
        }),
        location: appointment_context
            .as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>("location").ok().flatten()),
        order_number,
        generated_at,
    };

    let preview_html = build_visa_invitation_html(&context);
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("visa_invitation_letter", move || {
        build_visa_invitation_pdf(&context, &doc_id)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build generated visa invitation PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(
        preview_html,
        pdf_bytes,
    ))
}

async fn render_patient_sticker_template(
    ctx: GeneratedTemplateRenderContext<'_>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_uuid,
        language,
        generated_at,
        auto_name,
        bindings,
        patient_pid,
        patient_first_name,
        patient_last_name,
        patient_title,
        birth_date,
        patient_gender,
        nationality,
        residence_country,
        insurance_provider,
        ..
    } = ctx;
    let Some(format) = patient_sticker_format_for_template(template.id) else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown patient sticker format",
        ));
    };
    let agency = match load_patient_label_agency_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let Some(sticker_birth_date) = birth_date else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient birth date is required for a patient sticker",
        ));
    };
    let context = GeneratedPatientStickerContext {
        patient_pid: patient_pid.clone(),
        patient_title: patient_title.clone(),
        patient_salutation: patient_label_salutation(&patient_gender).to_string(),
        patient_first_name,
        patient_last_name,
        birth_date: sticker_birth_date,
        country_code: patient_label_country_code(
            nationality.as_deref(),
            residence_country.as_deref(),
        ),
        insurance_provider,
        kt1: bindings.kt1.clone(),
        kt2: bindings.kt2.clone(),
        cost_code: bindings.cost_code.clone(),
        agency,
        format,
        auto_name: auto_name.clone(),
        language: language.to_string(),
        generated_at,
    };

    let preview_html = build_patient_sticker_html(&context);
    let pdf_bytes = match spawn_pdf_build("patient_sticker", move || {
        build_patient_sticker_pdf(&context)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(PATIENT_STICKER_TOO_MUCH_TEXT) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                PATIENT_STICKER_TOO_MUCH_TEXT,
            ));
        }
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build generated patient sticker PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(
        preview_html,
        pdf_bytes,
    ))
}

async fn render_appointment_confirmation_template(
    ctx: GeneratedTemplateRenderContext<'_>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        body,
        template,
        patient_uuid,
        order_id,
        appointment_id,
        language,
        generated_at,
        generated_doc_id,
        title_override,
        bindings,
        patient_party,
        ..
    } = ctx;
    let mut agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    apply_bank_overrides(&mut agency, &bindings);
    let sign_place = bindings
        .sign_place
        .clone()
        .or_else(|| Some(agency.sign_place.clone()));
    let appointment_scope =
        match load_generated_appointment_scope(state, patient_uuid, order_id, appointment_id).await
        {
            Ok(value) => value,
            Err(resp) => return Err(resp),
        };
    let (passport_number, passport_valid_until) =
        match resolved_passport(state, patient_uuid, &bindings).await {
            Ok(value) => value,
            Err(resp) => return Err(resp),
        };
    let context = GeneratedAppointmentConfirmationContext {
        language: language.to_string(),
        title_override: title_override.clone(),
        doc_id: bindings
            .doc_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| Some(generated_doc_id.clone())),
        patient: patient_party.clone(),
        passport_number,
        passport_valid_until,
        recipient_block: bindings.recipient_block.clone(),
        clinics: if bindings.clinics.is_empty() {
            appointment_scope.clinics
        } else {
            bindings.clinics.clone()
        },
        first_examination: bindings.period_from.or(appointment_scope.first_examination),
        examination_weeks: bindings
            .examination_weeks
            .clone()
            .or(appointment_scope.examination_weeks),
        continuation_statement: bindings.continuation_statement.clone(),
        contact_phones: bindings.contact_phones.clone(),
        agency,
        sign_place,
        sign_date: bindings
            .sign_date
            .or(body.document_date)
            .or_else(|| Some(crate::app_time::date_of(generated_at))),
        generated_at,
    };
    let preview = admin_preview_html(
        admin_doc_label(&context.language, "appointment_confirmation_title"),
        &party_block_lines(&context.patient),
    );
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("appointment_confirmation", move || {
        build_appointment_confirmation_pdf(&context, &doc_id)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build appointment confirmation PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}
