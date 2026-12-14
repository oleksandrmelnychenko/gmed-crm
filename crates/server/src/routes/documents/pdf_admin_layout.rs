use super::*;

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::pdf_admin_layout::{
    ADMIN_SIGNATURE_ROW_HEIGHT_MM, AdminSignatureParty, LEGAL_META_MIN_VALUE_PT, LegalMetaCell,
    add_unicode_pdf_fonts, admin_block, admin_block_height_mm, admin_doc_label, admin_heading,
    admin_preview_html, admin_signature_grid, admin_signature_rows, agency_address_line,
    agency_block_lines, build_agency_free_text_document_pdf, build_agency_letterhead_pdf,
    build_manual_generated_text_pdf, compact_generated_binding_value,
    default_generated_document_name, finalize_admin_pdf, finalize_generated_pdf, fmt_de_date,
    generated_binding_snapshot, generated_cost_estimate_document_number,
    generated_document_number_for_template, generated_document_public_id,
    generated_manual_text_paragraphs, generated_typed_document_number,
    keep_closing_with_signature_rows, legal_agency_block_lines, legal_meta_cell, legal_meta_grid,
    manual_generated_text_preview_html, new_admin_pdf, party_block_lines,
    payer_cost_estimate_number, record_person_signature_anchors, record_signature_anchors,
    uses_business_document_number,
};
#[allow(unused_imports)]
pub(crate) use gmed_doc_pdfs::documents::pdf_admin_layout::{
    AGENCY_TEMPLATE_PAGE_FRAME, GeneratedPdf, SIGNATURE_ANCHORS_BINDING_KEY, SignatureAnchor,
};

pub(super) async fn allocate_generated_document_number(
    state: &AppState,
    number_kind: &str,
    replacement: Option<&ReplacementDocumentVersion>,
) -> Result<String, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, number_kind, "allocate generated document number");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to allocate document number",
        )
    };
    if let Some(replaced) = replacement {
        let version_number =
            sqlx::query_scalar::<_, Option<String>>("SELECT document_version_number($1, $2)")
                .bind(replaced.document_id)
                .bind(replaced.version_number + 1)
                .fetch_one(&state.db)
                .await
                .map_err(failed)?;
        if let Some(number) = version_number {
            return Ok(number);
        }
    }
    sqlx::query_scalar::<_, String>("SELECT next_document_number($1)")
        .bind(number_kind)
        .fetch_one(&state.db)
        .await
        .map_err(failed)
}

pub(super) async fn load_agency_contract_settings(
    state: &AppState,
) -> Result<AgencyContractSettings, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT key, value #>> '{}' AS value_text
           FROM system_settings
           WHERE key IN (
               'agency_name', 'agency_care_of', 'agency_address', 'agency_phone', 'agency_email',
               'agency_website',
               'agency_principal_birth_date', 'agency_privacy_email',
               'agency_sign_place', 'agency_data_system_name',
               'agency_data_controller_statement', 'agency_data_processor_notice',
               'agency_bank_holder', 'agency_bank_name', 'agency_bank_swift', 'agency_bank_iban'
           )"#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load agency contract settings");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load agency settings",
        )
    })?;

    let mut values: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for row in rows {
        let key: String = row.try_get("key").unwrap_or_default();
        let value: Option<String> = row.try_get("value_text").unwrap_or_default();
        if let Some(value) = value {
            let trimmed = value.trim().to_string();
            if !trimmed.is_empty() {
                values.insert(key, trimmed);
            }
        }
    }

    let required_value = |key: &'static str| {
        values.get(key).cloned().ok_or_else(|| {
            tracing::error!(
                setting_key = key,
                "required agency document setting is missing"
            );
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Agency document profile is incomplete",
            )
        })
    };
    let name = required_value("agency_name")?;
    let responsible_person = required_value("agency_care_of")?;
    let sign_place = required_value("agency_sign_place")?;
    let data_system_name = required_value("agency_data_system_name")?;
    let data_controller_statement = required_value("agency_data_controller_statement")?;
    Ok(AgencyContractSettings {
        name,
        care_of: Some(responsible_person),
        principal_birth_date: values
            .get("agency_principal_birth_date")
            .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()),
        address: values.get("agency_address").cloned(),
        phone: values.get("agency_phone").cloned(),
        email: values.get("agency_email").cloned(),
        website: values.get("agency_website").cloned(),
        privacy_email: values
            .get("agency_privacy_email")
            .cloned()
            .or_else(|| values.get("agency_email").cloned()),
        sign_place,
        data_system_name,
        data_controller_statement,
        data_processor_notice: values.get("agency_data_processor_notice").cloned(),
        bank_holder: values.get("agency_bank_holder").cloned(),
        bank_name: values.get("agency_bank_name").cloned(),
        bank_swift: values.get("agency_bank_swift").cloned(),
        bank_iban: values.get("agency_bank_iban").cloned(),
    })
}

pub(super) fn normalize_generated_manual_text(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > MAX_GENERATED_MANUAL_TEXT_LEN {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Generated document text is too long",
        ));
    }
    Ok(Some(value.to_string()))
}

pub(super) fn trusted_contact_recipients_binding(contacts: &Value) -> Option<String> {
    let lines = contacts
        .as_array()?
        .iter()
        .filter_map(|contact| {
            let contact = contact.as_object()?;
            let value = |key: &str| {
                contact
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            };
            let name = value("name")?;
            let mut parts = vec![name.to_string()];
            if let Some(birth_date) = value("birth_date") {
                let formatted = NaiveDate::parse_from_str(birth_date, "%Y-%m-%d")
                    .ok()
                    .map(|date| fmt_de_date(Some(date)))
                    .unwrap_or_else(|| birth_date.to_string());
                parts.push(format!("geb. am {formatted}"));
            }
            if let Some(address) = value("address") {
                parts.push(format!("Adresse: {address}"));
            }
            if let Some(email) = value("email") {
                parts.push(format!("E-Mail: {email}"));
            }
            if let Some(phone) = value("phone") {
                parts.push(format!("Tel.: {phone}"));
            }
            let scope_codes: Vec<String> = contact
                .get("scope_codes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            let scope = crate::consent_choices::scope_codes_label(&scope_codes);
            let line = parts.join(", ");
            Some(if scope.is_empty() {
                line
            } else {
                format!("{line}; Umfang der Auskunft: {scope}")
            })
        })
        .collect::<Vec<_>>();

    (!lines.is_empty()).then(|| lines.join("\n"))
}

pub(super) fn build_agency_template_document_pdf(
    agency: &AgencyContractSettings,
    title: &str,
    text: &str,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    use crate::routes::document_template_imports::{
        TemplateLineKind, parse_template_line, template_text_starts_with_heading,
    };
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    if !template_text_starts_with_heading(text) {
        layout.text_block_centered(title, 16.0, true, TreatmentPlanPdfColor::Body, 0.0, 4.0);
    }
    for line in generated_manual_text_paragraphs(text) {
        if line.trim().is_empty() {
            layout.spacer(3.0);
            continue;
        }
        let line = parse_template_line(&line);
        let color = TreatmentPlanPdfColor::Body;
        match line.kind {
            TemplateLineKind::Heading => {
                layout.text_block_centered(line.text, 16.0, true, color, 0.0, 4.0);
            }
            TemplateLineKind::Center => {
                layout.text_block_centered(line.text, 11.0, line.bold, color, 0.0, 1.0);
            }
            TemplateLineKind::Right => {
                layout.text_block_right(line.text, 11.0, line.bold, color, 0.0, 1.0);
            }
            TemplateLineKind::Plain if line.bold => {
                layout.text_block(line.text, 11.0, true, 0.0, color, 0.0, 1.0);
            }
            TemplateLineKind::Plain => admin_block(&mut layout, line.text, 0.0, 1.0),
        }
    }
    Ok(finalize_admin_pdf(document, layout))
}

pub(super) async fn agency_template_pdf(
    agency: &AgencyContractSettings,
    title: &str,
    text: &str,
    docx: Option<&[u8]>,
    document_reference: &str,
) -> Result<Vec<u8>, axum::response::Response> {
    use crate::docx_render::{ConvertError, docx_to_pdf, pdf_page_count, stamp_letterhead};
    let failed = |message: &str| err(StatusCode::INTERNAL_SERVER_ERROR, message);
    if let Some(docx) = docx {
        match docx_to_pdf(docx).await {
            Ok(content) => {
                let agency_owned = agency.clone();
                let reference_owned = document_reference.to_string();
                return spawn_pdf_build("agency_template_letterhead", move || {
                    let pages = pdf_page_count(&content)?;
                    let letterhead =
                        build_agency_letterhead_pdf(&agency_owned, &reference_owned, pages)?;
                    stamp_letterhead(&content, &letterhead)
                })
                .await
                .map_err(failed);
            }
            Err(ConvertError::Unavailable) => {
                tracing::warn!(
                    "LibreOffice is not installed: the Word template is printed as text"
                );
            }
            Err(ConvertError::Failed(message)) => {
                tracing::error!(error = %message, "convert agency Word template");
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "The Word file could not be converted to PDF",
                ));
            }
        }
    }
    let agency_owned = agency.clone();
    let title_owned = title.to_string();
    let text_owned = text.to_string();
    let reference_owned = document_reference.to_string();
    spawn_pdf_build("agency_template_text", move || {
        build_agency_template_document_pdf(
            &agency_owned,
            &title_owned,
            &text_owned,
            &reference_owned,
        )
    })
    .await
    .map_err(failed)
}

pub(crate) async fn agency_template_preview_pdf(
    state: &AppState,
    title: &str,
    text: &str,
    docx: Option<&[u8]>,
) -> Result<Vec<u8>, axum::response::Response> {
    let agency = load_agency_contract_settings(state).await?;
    agency_template_pdf(&agency, title, text, docx, "VORSCHAU").await
}
