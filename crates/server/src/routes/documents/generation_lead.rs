use super::*;

pub(super) async fn render_lead_generated_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    template_match_id: &str,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    match template_match_id {
        "confidentiality_release" => {
            Box::pin(render_confidentiality_release_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "privacy_consents" => {
            Box::pin(render_privacy_consents_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "privacy_information" => Box::pin(render_privacy_information_template(ctx)).await,
        "enhanced_due_diligence" => {
            Box::pin(render_enhanced_due_diligence_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "gwg_identification" if ctx.gwg_legal_entity_sheet.is_some() => {
            Box::pin(render_gwg_legal_entity_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "gwg_identification" => {
            Box::pin(render_gwg_identification_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "lead_self_disclosure" => {
            Box::pin(render_lead_self_disclosure_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "payer_self_disclosure" => {
            Box::pin(render_payer_self_disclosure_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "patient_payer_statement" => {
            Box::pin(render_patient_payer_statement_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "consent_data_release_child" | "consent_data_release_single" => {
            Box::pin(render_child_consent_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown document template",
        )),
    }
}

async fn render_confidentiality_release_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_id,
        lead_id,
        order_id,
        generated_doc_id,
        bindings,
        patient_party,
        ..
    } = ctx;
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let preview = admin_preview_html(
        "Schweigepflichtsentbindung",
        &[patient_party.name.clone(), generated_doc_id.clone()],
    );
    let betreuer = match adult_betreuer_doc(state, patient_id, lead_id, order_id).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let frame_emails = betreuer
        .as_ref()
        .map(ContractingDoc::frame_emails)
        .unwrap_or_default();
    let patient_party_owned = patient_party.clone();
    let bindings_owned = bindings.clone();
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("confidentiality_release", move || {
        build_adult_confidentiality_release_pdf_for(
            &patient_party_owned,
            &agency,
            &bindings_owned,
            &doc_id,
            betreuer.as_ref(),
        )
    })
    .await
    {
        Ok(generated) => {
            record_person_signature_anchors(generated_bindings_snapshot, generated, &frame_emails)
        }
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?patient_id,
                ?lead_id,
                "build confidentiality release PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_privacy_consents_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_id,
        lead_id,
        order_id,
        generated_doc_id,
        bindings,
        patient_party,
        own_consent_choice,
        ..
    } = ctx;
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let preview = admin_preview_html(
        "Einverständniserklärung zur Datenübermittlung",
        &[patient_party.name.clone(), generated_doc_id.clone()],
    );
    let betreuer = match adult_betreuer_doc(state, patient_id, lead_id, order_id).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let frame_emails = betreuer
        .as_ref()
        .map(ContractingDoc::frame_emails)
        .unwrap_or_default();
    let patient_party_owned = patient_party.clone();
    let bindings_owned = bindings.clone();
    let own_consent_choice_owned = own_consent_choice.clone();
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("privacy_consents", move || {
        build_adult_privacy_consents_pdf_for(
            &patient_party_owned,
            &agency,
            &bindings_owned,
            &doc_id,
            own_consent_choice_owned.as_ref(),
            betreuer.as_ref(),
        )
    })
    .await
    {
        Ok(generated) => {
            record_person_signature_anchors(generated_bindings_snapshot, generated, &frame_emails)
        }
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?patient_id,
                ?lead_id,
                "build privacy consents PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_privacy_information_template(
    ctx: GeneratedTemplateRenderContext<'_>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_id,
        lead_id,
        generated_doc_id,
        ..
    } = ctx;
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let preview = admin_preview_html(
        "Informationsblatt zum Datenschutz",
        std::slice::from_ref(&generated_doc_id),
    );
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("privacy_information", move || {
        build_adult_privacy_information_pdf(&agency, &doc_id)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?patient_id,
                ?lead_id,
                "build privacy information PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_enhanced_due_diligence_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_id,
        patient_uuid,
        lead_id,
        generated_doc_id,
        bindings,
        order_number,
        patient_party,
        ..
    } = ctx;
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let Some(aml) = bindings.aml_enhanced_due_diligence.as_ref() else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Enhanced due diligence data is required",
        ));
    };
    let missing = aml_required_fields_missing(aml);
    if !missing.is_empty() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": StatusCode::UNPROCESSABLE_ENTITY.canonical_reason(),
                "code": "aml_fields_missing",
                "message": "Required enhanced due diligence fields are missing",
                "missing": missing,
            })),
        )
            .into_response());
    }
    let check_required = match lead_id {
        Some(lead_uuid) => match lead_enhanced_check_required(state, lead_uuid).await {
            Ok(required) => required,
            Err(resp) => return Err(resp),
        },
        None => false,
    };
    let contract_partners = if lead_id.is_some() || patient_id.is_some() {
        load_contracting_doc(
            state,
            patient_uuid,
            lead_id,
            None,
            None,
            crate::app_time::today(),
        )
        .await
        .ok()
        .filter(ContractingDoc::parents_contract)
        .map(|contracting| {
            contracting
                .representatives
                .iter()
                .map(DocPartyBlock::name_with_salutation)
                .filter(|name| !name.trim().is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    let preview = admin_preview_html(
        "Durchführung verstärkter Sorgfaltspflichten",
        &[patient_party.name.clone(), generated_doc_id.clone()],
    );
    let patient_party_owned = patient_party.clone();
    let aml_owned = aml.clone();
    let order_ref =
        generated_order_reference(bindings.order_number.as_deref(), order_number.as_deref())
            .map(ToOwned::to_owned);
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("enhanced_due_diligence", move || {
        build_enhanced_due_diligence_pdf(
            &patient_party_owned,
            &contract_partners,
            &agency,
            &aml_owned,
            check_required,
            order_ref.as_deref(),
            &doc_id,
        )
    })
    .await
    {
        Ok(generated) => record_signature_anchors(generated_bindings_snapshot, generated),
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?patient_id,
                ?lead_id,
                "build enhanced due diligence PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_gwg_legal_entity_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        lead_id,
        generated_doc_id,
        bindings,
        order_number,
        gwg_legal_entity_sheet,
        ..
    } = ctx;
    let sheet = gwg_legal_entity_sheet
        .as_ref()
        .expect("the guard checked the legal entity sheet");
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let organisation = sheet.display_name();
    let preview = admin_preview_html(
        gwg_legal_entity::PREVIEW_TITLE,
        &[organisation.clone(), generated_doc_id.clone()],
    );
    generated_bindings_snapshot.get_or_insert_with(|| json!({}))["gwg_identification"]
        [gwg_legal_entity::FORM_BINDING_KEY] = json!(gwg_legal_entity::LEGAL_ENTITY_FORM);
    let sheet_owned = sheet.clone();
    let order_ref =
        generated_order_reference(bindings.order_number.as_deref(), order_number.as_deref())
            .map(ToOwned::to_owned);
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("gwg_legal_entity", move || {
        gwg_legal_entity::build_pdf(&sheet_owned, &agency, order_ref.as_deref(), &doc_id)
    })
    .await
    {
        Ok(generated) => record_signature_anchors(generated_bindings_snapshot, generated),
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?lead_id,
                "build GwG legal entity sheet PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult {
        preview_html: preview,
        pdf_bytes,
        gwg_sheet_person: None,
        gwg_legal_entity_name: Some(organisation),
        organisation_self_disclosure: false,
    })
}

async fn render_gwg_identification_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        auth,
        template,
        lead_id,
        generated_doc_id,
        bindings,
        order_number,
        ..
    } = ctx;
    let Some(lead_uuid) = lead_id else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The identification sheet is generated for a lead",
        ));
    };
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let subject = match GwgSheetSubject::parse(
        bindings
            .gwg_identification
            .as_ref()
            .and_then(|binding| binding.subject.as_deref()),
    ) {
        Ok(subject) => subject,
        Err(resp) => return Err(resp),
    };
    let sheet = match load_gwg_identification_sheet(state, lead_uuid, subject, auth.user_id).await {
        Ok(sheet) => sheet,
        Err(resp) => return Err(resp),
    };
    let person = format!("{} {}", sheet.first_name.trim(), sheet.last_name.trim())
        .trim()
        .to_string();
    let preview = admin_preview_html(
        "Dokumentationsbogen natürliche Personen (GwG)",
        &[person.clone(), generated_doc_id.clone()],
    );
    let order_ref =
        generated_order_reference(bindings.order_number.as_deref(), order_number.as_deref())
            .map(ToOwned::to_owned);
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("gwg_identification", move || {
        build_gwg_identification_pdf(&sheet, &agency, order_ref.as_deref(), &doc_id)
    })
    .await
    {
        Ok(generated) => record_signature_anchors(generated_bindings_snapshot, generated),
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?lead_id,
                "build GwG identification sheet PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult {
        preview_html: preview,
        pdf_bytes,
        gwg_sheet_person: Some(person),
        gwg_legal_entity_name: None,
        organisation_self_disclosure: false,
    })
}

async fn render_lead_self_disclosure_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        lead_id,
        generated_doc_id,
        bindings,
        order_number,
        ..
    } = ctx;
    let Some(lead_uuid) = lead_id else {
        return Err(gwg_sheet_refusal(
            "lead_document_only",
            "The patient form is generated for a lead",
        ));
    };
    let mut disclosure = match load_lead_self_disclosure(state, lead_uuid).await {
        Ok(disclosure) => disclosure,
        Err(response) => return Err(response),
    };
    disclosure.sign_place = bindings
        .party_sign_place
        .as_deref()
        .or(bindings.sign_place.as_deref())
        .map(str::trim)
        .filter(|place| !place.is_empty())
        .map(str::to_string);
    generated_bindings_snapshot.get_or_insert_with(|| json!({}))
        [crate::consent_choices::PATIENT_FORM_DISCLOSURE_KEY] = json!(true);
    if disclosure.submitted_at.is_none() {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))
            [crate::lead_self_disclosure::RECORDED_BY_GMED_KEY] = json!(true);
    }
    if let Some(choice) = &disclosure.consent_choice {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))
            [crate::consent_choices::BINDING_KEY] = choice.binding();
    }
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let order_reference =
        match lead_order_reference(state, lead_uuid, order_number.as_deref()).await {
            Ok(value) => value,
            Err(resp) => return Err(resp),
        };
    let preview = admin_preview_html(
        "Patientenformular – Angaben und Erklärungen",
        std::slice::from_ref(&generated_doc_id),
    );
    let frame_emails = disclosure.frame_emails();
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("lead_self_disclosure", move || {
        build_lead_self_disclosure_pdf(&disclosure, &agency, order_reference.as_deref(), &doc_id)
    })
    .await
    {
        Ok(generated) => {
            record_person_signature_anchors(generated_bindings_snapshot, generated, &frame_emails)
        }
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?lead_id,
                "build lead self-disclosure PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_payer_self_disclosure_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        body,
        template,
        lead_id,
        generated_doc_id,
        order_number,
        patient_name,
        ..
    } = ctx;
    let Some(lead_uuid) = lead_id else {
        return Err(gwg_sheet_refusal(
            "lead_document_only",
            "The self-disclosure of the payer is generated for a lead",
        ));
    };
    let disclosure = match load_payer_self_disclosure(state, lead_uuid, body.paper_form).await {
        Ok(Some(disclosure)) => disclosure,
        Ok(None) if body.paper_form => {
            return Err(gwg_sheet_refusal(
                "payer_declaration_not_third_party",
                "No third-party payer answers on paper for this lead",
            ));
        }
        Ok(None) => {
            return Err(gwg_sheet_refusal(
                "payer_not_submitted",
                "The payer has not sent its answers yet",
            ));
        }
        Err(response) => return Err(response),
    };
    let organisation_self_disclosure = disclosure.organisation;
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let order_reference =
        match lead_order_reference(state, lead_uuid, order_number.as_deref()).await {
            Ok(value) => value,
            Err(resp) => return Err(resp),
        };
    let preview = admin_preview_html(
        if disclosure.organisation {
            "Selbstauskunft der zahlenden Organisation"
        } else {
            "Selbstauskunft der zahlenden Person"
        },
        std::slice::from_ref(&generated_doc_id),
    );
    let patient_name_owned = patient_name.clone();
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("payer_self_disclosure", move || {
        build_payer_self_disclosure_pdf(
            &disclosure,
            &patient_name_owned,
            &agency,
            order_reference.as_deref(),
            &doc_id,
        )
    })
    .await
    {
        Ok(generated) => record_signature_anchors(generated_bindings_snapshot, generated),
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?lead_id,
                "build payer self-disclosure PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult {
        preview_html: preview,
        pdf_bytes,
        gwg_sheet_person: None,
        gwg_legal_entity_name: None,
        organisation_self_disclosure,
    })
}

async fn render_patient_payer_statement_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        lead_id,
        generated_doc_id,
        order_number,
        patient_name,
        ..
    } = ctx;
    let Some(lead_uuid) = lead_id else {
        return Err(gwg_sheet_refusal(
            "lead_document_only",
            "The statement about the payer is generated for a lead",
        ));
    };
    let statement = match load_patient_payer_statement(state, lead_uuid).await {
        Ok(statement) => statement,
        Err(response) => return Err(response),
    };
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let order_reference =
        match lead_order_reference(state, lead_uuid, order_number.as_deref()).await {
            Ok(value) => value,
            Err(resp) => return Err(resp),
        };
    let preview = admin_preview_html(
        "Erklärung zur Kostenübernahme durch Dritte",
        std::slice::from_ref(&generated_doc_id),
    );
    let patient_name_owned = patient_name.clone();
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("patient_payer_statement", move || {
        build_patient_payer_statement_pdf(
            &statement,
            &patient_name_owned,
            &agency,
            order_reference.as_deref(),
            &doc_id,
        )
    })
    .await
    {
        Ok(generated) => record_signature_anchors(generated_bindings_snapshot, generated),
        Err(message) => {
            tracing::error!(
                template_id = template.id,
                ?lead_id,
                "build patient payer statement PDF"
            );
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_child_consent_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_id,
        patient_uuid,
        lead_id,
        generated_at,
        generated_doc_id,
        auto_name,
        bindings,
        patient_name,
        birth_date,
        patient_party,
        consent_custody,
        own_consent_choice,
        ..
    } = ctx;
    let sole_guardian = template.id == "consent_data_release_single";
    let guardians = match (patient_id, lead_id) {
        (None, Some(lead_uuid)) => {
            match lead_consent_guardians(state, lead_uuid, own_consent_choice.as_ref()).await {
                Ok(guardians) => guardians,
                Err(error) => {
                    tracing::error!(error = %error, lead_id = %lead_uuid, "load the lead's representatives for the consent form");
                    return Err(err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load the representatives",
                    ));
                }
            }
        }
        _ => {
            let representatives = match state.db.acquire().await {
                Ok(mut conn) => crate::services::contracting_party::load_representatives(
                    &mut conn,
                    patient_uuid,
                    &[],
                    crate::app_time::today(),
                )
                .await
                .unwrap_or_default(),
                Err(_) => Vec::new(),
            };
            representatives
                .iter()
                .map(|representative| ConsentGuardian {
                    name: Some(representative.name.clone()).filter(|name| !name.is_empty()),
                    birth_date: representative.birth_date,
                    address: DocPartyBlock {
                        address_supplement: representative.address_supplement.clone(),
                        street: representative.street.clone(),
                        zip: representative.zip.clone(),
                        city: representative.city.clone(),
                        country: representative.country.clone(),
                        ..DocPartyBlock::default()
                    }
                    .address_line(),
                    email: representative.email.clone(),
                })
                .collect()
        }
    };
    let guardian_at = |idx: usize| guardians.get(idx).cloned().unwrap_or_default();
    let ConsentGuardian {
        name: guardian1_name,
        birth_date: guardian1_birth,
        address: guardian1_address,
        email: guardian1_email,
    } = guardian_at(0);
    let ConsentGuardian {
        name: guardian2_name_derived,
        birth_date: guardian2_birth_derived,
        email: guardian2_email,
        ..
    } = guardian_at(1);
    let frame_emails = [
        guardian1_email.filter(|_| bindings.guardian_name.is_none()),
        guardian2_email.filter(|_| bindings.guardian2_name.is_none()),
    ];
    let agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let context = GeneratedConsentContext {
        sole_guardian,
        court_guardian: sole_guardian
            && consent_custody.as_deref()
                == Some(crate::routes::lead_representatives::CUSTODY_GUARDIAN),
        auto_name: auto_name.clone(),
        document_reference: generated_doc_id.clone(),
        child_name: bindings.child_name.clone().or_else(|| {
            if patient_name.is_empty() {
                None
            } else {
                Some(patient_name.clone())
            }
        }),
        child_birth_date: bindings.child_birth_date.or(birth_date),
        child_address: bindings
            .child_address
            .clone()
            .or_else(|| patient_party.address_line()),
        guardian_name: bindings.guardian_name.clone().or(guardian1_name),
        guardian_label: bindings.guardian_label.clone(),
        guardian_birth_date: bindings.guardian_birth_date.or(guardian1_birth),
        guardian_address: bindings.guardian_address.clone().or(guardian1_address),
        guardian2_name: bindings.guardian2_name.clone().or(guardian2_name_derived),
        guardian2_label: bindings.guardian2_label.clone(),
        guardian2_birth_date: bindings.guardian2_birth_date.or(guardian2_birth_derived),
        extra_release_recipients: bindings.extra_release_recipients.clone(),
        own_choice: own_consent_choice.clone(),
        agency,
        generated_at,
    };
    let preview = admin_preview_html(
        admin_doc_label("de", "consent_title"),
        &[context
            .child_name
            .clone()
            .map(|name| format!("Kind: {name}"))
            .unwrap_or_default()],
    );
    let pdf_bytes = match spawn_pdf_build("consent", move || build_consent_pdf(&context)).await {
        Ok(generated) => {
            record_person_signature_anchors(generated_bindings_snapshot, generated, &frame_emails)
        }
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build consent PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

pub(crate) struct LeadDocumentGeneration {
    pub(crate) template_id: &'static str,
    pub(crate) lead_id: Uuid,
    pub(crate) order_id: Option<Uuid>,
    pub(crate) replace_document_id: Option<Uuid>,
    pub(crate) bindings_from_document_id: Option<Uuid>,
}

pub(crate) async fn generate_lead_document(
    state: &AppState,
    auth: &AuthUser,
    generation: LeadDocumentGeneration,
) -> Result<Uuid, axum::response::Response> {
    let mut bindings = None;
    if let Some(source) = generation.bindings_from_document_id {
        let stored: Option<Value> = sqlx::query_scalar(
            "SELECT generated_bindings FROM documents WHERE id = $1 AND lead_id = $2",
        )
        .bind(source)
        .bind(generation.lead_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %source, "load the bindings of the client's estimate");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the client's cost estimate",
            )
        })?
        .flatten();
        let mut stored = stored.unwrap_or_else(|| json!({}));
        if let Some(object) = stored.as_object_mut() {
            object.retain(|key, _| !key.starts_with('_'));
        }
        bindings = Some(
            serde_json::from_value::<DocumentBindingOverrides>(stored).map_err(|error| {
                tracing::error!(%error, %source, "read the bindings of the client's estimate");
                err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "The client's cost estimate cannot be copied",
                )
            })?,
        );
    }
    let financial = matches!(
        generation.template_id,
        "cost_coverage_declaration" | "payer_cost_estimate"
    );
    let request = GenerateDocumentRequest {
        template_id: generation.template_id.to_string(),
        lead_id: Some(generation.lead_id),
        order_id: generation.order_id,
        replace_document_id: generation.replace_document_id,
        status: Some("active".to_string()),
        document_direction: Some("outgoing".to_string()),
        document_variant: Some("original".to_string()),
        document_language: Some("de".to_string()),
        language: Some("de".to_string()),
        access_category: financial.then(|| "financial".to_string()),
        bindings,
        source_cost_estimate_id: generation.bindings_from_document_id,
        ..GenerateDocumentRequest::default()
    };
    let response = Box::pin(generate_document(
        State(state.clone()),
        Extension(auth.clone()),
        Json(request),
    ))
    .await;
    if !response.status().is_success() {
        return Err(response);
    }
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to read the generated document",
            )
        })?;
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
        .ok_or_else(|| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The generated document has no id",
            )
        })
}

pub(super) const CONSENT_FORM_KEPT_BINDINGS: [&str; 3] =
    ["party_sign_place", "party_city", "agency_sign_place"];

pub(crate) struct SystemConsentFormVersion {
    pub(crate) document_id: Uuid,
    pub(crate) released: bool,
}

pub(crate) async fn generate_consent_form_version_as_system(
    state: &AppState,
    previous_document_id: Uuid,
    context: Value,
) -> Result<Option<SystemConsentFormVersion>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %previous_document_id, "load the consent form to renew");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the consent form",
        )
    };
    let Some(previous) = sqlx::query(
        r#"SELECT patient_id, order_id, appointment_id, generated_template_id, document_language,
                  visibility, klinik, access_category, generated_bindings, uploaded_by,
                  source_person, source_institution
           FROM documents
           WHERE id = $1 AND patient_id IS NOT NULL AND lead_id IS NULL"#,
    )
    .bind(previous_document_id)
    .fetch_optional(&state.db)
    .await
    .map_err(failed)?
    else {
        return Err(err(StatusCode::NOT_FOUND, "Document not found"));
    };
    let patient_id: Uuid = previous.get("patient_id");
    let Some(template_id) = previous
        .get::<Option<String>, _>("generated_template_id")
        .filter(|template| {
            crate::consent_choices::patient::consent_form_templates().contains(template)
        })
    else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a consent form is renewed automatically",
        ));
    };
    match crate::routes::patients::ensure_patient_processing_allows(
        state,
        patient_id,
        "renewing the consent form",
    )
    .await
    {
        Ok(()) => {}
        Err(response) if response.status() == StatusCode::LOCKED => return Ok(None),
        Err(response) => return Err(response),
    }
    let kept: serde_json::Map<String, Value> = previous
        .get::<Option<Value>, _>("generated_bindings")
        .and_then(|bindings| bindings.as_object().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|(key, value)| {
            CONSENT_FORM_KEPT_BINDINGS.contains(&key.as_str())
                && value.as_str().is_some_and(|value| !value.trim().is_empty())
        })
        .collect();
    let bindings = serde_json::from_value::<DocumentBindingOverrides>(Value::Object(kept)).ok();
    let language = previous
        .get::<Option<String>, _>("document_language")
        .filter(|language| normalize_document_language(Some(language.as_str())).is_some())
        .unwrap_or_else(|| "de".to_string());
    let uploaded_by: Uuid = previous.get("uploaded_by");
    let status = "active";
    let request = GenerateDocumentRequest {
        template_id,
        patient_id: Some(patient_id),
        order_id: previous.get("order_id"),
        appointment_id: previous.get("appointment_id"),
        replace_document_id: Some(previous_document_id),
        status: Some(status.to_string()),
        visibility: previous.get("visibility"),
        klinik: previous.get("klinik"),
        document_direction: Some("outgoing".to_string()),
        document_variant: Some("original".to_string()),
        document_language: Some(language.clone()),
        language: Some(language),
        access_category: previous.get("access_category"),
        document_date: Some(crate::app_time::today()),
        source_person: previous.get("source_person"),
        source_institution: previous
            .get::<Option<String>, _>("source_institution")
            .or_else(|| Some("GMED".to_string())),
        bindings,
        system_context: Some(context),
        ..GenerateDocumentRequest::default()
    };
    let auth = AuthUser {
        selected_patient_id: None,
        user_id: uploaded_by,
        role: Role::Ceo,
        family_id: Uuid::nil(),
        access_token_jti: Uuid::nil(),
        access_token_expires_at: chrono::Utc::now(),
    };
    let response = Box::pin(generate_document(
        State(state.clone()),
        Extension(auth),
        Json(request),
    ))
    .await;
    if !response.status().is_success() {
        return Err(response);
    }
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to read the generated document",
            )
        })?;
    let document_id = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
        .ok_or_else(|| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The generated document has no id",
            )
        })?;
    let already_released: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM document_shares
                          WHERE document_id = $1 AND channel = 'patient_portal'
                            AND revoked_at IS NULL)"#,
    )
    .bind(document_id)
    .fetch_one(&state.db)
    .await
    .map_err(failed)?;
    let released = already_released
        || match release_document_to_patient_portal_as(state, uploaded_by, None, document_id, true)
            .await
        {
            Ok(_) => true,
            Err(response) => {
                tracing::warn!(status = %response.status(), %document_id, "release the renewed consent form to the portal");
                false
            }
        };
    Ok(Some(SystemConsentFormVersion {
        document_id,
        released,
    }))
}
