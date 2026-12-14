use super::*;

pub(super) async fn render_order_generated_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    template_match_id: &str,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    match template_match_id {
        "framework_contract" => {
            Box::pin(render_framework_contract_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "single_order" | "order_cost_estimate" | "payer_cost_estimate" => {
            Box::pin(render_single_order_or_estimate_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "cost_coverage_declaration" => {
            Box::pin(render_cost_coverage_declaration_template(
                ctx,
                generated_bindings_snapshot,
            ))
            .await
        }
        "cost_estimate" => {
            Box::pin(render_cost_estimate_template(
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

async fn render_framework_contract_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        template,
        patient_uuid,
        lead_id,
        order_id,
        language,
        generated_at,
        generated_doc_id,
        auto_name,
        title_override,
        introduction,
        closing_note,
        text_blocks,
        bindings,
        prepared_contracting,
        order_number,
        patient_pid,
        patient_name,
        patient_title,
        birth_date,
        patient_party,
        ..
    } = ctx;
    let contract_row = if let Some(order_uuid) = order_id {
        match sqlx::query(
            r#"SELECT fc.id, fc.contract_number, fc.status, fc.signed_at, fc.valid_from, fc.valid_to, fc.conditions
               FROM orders o
               LEFT JOIN framework_contracts fc ON fc.id = o.contract_id
               WHERE o.id = $1"#,
        )
        .bind(order_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row))
                if row
                    .try_get::<Option<String>, _>("contract_number")
                    .unwrap_or_default()
                    .is_some() =>
            {
                Some(row)
            }
            Ok(Some(_)) | Ok(None) => match sqlx::query(
                r#"SELECT id, contract_number, status, signed_at, valid_from, valid_to, conditions
                   FROM framework_contracts
                   WHERE patient_id = $1
                   ORDER BY created_at DESC, id DESC
                   LIMIT 1"#,
            )
            .bind(patient_uuid)
            .fetch_optional(&state.db)
            .await
            {
                Ok(row) => row,
                Err(e) => {
                    tracing::error!(error = %e, patient_id = %patient_uuid, "load fallback framework contract context");
                    return Err(err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load framework contract context",
                    ));
                }
            },
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_uuid, "load framework contract context from order");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load framework contract context",
                ));
            }
        }
    } else {
        match sqlx::query(
            r#"SELECT id, contract_number, status, signed_at, valid_from, valid_to, conditions
               FROM framework_contracts
               WHERE patient_id = $1
               ORDER BY created_at DESC, id DESC
               LIMIT 1"#,
        )
        .bind(patient_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "load framework contract context");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load framework contract context",
                ));
            }
        }
    };

    let Some(contract_row) = contract_row else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Framework contract template requires an existing framework contract in scope",
        ));
    };
    let contracting = match if let Some(value) = &prepared_contracting {
        Ok(value.clone())
    } else {
        load_contracting_doc(
            state,
            patient_uuid,
            lead_id,
            order_id,
            contract_row.try_get::<Uuid, _>("id").ok(),
            crate::app_time::today(),
        )
        .await
    } {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };

    let quote_row = if let Some(order_uuid) = order_id {
        match sqlx::query(
            r#"SELECT quote_number, valid_until, total_net::TEXT AS total_net,
                      total_vat::TEXT AS total_vat, total_gross::TEXT AS total_gross,
                      line_items, notes
               FROM quotes
               WHERE order_id = $1
                 AND status <> 'superseded'
               ORDER BY created_at DESC, id DESC
               LIMIT 1"#,
        )
        .bind(order_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_uuid, "load framework contract quote context");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load framework contract quote context",
                ));
            }
        }
    } else {
        None
    };
    let conditions = contract_row
        .try_get::<Option<Value>, _>("conditions")
        .unwrap_or_default()
        .as_ref()
        .map(parse_contract_conditions)
        .unwrap_or_default();

    let mut line_items = match quote_row
        .as_ref()
        .and_then(|row| row.try_get::<Option<Value>, _>("line_items").ok().flatten())
    {
        Some(value) => match quote_lines_without_staff_notes(state, &value).await {
            Ok(cleaned) => parse_quote_line_items(&cleaned),
            Err(resp) => return Err(resp),
        },
        None => Vec::new(),
    };
    exemption_reasons_or_500(state, &mut line_items).await?;
    let (order_metadata, mut agency) = match tokio::try_join!(
        load_generated_order_metadata(state, order_id),
        load_agency_contract_settings(state),
    ) {
        Ok(values) => values,
        Err(resp) => return Err(resp),
    };
    apply_bank_overrides(&mut agency, &bindings);
    let agency_sign_place = bindings
        .agency_sign_place
        .clone()
        .or_else(|| Some(agency.sign_place.clone()));
    let contract_valid_from = contract_row
        .try_get::<Option<NaiveDate>, _>("valid_from")
        .unwrap_or_default();

    let context = GeneratedFrameworkContractContext {
        patient_pid: patient_pid.clone(),
        patient_name: patient_name.clone(),
        patient_title: patient_title.clone(),
        birth_date,
        patient_address: patient_party.address_line(),
        patient_email: patient_party.email.clone(),
        patient_phone: patient_party.phone.clone(),
        patient_salutation: patient_party.salutation.clone(),
        language: language.to_string(),
        auto_name: auto_name.clone(),
        title_override,
        introduction,
        closing_note,
        agency,
        party_sign_place: resolve_contract_party_sign_place(
            &contracting,
            bindings
                .party_sign_place
                .as_deref()
                .or(bindings.sign_place.as_deref()),
            patient_party.city.as_deref(),
        ),
        party_sign_date: bindings.party_sign_date.or(bindings.sign_date),
        agency_sign_place,
        agency_sign_date: bindings.agency_sign_date.or(bindings.sign_date),
        effective_date: bindings.contract_date.or(contract_valid_from),
        cost_threshold: bindings.cost_threshold.clone(),
        order_sequence: bindings
            .order_sequence
            .unwrap_or(order_metadata.order_sequence),
        extra_release_recipients: bindings.extra_release_recipients.clone(),
        contract_number: contract_row
            .try_get::<String, _>("contract_number")
            .unwrap_or_default(),
        contract_status: contract_row
            .try_get::<String, _>("status")
            .unwrap_or_default(),
        valid_from: contract_row
            .try_get::<Option<NaiveDate>, _>("valid_from")
            .unwrap_or_default(),
        signed_at: contract_row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at")
            .unwrap_or_default(),
        order_number,
        quote_number: quote_row.as_ref().and_then(|row| {
            row.try_get::<Option<String>, _>("quote_number")
                .ok()
                .flatten()
        }),
        quote_valid_until: quote_row.as_ref().and_then(|row| {
            row.try_get::<Option<NaiveDate>, _>("valid_until")
                .ok()
                .flatten()
        }),
        quote_total_net: quote_row
            .as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>("total_net").ok().flatten())
            .map(|v| fmt_money_de(&v)),
        quote_total_vat: quote_row
            .as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>("total_vat").ok().flatten())
            .map(|v| fmt_money_de(&v)),
        quote_total_gross: quote_row
            .as_ref()
            .and_then(|row| {
                row.try_get::<Option<String>, _>("total_gross")
                    .ok()
                    .flatten()
            })
            .map(|v| fmt_money_de(&v)),
        quote_notes: quote_row
            .as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>("notes").ok().flatten()),
        conditions,
        line_items,
        text_blocks,
        generated_at,
        contracting: contracting.clone(),
    };

    let preview_html = build_framework_contract_html(&context);
    let frame_emails = context.contracting.frame_emails();
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("framework_contract", move || {
        build_framework_contract_pdf(&context, &doc_id)
    })
    .await
    {
        Ok(generated) => {
            record_person_signature_anchors(generated_bindings_snapshot, generated, &frame_emails)
        }
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build generated framework contract PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(
        preview_html,
        pdf_bytes,
    ))
}

async fn render_single_order_or_estimate_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        body,
        template,
        patient_uuid,
        lead_id,
        order_id,
        appointment_id,
        language,
        generated_at,
        generated_doc_id,
        auto_name,
        title_override,
        bindings,
        intake_context,
        repeat_context,
        prepared_contracting,
        order_number,
        patient_pid,
        patient_party,
        ..
    } = ctx;
    let is_order_cost_estimate = template.id == "order_cost_estimate";
    let is_payer_copy = template.id == "payer_cost_estimate";
    if is_payer_copy && lead_id.is_none() {
        return Err(gwg_sheet_refusal(
            "lead_document_only",
            "The payer's copy of the cost estimate is generated for a lead",
        ));
    }
    let contracting = match if let Some(value) = &prepared_contracting {
        Ok(value.clone())
    } else {
        load_contracting_doc(
            state,
            patient_uuid,
            lead_id,
            order_id,
            None,
            crate::app_time::today(),
        )
        .await
    } {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let (mut agency, order_metadata, appointment_scope, invoice_payer) = match tokio::try_join!(
        load_agency_contract_settings(state),
        load_generated_order_metadata(state, order_id),
        load_generated_appointment_scope(state, patient_uuid, order_id, appointment_id),
        load_invoice_payer(state, order_id, patient_uuid, false),
    ) {
        Ok(values) => values,
        Err(resp) => return Err(resp),
    };
    apply_bank_overrides(&mut agency, &bindings);
    let agency_sign_place = bindings
        .agency_sign_place
        .clone()
        .or_else(|| Some(agency.sign_place.clone()));
    let mut payer = merge_payer(payer_block_from_bindings(&bindings), invoice_payer);
    if !is_payer_copy {
        let parent_pays = match state.db.acquire().await {
            Ok(mut conn) => {
                crate::routes::lead_payer::representative_pays(&mut conn, lead_id, order_id).await
            }
            Err(error) => Err(error),
        };
        match parent_pays {
            Ok(true) => payer = DocPartyBlock::default(),
            Ok(false) => {}
            Err(error) => {
                tracing::error!(%error, ?lead_id, ?order_id, "load the paying parent");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load payer context",
                ));
            }
        }
    }
    let mut payer_estimate_catalog: Vec<(String, String)> = Vec::new();
    if is_payer_copy {
        match crate::routes::lead_payer::cost_assumption_payer(&state.db, lead_id, order_id).await {
            Ok(Some(declared)) => {
                payer = DocPartyBlock {
                    name: declared.name,
                    birth_date: declared.date_of_birth,
                    address_supplement: declared.address_supplement,
                    street: declared.street,
                    zip: declared.zip,
                    city: declared.city,
                    country: declared.country,
                    email: declared.email,
                    phone: declared.phone,
                    ..DocPartyBlock::default()
                };
                let snapshot = generated_bindings_snapshot.get_or_insert_with(|| json!({}));
                snapshot[crate::routes::lead_payer::PAYER_IDENTITY_BINDING_KEY] =
                    json!(declared.identity_version);
                if let Some(source) = body.source_cost_estimate_id {
                    snapshot[PAYER_COST_ESTIMATE_SOURCE_BINDING_KEY] = json!(source);
                }
            }
            Ok(None) => {
                return Err(gwg_sheet_refusal(
                    "payer_declaration_not_third_party",
                    "The payer declaration names no third-party payer",
                ));
            }
            Err(response) => return Err(response),
        }
        payer_estimate_catalog = match load_payer_estimate_catalog(state).await {
            Ok(value) => value,
            Err(response) => return Err(response),
        };
    }
    let quote = if let Some(order_uuid) = order_id {
        match load_order_quote_summary(state, order_uuid).await {
            Ok(value) => value,
            Err(resp) => return Err(resp),
        }
    } else {
        None
    };
    let uses_quote_lines = bindings.service_lines.is_empty();
    let line_items = if uses_quote_lines {
        quote
            .as_ref()
            .map(|value| value.line_items.clone())
            .unwrap_or_default()
    } else {
        let mut items = service_lines_to_items(&bindings.service_lines);
        exemption_reasons_or_500(state, &mut items).await?;
        items
    };
    let manual_totals = if let Some(context) = intake_context {
        intake_documents::totals(&context["data"])
    } else if let Some(context) = repeat_context {
        intake_documents::totals(&json!({"lines": context["services"]}))
    } else if uses_quote_lines {
        None
    } else {
        compute_line_item_totals(&line_items)
    };
    let quote_number = quote
        .as_ref()
        .and_then(|value| value.quote_number.clone())
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            bindings
                .quote_number
                .clone()
                .filter(|value| !value.trim().is_empty())
        });
    let payer = if payer.name.trim().is_empty() {
        None
    } else {
        Some(payer)
    };
    let resolved_order_number = order_number
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            bindings
                .order_number
                .clone()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_default();
    let order_sequence = bindings
        .order_sequence
        .unwrap_or(order_metadata.order_sequence);
    if is_order_cost_estimate && let Some(number) = &quote_number {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))["_quote_number"] =
            json!(number);
    }
    let quote_annex_reference = quote_number.as_ref().map(|number| {
        format!(
            "Anlage 1 zum {order_sequence}. Einzelauftrag: Kostenvoranschlag Nr.: {number} (separates Dokument)"
        )
    });
    let configured_order_components = bindings
        .order_components
        .clone()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let order_components = match (configured_order_components, quote_annex_reference) {
        (Some(configured), Some(reference))
            if !configured.to_ascii_lowercase().contains("anlage 1") =>
        {
            Some(format!("{configured}\n{reference}"))
        }
        (Some(configured), _) => Some(configured),
        (None, reference) => reference,
    };
    let has_flat_fee = order_has_flat_fee(state, order_id).await;
    let context = GeneratedSingleOrderContext {
        has_flat_fee,
        language: language.to_string(),
        auto_name: auto_name.clone(),
        title_override: title_override.clone(),
        patient_pid: patient_pid.clone(),
        party: patient_party.clone(),
        agency,
        order_number: resolved_order_number,
        contract_number: order_metadata.contract_number.clone(),
        order_sequence,
        order_date: bindings.order_date.or(order_metadata.order_date),
        document_date: bindings
            .sign_date
            .or(body.document_date)
            .or_else(|| Some(crate::app_time::date_of(generated_at))),
        contract_date: bindings.contract_date.or(order_metadata.contract_date),
        specialties: bindings
            .specialties
            .clone()
            .or(appointment_scope.specialties),
        examination_purpose: bindings.examination_purpose.clone(),
        treatment_purpose: bindings.treatment_purpose.clone(),
        order_components,
        period_from: bindings.period_from.or(appointment_scope.first_date),
        period_to: bindings.period_to.or(appointment_scope.last_date),
        payer,
        quote_number,
        line_items,
        total_net: if uses_quote_lines {
            quote.as_ref().and_then(|value| value.total_net.clone())
        } else {
            manual_totals.as_ref().map(|totals| totals.0.clone())
        },
        total_vat: if uses_quote_lines {
            quote.as_ref().and_then(|value| value.total_vat.clone())
        } else {
            manual_totals.as_ref().map(|totals| totals.1.clone())
        },
        total_gross: if uses_quote_lines {
            quote.as_ref().and_then(|value| value.total_gross.clone())
        } else {
            manual_totals.as_ref().map(|totals| totals.2.clone())
        },
        party_sign_place: resolve_contract_party_sign_place(
            &contracting,
            bindings
                .party_sign_place
                .as_deref()
                .or(bindings.sign_place.as_deref()),
            patient_party.city.as_deref(),
        ),
        party_sign_date: bindings.party_sign_date.or(bindings.sign_date),
        agency_sign_place,
        agency_sign_date: bindings.agency_sign_date.or(bindings.sign_date),
        generated_at,
        contracting: contracting.clone(),
    };
    let preview = admin_preview_html(
        &context.title_override.clone().unwrap_or_else(|| {
            admin_doc_label(
                &context.language,
                if is_payer_copy {
                    "payer_cost_estimate_title"
                } else if is_order_cost_estimate {
                    "order_cost_estimate_title"
                } else {
                    "single_order_title"
                },
            )
            .to_string()
        }),
        &party_block_lines(&context.party),
    );
    let payment_terms = match order_id {
        Some(order_uuid) if is_payer_copy || is_order_cost_estimate => {
            match crate::order_document_texts::load_kv_payment_terms(&state.db, order_uuid).await {
                Ok(terms) => terms,
                Err(error) => {
                    tracing::error!(%error, %order_uuid, "load cost estimate payment terms");
                    return Err(err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load the order prepayment",
                    ));
                }
            }
        }
        _ => None,
    };
    let frame_emails = context.contracting.frame_emails();
    let quote_terms = quote
        .as_ref()
        .map(|value| value.terms.clone())
        .unwrap_or_default();
    let doc_id = generated_doc_id.clone();
    let pdf_result = spawn_pdf_build("order_document", move || {
        if is_payer_copy {
            build_payer_cost_estimate_pdf_with_terms(
                &context,
                &payer_estimate_catalog,
                &doc_id,
                payment_terms.as_ref(),
            )
        } else if is_order_cost_estimate {
            build_order_cost_estimate_pdf_with_terms(
                &context,
                &doc_id,
                payment_terms.as_ref(),
                &quote_terms,
            )
        } else {
            build_single_order_pdf(&context, &doc_id)
        }
    })
    .await;
    let pdf_bytes = match pdf_result {
        Ok(generated) => {
            record_person_signature_anchors(generated_bindings_snapshot, generated, &frame_emails)
        }
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build order document PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_cost_coverage_declaration_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        body,
        template,
        patient_uuid,
        lead_id,
        order_id,
        language,
        generated_at,
        generated_doc_id,
        auto_name,
        title_override,
        bindings,
        prepared_contracting,
        order_number,
        patient_party,
        ..
    } = ctx;
    let contracting = match if let Some(value) = &prepared_contracting {
        Ok(value.clone())
    } else {
        load_contracting_doc(
            state,
            patient_uuid,
            lead_id,
            order_id,
            None,
            crate::app_time::today(),
        )
        .await
    } {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let quote_fut = async {
        match order_id {
            Some(order_uuid) => load_order_quote_summary(state, order_uuid).await,
            None => Ok(None),
        }
    };
    let (mut agency, order_metadata, invoice_payer, declared_payer, quote, service_catalog) = match tokio::try_join!(
        load_agency_contract_settings(state),
        load_generated_order_metadata(state, order_id),
        load_invoice_payer(state, order_id, patient_uuid, true),
        crate::routes::lead_payer::cost_assumption_payer(&state.db, lead_id, order_id),
        quote_fut,
        load_payer_estimate_catalog(state),
    ) {
        Ok(values) => values,
        Err(resp) => return Err(resp),
    };
    apply_bank_overrides(&mut agency, &bindings);
    let agency_sign_place = bindings
        .agency_sign_place
        .clone()
        .or_else(|| Some(agency.sign_place.clone()));
    let mut payer = merge_payer(payer_block_from_bindings(&bindings), invoice_payer);
    if let Some(declared) = declared_payer {
        if payer.name.trim().is_empty() {
            payer.name = declared.name;
            payer.address_supplement = declared.address_supplement;
            payer.street = declared.street;
            payer.zip = declared.zip;
            payer.city = declared.city;
            payer.country = declared.country;
        }
        payer.birth_date = payer.birth_date.or(declared.date_of_birth);
        payer.email = payer.email.or(declared.email);
        payer.phone = payer.phone.or(declared.phone);
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))
            [crate::routes::lead_payer::PAYER_IDENTITY_BINDING_KEY] =
            json!(declared.identity_version);
    }
    let payer_sign_place = bindings
        .payer_sign_place
        .clone()
        .or_else(|| bindings.sign_place.clone())
        .or_else(|| payer.city.clone());

    let uses_quote_lines = bindings.service_lines.is_empty();
    let line_items = if uses_quote_lines {
        quote
            .as_ref()
            .map(|q| q.line_items.clone())
            .unwrap_or_default()
    } else {
        let mut items = service_lines_to_items(&bindings.service_lines);
        exemption_reasons_or_500(state, &mut items).await?;
        items
    };
    let manual_totals = if uses_quote_lines {
        None
    } else {
        compute_line_item_totals(&line_items)
    };
    let resolved_order_number = order_number
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            bindings
                .order_number
                .clone()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_default();
    let context = GeneratedCostCoverageContext {
        language: language.to_string(),
        auto_name: auto_name.clone(),
        title_override: title_override.clone(),
        patient: patient_party.clone(),
        payer,
        agency,
        order_number: resolved_order_number,
        order_sequence: bindings
            .order_sequence
            .unwrap_or(order_metadata.order_sequence),
        order_date: bindings.order_date.or(order_metadata.order_date),
        document_date: bindings
            .sign_date
            .or(body.document_date)
            .or_else(|| Some(crate::app_time::date_of(generated_at))),
        contract_date: bindings.contract_date.or(order_metadata.contract_date),
        quote_number: quote
            .as_ref()
            .and_then(|value| value.quote_number.clone())
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                bindings
                    .quote_number
                    .clone()
                    .filter(|value| !value.trim().is_empty())
            }),
        line_items,
        service_catalog,
        total_net: if uses_quote_lines {
            quote.as_ref().and_then(|q| q.total_net.clone())
        } else {
            manual_totals.as_ref().map(|t| t.0.clone())
        },
        total_vat: if uses_quote_lines {
            quote.as_ref().and_then(|q| q.total_vat.clone())
        } else {
            manual_totals.as_ref().map(|t| t.1.clone())
        },
        total_gross: if uses_quote_lines {
            quote.as_ref().and_then(|q| q.total_gross.clone())
        } else {
            manual_totals.as_ref().map(|t| t.2.clone())
        },
        payer_sign_place,
        payer_sign_date: bindings.payer_sign_date.or(bindings.sign_date),
        agency_sign_place,
        agency_sign_date: bindings.agency_sign_date.or(bindings.sign_date),
        generated_at,
        contracting: contracting.clone(),
    };
    let preview = admin_preview_html(
        &context.title_override.clone().unwrap_or_else(|| {
            admin_doc_label(&context.language, "cost_coverage_title").to_string()
        }),
        &cost_coverage_summary_lines(&context),
    );
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("cost_coverage_declaration", move || {
        build_cost_coverage_pdf(&context, &doc_id)
    })
    .await
    {
        Ok(generated) => record_signature_anchors(generated_bindings_snapshot, generated),
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build cost coverage PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}

async fn render_cost_estimate_template(
    ctx: GeneratedTemplateRenderContext<'_>,
    generated_bindings_snapshot: &mut Option<Value>,
) -> Result<GeneratedTemplateRenderResult, axum::response::Response> {
    let GeneratedTemplateRenderContext {
        state,
        body,
        template,
        patient_uuid,
        lead_id,
        order_id,
        language,
        generated_at,
        generated_doc_id,
        auto_name,
        title_override,
        bindings,
        prepared_contracting,
        order_number,
        patient_pid,
        patient_party,
        cost_estimate_lines,
        ..
    } = ctx;
    let cost_estimate_agency = match load_agency_contract_settings(state).await {
        Ok(value) => value,
        Err(resp) => return Err(resp),
    };
    let Some(CostEstimateLines {
        line_items,
        total_range,
        work_type_ids,
    }) = cost_estimate_lines
    else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            COST_ESTIMATE_WORK_TYPES_REQUIRED,
        ));
    };
    if !work_type_ids.is_empty() {
        generated_bindings_snapshot.get_or_insert_with(|| json!({}))
            [COST_ESTIMATE_WORK_TYPE_IDS_BINDING_KEY] = json!(work_type_ids);
    }
    let contracting = match &prepared_contracting {
        Some(value) => value.clone(),
        None => load_contracting_doc(
            state,
            patient_uuid,
            lead_id,
            order_id,
            None,
            crate::app_time::today(),
        )
        .await
        .unwrap_or_default(),
    };
    let context = GeneratedCostEstimateContext {
        language: language.to_string(),
        auto_name: auto_name.clone(),
        title_override: title_override.clone(),
        patient: patient_party.clone(),
        patient_pid: patient_pid.clone(),
        order_number: order_number
            .clone()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                bindings
                    .order_number
                    .clone()
                    .filter(|value| !value.trim().is_empty())
            }),
        estimate_date: bindings
            .sign_date
            .or(bindings.order_date)
            .or(body.document_date)
            .or_else(|| Some(crate::app_time::date_of(generated_at))),
        line_items,
        total_range,
        agency: cost_estimate_agency,
        generated_at,
        contracting,
    };
    let preview = admin_preview_html(
        admin_doc_label(&context.language, "cost_estimate_title"),
        &cost_estimate_summary_lines(&context),
    );
    let doc_id = generated_doc_id.clone();
    let pdf_bytes = match spawn_pdf_build("cost_estimate", move || {
        build_cost_estimate_pdf(&context, &doc_id)
    })
    .await
    {
        Ok(bytes) => bytes,
        Err(message) => {
            tracing::error!(template_id = template.id, patient_id = %patient_uuid, "build cost estimate PDF");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, message));
        }
    };
    Ok(GeneratedTemplateRenderResult::simple(preview, pdf_bytes))
}
