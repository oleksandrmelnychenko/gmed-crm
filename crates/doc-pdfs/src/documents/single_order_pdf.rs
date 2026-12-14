use chrono::NaiveDate;

use super::legal_forms_contracts::{contract_vat_note, cost_coverage_money_cell};
use super::legal_forms_patient::{
    agency_legal_name, legal_document_pdf_layout, legal_document_reference,
};
use super::pdf_admin_layout::{
    AdminSignatureParty, GeneratedPdf, admin_block, admin_doc_label, admin_heading,
    admin_signature_rows, finalize_generated_pdf, fmt_de_date, legal_agency_block_lines,
    new_admin_pdf,
};
use super::pdf_layout::{PdfCellAlign, TreatmentPlanPdfColor, TreatmentPlanPdfLayout};
use super::types::{
    ContractSigner, DocPartyBlock, GeneratedContractLineItem, GeneratedSingleOrderContext,
};

pub fn contract_signature_rows(
    layout: &mut TreatmentPlanPdfLayout,
    signers: &[ContractSigner],
    party_place: Option<&str>,
    party_date: Option<NaiveDate>,
    agency: AdminSignatureParty<'_>,
) {
    let party_place = party_place.map(str::trim).filter(|value| !value.is_empty());
    let mut parties = signers
        .iter()
        .map(|signer| AdminSignatureParty {
            place: party_place.or(signer.place.as_deref()),
            date: party_date,
            name: &signer.name,
            role: signer.role,
            anchor: Some(signer.anchor.as_str()),
        })
        .collect::<Vec<_>>();
    let agency_index = 1.min(parties.len());
    parties.insert(agency_index, agency);
    admin_signature_rows(layout, parties);
}

pub fn legal_party_block(layout: &mut TreatmentPlanPdfLayout, lines: &[String], role_line: &str) {
    for (index, line) in lines.iter().enumerate() {
        if index == 0 {
            layout.text_block(line, 11.0, true, 0.0, TreatmentPlanPdfColor::Body, 0.0, 0.6);
        } else {
            layout.text_block(
                line,
                9.5,
                false,
                0.0,
                TreatmentPlanPdfColor::Muted,
                0.0,
                0.4,
            );
        }
    }
    layout.text_block(
        role_line,
        8.5,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.8,
        0.0,
    );
}

pub fn contracting_representative_lines(person: &DocPartyBlock) -> Vec<String> {
    let mut lines = vec![person.name_with_salutation_declined()];
    if let Some(birth) = person.birth_date {
        lines.push(format!("geb. am {}", birth.format("%d.%m.%Y")));
    }
    lines.extend(person.address_lines());
    for (label, value) in [("Email", &person.email), ("Tel.", &person.phone)] {
        if let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            lines.push(format!("{label}: {value}"));
        }
    }
    lines
}

pub fn single_order_party_lines(party: &DocPartyBlock) -> Vec<String> {
    let mut lines = vec![party.name_with_salutation_declined()];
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

pub fn single_order_scope_points(item: &GeneratedContractLineItem) -> Vec<String> {
    if let Some(items) = &item.description_items {
        if items.is_empty() {
            return (!item.description.trim().is_empty())
                .then(|| item.description.trim().to_string())
                .into_iter()
                .collect();
        }
        return items
            .iter()
            .map(|item| item.text.trim().to_string())
            .filter(|text| !text.is_empty())
            .collect();
    }
    let note = item.notes.as_deref().map(str::trim).unwrap_or_default();
    let normalized_note = note.to_ascii_lowercase();
    let source = if note.is_empty()
        || normalized_note.starts_with("leistungsumfang")
        || normalized_note.contains("einschließlich folgender absätze")
    {
        item.description.trim()
    } else {
        note
    };
    if source.is_empty() {
        return Vec::new();
    }

    fn strip_list_marker(line: &str) -> (&str, bool) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("• "))
        {
            return (rest.trim(), true);
        }
        let marker_end = trimmed
            .char_indices()
            .find_map(|(index, character)| matches!(character, ')' | '.').then_some(index));
        if let Some(marker_end) = marker_end {
            let prefix = &trimmed[..marker_end];
            let rest = trimmed[marker_end + 1..].trim_start();
            if !prefix.is_empty()
                && prefix.chars().all(|character| character.is_ascii_digit())
                && !rest.is_empty()
            {
                return (rest, true);
            }
        }
        (trimmed, false)
    }

    let mut points = Vec::new();
    let mut current = String::new();
    let flush = |points: &mut Vec<String>, current: &mut String| {
        let value = current.trim();
        if !value.is_empty() {
            points.push(value.to_string());
        }
        current.clear();
    };

    for raw_line in source.replace('\r', "").lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush(&mut points, &mut current);
            continue;
        }
        let (content, starts_new_point) = strip_list_marker(line);
        if starts_new_point {
            flush(&mut points, &mut current);
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(content);
    }
    flush(&mut points, &mut current);
    points
}

pub fn build_single_order_pdf(
    context: &GeneratedSingleOrderContext,
    fallback_document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let document_reference = legal_document_reference(
        Some(context.order_number.as_str()),
        fallback_document_reference,
    );
    let mut layout = legal_document_pdf_layout(&document_reference, &context.agency, regular, bold);
    let scope_points_by_item = context
        .line_items
        .iter()
        .map(single_order_scope_points)
        .collect::<Vec<_>>();
    let mut next_scope_number = 1usize;
    let scope_ranges = scope_points_by_item
        .iter()
        .map(|points| {
            let start = next_scope_number;
            next_scope_number += points.len();
            (start, next_scope_number.saturating_sub(1))
        })
        .collect::<Vec<_>>();

    let title = context.title_override.clone().unwrap_or_else(|| {
        format!(
            "{}. {} VOM {} ZUM RAHMENDIENSTLEISTUNGSVERTRAG VOM {}",
            context.order_sequence,
            admin_doc_label(&context.language, "single_order_title").to_uppercase(),
            fmt_de_date(context.order_date),
            fmt_de_date(context.contract_date)
        )
    });
    layout.text_block_centered(&title, 16.0, true, TreatmentPlanPdfColor::Body, 0.0, 3.5);
    let contract_number = context
        .contract_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let mut meta_lines = Vec::new();
    if !context.order_number.trim().is_empty() {
        meta_lines.push(format!("Auftragsnummer: {}", context.order_number));
    }
    if let Some(contract_number) = contract_number {
        meta_lines.push(format!(
            "Rahmendienstleistungsvertrag Nr.: {contract_number}"
        ));
    }
    if !meta_lines.is_empty() {
        let last_index = meta_lines.len() - 1;
        for (index, line) in meta_lines.iter().enumerate() {
            layout.text_block_centered(
                line,
                10.0,
                false,
                TreatmentPlanPdfColor::Muted,
                0.0,
                if index == last_index { 4.0 } else { 0.0 },
            );
        }
    }

    layout.text_block(
        "zwischen",
        9.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.2,
    );
    let party_groups = context.contracting.party_line_groups(&context.party);
    let last_group = party_groups.len().saturating_sub(1);
    for (index, lines) in party_groups.iter().enumerate() {
        if index > 0 {
            layout.text_block(
                "und",
                9.0,
                false,
                0.0,
                TreatmentPlanPdfColor::Muted,
                0.8,
                0.8,
            );
        }
        if index == last_group {
            let mut lines = lines.clone();
            lines.extend(context.contracting.beneficiary_lines(&context.party));
            legal_party_block(&mut layout, &lines, context.contracting.role_line());
        } else {
            legal_party_block(&mut layout, lines, "");
        }
    }
    layout.text_block(
        "und",
        9.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        2.0,
        1.2,
    );
    legal_party_block(
        &mut layout,
        &legal_agency_block_lines(&context.agency),
        "– nachfolgend „Auftragnehmer“ genannt –",
    );
    layout.text_block(
        "– nachfolgend „Auftraggeber“ und „Auftragnehmer“ gemeinsam „Vertragsparteien“ genannt –",
        8.5,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.8,
        4.0,
    );

    layout.page_break();
    admin_heading(&mut layout, "Präambel");
    admin_block(
        &mut layout,
        &format!(
            "Zwischen dem Auftraggeber und Auftragnehmer wurde am {} ein Rahmendienstleistungsvertrag (im Folgenden „Rahmendienstleistungsvertrag“ genannt) geschlossen.",
            fmt_de_date(context.contract_date)
        ),
        0.0,
        1.0,
    );
    admin_block(
        &mut layout,
        "Die in diesem Rahmendienstleistungsvertrag vereinbarten Beratungs- und Dienstleistungen werden auf Basis von Einzelaufträgen durch den Auftragnehmer erbracht. Vor diesem Hintergrund vereinbaren die Vertragspartner folgenden Einzelauftrag:",
        0.0,
        2.0,
    );

    admin_heading(&mut layout, "I. Leistungsumfang");
    admin_block(
        &mut layout,
        "Im Zuge der vorliegenden Beauftragung sind durch den Auftragnehmer folgende Leistungen zu erbringen:",
        0.0,
        1.0,
    );
    let mut scope_number = 1usize;
    for points in &scope_points_by_item {
        for point in points {
            admin_block(&mut layout, &format!("{scope_number}. {point}"), 0.0, 1.0);
            scope_number += 1;
        }
    }
    admin_block(
        &mut layout,
        if context.payer.is_some() {
            "Der konkrete Leistungsumfang beschränkt sich auf die im zugehörigen Kostenvoranschlag ausgewiesenen, vom Auftraggeber ausgewählten Leistungen."
        } else {
            "Der konkrete Leistungsumfang beschränkt sich auf die in Abschnitt II aufgeführten, vom Auftraggeber ausgewählten Leistungen und den zugehörigen Kostenvoranschlag."
        },
        0.0,
        2.0,
    );

    admin_heading(
        &mut layout,
        if context.payer.is_some() {
            "II. Vergütungsvereinbarung, Kostenübernahme durch Dritte und aufschiebende Bedingung für die Wirksamkeit des Einzelauftrags"
        } else {
            "II. Vergütungsvereinbarung"
        },
    );
    admin_block(
        &mut layout,
        if context.payer.is_some() {
            "Für diese Auftragserfüllung wird folgendes vereinbart:"
        } else {
            "1. Für diese Auftragserfüllung wird folgende Vergütung vereinbart:"
        },
        0.0,
        1.0,
    );
    if let Some(payer) = context.payer.as_ref() {
        let payer_birth = payer
            .birth_date
            .map(|value| format!(", geb. am {}", value.format("%d.%m.%Y")))
            .unwrap_or_default();
        admin_block(
            &mut layout,
            &format!(
                "Die im Rahmen dieses Einzelauftrags gemäß Rahmendienstleistungsvertrag vom {} anfallenden Kosten übernimmt ein Dritter – {}{} – (nachfolgend „Kostenübernehmer“) in voller Höhe. Der Kostenübernehmer tritt den Zahlungsverpflichtungen des Auftraggebers aus diesem Einzelauftrag durch eine gesonderte Kostenübernahmeerklärung als Gesamtschuldner bei (Schuldbeitritt).",
                fmt_de_date(context.contract_date),
                payer.name_with_salutation(),
                payer_birth
            ),
            0.0,
            1.5,
        );
        admin_block(
            &mut layout,
            &format!(
                "Der Auftraggeber bleibt neben dem Kostenübernehmer zur Zahlung verpflichtet; eine befreiende Schuldübernahme findet nicht statt. Seine übrigen Pflichten gemäß § 2 des Rahmendienstleistungsvertrages vom {} bleiben unberührt.",
                fmt_de_date(context.contract_date)
            ),
            0.0,
            1.5,
        );
        admin_block(
            &mut layout,
            "Dieser Einzelauftrag tritt erst dann in Kraft und entfaltet keine Rechtswirkung, solange dem Auftragnehmer keine schriftliche und rechtsverbindlich unterzeichnete Kostenübernahmeerklärung durch den benannten Kostenübernehmer vorliegt. Erst mit Zugang dieser Erklärung beim Auftragnehmer gilt der Einzelauftrag als wirksam zustande gekommen.",
            0.0,
            1.5,
        );
        admin_block(
            &mut layout,
            "Der Auftraggeber erklärt sich ausdrücklich damit einverstanden, dass der Auftragnehmer dem benannten Kostenübernehmer die für die Durchführung und Abrechnung des Einzelauftrags erforderlichen personenbezogenen Daten des Auftraggebers (insbesondere Name, Anschrift, Kontaktdaten sowie Informationen zur beauftragten Leistung) übermittelt. Die Datenweitergabe erfolgt ausschließlich zweckgebunden im Rahmen dieses Vertragsverhältnisses und auf Grundlage der Einwilligung des Auftraggebers gemäß Art. 6 Abs. 1 lit. a DSGVO.",
            0.0,
            2.0,
        );
    } else {
        if context.line_items.is_empty() {
            admin_block(
                &mut layout,
                "Die Vergütung richtet sich nach den Regelungen des Rahmendienstleistungsvertrages und dem zugehörigen Kostenvoranschlag.",
                0.0,
                2.0,
            );
        } else {
            layout.ensure_space(45.0);
            layout.table_header_row(&[
                ("Leistungen", 80.0, PdfCellAlign::Left),
                ("Honorar*", 40.0, PdfCellAlign::Left),
                ("Anmerkung", 54.0, PdfCellAlign::Left),
            ]);
            for (item_index, item) in context.line_items.iter().enumerate() {
                let fee = cost_coverage_money_cell(&item.unit_price)
                    .unwrap_or_else(|| "____________".to_string());
                let annotation = scope_ranges
                    .get(item_index)
                    .filter(|(start, end)| start <= end)
                    .map(|(start, end)| {
                        let references = (*start..=*end)
                            .map(|value| value.to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!(
                            "Einschließlich folgender Absätze aus dem (I) Leistungsumfang: {references}."
                        )
                    })
                    .unwrap_or_default();
                layout.table_row_aligned(
                    &[
                        (item.description.trim(), 80.0, PdfCellAlign::Left),
                        (&fee, 40.0, PdfCellAlign::Left),
                        (&annotation, 54.0, PdfCellAlign::Left),
                    ],
                    false,
                    false,
                );
            }
            let priced_items = context.line_items.iter().collect::<Vec<_>>();
            admin_block(
                &mut layout,
                &format!(
                    "*{} Der konkrete Aufwand wird im Kostenvoranschlag zu diesem Einzelauftrag ausgewiesen.",
                    contract_vat_note(&priced_items)
                ),
                7.0,
                1.5,
            );
            let mut clause = 2;
            if context.has_flat_fee {
                admin_block(
                    &mut layout,
                    "2. Die Pauschale für die Kommunikation mit den Ärzten und die Koordination der Behandlungen ist in voller Höhe zu zahlen, unabhängig davon, wie viele Ärzte tatsächlich konsultiert worden sind.",
                    0.0,
                    1.0,
                );
                clause += 1;
            }
            admin_block(
                &mut layout,
                &format!(
                    "{clause}. Die Parteien sind sich einig, dass sich die Vergütung auf die unter § 1 genannten Leistungen bezieht. Den Parteien steht es frei, jederzeit Folgeaufträge unter Geltung der Regelungen des Dienstleistungsvertrages abzuschließen."
                ),
                0.0,
                1.0,
            );
            admin_block(
                &mut layout,
                &format!(
                    "{}. Im Übrigen gelten die Regelungen des § 2 des Rahmendienstleistungsvertrages.",
                    clause + 1
                ),
                0.0,
                1.5,
            );
        }
    }

    for (heading, body) in [
        (
            "III. Fortgeltung",
            "Im Übrigen gelten die Regelungen des Rahmendienstleistungsvertrag mit allen enthaltenden Regelungen und Bestandteilen unverändert fort.",
        ),
        (
            "IV. Anwendbares Recht",
            "Auf diesen Vertrag ist ausschließlich das deutsche Recht anzuwenden.",
        ),
        (
            "V. Erfüllungsort",
            "Erfüllungsort für sämtliche Leistungen ist München.",
        ),
        (
            "VI. Gerichtstand",
            "Ausschließlicher Gerichtstand für alle, sich aus dem Vertragsverhältnis ergebenden Streitigkeiten, ist München, Deutschland.",
        ),
        (
            "VII. Änderungen und Ergänzungen",
            "Die Parteien vereinbaren, dass das Schriftformerfordernis für diesen Einzelauftrag als gewahrt gilt, sofern beide Parteien diesen mittels eines anerkannten elektronischen Signaturtools, wie beispielsweise Skribble, unterzeichnen. Kurzfristige Änderungen oder Ergänzungen des festgelegten Leistungsumfangs dieses Einzelauftrags können hingegen per E-Mail vereinbart werden.",
        ),
        (
            "VIII. Salvatorische Klausel",
            "Sollten einzelne Bestimmungen dieses Vertrages ganz oder teilweise unwirksam sein oder werden, so wird hierdurch die Wirksamkeit der übrigen Bestimmungen nicht berührt. Anstelle der unwirksamen Bestimmung gilt diejenige wirksame Bestimmung als vereinbart, die dem Sinn und Zweck der unwirksamen Bestimmung am nächsten kommt.",
        ),
    ] {
        admin_heading(&mut layout, heading);
        admin_block(&mut layout, body, 0.0, 1.0);
    }

    admin_heading(
        &mut layout,
        "IX. Bestandteile des Einzelauftrages und Rangfolge",
    );
    let order_components = context
        .order_components
        .as_deref()
        .into_iter()
        .flat_map(str::lines)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    if order_components.is_empty() {
        admin_block(&mut layout, "Keine", 0.0, 2.0);
    } else {
        let last_index = order_components.len() - 1;
        for (index, component) in order_components.into_iter().enumerate() {
            admin_block(
                &mut layout,
                component,
                0.0,
                if index == last_index { 2.0 } else { 0.5 },
            );
        }
    }

    let party_name = context.party.name_with_salutation();
    let agency_signature_name = agency_legal_name(&context.agency);
    contract_signature_rows(
        &mut layout,
        &context.contracting.signers(&party_name),
        context.party_sign_place.as_deref(),
        context.party_sign_date,
        AdminSignatureParty {
            place: context.agency_sign_place.as_deref(),
            date: context.agency_sign_date,
            name: &agency_signature_name,
            role: "Auftragnehmer",
            anchor: None,
        },
    );

    let _ = &context.patient_pid;
    Ok(finalize_generated_pdf(document, layout))
}
