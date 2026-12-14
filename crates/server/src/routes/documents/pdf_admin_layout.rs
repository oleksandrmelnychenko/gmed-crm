use super::*;

pub(super) fn default_generated_document_name(
    template: DocumentTemplateDefinition,
    patient_name: &str,
    generated_at: chrono::DateTime<chrono::Utc>,
    language: &str,
) -> String {
    let base = match (template.id, language) {
        ("framework_contract", "uk") => "Рамковий договір",
        ("framework_contract", "en") => "Framework contract",
        ("framework_contract", _) => "Rahmenvertrag",
        ("visa_invitation_letter", "uk") => "Візове запрошення",
        ("visa_invitation_letter", "en") => "Visa invitation letter",
        ("visa_invitation_letter", _) => "Einladungsschreiben (Visum)",
        (
            "patient_sticker_compact" | "patient_sticker_standard" | "patient_sticker_sheet",
            "uk",
        ) => "Пацієнтський стікер",
        (
            "patient_sticker_compact" | "patient_sticker_standard" | "patient_sticker_sheet",
            "en",
        ) => "Patient sticker",
        ("patient_sticker_compact" | "patient_sticker_standard" | "patient_sticker_sheet", _) => {
            "Patientenaufkleber"
        }
        ("medication_summary", "uk") => "Медикаментозний план",
        ("medication_summary", "en") => "Medication summary",
        ("medication_summary", _) => "Medikamentenübersicht",
        ("treatment_plan", "uk") => "Програма медичних обстежень",
        ("treatment_plan", "ru") => "Программа медицинских обследований",
        ("treatment_plan", "en") => "Medical examination programme",
        ("treatment_plan", _) => "Untersuchungsplan",
        ("single_order", "en") => "Single order",
        ("single_order", _) => "Einzelauftrag",
        ("order_cost_estimate", "en") => "Cost estimate for single order",
        ("order_cost_estimate", _) => "Kostenvoranschlag zum Einzelauftrag",
        ("cost_coverage_declaration", "en") => "Cost coverage declaration",
        ("cost_coverage_declaration", _) => "Kostenübernahmeerklärung",
        ("cost_estimate", "uk") => "Попередній розрахунок витрат",
        ("cost_estimate", "en") => "Preliminary cost calculation",
        ("cost_estimate", _) => "Vorläufige Kostenkalkulation",
        ("privacy_information", _) => "Informationsblatt zum Datenschutz",
        ("enhanced_due_diligence", _) => "Durchführung verstärkter Sorgfaltspflichten",
        ("gwg_identification", _) => "Dokumentationsbogen natürliche Personen",
        ("lead_self_disclosure", _) => "Patientenformular – Angaben und Erklärungen",
        ("payer_self_disclosure", _) => "Selbstauskunft der zahlenden Person",
        ("patient_payer_statement", _) => "Erklärung zur Kostenübernahme durch Dritte",
        ("payer_cost_estimate", _) => "Kostenvoranschlag (Ausfertigung Zahler/in)",
        ("appointment_confirmation", "en") => "Appointment confirmation",
        ("appointment_confirmation", _) => "Terminbestätigung",
        ("consent_data_release_child" | "consent_data_release_single", "en") => {
            "Data release consent"
        }
        ("consent_data_release_child" | "consent_data_release_single", _) => {
            "Einverständniserklärung"
        }
        _ => template.default_auto_name,
    };
    format!(
        "{base} · {patient_name} · {}",
        crate::app_time::local(generated_at).format("%d.%m.%Y")
    )
}

pub(super) fn generated_document_public_id(document_id: Uuid) -> String {
    let simple = document_id.simple().to_string();
    let suffix = simple
        .get(..8)
        .unwrap_or(simple.as_str())
        .to_ascii_uppercase();
    format!("DOC-{suffix}")
}

pub(super) fn generated_typed_document_number(
    template_id: &str,
    document_id: Uuid,
    generated_at: chrono::DateTime<chrono::Utc>,
) -> Option<String> {
    let prefix = match template_id {
        "confidentiality_release" => "SE",
        "privacy_consents" | "consent_data_release_child" | "consent_data_release_single" => "EW",
        "privacy_information" => "DS",
        "enhanced_due_diligence" => "AML",
        "gwg_identification" => "GWG",
        "lead_self_disclosure" => "PF",
        GWG_STAFF_TRAINING_TEMPLATE_ID => "GWU",
        _ => return None,
    };
    let simple = document_id.simple().to_string();
    let suffix = simple
        .get(..12)
        .unwrap_or(simple.as_str())
        .to_ascii_uppercase();
    Some(format!(
        "{prefix}-{}-{suffix}",
        crate::app_time::local(generated_at).format("%Y%m%d")
    ))
}

pub(super) fn generated_cost_estimate_document_number(
    generated_at: chrono::DateTime<chrono::Utc>,
    sequence: i64,
) -> String {
    format!(
        "VKS-{}-{sequence:04}",
        crate::app_time::local(generated_at).format("%Y%m%d")
    )
}

pub(super) fn generated_document_number_for_template(
    template_id: &str,
    document_id: Uuid,
    generated_at: chrono::DateTime<chrono::Utc>,
) -> String {
    generated_typed_document_number(template_id, document_id, generated_at)
        .unwrap_or_else(|| generated_document_public_id(document_id))
}

pub(super) fn uses_business_document_number(template_id: &str) -> bool {
    matches!(
        template_id,
        "framework_contract" | "single_order" | "order_cost_estimate" | "payer_cost_estimate"
    )
}

pub(super) fn payer_cost_estimate_number(quote_number: Option<&str>) -> Option<String> {
    let base = legal_document_reference(quote_number, "");
    (!base.is_empty()).then(|| format!("{base}-Z"))
}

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

pub(super) fn fmt_de_date(date: Option<NaiveDate>) -> String {
    date.map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "____________".to_string())
}

pub(super) fn admin_doc_label(language: &str, key: &str) -> &'static str {
    match (language, key) {
        ("uk", "single_order_title") => "Окреме замовлення",
        ("uk", "order_cost_estimate_title") => "Кошторис до окремого замовлення",
        ("uk", "cost_coverage_title") => "Декларація про прийняття витрат",
        ("uk", "cost_estimate_title") => "Орієнтовний кошторис витрат",
        ("uk", "appointment_confirmation_title") => "Підтвердження запису",
        ("uk", "consent_title") => "Згода на передачу даних та звільнення від таємниці",
        ("en", "single_order_title") => "Single order",
        ("en", "order_cost_estimate_title") => "Cost estimate for single order",
        ("en", "cost_coverage_title") => "Cost coverage declaration",
        ("en", "cost_estimate_title") => "Non-binding cost estimate",
        ("en", "appointment_confirmation_title") => "Appointment confirmation",
        ("en", "consent_title") => "Data transfer and confidentiality release",
        (_, "single_order_title") => "Einzelauftrag",
        (_, "order_cost_estimate_title") => "Kostenvoranschlag zum Einzelauftrag",
        (_, "payer_cost_estimate_title") => "Kostenvoranschlag für die zahlende Person",
        (_, "cost_coverage_title") => "Kostenübernahmeerklärung",
        (_, "cost_estimate_title") => cost_estimate_default_title(language),
        (_, "appointment_confirmation_title") => "Terminbestätigung",
        (_, "consent_title") => {
            "Einverständniserklärung zur Datenübermittlung und Schweigepflichtsentbindung"
        }
        _ => "",
    }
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

pub(super) fn party_block_lines(party: &DocPartyBlock) -> Vec<String> {
    let mut lines = vec![party.name_with_title()];
    if let Some(birth) = party.birth_date {
        lines.push(format!("geb. am {}", birth.format("%d.%m.%Y")));
    }
    if let Some(address) = party.address_line() {
        lines.push(address);
    }
    if let Some(email) = party
        .email
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        lines.push(format!("Email: {email}"));
    }
    if let Some(phone) = party
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        lines.push(format!("Tel.: {phone}"));
    }
    lines
}

pub(super) fn agency_block_lines(agency: &AgencyContractSettings) -> Vec<String> {
    let mut lines = agency_identity_profile_lines(agency);
    if let Some(address) = agency.address.as_deref().and_then(agency_address_line) {
        lines.push(address);
    }
    if let Some(email) = agency
        .email
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        lines.push(format!("Email: {email}"));
    }
    if let Some(phone) = agency
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        lines.push(format!("Tel.: {phone}"));
    }
    lines
}

pub(super) fn legal_agency_block_lines(agency: &AgencyContractSettings) -> Vec<String> {
    let mut lines = agency_identity_profile_lines(agency);
    if let Some(address) = agency.address.as_deref().and_then(agency_address_line) {
        lines.push(address);
    }
    if let Some(email) = agency
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        lines.push(format!("Email: {email}"));
    }
    if let Some(phone) = agency
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        lines.push(format!("Tel.: {phone}"));
    }
    lines
}

pub(super) fn agency_address_line(address: &str) -> Option<String> {
    let parts = address
        .lines()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join(" | "))
}

pub(super) fn admin_preview_html(title: &str, lines: &[String]) -> String {
    let body = lines
        .iter()
        .map(|line| format!("<p>{}</p>", escape_html(line)))
        .collect::<String>();
    format!(
        "<section class=\"generated-document\"><h2>{}</h2>{}</section>",
        escape_html(title),
        body
    )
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

pub(super) fn compact_generated_binding_value(value: Value) -> Option<Value> {
    match value {
        Value::Null => None,
        Value::String(value) if value.trim().is_empty() => None,
        Value::Array(values) => {
            let values = values
                .into_iter()
                .filter_map(compact_generated_binding_value)
                .collect::<Vec<_>>();
            (!values.is_empty()).then_some(Value::Array(values))
        }
        Value::Object(values) => {
            let values = values
                .into_iter()
                .filter_map(|(key, value)| {
                    compact_generated_binding_value(value).map(|value| (key, value))
                })
                .collect::<serde_json::Map<_, _>>();
            (!values.is_empty()).then_some(Value::Object(values))
        }
        value => Some(value),
    }
}

pub(super) fn generated_binding_snapshot(bindings: &DocumentBindingOverrides) -> Option<Value> {
    serde_json::to_value(bindings)
        .ok()
        .and_then(compact_generated_binding_value)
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

pub(super) fn generated_manual_text_paragraphs(value: &str) -> Vec<String> {
    value
        .lines()
        .map(str::trim_end)
        .map(ToOwned::to_owned)
        .collect()
}

pub(super) fn manual_generated_text_preview_html(title: &str, text: &str) -> String {
    let body = generated_manual_text_paragraphs(text)
        .into_iter()
        .map(|line| {
            if line.trim().is_empty() {
                "<p>&nbsp;</p>".to_string()
            } else {
                format!("<p>{}</p>", escape_html(line.trim()))
            }
        })
        .collect::<String>();
    format!(
        "<section class=\"generated-document\"><h2>{}</h2>{}</section>",
        escape_html(title),
        body
    )
}

pub(super) const PDF_ARIAL_REGULAR_BYTES: &[u8] =
    include_bytes!("../../../../../docs/comparison/fonts/arial.ttf");
pub(super) const PDF_ARIAL_BOLD_BYTES: &[u8] =
    include_bytes!("../../../../../docs/comparison/fonts/arialbd.ttf");

pub(super) fn parsed_unicode_pdf_font(bytes: &[u8], font_name: &str) -> Option<ParsedFont> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    let cmap = face.tables().cmap?;
    let mut codepoint_to_glyph = BTreeMap::new();
    let mut glyph_widths = BTreeMap::new();

    for subtable in cmap.subtables {
        if !subtable.is_unicode() {
            continue;
        }
        subtable.codepoints(|codepoint| {
            let Some(character) = char::from_u32(codepoint) else {
                return;
            };
            let Some(glyph) = face.glyph_index(character) else {
                return;
            };
            codepoint_to_glyph.entry(codepoint).or_insert(glyph.0);
            glyph_widths.entry(glyph.0).or_insert_with(|| {
                face.glyph_hor_advance(glyph)
                    .unwrap_or(face.units_per_em() / 2)
            });
        });
    }

    Some(ParsedFont::with_glyph_data(
        bytes.to_vec(),
        0,
        Some(font_name.to_string()),
        codepoint_to_glyph,
        glyph_widths,
        face.units_per_em(),
        FontMetrics {
            ascent: face.ascender(),
            descent: face.descender(),
        },
    ))
}

pub(super) fn add_unicode_pdf_fonts(
    document: &mut PdfDocument,
) -> Result<(PdfFontHandle, PdfFontHandle), &'static str> {
    let regular_font = parsed_unicode_pdf_font(PDF_ARIAL_REGULAR_BYTES, "Arial")
        .ok_or("Failed to load PDF regular font")?;
    let bold_font = parsed_unicode_pdf_font(PDF_ARIAL_BOLD_BYTES, "Arial Bold")
        .ok_or("Failed to load PDF bold font")?;
    let regular = PdfFontHandle::External(document.add_font(&regular_font));
    let bold = PdfFontHandle::External(document.add_font(&bold_font));
    Ok((regular, bold))
}

pub(super) fn new_admin_pdf() -> Result<(PdfDocument, PdfFontHandle, PdfFontHandle), &'static str> {
    let mut document = PdfDocument::new("Generated document");
    let (regular, bold) = add_unicode_pdf_fonts(&mut document)?;
    Ok((document, regular, bold))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SignatureAnchor {
    pub(crate) role: String,
    pub(crate) page: usize,
    pub(crate) x_mm: f32,
    pub(crate) y_mm: f32,
    pub(crate) width_mm: f32,
    pub(crate) height_mm: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) email: Option<String>,
}

pub(crate) const SIGNATURE_ANCHORS_BINDING_KEY: &str = "_signature_anchors";

pub(crate) struct GeneratedPdf {
    pub(crate) bytes: Vec<u8>,
    pub(crate) signature_anchors: Vec<SignatureAnchor>,
}

impl AsRef<[u8]> for GeneratedPdf {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

impl std::ops::Deref for GeneratedPdf {
    type Target = Vec<u8>;

    fn deref(&self) -> &Vec<u8> {
        &self.bytes
    }
}

pub(super) fn finalize_generated_pdf(
    document: PdfDocument,
    mut layout: TreatmentPlanPdfLayout,
) -> GeneratedPdf {
    let signature_anchors = std::mem::take(&mut layout.signature_anchors);
    GeneratedPdf {
        bytes: finalize_admin_pdf(document, layout),
        signature_anchors,
    }
}

pub(super) fn record_signature_anchors(
    bindings: &mut Option<Value>,
    generated: GeneratedPdf,
) -> Vec<u8> {
    if !generated.signature_anchors.is_empty() {
        bindings.get_or_insert_with(|| json!({}))[SIGNATURE_ANCHORS_BINDING_KEY] =
            json!(generated.signature_anchors);
    }
    generated.bytes
}

pub(super) fn record_person_signature_anchors(
    bindings: &mut Option<Value>,
    mut generated: GeneratedPdf,
    emails: &[Option<String>],
) -> Vec<u8> {
    for anchor in &mut generated.signature_anchors {
        let person = anchor
            .role
            .strip_prefix("guardian_")
            .and_then(|number| number.parse::<usize>().ok())
            .and_then(|number| emails.get(number.checked_sub(1)?))
            .and_then(|email| email.as_deref())
            .map(|email| email.trim().to_lowercase())
            .filter(|email| !email.is_empty());
        anchor.email = person;
    }
    record_signature_anchors(bindings, generated)
}

pub(super) fn finalize_admin_pdf(
    mut document: PdfDocument,
    layout: TreatmentPlanPdfLayout,
) -> Vec<u8> {
    let pages = layout.finish();
    let mut save_warnings: Vec<PdfWarnMsg> = Vec::new();
    let save_options = pdf_text_save_options();
    document
        .with_pages(pages)
        .save(&save_options, &mut save_warnings)
}

pub(super) fn admin_block(
    layout: &mut TreatmentPlanPdfLayout,
    text: &str,
    before: f32,
    after: f32,
) {
    layout.text_block_justified(
        text,
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        before,
        after,
    );
}

pub(super) fn admin_heading(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    let heading_lines = wrap_text_to_width_precise(text, 13.0, layout.available_width(0.0))
        .len()
        .max(1);
    layout.ensure_space(5.0 + heading_lines as f32 * pdf_line_height_mm(13.0, 1.2) + 18.0);
    layout.text_block(text, 13.0, true, 0.0, TreatmentPlanPdfColor::Body, 3.0, 2.0);
}

pub(super) fn legal_meta_grid(layout: &mut TreatmentPlanPdfLayout, cells: &[(&str, String)]) {
    if cells.is_empty() {
        return;
    }

    const COLUMN_GAP_MM: f32 = 10.0;
    const CARD_PADDING_X_MM: f32 = 5.0;
    const CARD_PADDING_Y_MM: f32 = 4.0;
    const ROW_HEIGHT_MM: f32 = 8.5;

    layout.spacer(4.0);
    let column_width_mm = (PDF_CONTENT_WIDTH_MM - COLUMN_GAP_MM) / 2.0;
    let available_text_width_mm = column_width_mm - CARD_PADDING_X_MM * 2.0;
    let fitted = cells
        .iter()
        .map(|(label, value)| legal_meta_cell(label, value, available_text_width_mm))
        .collect::<Vec<_>>();
    let row_heights = fitted
        .chunks(2)
        .map(|row| {
            row.iter()
                .map(|cell| {
                    ROW_HEIGHT_MM
                        + cell.value_lines.len().saturating_sub(1) as f32
                            * pdf_line_height_mm(cell.value_size_pt, 1.3)
                })
                .fold(ROW_HEIGHT_MM, f32::max)
        })
        .collect::<Vec<_>>();
    let card_height_mm = CARD_PADDING_Y_MM * 2.0 + row_heights.iter().sum::<f32>();
    layout.ensure_space(card_height_mm);

    let card_top_mm = layout.y_mm;
    let card_bottom_mm = card_top_mm - card_height_mm;
    let background = Color::Rgb(Rgb::new(0.98, 0.976, 0.973, None));
    let border = Color::Rgb(Rgb::new(0.91, 0.90, 0.89, None));
    append_pdf_filled_rect(
        &mut layout.page_ops,
        PDF_LEFT_MARGIN_MM,
        card_bottom_mm,
        PDF_CONTENT_WIDTH_MM,
        card_height_mm,
        background,
    );
    for (x, y, width, height) in [
        (
            PDF_LEFT_MARGIN_MM,
            card_top_mm - 0.2,
            PDF_CONTENT_WIDTH_MM,
            0.2,
        ),
        (
            PDF_LEFT_MARGIN_MM,
            card_bottom_mm,
            PDF_CONTENT_WIDTH_MM,
            0.2,
        ),
        (PDF_LEFT_MARGIN_MM, card_bottom_mm, 0.2, card_height_mm),
        (
            PDF_LEFT_MARGIN_MM + PDF_CONTENT_WIDTH_MM - 0.2,
            card_bottom_mm,
            0.2,
            card_height_mm,
        ),
    ] {
        append_pdf_filled_rect(&mut layout.page_ops, x, y, width, height, border.clone());
    }

    let regular_font = layout.regular_font.clone();
    let bold_font = layout.bold_font.clone();
    for (index, cell) in fitted.iter().enumerate() {
        let row = index / 2;
        let column = index % 2;
        let column_left_mm = PDF_LEFT_MARGIN_MM + column as f32 * (column_width_mm + COLUMN_GAP_MM);
        let text_x_mm = column_left_mm + CARD_PADDING_X_MM;
        let column_right_mm = column_left_mm + column_width_mm - CARD_PADDING_X_MM;
        let row_top_mm = card_top_mm - CARD_PADDING_Y_MM - row_heights[..row].iter().sum::<f32>();
        let baseline_y_mm = row_top_mm - 3.2;

        append_pdf_text_line(
            &mut layout.page_ops,
            cell.label,
            text_x_mm,
            baseline_y_mm,
            cell.label_size_pt,
            &regular_font,
            TreatmentPlanPdfColor::Muted,
        );
        let value_line_height_mm = pdf_line_height_mm(cell.value_size_pt, 1.3);
        for (line_index, line) in cell.value_lines.iter().enumerate() {
            let value_width_mm = approx_text_width_mm(line, cell.value_size_pt);
            let value_x_mm = (column_right_mm - value_width_mm).max(text_x_mm);
            append_pdf_text_line(
                &mut layout.page_ops,
                line,
                value_x_mm,
                baseline_y_mm - line_index as f32 * value_line_height_mm,
                cell.value_size_pt,
                &bold_font,
                TreatmentPlanPdfColor::Body,
            );
        }
    }

    layout.y_mm = card_bottom_mm;
    layout.spacer(6.0);
}

pub(super) const LEGAL_META_MIN_VALUE_PT: f32 = 7.0;

pub(super) struct LegalMetaCell<'a> {
    pub(super) label: &'a str,
    pub(super) label_size_pt: f32,
    pub(super) value_size_pt: f32,
    pub(super) value_lines: Vec<String>,
}

pub(super) fn legal_meta_cell<'a>(
    label: &'a str,
    value: &str,
    available_width_mm: f32,
) -> LegalMetaCell<'a> {
    const LABEL_PT: f32 = 7.0;
    const VALUE_PT: f32 = 9.5;
    const GAP_MM: f32 = 2.0;
    let natural_width_mm =
        approx_text_width_mm(label, LABEL_PT) + approx_text_width_mm(value, VALUE_PT);
    let scale = if natural_width_mm + GAP_MM > available_width_mm {
        ((available_width_mm - GAP_MM) / natural_width_mm).max(LEGAL_META_MIN_VALUE_PT / VALUE_PT)
    } else {
        1.0
    };
    let label_size_pt = LABEL_PT * scale;
    let value_size_pt = VALUE_PT * scale;
    let fits = approx_text_width_mm(label, label_size_pt)
        + approx_text_width_mm(value, value_size_pt)
        + GAP_MM
        <= available_width_mm + 0.01;
    let value_lines = if fits {
        vec![value.to_string()]
    } else {
        let value_width_mm =
            (available_width_mm - approx_text_width_mm(label, label_size_pt) - GAP_MM)
                .max(available_width_mm * 0.5);
        let lines = wrap_text_to_width_precise(value, value_size_pt, value_width_mm);
        if lines.is_empty() {
            vec![value.to_string()]
        } else {
            lines
        }
    };
    LegalMetaCell {
        label,
        label_size_pt,
        value_size_pt,
        value_lines,
    }
}

pub(super) fn build_manual_generated_text_pdf(
    auto_name: &str,
    title: &str,
    text: &str,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let footer = auto_name.trim();
    let footer = if footer.is_empty() {
        "Generated document"
    } else {
        footer
    };
    let mut layout = TreatmentPlanPdfLayout::new(footer.to_string(), regular, bold);
    layout.set_document_reference(document_reference);
    layout.text_block_centered(title, 13.0, true, TreatmentPlanPdfColor::Body, 3.0, 2.0);
    for line in generated_manual_text_paragraphs(text) {
        if line.trim().is_empty() {
            layout.spacer(3.0);
        } else {
            admin_block(&mut layout, line.trim(), 0.0, 1.0);
        }
    }
    Ok(finalize_admin_pdf(document, layout))
}

pub(super) fn build_agency_free_text_document_pdf(
    agency: &AgencyContractSettings,
    title: &str,
    text: &str,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    layout.text_block_centered(title, 16.0, true, TreatmentPlanPdfColor::Body, 0.0, 4.0);
    for line in generated_manual_text_paragraphs(text) {
        if line.trim().is_empty() {
            layout.spacer(3.0);
        } else {
            admin_block(&mut layout, line.trim(), 0.0, 1.0);
        }
    }
    Ok(finalize_admin_pdf(document, layout))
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

pub(crate) const AGENCY_TEMPLATE_PAGE_FRAME: crate::docx_render::PageFrame =
    crate::docx_render::PageFrame {
        top_mm: PDF_LEGAL_TOP_MARGIN_MM,
        bottom_mm: PDF_LEGAL_CONTENT_BOTTOM_MM,
        left_mm: PDF_LEFT_MARGIN_MM,
        right_mm: PDF_RIGHT_MARGIN_MM,
    };

pub(super) fn build_agency_letterhead_pdf(
    agency: &AgencyContractSettings,
    document_reference: &str,
    pages: usize,
) -> Result<Vec<u8>, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    for _ in 0..pages.max(1) {
        layout.page_ops.push(Op::SaveGraphicsState);
        layout.page_ops.push(Op::RestoreGraphicsState);
        layout.page_break();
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

pub(super) struct AdminSignatureParty<'a> {
    pub(super) place: Option<&'a str>,
    pub(super) date: Option<NaiveDate>,
    pub(super) name: &'a str,
    pub(super) role: &'a str,
    pub(super) anchor: Option<&'a str>,
}

pub(super) fn admin_signature_grid(
    layout: &mut TreatmentPlanPdfLayout,
    left: AdminSignatureParty<'_>,
    right: AdminSignatureParty<'_>,
) {
    admin_signature_rows(layout, vec![left, right]);
}

pub(super) const ADMIN_SIGNATURE_ROW_HEIGHT_MM: f32 = 37.0;

pub(super) fn admin_block_height_mm(
    layout: &TreatmentPlanPdfLayout,
    text: &str,
    before: f32,
    after: f32,
) -> f32 {
    let lines = wrap_text_to_width_precise(text, 11.0, layout.available_width(0.0)).len();
    before + after + lines as f32 * pdf_line_height_mm(11.0, 1.45)
}

pub(super) fn keep_closing_with_signature_rows(
    layout: &mut TreatmentPlanPdfLayout,
    closing_mm: f32,
    signers: usize,
) {
    let rows = signers.div_ceil(2).max(1);
    layout.ensure_space(closing_mm + ADMIN_SIGNATURE_ROW_HEIGHT_MM * rows as f32 + 12.0);
}

pub(super) fn admin_signature_rows(
    layout: &mut TreatmentPlanPdfLayout,
    parties: Vec<AdminSignatureParty<'_>>,
) {
    const COLUMN_GAP_MM: f32 = 14.0;
    const BLOCK_HEIGHT_MM: f32 = ADMIN_SIGNATURE_ROW_HEIGHT_MM;
    const SIGNATURE_LINE_OFFSET_MM: f32 = 17.0;
    const PLACE_DATE_OFFSET_MM: f32 = 10.5;

    let rows = parties.len().div_ceil(2).max(1);
    let total_height_mm = BLOCK_HEIGHT_MM * rows as f32;
    if layout.page_style == PdfPageStyle::Legal {
        let anchored_top_mm = PDF_LEGAL_CONTENT_BOTTOM_MM + total_height_mm;
        if layout.y_mm < anchored_top_mm + 12.0 {
            layout.page_break();
            layout.y_mm = layout.top_start_y_mm();
        } else {
            layout.y_mm = anchored_top_mm;
        }
    } else {
        layout.ensure_space(total_height_mm);
    }

    let top_y_mm = layout.y_mm;
    let column_width_mm = (PDF_CONTENT_WIDTH_MM - COLUMN_GAP_MM) / 2.0;
    let right_x_mm = PDF_LEFT_MARGIN_MM + column_width_mm + COLUMN_GAP_MM;
    let regular_font = layout.regular_font.clone();
    let bold_font = layout.bold_font.clone();

    for (index, party) in parties.into_iter().enumerate() {
        let x_mm = if index % 2 == 0 {
            PDF_LEFT_MARGIN_MM
        } else {
            right_x_mm
        };
        let row_top_mm = top_y_mm - BLOCK_HEIGHT_MM * (index / 2) as f32;
        let place = party
            .place
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("____________________");
        let place_and_date = truncate_text_to_width(
            &format!("{place}, den {}", fmt_de_date(party.date)),
            8.5,
            column_width_mm,
        );
        let signature_line_y_mm = row_top_mm - SIGNATURE_LINE_OFFSET_MM;
        append_pdf_filled_rect(
            &mut layout.page_ops,
            x_mm,
            signature_line_y_mm,
            column_width_mm,
            0.25,
            treatment_plan_pdf_color(TreatmentPlanPdfColor::Body),
        );
        let anchor_role = party.anchor.unwrap_or(if party.role == "Auftragnehmer" {
            "agency"
        } else {
            "client"
        });
        layout.push_signature_anchor(
            anchor_role,
            x_mm,
            signature_line_y_mm + 0.5,
            column_width_mm.min(60.0),
            SIGNATURE_LINE_OFFSET_MM - 1.5,
        );
        let caption = if party.role == "Auftragnehmer" {
            "Unterschrift, Stempel".to_string()
        } else {
            format!("Unterschrift {}", party.role)
        };
        let (name_size, name_lines) = admin_signature_name_lines(party.name, column_width_mm);
        for (line_index, line) in name_lines.iter().enumerate() {
            append_pdf_text_line(
                &mut layout.page_ops,
                line,
                x_mm,
                signature_line_y_mm - 4.0 - line_index as f32 * pdf_line_height_mm(name_size, 1.15),
                name_size,
                &bold_font,
                TreatmentPlanPdfColor::Body,
            );
        }
        append_pdf_text_line(
            &mut layout.page_ops,
            &place_and_date,
            x_mm,
            signature_line_y_mm - PLACE_DATE_OFFSET_MM,
            8.5,
            &regular_font,
            TreatmentPlanPdfColor::Body,
        );
        append_pdf_text_line(
            &mut layout.page_ops,
            &truncate_text_to_width(&caption, 7.5, column_width_mm),
            x_mm,
            signature_line_y_mm - PLACE_DATE_OFFSET_MM - 4.5,
            7.5,
            &regular_font,
            TreatmentPlanPdfColor::Muted,
        );
    }

    layout.y_mm = top_y_mm - total_height_mm;
}
