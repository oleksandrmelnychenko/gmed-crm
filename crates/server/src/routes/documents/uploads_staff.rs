use super::*;

pub(super) async fn upload_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    multipart: Multipart,
) -> axum::response::Response {
    upload_document_with_mode(state, auth, multipart, false).await
}

pub(super) async fn upload_invoice_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    multipart: Multipart,
) -> axum::response::Response {
    upload_document_with_mode(state, auth, multipart, true).await
}

pub(super) async fn upload_document_with_mode(
    state: AppState,
    auth: AuthUser,
    mut multipart: Multipart,
    invoice_import: bool,
) -> axum::response::Response {
    let allowed = if invoice_import {
        &[Role::PatientManager, Role::Billing, Role::Ceo][..]
    } else {
        &[
            Role::Ceo,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Concierge,
        ][..]
    };
    if let Err(resp) = auth.require_any_role(allowed) {
        return resp;
    }

    let mut file_data: Option<Vec<u8>> = None;
    let mut file_name: Option<String> = None;
    let mut mime_type = String::from("application/octet-stream");
    let mut patient_id: Option<Uuid> = None;
    let mut lead_id: Option<Uuid> = None;
    let mut order_id: Option<Uuid> = None;
    let mut appointment_id: Option<Uuid> = None;
    let mut auto_name = String::new();
    let mut auto_name_generated = false;
    let mut art = String::new();
    let mut category: Option<String> = None;
    let mut status = String::from("active");
    let mut visibility = String::from("internal");
    let mut is_medical_override: Option<bool> = None;
    let mut klinik: Option<String> = None;
    let mut ursprung: Option<String> = None;
    let mut notes: Option<String> = None;
    let mut document_direction: Option<String> = None;
    let mut document_variant: Option<String> = None;
    let mut document_language: Option<String> = None;
    let mut access_category: Option<String> = None;
    let mut medical_specialty: Option<String> = None;
    let mut document_date: Option<NaiveDate> = None;
    let mut source_person: Option<String> = None;
    let mut source_institution: Option<String> = None;
    let mut source_provider_id: Option<Uuid> = None;
    let mut addressee_person: Option<String> = None;
    let mut addressee_institution: Option<String> = None;
    let mut financial_status: Option<String> = None;
    let mut payment_due_date: Option<NaiveDate> = None;
    let mut payment_date: Option<NaiveDate> = None;
    let mut payment_method: Option<String> = None;
    let mut invoice_scope: Option<String> = None;
    let mut manual_intake = false;
    let mut valid_until: Option<NaiveDate> = None;
    let mut replaces_document_id: Option<Uuid> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                if let Some(content_type) = field.content_type() {
                    mime_type = content_type.to_string();
                }
                match field.bytes().await {
                    Ok(bytes) => {
                        if bytes.len() > MAX_FILE_SIZE {
                            return crate::file_sniff::upload_too_large(MAX_FILE_SIZE);
                        }
                        file_data = Some(bytes.to_vec());
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "read document multipart file");
                        return crate::file_sniff::upload_read_failure(&e, MAX_FILE_SIZE);
                    }
                }
            }
            "patient_id" => {
                patient_id = match parse_uuid_field(field).await {
                    Ok(v) => v,
                    Err(resp) => return resp,
                }
            }
            "lead_id" => {
                lead_id = match parse_uuid_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "replaces_document_id" => {
                replaces_document_id = match parse_uuid_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "order_id" => {
                order_id = match parse_uuid_field(field).await {
                    Ok(v) => v,
                    Err(resp) => return resp,
                }
            }
            "appointment_id" => {
                appointment_id = match parse_uuid_field(field).await {
                    Ok(v) => v,
                    Err(resp) => return resp,
                }
            }
            "auto_name" => auto_name = parse_text_field(field).await.unwrap_or_default(),
            "auto_name_generated" => {
                auto_name_generated = parse_optional_text_field(field)
                    .await
                    .as_deref()
                    .map(parse_bool_flag)
                    .unwrap_or(false)
            }
            "art" => art = parse_text_field(field).await.unwrap_or_default(),
            "category" => category = parse_optional_text_field(field).await,
            "status" => {
                status = parse_text_field(field)
                    .await
                    .unwrap_or_else(|| "active".to_string())
            }
            "visibility" => {
                visibility = parse_text_field(field)
                    .await
                    .unwrap_or_else(|| "internal".to_string())
            }
            "is_medical" => {
                is_medical_override = parse_optional_text_field(field)
                    .await
                    .as_deref()
                    .map(parse_bool_flag)
            }
            "klinik" => klinik = parse_optional_text_field(field).await,
            "ursprung" => ursprung = parse_optional_text_field(field).await,
            "notes" => notes = parse_optional_text_field(field).await,
            "document_direction" => {
                document_direction = match normalize_document_direction(
                    parse_optional_text_field(field).await.as_deref(),
                ) {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "document_variant" => {
                document_variant = match normalize_document_variant(
                    parse_optional_text_field(field).await.as_deref(),
                ) {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "document_language" => {
                document_language = match parse_optional_text_field(field).await {
                    Some(value) => match normalize_stored_document_language(Some(value.as_str())) {
                        Some(language) => Some(language),
                        None => {
                            return err(
                                StatusCode::UNPROCESSABLE_ENTITY,
                                "Unknown document language",
                            );
                        }
                    },
                    None => None,
                }
            }
            "access_category" => {
                access_category = match normalize_document_access_category(
                    parse_optional_text_field(field).await.as_deref(),
                ) {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "medical_specialty" => {
                medical_specialty = parse_optional_text_field(field)
                    .await
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty());
            }
            "document_date" => {
                document_date = match parse_optional_date_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "source_person" => source_person = parse_optional_text_field(field).await,
            "source_institution" => source_institution = parse_optional_text_field(field).await,
            "source_provider_id" => {
                source_provider_id = match parse_optional_text_field(field).await {
                    Some(raw) => match Uuid::parse_str(&raw) {
                        Ok(id) => Some(id),
                        Err(_) => {
                            return err(
                                StatusCode::UNPROCESSABLE_ENTITY,
                                "Invalid source provider",
                            );
                        }
                    },
                    None => None,
                };
            }
            "addressee_person" => addressee_person = parse_optional_text_field(field).await,
            "addressee_institution" => {
                addressee_institution = parse_optional_text_field(field).await
            }
            "financial_status" => {
                financial_status = match normalize_document_financial_status(
                    parse_optional_text_field(field).await.as_deref(),
                ) {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "payment_due_date" => {
                payment_due_date = match parse_optional_date_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "valid_until" => {
                valid_until = match parse_optional_date_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "payment_date" => {
                payment_date = match parse_optional_date_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "payment_method" => {
                payment_method = match normalize_document_payment_method(
                    parse_optional_text_field(field).await.as_deref(),
                ) {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "invoice_scope" => invoice_scope = parse_optional_text_field(field).await,
            "manual_intake" => {
                manual_intake = parse_optional_text_field(field)
                    .await
                    .as_deref()
                    .map(parse_bool_flag)
                    .unwrap_or(false)
            }
            _ => {}
        }
    }

    let data = match file_data {
        Some(data) if !data.is_empty() => data,
        _ => return err(StatusCode::BAD_REQUEST, "No file uploaded"),
    };
    let replacement = match replaces_document_id {
        Some(_) if invoice_import || !matches!(auth.role, Role::Ceo | Role::PatientManager) => {
            return err(
                StatusCode::FORBIDDEN,
                "Only CEO and patient managers upload a new version of a document",
            );
        }
        Some(previous_id) => match load_upload_replacement(&state, &auth, previous_id).await {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    if let Some(previous) = replacement.as_ref() {
        if patient_id.is_some_and(|value| Some(value) != previous.patient_id)
            || lead_id.is_some_and(|value| Some(value) != previous.lead_id)
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Replacement document must belong to the same patient",
            );
        }
        if !art.trim().is_empty() && art.trim() != previous.art {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Replacement document must keep the document type",
            );
        }
        patient_id = previous.patient_id;
        lead_id = previous.lead_id;
        order_id = order_id.or(previous.order_id);
        appointment_id = appointment_id.or(previous.appointment_id);
        art = previous.art.clone();
        if category
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        {
            category = previous.category.clone();
        }
        if medical_specialty.is_none() {
            medical_specialty = previous.medical_specialty.clone();
        }
        manual_intake = false;
    }
    if let Err(resp) = validate_medical_specialty(&state, medical_specialty.as_deref()).await {
        return resp;
    }
    let normalized_mime = mime_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let invoice_xml = invoice_import
        && matches!(normalized_mime.as_str(), "application/xml" | "text/xml")
        && file_name
            .as_deref()
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".xml"));
    let data = if invoice_xml {
        if let Err(response) =
            crate::routes::invoice_imports::validate_xml_invoice_source(&data).await
        {
            return response;
        }
        mime_type = "application/octet-stream".to_string();
        data
    } else {
        let file_name_check = file_name.clone();
        let mime_check = mime_type.clone();
        let (sniff_result, data) = match tokio::task::spawn_blocking(move || {
            let result = validate_upload_magic_bytes(
                file_name_check.as_deref(),
                Some(mime_check.as_str()),
                &data,
            );
            (result, data)
        })
        .await
        {
            Ok(result) => result,
            Err(error) => {
                tracing::error!(error = %error, "validate document upload task");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate file");
            }
        };
        match sniff_result {
            Ok(Some(validated_mime)) => mime_type = validated_mime,
            Ok(None) => {}
            Err(message) => return crate::file_sniff::upload_refusal(message),
        }
        data
    };
    match scan_upload_bytes(file_name.as_deref(), &data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(filename = ?file_name, "virus scanner unavailable; document scan skipped");
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }
    let invoice_scope = invoice_scope
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("patient_order");
    if invoice_import && !matches!(invoice_scope, "patient_order" | "company") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice scope");
    }
    let company_invoice_import = invoice_import && invoice_scope == "company";
    if invoice_import {
        if company_invoice_import {
            if patient_id.is_some()
                || order_id.is_some()
                || lead_id.is_some()
                || appointment_id.is_some()
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Company invoice cannot use patient or order context",
                );
            }
        } else if patient_id.is_none() || lead_id.is_some() || appointment_id.is_some() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Patient invoice requires a patient; order is optional",
            );
        }
        if !invoice_xml
            && !matches!(
                mime_type.as_str(),
                "application/pdf" | "image/png" | "image/jpeg"
            )
        {
            return portal_upload_refusal(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "invoice_file_type_not_allowed",
                "Invoice must be a PDF, PNG, JPEG or supported invoice XML",
            );
        }
        manual_intake = false;
        auto_name_generated = false;
        art = "invoice_document".to_string();
        category = Some("finance".to_string());
        status = "active".to_string();
        visibility = "internal".to_string();
        is_medical_override = Some(false);
        document_direction = Some("incoming".to_string());
        access_category = Some("internal".to_string());
        ursprung = Some("invoice_import".to_string());
    }
    let auto_name_was_supplied = !auto_name.trim().is_empty();
    if !auto_name_was_supplied {
        auto_name = file_name
            .clone()
            .unwrap_or_else(|| "Uploaded document".to_string());
    }
    if manual_intake {
        if !matches!(auth.role, Role::Ceo | Role::PatientManager) {
            return err(
                StatusCode::FORBIDDEN,
                "Manual document intake requires document management access",
            );
        }
        if patient_id.is_some()
            || lead_id.is_some()
            || order_id.is_some()
            || appointment_id.is_some()
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Manual intake documents must be linked during review",
            );
        }
        status = "draft".to_string();
        visibility = "internal".to_string();
        art = "uploaded_document".to_string();
        category = None;
        is_medical_override = Some(false);
        ursprung = Some("manual_intake".to_string());
        document_direction = Some("incoming".to_string());
        access_category = Some("internal".to_string());
    }
    if !matches!(status.as_str(), "draft" | "active" | "archived") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid document status");
    }
    if parse_share_status(&visibility).is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid document visibility",
        );
    }
    if is_aml_paper_parts(category.as_deref(), Some(art.as_str()), None)
        && visibility.trim() != "internal"
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "AML compliance documents must remain internal",
        );
    }

    let (patient_id, lead_id, order_id, appointment_id) = match validate_document_context(
        &state,
        patient_id,
        lead_id,
        order_id,
        appointment_id,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_document_appointment_open_to_role(&state, &auth, appointment_id).await
    {
        return resp;
    }

    if let Some(document_patient_id) = patient_id
        && let Err(resp) = crate::routes::patients::ensure_patient_processing_not_restricted(
            &state,
            document_patient_id,
        )
        .await
    {
        return resp;
    }

    if !manual_intake
        && patient_id.is_none()
        && lead_id.is_none()
        && order_id.is_none()
        && appointment_id.is_none()
        && !company_invoice_import
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document must be linked to lead, patient, order or appointment",
        );
    }

    if let Some(document_patient_id) = patient_id
        && let Err(resp) =
            require_generated_document_patient_access(&state, &auth, document_patient_id).await
    {
        return resp;
    }

    if lead_id.is_some() && !matches!(auth.role, Role::PatientManager | Role::Ceo) {
        return err(
            StatusCode::FORBIDDEN,
            "Insufficient permissions for lead documents",
        );
    }

    if auth.role == Role::Concierge {
        visibility = "internal".to_string();
        if ursprung.as_deref().unwrap_or_default().trim().is_empty() {
            ursprung = Some("concierge_upload".to_string());
        }
    }

    if matches!(auth.role, Role::Interpreter | Role::TeamleadInterpreter) {
        let assignment_set = match load_assignment_set(&state, &auth).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        let Some(document_patient_id) = patient_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Interpreter document upload requires patient-linked context",
            );
        };
        if !assignment_set.contains(&document_patient_id) {
            return err(
                StatusCode::FORBIDDEN,
                "Interpreter document upload is limited to assigned patients",
            );
        }

        visibility = "internal".to_string();
        if auth.role == Role::Interpreter {
            status = "draft".to_string();
            ursprung = Some("interpreter_upload".to_string());
        } else if ursprung.as_deref().unwrap_or_default().trim().is_empty() {
            ursprung = Some("teamlead_upload".to_string());
        }
    }

    let original_filename = file_name.unwrap_or_else(|| "document".to_string());
    let classification_suggestion = if manual_intake {
        None
    } else {
        suggest_document_classification(
            Some(original_filename.as_str()),
            Some(auto_name.trim()),
            Some(mime_type.as_str()),
            ursprung.as_deref(),
            notes.as_deref(),
        )
    };
    let resolved_art = if art.trim().is_empty() {
        classification_suggestion
            .as_ref()
            .and_then(classification_suggestion_art)
            .unwrap_or("uploaded_document")
            .to_string()
    } else {
        art.trim().to_string()
    };
    let resolved_art = match canonical_document_art(&state, resolved_art).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let resolved_category = category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            classification_suggestion
                .as_ref()
                .and_then(classification_suggestion_category)
                .map(ToOwned::to_owned)
        });
    let requested_is_medical = is_medical_override.unwrap_or_else(|| {
        classification_suggestion
            .as_ref()
            .and_then(classification_suggestion_is_medical)
            .unwrap_or_else(|| {
                document_fields_imply_medical(&resolved_art, resolved_category.as_deref())
            })
    });
    let identity_document =
        is_identity_document_classification(&resolved_art, resolved_category.as_deref());
    let requested_is_medical = requested_is_medical && !identity_document;
    let access_category = if identity_document && access_category.as_deref() == Some("medical") {
        None
    } else {
        access_category
    };
    let office_access_category = match office_category(&state, resolved_category.as_deref()).await {
        Ok(value) => value.and_then(|category| category.access),
        Err(response) => return response,
    };
    let requested_access_category = access_category
        .clone()
        .or(office_access_category)
        .unwrap_or_else(|| {
            infer_document_access_category(
                resolved_category.as_deref(),
                resolved_art.as_str(),
                requested_is_medical,
                visibility.as_str(),
            )
            .to_string()
        });
    let medical = enforce_medical_classification(
        match document_classification_is_medical(
            &state,
            resolved_category.as_deref(),
            &resolved_art,
        )
        .await
        {
            Ok(value) => value || medical_specialty.is_some(),
            Err(response) => return response,
        },
        requested_is_medical,
        Some(requested_access_category.as_str()),
    )
    .reconciled(
        resolved_category.as_deref(),
        &resolved_art,
        visibility.as_str(),
    );
    let resolved_is_medical = medical.is_medical;
    let concierge_upload_is_medical = resolved_is_medical
        || document_fields_imply_medical(&resolved_art, resolved_category.as_deref())
        || classification_suggestion
            .as_ref()
            .and_then(classification_suggestion_is_medical)
            .unwrap_or(false);
    if auth.role == Role::Concierge && concierge_upload_is_medical {
        return err(
            StatusCode::FORBIDDEN,
            "Concierge cannot upload medical documents",
        );
    }
    let concierge_all_upload_allowed = if auth.role == Role::Concierge {
        match has_explicit_all_document_upload_allow(&state, &auth).await {
            Ok(allowed) => allowed,
            Err(response) => return response,
        }
    } else {
        true
    };
    let upload_access = match resolve_document_explicit_access(
        &state,
        &auth,
        Uuid::nil(),
        AccessCapability::Upload,
        resolved_is_medical,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    if matches!(
        upload_access,
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_)
    ) || (auth.role == Role::Concierge
        && (!concierge_all_upload_allowed
            || !matches!(upload_access, ResourceAccessDecision::Allow(_))))
    {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let needs_categorization =
        document_needs_categorization(Some(resolved_art.as_str()), resolved_category.as_deref());
    let source_provider_name = match resolve_source_provider_name(&state, source_provider_id).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let resolved_source_institution = resolve_source_institution(
        source_institution.as_deref().or(klinik.as_deref()),
        source_provider_name.as_deref(),
    );
    // Never the day of the upload: it looks like a date somebody checked.
    let undated = document_date.is_none();
    let personal_paper = !document_date_is_readable(
        resolved_art.as_str(),
        resolved_category.as_deref(),
        "application/pdf",
    );
    let reads_date = undated && !personal_paper;
    let date_from_file = reads_date
        && document_date_is_readable(
            resolved_art.as_str(),
            resolved_category.as_deref(),
            mime_type.as_str(),
        );
    let persist_input = NewStoredDocument {
        medical_specialty: medical_specialty.as_deref(),
        document_id: None,
        document_number: None,
        patient_id,
        lead_id,
        order_id,
        appointment_id,
        auto_name: auto_name.trim(),
        original_filename: &original_filename,
        art: resolved_art.as_str(),
        category: resolved_category.as_deref(),
        status: status.as_str(),
        visibility: visibility.as_str(),
        is_medical: resolved_is_medical,
        mime_type: &mime_type,
        klinik: klinik.as_deref(),
        ursprung: ursprung.as_deref(),
        notes: notes.as_deref(),
        document_direction: document_direction
            .as_deref()
            .or(Some(infer_document_direction(None, ursprung.as_deref()))),
        document_variant: document_variant.as_deref().or(Some("original")),
        document_language: document_language.as_deref(),
        access_category: medical.access_category.as_deref(),
        document_date: document_date.or_else(|| (!reads_date).then(crate::app_time::today)),
        source_person: if manual_intake {
            source_person.as_deref()
        } else {
            source_person.as_deref().or(ursprung.as_deref())
        },
        source_institution: resolved_source_institution.as_deref(),
        addressee_person: addressee_person.as_deref(),
        addressee_institution: addressee_institution.as_deref(),
        financial_status: financial_status.as_deref(),
        payment_due_date,
        payment_date,
        payment_method: payment_method.as_deref(),
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: None,
        version_root_document_id: replacement
            .as_ref()
            .map(|value| value.version.version_root_document_id),
        replaces_document_id: replacement.as_ref().map(|value| value.version.document_id),
        version_number: replacement
            .as_ref()
            .map(|value| value.version.version_number + 1)
            .unwrap_or(1),
        uploaded_by: auth.user_id,
    };
    let (document_id, file_size, original_filename, storage_key) =
        match persist_document_file(&state, &data, &persist_input).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if let Some(previous) = replacement.as_ref() {
        if let Err(response) =
            supersede_replaced_document(&state, previous.version.document_id).await
        {
            return response;
        }
        if let Err(response) =
            carry_record_rules_to_new_version(&state, previous.version.document_id, document_id)
                .await
        {
            return response;
        }
        if valid_until.is_none()
            && let Some(previous_day) = previous.valid_until
            && let Err(error) = sqlx::query(
                "UPDATE documents SET valid_until = NULL WHERE id = $1 AND valid_until = $2",
            )
            .bind(document_id)
            .bind(previous_day)
            .execute(&state.db)
            .await
        {
            tracing::warn!(%error, %document_id, "clear the inherited validity of a new version");
        }
    }
    if let Some(day) = valid_until
        && let Err(error) = sqlx::query("UPDATE documents SET valid_until = $2 WHERE id = $1")
            .bind(document_id)
            .bind(day)
            .execute(&state.db)
            .await
    {
        tracing::warn!(%error, %document_id, "store document validity on upload");
    }
    if let Some(provider_id) = source_provider_id {
        if let Err(error) =
            sqlx::query("UPDATE documents SET source_provider_id = $2 WHERE id = $1")
                .bind(document_id)
                .bind(provider_id)
                .execute(&state.db)
                .await
        {
            tracing::warn!(%error, %document_id, "store document source provider on upload");
        }
    } else if source_institution.is_none()
        && let Some(previous) = replacement.as_ref()
        && let Err(error) = sqlx::query(
            "UPDATE documents d
             SET source_provider_id = prev.source_provider_id,
                 source_institution = COALESCE(d.source_institution, prev.source_institution)
             FROM documents prev
             WHERE d.id = $1
               AND prev.id = $2
               AND prev.source_provider_id IS NOT NULL",
        )
        .bind(document_id)
        .bind(previous.version.document_id)
        .execute(&state.db)
        .await
    {
        tracing::warn!(%error, %document_id, "inherit document source provider on replacement");
    }

    let should_auto_name = !auto_name_was_supplied || auto_name_generated;
    let rename = !manual_intake && patient_id.is_some() && should_auto_name;
    if !rename && !manual_intake {
        best_effort_extract_document_text_and_store(
            &state,
            document_id,
            Some(original_filename.as_str()),
            Some(mime_type.as_str()),
            storage_key.as_str(),
            auth.user_id,
        )
        .await;
    }
    let reading_queued = if rename || date_from_file {
        match enqueue_document_auto_naming(
            &state,
            document_id,
            auto_name.trim(),
            auth.user_id,
            rename,
        )
        .await
        {
            Ok(()) => true,
            Err(response) => {
                tracing::warn!(
                    document_id = %document_id,
                    status = %response.status(),
                    "falling back to inline document text extraction"
                );
                if rename {
                    best_effort_extract_document_text_and_store(
                        &state,
                        document_id,
                        Some(original_filename.as_str()),
                        Some(mime_type.as_str()),
                        storage_key.as_str(),
                        auth.user_id,
                    )
                    .await;
                }
                false
            }
        }
    } else {
        false
    };
    let auto_naming_queued = rename && reading_queued;

    if medical.enforced {
        state
            .audit_sender
            .try_send(medical_classification_audit_event(
                auth.user_id,
                document_id,
                resolved_category.as_deref(),
                resolved_art.as_str(),
                requested_is_medical,
                Some(requested_access_category.as_str()),
                "upload_document",
            ));
    }
    state.audit_sender.try_send(audit::domain_event(
        "upload_document",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "patient_id": patient_id,
            "lead_id": lead_id,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "art": persist_input.art,
            "category": resolved_category.as_deref(),
            "visibility": visibility,
            "status": status,
            "is_medical": resolved_is_medical,
            "ursprung": ursprung.as_deref(),
            "classification_suggestion": classification_suggestion.clone(),
            "valid_until": valid_until.map(|day| day.to_string()),
            "replaces_document_id": replacement.as_ref().map(|value| value.version.document_id),
            "version_number": persist_input.version_number,
        }),
    ));

    if auth.role == Role::Interpreter
        && let Some(document_patient_id) = patient_id
    {
        let patient_label = sqlx::query(
            r#"SELECT patient_id, trim(concat_ws(' ', first_name, last_name)) AS patient_name
               FROM patients
               WHERE id = $1"#,
        )
        .bind(document_patient_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|row| {
            let pid = row.try_get::<String, _>("patient_id").unwrap_or_default();
            let name = row.try_get::<String, _>("patient_name").unwrap_or_default();
            if pid.is_empty() {
                name
            } else if name.is_empty() {
                pid
            } else {
                format!("{pid} · {name}")
            }
        })
        .unwrap_or_else(|| document_patient_id.to_string());

        if let Ok(notification_rows) = sqlx::query(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
               SELECT pa.user_id, 'interpreter_upload', $2, $3, 'document', $1, $5
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $4
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role IN ('patient_manager', 'teamlead_interpreter', 'ceo')
               RETURNING id, user_id"#,
        )
        .bind(document_id)
        .bind("Interpreter document uploaded")
        .bind(format!(
            "{patient_label} has a new interpreter document awaiting review: {}.",
            auto_name.trim()
        ))
        .bind(document_patient_id)
        .bind(json!({
            "patient_label": patient_label,
            "document_name": auto_name.trim(),
        }))
        .fetch_all(&state.db)
        .await
        {
            for notification_row in notification_rows {
                let notification_id = notification_row
                    .try_get::<Uuid, _>("id")
                    .unwrap_or_else(|_| Uuid::nil());
                let user_id = notification_row
                    .try_get::<Uuid, _>("user_id")
                    .unwrap_or_else(|_| Uuid::nil());
                if notification_id != Uuid::nil() && user_id != Uuid::nil() {
                    crate::realtime::publish_notification_event(
                        &state,
                        user_id,
                        "notification.created",
                        Some(notification_id),
                        json!({
                            "entity_type": "document",
                            "entity_id": document_id,
                        }),
                    )
                    .await;
                }
            }
        }
    }

    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.uploaded",
        document_id,
        json!({
            "patient_id": patient_id,
            "lead_id": lead_id,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "art": persist_input.art,
            "category": resolved_category.as_deref(),
            "visibility": persist_input.visibility,
            "status": persist_input.status,
            "is_medical": resolved_is_medical,
            "ursprung": ursprung.as_deref(),
            "needs_categorization": needs_categorization,
        }),
    )
    .await;

    Json(json!({
        "ok": true,
        "id": document_id,
        "patient_id": patient_id,
        "lead_id": lead_id,
        "order_id": order_id,
        "appointment_id": appointment_id,
        "original_filename": original_filename,
        "mime_type": mime_type,
        "file_size": file_size,
        "art": persist_input.art,
        "category": resolved_category,
        "is_medical": resolved_is_medical,
        "needs_categorization": needs_categorization,
        "classification_suggestion": classification_suggestion,
        "date_reading": reading_queued && reads_date,
        "auto_naming_status": if auto_naming_queued {
            "queued"
        } else {
            "not_queued"
        },
    }))
    .into_response()
}

pub(super) async fn update_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateDocumentRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsView) {
        return resp;
    }

    let current = match fetch_document_row(&state, id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let is_medical = current.try_get::<bool, _>("is_medical").unwrap_or(false);
    let teamlead_review = auth.role == Role::TeamleadInterpreter
        && can_review_document_intake_row(&auth, &current, &assignment_set);
    let baseline_view = can_view_document_row(&auth, &current, &assignment_set) || teamlead_review;
    let view_access = match resolve_document_explicit_access(
        &state,
        &auth,
        id,
        AccessCapability::View,
        is_medical,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !document_access_allowed(&auth, &current, baseline_view, view_access) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let baseline_edit = match auth.role {
        Role::Ceo | Role::PatientManager => true,
        Role::TeamleadInterpreter => teamlead_review,
        _ => false,
    };
    let edit_access = match resolve_document_explicit_access(
        &state,
        &auth,
        id,
        AccessCapability::Edit,
        is_medical,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !document_access_allowed(&auth, &current, baseline_edit, edit_access) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if is_concierge_expense_receipt_row(&current) {
        return err(
            StatusCode::CONFLICT,
            "Concierge expense receipt documents are immutable",
        );
    }

    if auth.role == Role::TeamleadInterpreter
        && let Err(resp) = validate_teamlead_document_review_update(&body)
    {
        return resp;
    }

    let current_patient_id: Option<Uuid> = current.try_get("patient_id").unwrap_or_default();
    let current_lead_id: Option<Uuid> = current.try_get("lead_id").unwrap_or_default();
    let current_order_id: Option<Uuid> = current.try_get("order_id").unwrap_or_default();
    let current_appointment_id: Option<Uuid> =
        current.try_get("appointment_id").unwrap_or_default();

    let (patient_id, resolved_lead_id, order_id, appointment_id) = match validate_document_context(
        &state,
        body.patient_id.or(current_patient_id),
        current_lead_id,
        body.order_id.or(current_order_id),
        body.appointment_id.or(current_appointment_id),
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_document_appointment_open_to_role(&state, &auth, appointment_id).await
    {
        return resp;
    }

    for locked_patient in [current_patient_id, patient_id].into_iter().flatten() {
        if let Err(resp) = crate::routes::patients::ensure_patient_processing_not_restricted(
            &state,
            locked_patient,
        )
        .await
        {
            return resp;
        }
    }

    let refile_requested = body
        .patient_id
        .is_some_and(|value| Some(value) != current_patient_id)
        || body
            .order_id
            .is_some_and(|value| Some(value) != current_order_id)
        || body
            .appointment_id
            .is_some_and(|value| Some(value) != current_appointment_id);
    if refile_requested || patient_id != current_patient_id {
        match patient_id {
            Some(target_patient_id) => {
                match crate::routes::patients::has_patient_edit_access(
                    &state,
                    &auth,
                    target_patient_id,
                )
                .await
                {
                    Ok(true) => {}
                    Ok(false) => {
                        return err(
                            StatusCode::FORBIDDEN,
                            "You are not assigned to this patient",
                        );
                    }
                    Err(resp) => return resp,
                }
            }
            None if !matches!(auth.role, Role::Ceo | Role::PatientManager) => {
                return err(
                    StatusCode::FORBIDDEN,
                    "Insufficient permissions for lead documents",
                );
            }
            None => {}
        }
    }

    let auto_name = body.auto_name.clone().unwrap_or_else(|| {
        current
            .try_get::<String, _>("auto_name")
            .unwrap_or_default()
    });
    let current_art = current.try_get::<String, _>("art").unwrap_or_default();
    let art = body.art.clone().unwrap_or_else(|| current_art.clone());
    let current_category = current
        .try_get::<Option<String>, _>("category")
        .unwrap_or_default();
    let category_chosen = body
        .category
        .as_deref()
        .map(str::trim)
        .filter(|chosen| !chosen.is_empty())
        .is_some_and(|chosen| {
            !current_category
                .as_deref()
                .map(str::trim)
                .is_some_and(|stored| stored.eq_ignore_ascii_case(chosen))
        });
    let category = body.category.clone().or(current_category);
    let office_category = match office_category(&state, category.as_deref()).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let art = if category_chosen {
        classified_document_art(
            art,
            office_category
                .as_ref()
                .and_then(|office| office.group.as_deref())
                .or(category.as_deref()),
        )
    } else {
        art
    };
    let art = match canonical_document_art(&state, art).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let current_status = current.try_get::<String, _>("status").unwrap_or_default();
    let status = body
        .status
        .clone()
        .unwrap_or_else(|| current_status.clone());
    let visibility = body.visibility.clone().unwrap_or_else(|| {
        current
            .try_get::<String, _>("visibility")
            .unwrap_or_default()
    });
    let is_medical = body
        .is_medical
        .unwrap_or_else(|| current.try_get::<bool, _>("is_medical").unwrap_or(false));
    let klinik = body.klinik.clone().or_else(|| {
        current
            .try_get::<Option<String>, _>("klinik")
            .unwrap_or_default()
    });
    let current_ursprung = current
        .try_get::<Option<String>, _>("ursprung")
        .unwrap_or_default();
    let is_manual_intake = matches!(current_ursprung.as_deref(), Some("manual_intake"));
    let ursprung = if is_manual_intake {
        current_ursprung.clone()
    } else {
        body.ursprung.clone().or_else(|| current_ursprung.clone())
    };
    let current_signed_at: Option<chrono::DateTime<chrono::Utc>> =
        current.try_get("signed_at").unwrap_or_default();
    let is_signed_evidence = current_signed_at.is_some()
        || matches!(
            current_ursprung.as_deref(),
            Some("electronic_signature" | "electronic_signature_package")
        );
    if is_signed_evidence
        && (patient_id != current_patient_id
            || resolved_lead_id != current_lead_id
            || order_id != current_order_id
            || appointment_id != current_appointment_id
            || art.trim() != current_art.trim()
            || status != current_status
            || ursprung.as_deref().map(str::trim) != current_ursprung.as_deref().map(str::trim))
    {
        return err(
            StatusCode::CONFLICT,
            "Signed documents cannot change patient, lead, order, appointment, type, status, or origin",
        );
    }
    let notes = body.notes.clone().or_else(|| {
        current
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default()
    });
    let document_direction = match nullable_document_enum(
        &body.document_direction,
        &["incoming", "outgoing"],
        "Invalid document direction",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<String>, _>("document_direction")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let document_variant = match nullable_document_enum(
        &body.document_variant,
        &["original", "translation"],
        "Invalid document variant",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<String>, _>("document_variant")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let document_language = match nullable_document_language(&body.document_language) {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<String>, _>("document_language")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let medical_specialty =
        match nullable_trimmed_text(&body.medical_specialty, "Unknown medical specialty") {
            Ok(Some(value)) => value,
            Ok(None) => current
                .try_get::<Option<String>, _>("medical_specialty")
                .unwrap_or_default(),
            Err(resp) => return resp,
        };
    if let Err(resp) = validate_medical_specialty(&state, medical_specialty.as_deref()).await {
        return resp;
    }
    let previous_access_category = current
        .try_get::<Option<String>, _>("access_category")
        .unwrap_or_default();
    let access_category = match nullable_document_enum(
        &body.access_category,
        &[
            "internal",
            "patient",
            "provider",
            "authority",
            "financial",
            "medical",
            "other",
        ],
        "Invalid document access category",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<String>, _>("access_category")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let document_date = match nullable_document_date(&body.document_date, "Invalid document date") {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<NaiveDate>, _>("document_date")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let source_person = match nullable_trimmed_text(&body.source_person, "Invalid source person") {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<String>, _>("source_person")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let current_source_provider_id: Option<Uuid> =
        current.try_get("source_provider_id").unwrap_or_default();
    let (source_provider_id, source_provider_updated) =
        match nullable_uuid_field(&body.source_provider_id, "Invalid source provider") {
            Ok(Some(value)) => (value, value != current_source_provider_id),
            Ok(None) => (current_source_provider_id, false),
            Err(resp) => return resp,
        };
    let source_provider_name = match resolve_source_provider_name(&state, source_provider_id).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let current_source_institution = current
        .try_get::<Option<String>, _>("source_institution")
        .unwrap_or_default();
    let source_institution =
        match nullable_trimmed_text(&body.source_institution, "Invalid source institution") {
            Ok(Some(explicit)) => {
                resolve_source_institution(explicit.as_deref(), source_provider_name.as_deref())
            }
            Ok(None) => {
                if source_provider_updated && source_provider_name.is_some() {
                    source_provider_name.clone()
                } else {
                    resolve_source_institution(
                        current_source_institution.as_deref(),
                        source_provider_name.as_deref(),
                    )
                }
            }
            Err(resp) => return resp,
        };
    let addressee_person =
        match nullable_trimmed_text(&body.addressee_person, "Invalid addressee person") {
            Ok(Some(value)) => value,
            Ok(None) => current
                .try_get::<Option<String>, _>("addressee_person")
                .unwrap_or_default(),
            Err(resp) => return resp,
        };
    let addressee_institution =
        match nullable_trimmed_text(&body.addressee_institution, "Invalid addressee institution") {
            Ok(Some(value)) => value,
            Ok(None) => current
                .try_get::<Option<String>, _>("addressee_institution")
                .unwrap_or_default(),
            Err(resp) => return resp,
        };
    let financial_status = match nullable_document_enum(
        &body.financial_status,
        &[
            "open",
            "in_progress",
            "paid",
            "overdue",
            "billed_to_patient",
            "reimbursed",
        ],
        "Invalid document financial status",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<String>, _>("financial_status")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let payment_due_date =
        match nullable_document_date(&body.payment_due_date, "Invalid payment due date") {
            Ok(Some(value)) => value,
            Ok(None) => current
                .try_get::<Option<NaiveDate>, _>("payment_due_date")
                .unwrap_or_default(),
            Err(resp) => return resp,
        };
    let payment_date = match nullable_document_date(&body.payment_date, "Invalid payment date") {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<NaiveDate>, _>("payment_date")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let payment_method = match nullable_document_enum(
        &body.payment_method,
        &["cash", "bank_transfer", "card", "other"],
        "Invalid document payment method",
    ) {
        Ok(Some(value)) => value,
        Ok(None) => current
            .try_get::<Option<String>, _>("payment_method")
            .unwrap_or_default(),
        Err(resp) => return resp,
    };
    let previous_valid_until = current
        .try_get::<Option<NaiveDate>, _>("valid_until")
        .unwrap_or_default();
    let valid_until = match nullable_document_date(&body.valid_until, "Invalid valid until date") {
        Ok(Some(value)) => value,
        Ok(None) => previous_valid_until,
        Err(resp) => return resp,
    };

    let requested_is_medical = is_medical;
    let access_follows_category = (category_chosen
        && matches!(body.access_category, NullableJsonField::Missing))
        || (access_category.as_deref() == Some("medical") && !is_medical);
    let office_access_category = office_category
        .filter(|_| access_follows_category)
        .and_then(|office| office.access);
    let requested_access_category = office_access_category.or(access_category);
    let medical = enforce_medical_classification(
        match document_classification_is_medical(&state, category.as_deref(), art.trim()).await {
            Ok(value) => value || medical_specialty.is_some(),
            Err(response) => return response,
        },
        requested_is_medical,
        requested_access_category.as_deref(),
    )
    .reconciled(category.as_deref(), art.trim(), visibility.as_str());
    let is_medical = medical.is_medical;
    let access_category = medical.access_category.clone();

    if is_manual_intake && status == "active" {
        if patient_id.is_none() && order_id.is_none() && appointment_id.is_none() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Manual intake review requires a patient, order or appointment link",
            );
        }
        if document_needs_categorization(Some(art.trim()), category.as_deref()) {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Manual intake review requires document type and category",
            );
        }
    }

    if auth.role == Role::TeamleadInterpreter && visibility != "internal" {
        return err(
            StatusCode::FORBIDDEN,
            "Teamlead review cannot change document visibility",
        );
    }
    if !matches!(auth.role, Role::Ceo | Role::PatientManager)
        && visibility.trim()
            != current
                .try_get::<String, _>("visibility")
                .unwrap_or_default()
                .trim()
    {
        return err(
            StatusCode::FORBIDDEN,
            "Only CEO and patient manager can change document visibility",
        );
    }

    if auth.role == Role::TeamleadInterpreter
        && status == "active"
        && document_needs_categorization(Some(art.trim()), category.as_deref())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Teamlead release requires document classification fields",
        );
    }

    if auto_name.trim().is_empty() || art.trim().is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document auto name and art are required",
        );
    }
    if !matches!(status.as_str(), "draft" | "active" | "archived") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid document status");
    }
    if status == "archived"
        && current.try_get::<String, _>("status").unwrap_or_default() != "archived"
        && let Err(response) = ensure_no_active_signature_request(&state, id).await
    {
        return response;
    }
    if parse_share_status(&visibility).is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid document visibility",
        );
    }
    let current_template_id = current
        .try_get::<Option<String>, _>("generated_template_id")
        .unwrap_or_default();
    if (is_aml_paper(&current)
        || is_aml_paper_parts(
            category.as_deref(),
            Some(art.as_str()),
            current_template_id.as_deref(),
        ))
        && visibility.trim() != "internal"
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "AML compliance documents must remain internal",
        );
    }

    let resulting_request = ResourceAccessRequest {
        resource_type: ResourceType::Document,
        resource_id: id,
        capability: AccessCapability::Edit,
        is_medical,
    };
    let resulting_share_status = parse_share_status(&visibility)
        .expect("document visibility was validated immediately above");
    let resulting_sensitivity = infer_document_sensitivity(
        is_medical,
        Some(art.clone()),
        category.clone(),
        access_category.as_deref(),
        resulting_share_status,
    );
    let intake_medical_classification = teamlead_review
        && resulting_sensitivity == DataSensitivity::Medical
        && resulting_share_status == ShareStatus::InternalOnly;
    if !passes_absolute_resource_boundary(auth.role, &resulting_request)
        || (!intake_medical_classification
            && !policy::check_access(&AccessContext {
                role: auth.role,
                user_id: auth.user_id,
                is_assigned: true,
                data_sensitivity: resulting_sensitivity,
                share_status: Some(resulting_share_status),
            })
            .allowed)
    {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let next_status = status.clone();
    let next_visibility = visibility.clone();

    let mut update_tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, document_id = %id, "begin document update tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update document",
            );
        }
    };
    let update_result = sqlx::query(
        r#"UPDATE documents
           SET patient_id = $2,
               lead_id = $28,
               order_id = $3,
               appointment_id = $4,
               auto_name = $5,
               art = $6,
               category = $7,
               status = $8,
               visibility = $9,
               is_medical = $10,
               klinik = $11,
               ursprung = $12,
               notes = $13,
               document_direction = $14,
               document_variant = $15,
               document_language = $16,
               access_category = $17,
               document_date = $18,
               source_person = $19,
               source_institution = $20,
               source_provider_id = $29,
               addressee_person = $21,
               addressee_institution = $22,
               financial_status = $23,
               payment_due_date = $24,
               payment_date = $25,
               payment_method = $26,
               valid_until = $27,
               medical_specialty = $30
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(patient_id)
    .bind(order_id)
    .bind(appointment_id)
    .bind(auto_name.trim())
    .bind(art.trim())
    .bind(category.as_deref())
    .bind(status)
    .bind(visibility)
    .bind(is_medical)
    .bind(klinik.as_deref())
    .bind(ursprung.as_deref())
    .bind(notes.as_deref())
    .bind(document_direction.as_deref())
    .bind(document_variant.as_deref())
    .bind(document_language.as_deref())
    .bind(access_category.as_deref())
    .bind(document_date)
    .bind(source_person.as_deref())
    .bind(source_institution.as_deref())
    .bind(addressee_person.as_deref())
    .bind(addressee_institution.as_deref())
    .bind(financial_status.as_deref())
    .bind(payment_due_date)
    .bind(payment_date)
    .bind(payment_method.as_deref())
    .bind(valid_until)
    .bind(resolved_lead_id)
    .bind(source_provider_id)
    .bind(medical_specialty.as_deref())
    .execute(&mut *update_tx)
    .await;
    if let Ok(_) = &update_result
        && patient_id != current_patient_id
        && let Err(error) = sqlx::query(
            "UPDATE document_shares SET revoked_at = now() WHERE document_id = $1 AND revoked_at IS NULL",
        )
        .bind(id)
        .execute(&mut *update_tx)
        .await
    {
        tracing::error!(error = %error, document_id = %id, "revoke shares on document patient re-filing");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update document",
        );
    }
    let commit_result = match update_result {
        Ok(res) => update_tx.commit().await.map(|_| res),
        Err(error) => Err(error),
    };
    match commit_result {
        Ok(_) => {
            if let Err(error) = sqlx::query(
                // What was saved by hand stays. While the date is still missing the file is
                // read on, for the date and the empty fields only.
                r#"UPDATE document_auto_naming_jobs job
                   SET rename = false,
                       status = CASE WHEN dated.done THEN 'completed' ELSE job.status END,
                       result = job.result || jsonb_build_object(
                           'manual_override', true,
                           'manual_override_by', $2,
                           'manual_override_at', now()
                       ),
                       error_code = NULL,
                       completed_at = CASE WHEN dated.done THEN now() END
                   FROM (SELECT document_date IS NOT NULL AS done FROM documents WHERE id = $1) dated
                   WHERE job.document_id = $1
                     AND job.status IN ('queued', 'processing')"#,
            )
            .bind(id)
            .bind(auth.user_id)
            .execute(&state.db)
            .await
            {
                tracing::error!(
                    error = %error,
                    document_id = %id,
                    "mark background document naming as manually overridden"
                );
            }
            let mut audit_details = json!({
                "patient_id": patient_id,
                "order_id": order_id,
                "appointment_id": appointment_id,
                "status": body.status,
                "visibility": body.visibility,
                "is_medical": is_medical,
                "access_category": access_category,
                "access_category_before": previous_access_category,
            });
            if valid_until != previous_valid_until {
                audit_details["valid_until"] = json!(valid_until.map(|day| day.to_string()));
                audit_details["valid_until_before"] =
                    json!(previous_valid_until.map(|day| day.to_string()));
            }
            state.audit_sender.try_send(audit::domain_event(
                "update_document",
                Some(auth.user_id),
                "document",
                Some(id),
                audit_details,
            ));
            if medical.enforced {
                state
                    .audit_sender
                    .try_send(medical_classification_audit_event(
                        auth.user_id,
                        id,
                        category.as_deref(),
                        art.trim(),
                        requested_is_medical,
                        requested_access_category.as_deref(),
                        "update_document",
                    ));
            }
            crate::realtime::publish_document_event(
                &state,
                Some(auth.user_id),
                "document.updated",
                id,
                json!({
                    "patient_id": patient_id,
                    "order_id": order_id,
                    "appointment_id": appointment_id,
                    "status": next_status,
                    "visibility": next_visibility,
                    "is_medical": is_medical,
                }),
            )
            .await;
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "update document");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update document",
            )
        }
    }
}
