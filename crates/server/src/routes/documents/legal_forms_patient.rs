use super::*;

pub(super) fn consent_caption_while_blank(
    layout: &mut TreatmentPlanPdfLayout,
    text: &str,
    filled: bool,
) {
    if !filled {
        consent_caption(layout, text);
    }
}

pub(super) fn consent_caption(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block(
        text,
        9.0,
        false,
        4.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.0,
    );
}

pub(super) fn fitted_consent_blank(
    before: &str,
    after: &str,
    size_pt: f32,
    width_mm: f32,
) -> String {
    const MIN: usize = 8;
    let max_chars = ((width_mm / (pt_to_mm(size_pt) * 0.54)).floor() as usize).max(18);
    let used = before.chars().count() + after.chars().count();
    let mut count = max_chars.saturating_sub(used + 1).clamp(MIN, 80);
    while count > MIN
        && approx_text_width_mm(&format!("{before}{}{after}", "_".repeat(count)), size_pt)
            > width_mm - 1.0
    {
        count -= 1;
    }
    "_".repeat(count)
}

pub(super) fn consent_labelled_value(
    label: &str,
    value: Option<&str>,
    size_pt: f32,
    width_mm: f32,
) -> String {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => format!("{label}{value}"),
        None => format!(
            "{label}{}",
            fitted_consent_blank(label, "", size_pt, width_mm)
        ),
    }
}

pub(super) fn consent_contact_line(
    phone: Option<&str>,
    email: Option<&str>,
    size_pt: f32,
    width_mm: f32,
) -> String {
    const PHONE: &str = "Telefonnummer: ";
    const EMAIL: &str = ".   E-mail: ";
    let phone = phone.map(str::trim).filter(|value| !value.is_empty());
    let email = email.map(str::trim).filter(|value| !value.is_empty());
    match (phone, email) {
        (Some(phone), Some(email)) => format!("{PHONE}{phone}{EMAIL}{email}"),
        (Some(phone), None) => {
            let before = format!("{PHONE}{phone}{EMAIL}");
            let blank = fitted_consent_blank(&before, "", size_pt, width_mm);
            format!("{before}{blank}")
        }
        (None, Some(email)) => {
            let after = format!("{EMAIL}{email}");
            let blank = fitted_consent_blank(PHONE, &after, size_pt, width_mm);
            format!("{PHONE}{blank}{after}")
        }
        (None, None) => {
            let both = fitted_consent_blank(PHONE, EMAIL, size_pt, width_mm)
                .chars()
                .count();
            let half = "_".repeat((both / 2).max(8));
            format!("{PHONE}{half}{EMAIL}{half}")
        }
    }
}

pub(super) fn adult_consent_subject_line(party: &DocPartyBlock) -> String {
    consent_person_line(Some(party.name.as_str()), party.birth_date)
}

pub(super) fn normalized_agency_person(value: &str) -> Option<&str> {
    let mut value = value.trim();
    if value
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("c/o"))
    {
        value = value
            .get(3..)
            .unwrap_or_default()
            .trim_start_matches(|character: char| {
                character.is_whitespace() || matches!(character, '-' | '/' | ':' | '·')
            });
    }
    (!value.is_empty()).then_some(value)
}

pub(super) fn strip_trailing_agency_person<'a>(name: &'a str, responsible_person: &str) -> &'a str {
    let Some(start) = name.len().checked_sub(responsible_person.len()) else {
        return name;
    };
    let Some(suffix) = name.get(start..) else {
        return name;
    };
    if !suffix.eq_ignore_ascii_case(responsible_person) {
        return name;
    }
    name.get(..start)
        .unwrap_or(name)
        .trim_end_matches(|character: char| {
            character.is_whitespace() || matches!(character, '-' | '/' | '·' | ',')
        })
}

pub(super) fn agency_legal_name(agency: &AgencyContractSettings) -> String {
    let configured_name = agency.name.trim();
    let name = configured_agency_responsible_person(agency)
        .map(|responsible_person| strip_trailing_agency_person(configured_name, responsible_person))
        .filter(|value| !value.is_empty())
        .unwrap_or(configured_name);
    name.to_string()
}

pub(super) fn configured_agency_responsible_person(
    agency: &AgencyContractSettings,
) -> Option<&str> {
    agency.care_of.as_deref().and_then(normalized_agency_person)
}

pub(super) fn agency_responsible_person(agency: &AgencyContractSettings) -> &str {
    configured_agency_responsible_person(agency).unwrap_or_default()
}

pub(super) fn agency_identity_profile_lines(agency: &AgencyContractSettings) -> Vec<String> {
    let legal_name = agency_legal_name(agency);
    let mut lines = vec![legal_name.clone()];
    if let Some(responsible_person) = configured_agency_responsible_person(agency)
        && !legal_name
            .to_lowercase()
            .contains(&responsible_person.to_lowercase())
    {
        lines.push(responsible_person.to_string());
    }
    lines
}

pub(super) fn adult_legal_agency_identity(agency: &AgencyContractSettings) -> String {
    agency_identity_profile_lines(agency).join(" ")
}

pub(super) fn agency_document_address(agency: &AgencyContractSettings) -> Option<&str> {
    agency
        .address
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(super) fn agency_document_phone(agency: &AgencyContractSettings) -> Option<&str> {
    agency
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(super) fn agency_document_email(agency: &AgencyContractSettings) -> Option<&str> {
    agency
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(super) fn agency_document_website(agency: &AgencyContractSettings) -> Option<&str> {
    agency
        .website
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(super) fn footer_website_display(value: &str) -> &str {
    value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .unwrap_or(value)
        .trim_end_matches('/')
}

pub(super) fn adult_legal_footer_lines(agency: &AgencyContractSettings) -> Vec<String> {
    let mut lines = vec![adult_legal_agency_identity(agency)];
    if let Some(address) = agency_document_address(agency) {
        lines.push(
            address
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
    let mut contacts = Vec::new();
    if let Some(phone) = agency_document_phone(agency) {
        contacts.push(format!("Tel.: {phone}"));
    }
    if let Some(email) = agency_document_email(agency) {
        contacts.push(format!("E-Mail: {email}"));
    }
    if let Some(website) = agency_document_website(agency) {
        contacts.push(format!("Web: {}", footer_website_display(website)));
    }
    if !contacts.is_empty() {
        lines.push(contacts.join(" · "));
    }
    lines
}

pub(super) fn legal_document_reference(business_number: Option<&str>, fallback: &str) -> String {
    let reference = business_number
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(fallback.trim());
    let Some((base, version)) = reference.rsplit_once("-V") else {
        return reference.to_string();
    };
    if !base.is_empty()
        && !version.is_empty()
        && version.chars().all(|character| character.is_ascii_digit())
    {
        base.to_string()
    } else {
        reference.to_string()
    }
}

pub(super) fn legal_document_pdf_layout(
    document_reference: &str,
    agency: &AgencyContractSettings,
    regular: PdfFontHandle,
    bold: PdfFontHandle,
) -> TreatmentPlanPdfLayout {
    let mut layout =
        TreatmentPlanPdfLayout::new_legal(adult_legal_footer_lines(agency), regular, bold);
    layout.set_document_reference(document_reference);
    layout
}

pub(super) fn adult_legal_document_header(
    layout: &mut TreatmentPlanPdfLayout,
    annex: &str,
    title: &str,
) {
    layout.text_block_centered(annex, 11.0, true, TreatmentPlanPdfColor::Primary, 0.0, 1.0);
    layout.text_block_centered(title, 16.0, true, TreatmentPlanPdfColor::Body, 0.0, 4.0);
}

pub(super) fn adult_legal_identity_block(
    layout: &mut TreatmentPlanPdfLayout,
    party: &DocPartyBlock,
    include_contacts: bool,
) {
    layout.text_block(
        &format!("Ich, {},", adult_consent_subject_line(party)),
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    let width = layout.available_width(0.0);
    layout.text_block(
        &consent_labelled_value("Adresse: ", party.address_line().as_deref(), 11.0, width),
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    if include_contacts {
        layout.text_block(
            &consent_contact_line(party.phone.as_deref(), party.email.as_deref(), 11.0, width),
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            2.0,
        );
    }
}

pub(super) fn adult_legal_signature_line(
    layout: &mut TreatmentPlanPdfLayout,
    party: &DocPartyBlock,
    bindings: &DocumentBindingOverrides,
) {
    let place = bindings
        .party_sign_place
        .as_deref()
        .or(bindings.sign_place.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("____________________");
    let date = bindings
        .party_sign_date
        .or(bindings.sign_date)
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "______________".to_string());
    legal_signature_line(
        layout,
        &format!("Ort, Datum: {place}, {date}"),
        party.name.trim(),
        "client",
    );
}

pub(super) fn adult_legal_betreuer(
    representative: Option<&ContractingDoc>,
) -> Option<&ContractingDoc> {
    representative.filter(|representative| representative.represented())
}

pub(super) fn adult_legal_representation_line(
    layout: &mut TreatmentPlanPdfLayout,
    representative: Option<&ContractingDoc>,
) {
    if let Some(line) =
        adult_legal_betreuer(representative).and_then(ContractingDoc::represented_by_line)
    {
        layout.text_block(
            &format!("{line},"),
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            2.0,
        );
    }
}

pub(super) fn adult_legal_signature_lines(
    layout: &mut TreatmentPlanPdfLayout,
    party: &DocPartyBlock,
    bindings: &DocumentBindingOverrides,
    representative: Option<&ContractingDoc>,
) {
    let Some(representative) = adult_legal_betreuer(representative) else {
        adult_legal_signature_line(layout, party, bindings);
        return;
    };
    let explicit_override = explicit_representative_sign_place(
        bindings
            .party_sign_place
            .as_deref()
            .or(bindings.sign_place.as_deref()),
        party.city.as_deref(),
    );
    let date = bindings
        .party_sign_date
        .or(bindings.sign_date)
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "______________".to_string());
    for (index, person) in representative.representatives.iter().enumerate() {
        let place = explicit_override
            .or_else(|| {
                person
                    .city
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or("____________________");
        legal_signature_line(
            layout,
            &format!("Ort, Datum: {place}, {date}"),
            &format!("{}\nBetreuer/in (ges. Vertreter)", person.name.trim()),
            &format!("guardian_{}", index + 1),
        );
    }
}

pub(super) fn adult_legal_signature_count(representative: Option<&ContractingDoc>) -> usize {
    adult_legal_betreuer(representative)
        .map(|representative| representative.representatives.len())
        .unwrap_or(1)
}

pub(super) const LEGAL_SIGNATURE_FRAME_X_MM: f32 = 147.0;
pub(super) const LEGAL_SIGNATURE_FRAME_WIDTH_MM: f32 = 45.0;
pub(super) const LEGAL_SIGNATURE_FRAME_HEIGHT_MM: f32 = 15.0;

pub(super) const BOLD_WIDTH_FACTOR: f32 = 1.1;

pub(super) fn legal_signature_caption_lines(caption: &str, width_mm: f32) -> (f32, Vec<String>) {
    let caption = caption.split_whitespace().collect::<Vec<_>>().join(" ");
    let fits =
        |text: &str, size: f32| approx_text_width_mm(text, size) * BOLD_WIDTH_FACTOR <= width_mm;
    for size in [9.0, 8.0, 7.0] {
        if fits(&caption, size) {
            return (size, vec![caption]);
        }
    }
    let size = 7.0;
    let mut lines = wrap_text_to_width_precise(&caption, size, width_mm / BOLD_WIDTH_FACTOR);
    if lines.len() > 2 {
        let mut rest = lines[1..].join(" ");
        lines.truncate(1);
        while !rest.is_empty() && !fits(&format!("{rest}..."), size) {
            rest.pop();
        }
        lines.push(format!("{}...", rest.trim_end()));
    }
    (size, lines)
}

pub(super) fn admin_signature_name_lines(name: &str, width_mm: f32) -> (f32, Vec<String>) {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let fits =
        |text: &str, size: f32| approx_text_width_mm(text, size) * BOLD_WIDTH_FACTOR <= width_mm;
    for size in [8.5, 7.5] {
        if fits(&name, size) {
            return (size, vec![name]);
        }
    }
    let size = 6.5;
    let mut lines = wrap_text_to_width_precise(&name, size, width_mm / BOLD_WIDTH_FACTOR);
    if lines.len() > 2 {
        let mut rest = lines[1..].join(" ");
        lines.truncate(1);
        while !rest.is_empty() && !fits(&format!("{rest}..."), size) {
            rest.pop();
        }
        lines.push(format!("{}...", rest.trim_end()));
    }
    (size, lines)
}

pub(super) fn legal_signature_line(
    layout: &mut TreatmentPlanPdfLayout,
    left_text: &str,
    caption: &str,
    role: &str,
) {
    layout.spacer(LEGAL_SIGNATURE_FRAME_HEIGHT_MM);
    layout.ensure_space(14.0);
    let signature_y = layout.y_mm;
    append_pdf_text_line(
        &mut layout.page_ops,
        &truncate_text_to_width(left_text, 10.0, 122.0 - PDF_LEFT_MARGIN_MM - 3.0),
        PDF_LEFT_MARGIN_MM,
        signature_y,
        10.0,
        &layout.regular_font,
        TreatmentPlanPdfColor::Body,
    );
    append_pdf_text_line(
        &mut layout.page_ops,
        "Unterschrift: ____________________",
        122.0,
        signature_y,
        10.0,
        &layout.regular_font,
        TreatmentPlanPdfColor::Body,
    );
    let (name, role_caption) = match caption.split_once('\n') {
        Some((name, role_caption)) => (name, Some(role_caption.trim())),
        None => (caption, None),
    };
    let caption_width = PDF_PAGE_WIDTH_MM - PDF_RIGHT_MARGIN_MM - LEGAL_SIGNATURE_FRAME_X_MM;
    let (caption_size, caption_lines) = legal_signature_caption_lines(name, caption_width);
    let mut caption_y = signature_y - 6.0;
    if let Some(role_caption) = role_caption.filter(|value| !value.is_empty()) {
        append_pdf_text_line(
            &mut layout.page_ops,
            &truncate_text_to_width(role_caption, 7.0, caption_width),
            LEGAL_SIGNATURE_FRAME_X_MM,
            caption_y,
            7.0,
            &layout.regular_font,
            TreatmentPlanPdfColor::Muted,
        );
        caption_y -= pdf_line_height_mm(7.0, 1.2) + 0.6;
    }
    for line in &caption_lines {
        append_pdf_text_line(
            &mut layout.page_ops,
            line,
            LEGAL_SIGNATURE_FRAME_X_MM,
            caption_y,
            caption_size,
            &layout.bold_font,
            TreatmentPlanPdfColor::Body,
        );
        caption_y -= pdf_line_height_mm(caption_size, 1.2);
    }
    layout.push_signature_anchor(
        role,
        LEGAL_SIGNATURE_FRAME_X_MM,
        signature_y - 1.0,
        LEGAL_SIGNATURE_FRAME_WIDTH_MM,
        LEGAL_SIGNATURE_FRAME_HEIGHT_MM,
    );
    layout.y_mm -= 14.0;
}

pub(super) fn gwg_reviewer_signature_line(
    layout: &mut TreatmentPlanPdfLayout,
    review_date: &str,
    reviewer: &str,
) {
    const SIZE: f32 = 10.0;
    let prefix = format!("Datum: {review_date}     Bearbeiter/in:");
    let left_column = 122.0 - PDF_LEFT_MARGIN_MM - 3.0;
    let indent = approx_text_width_mm(&format!("{prefix} "), SIZE);
    let name_lines = gwg_reviewer_name_lines(reviewer, (left_column - indent).max(20.0));
    let line_height = pdf_line_height_mm(SIZE, 1.2);
    let extra = name_lines.len().saturating_sub(1) as f32 * line_height;
    layout.spacer(LEGAL_SIGNATURE_FRAME_HEIGHT_MM);
    layout.ensure_space(14.0 + extra);
    let signature_y = layout.y_mm;
    let first = match name_lines.first() {
        Some(name) => format!("{prefix} {name}"),
        None => prefix,
    };
    append_pdf_text_line(
        &mut layout.page_ops,
        &first,
        PDF_LEFT_MARGIN_MM,
        signature_y,
        SIZE,
        &layout.regular_font,
        TreatmentPlanPdfColor::Body,
    );
    for (index, line) in name_lines.iter().enumerate().skip(1) {
        append_pdf_text_line(
            &mut layout.page_ops,
            line,
            PDF_LEFT_MARGIN_MM + indent,
            signature_y - index as f32 * line_height,
            SIZE,
            &layout.regular_font,
            TreatmentPlanPdfColor::Body,
        );
    }
    append_pdf_text_line(
        &mut layout.page_ops,
        "Unterschrift: ____________________",
        122.0,
        signature_y,
        SIZE,
        &layout.regular_font,
        TreatmentPlanPdfColor::Body,
    );
    layout.push_signature_anchor(
        "agency",
        LEGAL_SIGNATURE_FRAME_X_MM,
        signature_y - 1.0,
        LEGAL_SIGNATURE_FRAME_WIDTH_MM,
        LEGAL_SIGNATURE_FRAME_HEIGHT_MM,
    );
    layout.y_mm -= 14.0 + extra;
}

pub(super) fn gwg_reviewer_name_lines(reviewer: &str, width_mm: f32) -> Vec<String> {
    let lines = wrap_text_to_width_precise(reviewer, 10.0, width_mm);
    if lines.is_empty() {
        vec!["—".to_string()]
    } else {
        lines
    }
}

pub(super) fn agency_data_controller_statement(agency: &AgencyContractSettings) -> &str {
    agency.data_controller_statement.trim()
}

pub(super) fn consent_box(chosen: bool) -> &'static str {
    if chosen { "[x]" } else { "[ ]" }
}

pub(super) fn adult_legal_checkbox(layout: &mut TreatmentPlanPdfLayout, chosen: bool, text: &str) {
    layout.text_block_justified(
        &format!("{}  {text}", consent_box(chosen)),
        10.5,
        false,
        4.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.5,
    );
}

pub(super) fn consent_channels(
    chosen: &crate::consent_choices::ConsentChoices,
) -> Vec<(&'static str, bool)> {
    let mut channels = vec![("E-mail", chosen.channel_email)];
    if chosen.channel_threema {
        channels.push(("Threema-Messenger", true));
    }
    channels.extend([
        ("WhatsApp-Messenger", chosen.channel_whatsapp),
        ("Telegram-Messenger", chosen.channel_telegram),
    ]);
    channels
}

pub(super) fn consent_channel_risk_list(
    chosen: &crate::consent_choices::ConsentChoices,
) -> &'static str {
    if chosen.channel_threema {
        "E-mail, WhatsApp-, Telegram- oder Threema-Messenger"
    } else {
        "E-mail, WhatsApp- oder Telegram-Messenger"
    }
}

pub(super) fn adult_legal_channel(layout: &mut TreatmentPlanPdfLayout, chosen: bool, label: &str) {
    layout.text_block(
        &format!("{}  {label}", consent_box(chosen)),
        10.5,
        false,
        12.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.8,
    );
}

pub(super) fn agency_privacy_email(agency: &AgencyContractSettings) -> Option<&str> {
    agency
        .privacy_email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            agency
                .email
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
}

#[cfg(test)]
pub(super) fn build_adult_confidentiality_release_pdf(
    party: &DocPartyBlock,
    agency: &AgencyContractSettings,
    bindings: &DocumentBindingOverrides,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    build_adult_confidentiality_release_pdf_for(party, agency, bindings, document_reference, None)
}

pub(super) fn build_adult_confidentiality_release_pdf_for(
    party: &DocPartyBlock,
    agency: &AgencyContractSettings,
    bindings: &DocumentBindingOverrides,
    document_reference: &str,
    representative: Option<&ContractingDoc>,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let agency_identity = adult_legal_agency_identity(agency);

    adult_legal_document_header(&mut layout, "Anlage 2", "Schweigepflichtsentbindung");
    adult_legal_identity_block(&mut layout, party, false);
    adult_legal_representation_line(&mut layout, representative);
    fc_body(
        &mut layout,
        "bin mir bewusst, dass ärztliche und medizinische Dokumentation, Arztberichte, Rezepte, Kostenvoranschläge, Rechnungen und Quittungen Informationen im Sinne von § 203 StGB enthalten können, die insbesondere Rückschlüsse auf meine Diagnosen, medizinischen Untersuchungen, medizinischen Zustände sowie geplante, abgeschlossene oder noch andauernde Behandlungen zulassen oder solche Informationen enthalten können.",
    );
    fc_body(
        &mut layout,
        &format!(
            "Daher entbinde ich alle meine behandelnden Ärzte und medizinischen Einrichtungen von ihrer Schweigepflicht gegenüber {agency_identity} und den von der Agentur beauftragten Mitarbeitenden."
        ),
    );

    layout.text_block_justified(
        "Mir ist bekannt, dass ich diese Erklärung über die Entbindung von der Schweigepflicht jederzeit mit Wirkung für die Zukunft widerrufen kann.",
        11.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        1.0,
        1.0,
    );
    adult_legal_signature_lines(&mut layout, party, bindings, representative);

    Ok(finalize_generated_pdf(document, layout))
}

pub(super) fn render_adult_privacy_information(
    layout: &mut TreatmentPlanPdfLayout,
    agency: &AgencyContractSettings,
) {
    let agency_identity = adult_legal_agency_identity(agency);
    let privacy_contact = agency_privacy_email(agency)
        .map(|value| format!("Per E-mail erreichen Sie den Datenschutzkontakt unter {value}."))
        .unwrap_or_else(|| {
            "Den Datenschutzkontakt erreichen Sie über die oben genannten Kontaktdaten der Agentur."
                .to_string()
        });
    let privacy_email = agency_privacy_email(agency);

    adult_legal_document_header(layout, "Anlage 3", "Informationsblatt zum Datenschutz");
    fc_body(
        layout,
        &format!(
            "Im Rahmen der Vermittlung von Gesundheitsdienstleistungen werden personenbezogene Daten sowohl des Auftraggebers als auch durch den vorliegenden Vertrag begünstigter Dritter durch {agency_identity} verarbeitet. Dabei werden die Anforderungen der Datenschutzgesetze (insbesondere DS-GVO und BDSG) umgesetzt. Hierzu werden technische und organisatorische Maßnahmen eingesetzt, um Ihre Daten zu schützen. Dieses Informationsblatt beschreibt die Verarbeitung personenbezogener Daten im Rahmen der allgemeinen geschäftlichen Tätigkeit und in der Vermittlungstätigkeit sowie die Rechte der durch die Verarbeitung betroffenen Personen."
        ),
    );
    fc_subhead(layout, "Name des Verantwortlichen");
    fc_body(layout, agency_data_controller_statement(agency));
    fc_subhead(layout, "Kontaktdaten des Datenschutzbeauftragten");
    fc_body(
        layout,
        "Postalisch können Sie unseren Datenschutzbeauftragten unter der oben genannten Adresse erreichen (Vertraulich, zu Händen des Datenschutzbeauftragten).",
    );
    fc_body(layout, &privacy_contact);
    fc_subhead(
        layout,
        "Kategorien der verarbeiteten personenbezogenen Daten",
    );
    fc_body(
        layout,
        "Personenbezogene Daten im Sinne dieses Schreibens sind alle Informationen, welche sich direkt oder indirekt auf eine Einzelperson beziehen (Art. 4 Nr. 1 DS-GVO).",
    );
    fc_body(
        layout,
        "Im Rahmen unserer allgemeinen Geschäftstätigkeit und bei den Vermittlungsmaßnahmen verarbeiten wir üblicherweise folgende Daten:",
    );
    fc_bullet(
        layout,
        "Persönliche Daten: Name, Kontaktdaten (E-mail, Handynummer, Anschrift, Geburtsdatum)",
    );
    fc_bullet(
        layout,
        "Gesundheitsdaten und behandlungsspezifische Daten: Vorbefunde, Laborbefunde, Bilddaten, ärztliche und medizinische Dokumentation, Rezepte",
    );
    fc_bullet(layout, "Zahlungsdaten: IBAN, BIC");
    fc_subhead(
        layout,
        "Zweckbestimmung und Rechtsgründe der Datenerhebung, -verarbeitung oder -nutzung",
    );
    fc_body(
        layout,
        "Wir verarbeiten personenbezogene Daten einerseits im Rahmen unserer allgemeinen Geschäftstätigkeit, andererseits im Rahmen der Vermittlungs- und Koordinationstätigkeit sowie im Kontakt zu den vermittelten Ärzten, Therapeuten und sonstigen Dritten, die an der vermittelten medizinischen Behandlung und Betreuung beteiligt sind.",
    );
    fc_subhead(
        layout,
        "Erfüllung vertraglicher Pflichten (Art. 6 Abs. 1 S. 1 lit. b DS-GVO)",
    );
    fc_body(
        layout,
        "Wir verarbeiten personenbezogene Daten zur Durchführung oder Anbahnung von Verträgen, deren Vertragspartei der Betroffene ist. Art und Umfang der Verarbeitung ergeben sich in diesem Falle aus dem jeweiligen Vertrag.",
    );
    fc_subhead(
        layout,
        "Wahrung berechtigter Interessen (Art. 6 Abs. 1 S. 1 lit. f DS-GVO)",
    );
    fc_body(
        layout,
        "Wir verarbeiten im Rahmen unseres allgemeinen Geschäftsbetriebes und unserer Vermittlungs- und Koordinationstätigkeit personenbezogene Daten auf Grundlage einer Interessenabwägung, sofern schutzwürdige entgegenstehende Interessen der betroffenen Person nicht überwiegen.",
    );
    fc_body(
        layout,
        "Die zu Grunde liegenden berechtigten Interessen sind dabei insbesondere die Aufrechterhaltung des Geschäftsbetriebes sowie die Erbringung der vertraglich vereinbarten Leistung gegenüber unseren Auftraggebern. Dabei verarbeiten wir die personenbezogenen Daten nur soweit, wie dies für die Erbringung unserer Leistung erforderlich ist.",
    );
    fc_subhead(
        layout,
        "Übersenden interessanter Informationen und Werbung (Art. 6 Abs. 1 S. 1 lit. f DS-GVO)",
    );
    let marketing_contact = privacy_email
        .map(|email| {
            format!(
                "Wir informieren unsere Auftraggeber gerne per E-mail oder Post über interessante Veranstaltungen, Ereignisse oder Neuigkeiten. Sollte dies von Ihnen nicht gewünscht sein, können Sie dieser Verwendung jederzeit widersprechen. Sie können den Widerspruch per E-mail an {email}, per Post oder an Ihren Ansprechpartner senden."
            )
        })
        .unwrap_or_else(|| {
            "Wir informieren unsere Auftraggeber gerne per E-mail oder Post über interessante Veranstaltungen, Ereignisse oder Neuigkeiten. Sollte dies von Ihnen nicht gewünscht sein, können Sie dieser Verwendung jederzeit per Post oder gegenüber Ihrem Ansprechpartner widersprechen."
                .to_string()
        });
    fc_body(layout, &marketing_contact);
    fc_body(
        layout,
        "Selbstverständlich können Sie Ihren Widerspruch zur Zusendung dieser Informationen auch bereits als Anlage an den Rahmenvertrag sowie Einzelauftrag erklären.",
    );
    fc_body(
        layout,
        "Sofern keine der vorgenannten Rechtsgrundlagen vorliegt, holen wir für die Durchführung einer Verarbeitung eine Einwilligung des Betroffenen ein, den wir über die geplante Verarbeitung umfassend informieren.",
    );
    fc_subhead(
        layout,
        "Empfänger oder Kategorien von Empfängern, denen Ihre Daten mitgeteilt werden können",
    );
    fc_subhead(layout, "Technische Dienstleistungen");
    fc_body(
        layout,
        "Für einzelne technische Aufgaben nehmen wir die Unterstützung von Spezialisten in Anspruch. Dabei kann nicht ausgeschlossen werden, dass Daten im Rahmen von Wartungs- und Reparaturarbeiten sowie Dienstleistungen zur Sicherstellung der Richtigkeit, Sicherheit und Verfügbarkeit von Daten auch an Subunternehmer weitergegeben werden. Durch vertragliche Regelungen und sorgfältige Auswahl stellen wir sicher, dass unsere Sicherheitsstandards auch bei den Dienstleistern umgesetzt werden.",
    );
    fc_subhead(layout, "Dauer der Datenspeicherung");
    fc_body(
        layout,
        "Wir speichern personenbezogene Daten so lange, wie wir sie für die Durchführung der jeweiligen Aufgabe benötigen. Soweit die Daten gesetzlichen Aufbewahrungspflichten unterliegen, speichern wir sie für die Dauer der Aufbewahrungsfrist. Darüber hinaus speichern wir personenbezogene Daten, wenn ein weiteres berechtigtes Interesse nach Art. 6 Abs. 1 S. 1 lit. f DS-GVO vorliegt.",
    );
    fc_body(
        layout,
        "Soweit personenbezogene Daten mehreren Aufbewahrungsfristen unterliegen, ist die jeweils längste Frist maßgeblich.",
    );
    fc_subhead(layout, "Betroffenenrechte");
    let rights_contact = privacy_email
        .map(|email| {
            format!(
                "Bei Fragen, Beschwerden und Anregungen zum Datenschutz dürfen Sie sich jederzeit an den Datenschutzbeauftragten unter {email} wenden."
            )
        })
        .unwrap_or_else(|| {
            "Bei Fragen, Beschwerden und Anregungen zum Datenschutz dürfen Sie sich jederzeit über die Kontaktdaten der Agentur an den Datenschutzbeauftragten wenden."
                .to_string()
        });
    fc_body(layout, &rights_contact);
    fc_body(
        layout,
        "Allen Betroffenen stehen von Gesetzes wegen Auskunftsrechte zu, etwa zum Zweck der Verarbeitung, zu Empfängern der Daten und geltenden Speicherfristen. Daneben bestehen Rechte auf Berichtigung unrichtiger Daten, Löschung, Einschränkung der Verarbeitung und Datenübertragbarkeit sowie Widerspruch.",
    );
    fc_body(
        layout,
        "Erteilte Einwilligungen können jederzeit mit Wirkung für die Zukunft widerrufen werden, wobei der Widerruf ebenso einfach zu erklären ist wie die Einwilligung.",
    );
    let complaint_contact = privacy_email
        .map(|email| {
            format!(
                "Bevor Sie von Ihrem Beschwerderecht bei einer Datenschutzaufsichtsbehörde Gebrauch machen, möchten wir Sie bitten, zunächst noch einmal auf uns zuzukommen, beispielsweise über {email} oder durch Anschreiben an Ihren Ansprechpartner."
            )
        })
        .unwrap_or_else(|| {
            "Bevor Sie von Ihrem Beschwerderecht bei einer Datenschutzaufsichtsbehörde Gebrauch machen, möchten wir Sie bitten, zunächst noch einmal über die Kontaktdaten der Agentur auf uns zuzukommen."
                .to_string()
        });
    fc_body(layout, &complaint_contact);
}

pub(super) fn build_adult_privacy_information_pdf(
    agency: &AgencyContractSettings,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    render_adult_privacy_information(&mut layout, agency);
    Ok(finalize_admin_pdf(document, layout))
}

pub(super) const THIRD_PARTY_DISCLOSURE_INTRO: &str = "Wir geben Auskunft über Ihre persönlichen und medizinischen Daten ausschließlich an Sie selbst. Das gilt auch für Personen aus Ihrem Umfeld, die an der Organisation und Behandlung nicht beteiligt sind, zum Beispiel Ehepartner, Partner, Freunde, Kinder oder andere Angehörige. Ohne Ihre ausdrückliche Benennung dürfen wir diesen Personen keine Auskunft geben.";

pub(super) const THIRD_PARTY_DISCLOSURE_INTRO_OWN_REPRESENTED: &str = "Wir geben Auskunft über Ihre persönlichen und medizinischen Daten ausschließlich an Sie selbst und an die Person, die Sie vertritt. Das gilt auch für Personen aus Ihrem Umfeld, die an der Organisation und Behandlung nicht beteiligt sind, zum Beispiel Ehepartner, Partner, Freunde, Kinder oder andere Angehörige. Ohne Ihre ausdrückliche Benennung dürfen wir diesen Personen keine Auskunft geben.";

pub(super) const THIRD_PARTY_DISCLOSURE_INTRO_REPRESENTED: &str = "Wir geben Auskunft über die persönlichen und medizinischen Daten der von Ihnen vertretenen Person ausschließlich an diese Person selbst und an Sie als ihre Vertretung. Das gilt auch für Personen aus dem Umfeld der vertretenen Person, die an der Organisation und Behandlung nicht beteiligt sind, zum Beispiel Ehepartner, Partner, Freunde, Kinder oder andere Angehörige. Ohne ausdrückliche Benennung dürfen wir diesen Personen keine Auskunft geben.";

pub(super) const THIRD_PARTY_DISCLOSURE_INTRO_PARENTS: &str = "Wir geben Auskunft über die persönlichen und medizinischen Daten Ihres Kindes ausschließlich an Sie als Eltern. Das gilt auch für Personen aus Ihrem Umfeld, die an der Organisation und Behandlung nicht beteiligt sind, zum Beispiel Partner, Freunde, Geschwister oder andere Angehörige. Ohne Ihre ausdrückliche Benennung dürfen wir diesen Personen keine Auskunft geben.";

pub(super) const THIRD_PARTY_DISCLOSURE_INTRO_SOLE_PARENT: &str = "Wir geben Auskunft über die persönlichen und medizinischen Daten Ihres Kindes ausschließlich an Sie als allein sorgeberechtigten Elternteil. Das gilt auch für Personen aus Ihrem Umfeld, die an der Organisation und Behandlung nicht beteiligt sind, zum Beispiel Partner, Freunde, Geschwister oder andere Angehörige. Ohne Ihre ausdrückliche Benennung dürfen wir diesen Personen keine Auskunft geben.";

pub(super) const THIRD_PARTY_DISCLOSURE_INTRO_VORMUND: &str = "Wir geben Auskunft über die persönlichen und medizinischen Daten des Kindes ausschließlich an Sie als Vormund. Das gilt auch für Personen aus Ihrem Umfeld, die an der Organisation und Behandlung nicht beteiligt sind, zum Beispiel Partner, Freunde, Geschwister oder andere Angehörige. Ohne Ihre ausdrückliche Benennung dürfen wir diesen Personen keine Auskunft geben.";

pub(super) fn third_party_disclosure_wording(
    access_kind: &str,
    minor: bool,
    custody: Option<&str>,
    has_representative: bool,
) -> (&'static str, &'static str) {
    if minor {
        return match custody {
            Some(crate::routes::lead_representatives::CUSTODY_GUARDIAN) => (
                THIRD_PARTY_DISCLOSURE_INTRO_VORMUND,
                "Nein, nur ich als Vormund.",
            ),
            Some(crate::routes::lead_representatives::CUSTODY_SOLE_PARENT) => (
                THIRD_PARTY_DISCLOSURE_INTRO_SOLE_PARENT,
                "Nein, nur ich als allein sorgeberechtigter Elternteil.",
            ),
            _ => (
                THIRD_PARTY_DISCLOSURE_INTRO_PARENTS,
                "Nein, nur wir als Eltern.",
            ),
        };
    }
    if access_kind == "guardian" {
        (
            THIRD_PARTY_DISCLOSURE_INTRO_REPRESENTED,
            "Nein, nur die vertretene Person selbst und ich als ihre Vertretung.",
        )
    } else if has_representative {
        (
            THIRD_PARTY_DISCLOSURE_INTRO_OWN_REPRESENTED,
            "Nein, nur ich selbst und meine Vertretung.",
        )
    } else {
        (THIRD_PARTY_DISCLOSURE_INTRO, "Nein, nur ich selbst.")
    }
}

pub(super) fn append_third_party_disclosure_pdf(
    layout: &mut TreatmentPlanPdfLayout,
    section: &mut PayerSectionCounter,
    choice: Option<&crate::consent_choices::OwnConsentChoice>,
    minor: bool,
    custody: Option<&str>,
    has_representative: bool,
) {
    let default_no;
    let disclosure = match choice.and_then(|choice| choice.disclosure.as_ref()) {
        Some(disclosure) => disclosure,
        None if choice.is_some_and(|choice| choice.choices.named_recipients) => return,
        None => {
            default_no = crate::consent_choices::DisclosureDecision::default_no(
                choice
                    .and_then(|choice| choice.access_kind.as_deref())
                    .unwrap_or(if minor { "guardian" } else { "self" }),
            );
            &default_no
        }
    };
    let recipients = choice
        .filter(|_| disclosure.allow_disclosure)
        .map(crate::consent_choices::OwnConsentChoice::recipient_lines)
        .unwrap_or_default();
    let (intro, no) =
        third_party_disclosure_wording(&disclosure.access_kind, minor, custody, has_representative);
    let guardian_intro = "Die folgenden Angaben und die Einwilligung erklärt die vertretende Person für die oben bezeichnete Person.";
    let question = "Soll eine weitere Person Auskunft erhalten dürfen?";
    let yes = "Ja, folgende Person(en) dürfen Auskunft erhalten:";
    let checkbox_height = |text: &str| {
        wrap_text_to_width_precise(&format!("[x]  {text}"), 10.5, layout.available_width(4.0)).len()
            as f32
            * pdf_line_height_mm(10.5, 1.45)
            + 1.5
    };
    let opening_height = 5.0
        + pdf_line_height_mm(12.0, 1.45)
        + admin_block_height_mm(layout, intro, 0.0, 2.0)
        + if disclosure.access_kind == "guardian" {
            admin_block_height_mm(layout, guardian_intro, 0.0, 2.0)
        } else {
            0.0
        };
    let answers_height = admin_block_height_mm(layout, question, 0.0, 2.0)
        + checkbox_height(no)
        + checkbox_height(yes)
        + recipients
            .first()
            .map(|line| admin_block_height_mm(layout, line, 0.0, 2.0))
            .unwrap_or(0.0);
    layout.ensure_space(opening_height);
    section.heading(layout, "Auskunft an Dritte");
    if disclosure.access_kind == "guardian" {
        fc_body(layout, guardian_intro);
    }
    fc_body(layout, intro);
    layout.ensure_space(answers_height);
    fc_body(layout, question);
    adult_legal_checkbox(layout, !disclosure.allow_disclosure, no);
    adult_legal_checkbox(layout, disclosure.allow_disclosure, yes);
    if disclosure.allow_disclosure {
        for line in recipients {
            fc_body(layout, &line);
        }
        fc_body(
            layout,
            "Einwilligung (nur auszufüllen, wenn Sie oben „Ja“ gewählt haben)",
        );
        adult_legal_checkbox(
            layout,
            disclosure.consent_given,
            &crate::consent_choices::disclosure_consent_text_for(
                "de",
                &disclosure.company_name,
                crate::consent_choices::DisclosureSubject::for_custody(
                    &disclosure.access_kind,
                    minor,
                    custody,
                ),
            ),
        );
    }
    fc_body(
        layout,
        "Hinweis: Nur die hier genannten Personen dürfen Auskunft erhalten. Änderungen oder den Widerruf teilen Sie uns bitte einfach kurz mit.",
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RecipientsConsentWording {
    Adult,
    SoleParent,
    Guardian,
    BothParents,
}

impl RecipientsConsentWording {
    pub(super) fn subject(self, access_kind: &str) -> crate::consent_choices::DisclosureSubject {
        use crate::consent_choices::DisclosureSubject;
        match self {
            Self::Adult => DisclosureSubject::of(access_kind, false),
            Self::SoleParent => DisclosureSubject::Child,
            Self::Guardian => DisclosureSubject::ChildUnderGuardianship,
            Self::BothParents => DisclosureSubject::ChildOfBothParents,
        }
    }
}

pub(super) fn append_named_recipients_consent_pdf(
    layout: &mut TreatmentPlanPdfLayout,
    choice: Option<&crate::consent_choices::OwnConsentChoice>,
    wording: RecipientsConsentWording,
) {
    let Some(choice) = choice else {
        return;
    };
    let Some(disclosure) = choice
        .disclosure
        .as_ref()
        .filter(|disclosure| disclosure.allow_disclosure && disclosure.consent_given)
    else {
        return;
    };
    if choice.recipient_lines().is_empty() {
        return;
    }
    if disclosure.access_kind == "guardian" && wording != RecipientsConsentWording::BothParents {
        layout.text_block(
            "Die folgende Einwilligung erklärt die vertretende Person für die oben bezeichnete Person.",
            10.5,
            false,
            12.0,
            TreatmentPlanPdfColor::Body,
            0.5,
            0.8,
        );
    }
    let consent = crate::consent_choices::disclosure_consent_text_for(
        "de",
        &disclosure.company_name,
        wording.subject(&disclosure.access_kind),
    )
    .replace("den oben genannten Personen", "den genannten Personen");
    layout.text_block(
        &consent,
        10.5,
        false,
        12.0,
        TreatmentPlanPdfColor::Body,
        0.5,
        1.5,
    );
}

#[cfg(test)]
pub(super) fn build_adult_privacy_consents_pdf(
    party: &DocPartyBlock,
    agency: &AgencyContractSettings,
    bindings: &DocumentBindingOverrides,
    document_reference: &str,
    own_choice: Option<&crate::consent_choices::OwnConsentChoice>,
) -> Result<GeneratedPdf, &'static str> {
    build_adult_privacy_consents_pdf_for(
        party,
        agency,
        bindings,
        document_reference,
        own_choice,
        None,
    )
}

pub(super) fn build_adult_privacy_consents_pdf_for(
    party: &DocPartyBlock,
    agency: &AgencyContractSettings,
    bindings: &DocumentBindingOverrides,
    document_reference: &str,
    own_choice: Option<&crate::consent_choices::OwnConsentChoice>,
    representative: Option<&ContractingDoc>,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let agency_identity = adult_legal_agency_identity(agency);
    let data_system_name = agency.data_system_name.trim();
    let chosen = own_choice.map(|choice| choice.choices).unwrap_or_default();

    adult_legal_document_header(
        &mut layout,
        "Anlage 1",
        "Einverständniserklärung zur Datenübermittlung",
    );
    adult_legal_identity_block(&mut layout, party, true);
    adult_legal_representation_line(&mut layout, representative);
    fc_body(
        &mut layout,
        if own_choice.is_some() {
            "bin damit einverstanden:"
        } else {
            "bin damit einverstanden (bitte ankreuzen):"
        },
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.agency_processing,
        &format!(
            "dass {agency_identity} und von der verantwortlichen Person beauftragte Mitarbeitende meine personenbezogenen und medizinischen Daten, Personalausweis- und Reisepasskopien, Vorbefunde, Laborbefunde, Bilddaten, ärztliche und medizinische Dokumentation, Rezepte, Kostenvoranschläge, Rechnungen, Quittungen, Behandlungs- und Leistungsverträge sowie Arzt- und Krankenhausberichte einholen, bearbeiten, speichern und erforderlichenfalls an behandelnde Ärzte, Krankenhäuser, Labore, andere medizinische Einrichtungen, Dolmetscher, Übersetzer, Gutachter oder Kostenträger übermitteln;"
        ),
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.doctors_to_agency,
        &format!(
            "dass alle meine behandelnden Ärzte und medizinischen Einrichtungen meine Behandlungsunterlagen und medizinischen Informationen an {agency_identity} übermitteln dürfen;"
        ),
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.data_system,
        &format!(
            "dass meine erforderlichen personenbezogenen und medizinischen Unterlagen im {data_system_name} gespeichert und verarbeitet werden;"
        ),
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.named_recipients,
        "dass meine personenbezogenen und medizinischen Daten an folgende Personen oder Institutionen übermittelt werden:",
    );
    let named = own_choice
        .map(|choice| choice.recipient_lines())
        .unwrap_or_else(|| {
            bindings
                .extra_release_recipients
                .as_deref()
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect()
        });
    for line in named
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        layout.text_block(
            line,
            10.5,
            false,
            12.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            0.8,
        );
    }
    append_named_recipients_consent_pdf(&mut layout, own_choice, RecipientsConsentWording::Adult);
    adult_legal_checkbox(
        &mut layout,
        chosen.any_channel(),
        "dass meine personenbezogenen und medizinischen Daten sowie erforderliche Unterlagen über folgende Kommunikationsmedien eingeholt und/oder übermittelt werden:",
    );
    for (channel, picked) in consent_channels(&chosen) {
        adult_legal_channel(&mut layout, picked, channel);
    }
    fc_body(
        &mut layout,
        &format!(
            "Ich bin mir der möglichen Risiken bei der Übermittlung sensibler Daten per {} bewusst.",
            consent_channel_risk_list(&chosen)
        ),
    );
    if let Some(processor_notice) = agency
        .data_processor_notice
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        fc_body(&mut layout, "Mir ist bekannt:");
        fc_body(&mut layout, processor_notice);
    }
    layout.text_block_justified(
        "Die Einwilligung in die Verarbeitung meiner Daten ist freiwillig und kann jederzeit ohne Angabe von Gründen schriftlich mit Wirkung für die Zukunft widerrufen werden. Der Widerruf berührt die Rechtmäßigkeit der bisherigen Verarbeitung nicht.",
        11.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        2.0,
    );
    fc_body(
        &mut layout,
        "Die Verarbeitung von personenbezogenen und Gesundheitsdaten bleibt bis zum Zeitpunkt des Widerrufs oder solange gesetzliche Aufbewahrungsfristen bestehen rechtmäßig.",
    );
    let closing = "Die Aufklärung gemäß EU-Datenschutz-Grundverordnung (DS-GVO) ist erfolgt. Ich wurde darüber aufgeklärt, dass ich ein Recht auf Auskunft, Berichtigung, Löschung oder Einschränkung der Verarbeitung meiner personenbezogenen Daten habe und diese Rechte jederzeit geltend machen kann.";
    let closing_height = admin_block_height_mm(&layout, closing, 0.0, 2.0);
    keep_closing_with_signature_rows(
        &mut layout,
        closing_height,
        adult_legal_signature_count(representative),
    );
    fc_body(&mut layout, closing);
    adult_legal_signature_lines(&mut layout, party, bindings, representative);

    Ok(finalize_generated_pdf(document, layout))
}

pub(super) fn build_consent_pdf(
    context: &GeneratedConsentContext,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout =
        legal_document_pdf_layout(&context.document_reference, &context.agency, regular, bold);
    let agency_person = fc_agency_person(&context.agency);
    let agency_identity = agency_legal_identity(&context.agency);
    let data_system_name = context.agency.data_system_name.trim();

    let filled = |value: Option<&str>| value.is_some_and(|value| !value.trim().is_empty());
    let we = if context.sole_guardian { "Ich" } else { "Wir" };
    let we_lower = if context.sole_guardian { "ich" } else { "wir" };
    let verb = if context.sole_guardian { "bin" } else { "sind" };
    let release_verb = if context.sole_guardian {
        "entbinde"
    } else {
        "entbinden"
    };
    let our = if context.court_guardian {
        "dem von mir vertretenen"
    } else if context.sole_guardian {
        "meinem"
    } else {
        "unserem"
    };
    let our_gen = if context.court_guardian {
        "des von mir vertretenen"
    } else if context.sole_guardian {
        "meines"
    } else {
        "unseres"
    };
    let us_dat = if context.sole_guardian { "Mir" } else { "Uns" };

    layout.text_block_centered(
        "Einverständniserklärung zur Datenübermittlung und Schweigepflichtsentbindung",
        15.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        2.0,
    );
    admin_block(&mut layout, "Gültig bis: bis auf Widerruf", 0.0, 2.5);

    if context.sole_guardian {
        admin_block(
            &mut layout,
            if context.court_guardian {
                "Ich (Vormund/in):"
            } else {
                "Ich (alleinige/r Personensorgeberechtigte/r):"
            },
            0.0,
            0.5,
        );
        admin_block(
            &mut layout,
            &consent_person_line(
                context.guardian_name.as_deref(),
                context.guardian_birth_date,
            ),
            0.0,
            0.5,
        );
        consent_caption_while_blank(
            &mut layout,
            "(Vorname, Name)                        (TT.MM.JJJJ)",
            filled(context.guardian_name.as_deref()) && context.guardian_birth_date.is_some(),
        );
        let width = layout.available_width(0.0);
        admin_block(
            &mut layout,
            &consent_labelled_value(
                "Adresse: ",
                context.guardian_address.as_deref(),
                11.0,
                width,
            ),
            0.0,
            0.5,
        );
        consent_caption_while_blank(
            &mut layout,
            "(Straße und Hausnummer, Adressenzusatz, Ort, PLZ, Land)",
            filled(context.guardian_address.as_deref()),
        );
        admin_block(&mut layout, "– nachfolgend „Ich“ –", 0.5, 1.5);
    } else {
        admin_block(&mut layout, "Wir (Erziehungsberechtigte):", 0.0, 0.5);
        admin_block(
            &mut layout,
            &consent_person_line(
                context.guardian_name.as_deref(),
                context.guardian_birth_date,
            ),
            0.0,
            0.5,
        );
        admin_block(&mut layout, "und", 0.0, 0.5);
        admin_block(
            &mut layout,
            &consent_person_line(
                context.guardian2_name.as_deref(),
                context.guardian2_birth_date,
            ),
            0.0,
            0.5,
        );
        admin_block(&mut layout, "nachfolgend „Wir“,", 0.5, 1.5);
    }

    admin_block(
        &mut layout,
        &format!(
            "von {our} Kind: {}",
            consent_person_line(context.child_name.as_deref(), context.child_birth_date)
        ),
        0.0,
        0.5,
    );
    consent_caption_while_blank(
        &mut layout,
        "(Vorname, Name)                        (TT.MM.JJJJ)",
        filled(context.child_name.as_deref()) && context.child_birth_date.is_some(),
    );
    let width = layout.available_width(0.0);
    admin_block(
        &mut layout,
        &consent_labelled_value(
            if context.sole_guardian {
                "Adresse: "
            } else {
                "Adresse(n): "
            },
            context.child_address.as_deref(),
            11.0,
            width,
        ),
        0.0,
        0.5,
    );
    if context.sole_guardian {
        consent_caption_while_blank(
            &mut layout,
            "(Straße und Hausnummer, Adressenzusatz, Ort, PLZ, Land)",
            filled(context.child_address.as_deref()),
        );
    }
    layout.spacer(1.5);

    let own_choice = context.own_choice.as_ref();
    let chosen = own_choice.map(|choice| choice.choices).unwrap_or_default();
    admin_block(
        &mut layout,
        &if own_choice.is_some() {
            format!("{verb} damit einverstanden:")
        } else {
            format!("{verb} damit einverstanden (bitte ankreuzen):")
        },
        0.0,
        1.0,
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.agency_processing,
        &format!(
            "dass {agency_identity} und von der verantwortlichen Person beauftragte Mitarbeitende personenbezogene und medizinische Daten von {our} Kind, Personalausweiskopien, Reisepasskopien, Vorbefunde, Laborbefunde, Bilddaten, ärztliche und medizinische Dokumentation, Kostenvoranschläge, Rechnungen, Quittungen, Behandlungsverträge, Leistungsverträge, Arzt- und Krankenhausberichte über eine abgeschlossene oder noch andauernde Behandlung von {our} Kind einholen, bearbeiten, speichern und/oder übermitteln, insbesondere an behandelnde Ärzte, Krankenhäuser, Labore oder andere medizinische Einrichtungen, Dolmetscher, Übersetzer oder Gutachter;"
        ),
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.doctors_to_agency,
        &format!(
            "dass alle behandelnden Ärzte und medizinischen Einrichtungen {our_gen} Kindes dessen Behandlungsunterlagen und medizinische Informationen an {agency_identity} übermitteln dürfen;"
        ),
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.data_system,
        &format!(
            "dass notwendige Personalausweiskopien, Reisepasskopien, Vorbefunde, Laborbefunde, Bilddaten, ärztliche und medizinische Dokumentation, Rechnungen und Quittungen, Arzt- und Krankenhausberichte sowie weitere personenbezogene und Gesundheitsdaten von {our} Kind im {data_system_name} gespeichert und verarbeitet werden;"
        ),
    );
    adult_legal_checkbox(
        &mut layout,
        chosen.named_recipients,
        &format!(
            "dass personenbezogene und medizinische Daten von {our} Kind an folgende Personen und/oder Institutionen/Einrichtungen übermittelt werden; insoweit {release_verb} {we_lower} {agency_person} auch von der Schweigepflicht:"
        ),
    );
    let named = own_choice
        .map(|choice| choice.recipient_lines())
        .unwrap_or_else(|| {
            context
                .extra_release_recipients
                .as_deref()
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        });
    let lines: Vec<&str> = named
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    match lines.is_empty() {
        false => {
            for line in lines {
                layout.text_block(
                    line,
                    10.5,
                    false,
                    12.0,
                    TreatmentPlanPdfColor::Body,
                    0.0,
                    0.8,
                );
            }
            append_named_recipients_consent_pdf(
                &mut layout,
                own_choice,
                if !context.sole_guardian {
                    RecipientsConsentWording::BothParents
                } else if context.court_guardian {
                    RecipientsConsentWording::Guardian
                } else {
                    RecipientsConsentWording::SoleParent
                },
            );
        }
        true => {
            layout.text_block(
                &fitted_consent_blank("", "", 10.5, layout.available_width(12.0)),
                10.5,
                false,
                12.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                0.5,
            );
            consent_caption(
                &mut layout,
                "(Vollständige Name der Institution / Name, Vorname und Geburtsdatum der Person; Adresse)",
            );
        }
    }
    adult_legal_checkbox(
        &mut layout,
        chosen.any_channel(),
        &format!(
            "dass personenbezogene und medizinische Daten von {our} Kind sowie erforderliche Unterlagen über folgende Kommunikationsmedien eingeholt und/oder übermittelt werden:"
        ),
    );
    for (channel, picked) in consent_channels(&chosen) {
        adult_legal_channel(&mut layout, picked, channel);
    }
    admin_block(
        &mut layout,
        &format!(
            "{we} {verb} {us_refl} der möglichen Risiken bei der Übermittlung sensibler Daten per {channels} bewusst.",
            us_refl = if context.sole_guardian { "mir" } else { "uns" },
            channels = consent_channel_risk_list(&chosen),
        ),
        0.0,
        1.5,
    );
    if let Some(processor_notice) = context
        .agency
        .data_processor_notice
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        admin_block(
            &mut layout,
            &format!("{us_dat} ist bekannt: {processor_notice}"),
            0.0,
            1.5,
        );
    }

    admin_block(
        &mut layout,
        &format!(
            "{we} {release_verb} alle nach § 203 StGB schweigepflichtigen Personen (insbesondere Ärzte, Angehörige anderer Heilberufe) sowie andere Personen, die im Rahmen der Verarbeitung von Daten {our_gen} Kindes tätig sind (Mitarbeitende von {agency_person}, Dolmetscher, Übersetzer, Gutachter, Kostenträger sowie Angehörige von Krankenhäusern, Privatpraxen und anderen medizinischen Einrichtungen), von ihrer Schweigepflicht gegenüber {agency_person}.",
            we = we,
            release_verb = release_verb,
            our_gen = our_gen,
            agency_person = agency_person
        ),
        0.0,
        1.5,
    );
    admin_block(
        &mut layout,
        &format!(
            "Ebenso {release_verb} {we_lower} {agency_person} und beauftragte Mitarbeitende von der Schweigepflicht nach § 203 StGB gegenüber allen Ärzten, Angehörigen anderer Heilberufe, Dolmetschern, Übersetzern, Gutachtern sowie Angehörigen von Krankenhäusern, Privatpraxen und anderen medizinischen Einrichtungen.",
            release_verb = release_verb,
            we_lower = we_lower,
            agency_person = agency_person
        ),
        0.0,
        1.5,
    );

    admin_block(
        &mut layout,
        "Die Einwilligung ist freiwillig und kann jederzeit ohne Angabe von Gründen schriftlich widerrufen werden, was keine Auswirkungen auf die Rechtmäßigkeit der bisherigen Verarbeitung hat. Die Verarbeitung von personenbezogenen und Gesundheitsdaten bleibt bis zum Zeitpunkt des Widerrufs oder solange gesetzliche Aufbewahrungsfristen bestehen rechtmäßig.",
        0.0,
        1.5,
    );

    admin_block(
        &mut layout,
        &format!(
            "Die Aufklärung gemäß EU-Datenschutz-Grundverordnung (DSGVO) ist erfolgt. {we} {wurden} darüber aufgeklärt, dass {we_lower} gemäß der DSGVO ein Recht auf Auskunft, Berichtigung, Löschung oder Einschränkung der Verarbeitung von personenbezogenen Daten {our_gen} Kindes {haben}. Diese Rechte {koennen} {we_lower}{einzeln} ebenfalls jederzeit geltend machen.",
            we = we,
            wurden = if context.sole_guardian {
                "wurde"
            } else {
                "wurden"
            },
            we_lower = we_lower,
            our_gen = our_gen,
            haben = if context.sole_guardian {
                "habe"
            } else {
                "haben"
            },
            koennen = if context.sole_guardian {
                "kann"
            } else {
                "können"
            },
            einzeln = if context.sole_guardian {
                ""
            } else {
                " (zusammen oder jeder einzeln)"
            }
        ),
        0.0,
        1.5,
    );

    let e_signature_clause = format!(
        "{we} {verb} damit einverstanden, dass diese Einverständniserklärung und Schweigepflichtsentbindung auch durch eine elektronische Unterschrift erteilt werden kann, die die gleiche rechtliche Gültigkeit wie eine handschriftliche Unterschrift hat. Die elektronische Unterschrift erfolgt unter der Voraussetzung, dass sie den geltenden rechtlichen Anforderungen entspricht.",
        we = we,
        verb = verb
    );
    let signature_lines = if context.sole_guardian { 1.0 } else { 2.0 };
    layout.ensure_space(
        admin_block_height_mm(&layout, &e_signature_clause, 0.0, 4.0)
            + signature_lines * (LEGAL_SIGNATURE_FRAME_HEIGHT_MM + 14.0),
    );
    admin_block(&mut layout, &e_signature_clause, 0.0, 4.0);

    let signer = |name: Option<&str>, role: &str| match name.map(str::trim) {
        Some(name) if !name.is_empty() => format!("{name}\n{role}"),
        _ => role.to_string(),
    };
    if context.sole_guardian {
        let named = context
            .guardian_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty());
        legal_signature_line(
            &mut layout,
            "Ort, Datum: __________________________",
            &signer(
                context.guardian_name.as_deref(),
                match (context.court_guardian, named) {
                    (true, _) => "Vormund/in (ges. Vertreter)",
                    (false, true) => "Personensorgeberechtigte/r",
                    (false, false) => "Personensorgeberechtigte/r / ges. Vertreter",
                },
            ),
            "guardian_1",
        );
    } else {
        legal_signature_line(
            &mut layout,
            "Ort, Datum: _________________",
            &signer(
                context.guardian_name.as_deref(),
                "Personensorgeberechtigte/r 1",
            ),
            "guardian_1",
        );
        legal_signature_line(
            &mut layout,
            "Ort, Datum: _________________",
            &signer(
                context.guardian2_name.as_deref(),
                "Personensorgeberechtigte/r 2",
            ),
            "guardian_2",
        );
    }

    Ok(finalize_generated_pdf(document, layout))
}

pub(super) fn consent_form_for_custody(custody: Option<&str>) -> Option<&'static str> {
    match crate::document_signatures::package::consent_forms_for_custody(custody) {
        [only] => Some(*only),
        _ => None,
    }
}

pub(super) fn consent_person_line(name: Option<&str>, birth: Option<NaiveDate>) -> String {
    let name = name
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("___________________________________");
    let birth = birth
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "________________".to_string());
    format!("{name}, geb. am {birth}")
}
