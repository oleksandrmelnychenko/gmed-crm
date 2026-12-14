use chrono::NaiveDate;
use gmed_doc_engine::app_time;
use gmed_doc_engine::order_document_texts::{self, KvPaymentTerms};
use gmed_shared::money;
use rust_decimal::Decimal;

use super::formatting::{format_eur, format_eur_decimal, gwg_address_line, parse_eur_decimal};
use super::gwg_aml_pdfs::{aml_binding_value, aml_labeled_value};
use super::legal_forms_contracts::{
    PAYER_MIXED_VAT_SENTENCE, contract_vat_groups, contract_vat_total_rows,
    contract_zero_vat_total, estimated_outlays_total, is_estimated_outlays_item,
    net_without_estimated_outlays,
};
use super::legal_forms_patient::{
    agency_legal_name, legal_document_pdf_layout, legal_document_reference,
};
use super::pdf_admin_layout::{
    AdminSignatureParty, GeneratedPdf, admin_block, admin_heading, admin_signature_grid,
    admin_signature_rows, finalize_generated_pdf, fmt_de_date, legal_meta_grid, new_admin_pdf,
    payer_cost_estimate_number,
};
use super::pdf_layout::{PdfCellAlign, TreatmentPlanPdfColor, TreatmentPlanPdfLayout};
use super::types::{
    AgencyContractSettings, GeneratedContractLineItem, GeneratedSingleOrderContext,
    PatientPayerStatement,
};

pub const PAYER_COST_ESTIMATE_SOURCE_BINDING_KEY: &str = "_source_cost_estimate_id";

pub const PAYER_COST_ESTIMATE_PRIVACY_SENTENCE: &str =
    "Diese Aufstellung enthält bewusst keine Angaben zu Diagnosen oder Behandlungen.";

pub fn payer_invoice_line_label(
    description: &str,
    is_cost_passthrough: bool,
    vat_rate: Decimal,
    catalog: &[(String, String)],
) -> String {
    let description = description.trim();
    if description.starts_with("Anzahlung gemäß Angebot") {
        return description.to_string();
    }
    if is_cost_passthrough {
        return "Auslagen".to_string();
    }
    let lower = description.to_lowercase();
    catalog
        .iter()
        .find(|(name, _)| !name.is_empty() && *name == lower)
        .map(|(_, key)| payer_estimate_catalog_label(key))
        .unwrap_or(if vat_rate.is_zero() {
            "Medizinische Leistungen"
        } else {
            "Leistungen der Agentur"
        })
        .to_string()
}

pub fn payer_estimate_catalog_label(service_key: &str) -> &'static str {
    let key = service_key.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| key.contains(needle));
    if has(&[
        "interpret",
        "dolmetsch",
        "translat",
        "uebersetz",
        "übersetz",
    ]) {
        "Dolmetscher- und Übersetzungsleistungen"
    } else if has(&["transfer", "transport", "fahrt"]) {
        "Transfer und Beförderung"
    } else if has(&["companion", "concierge", "begleit", "betreu"]) {
        "Begleitung und Betreuung vor Ort"
    } else if has(&["organi", "coordinat", "koordin"]) {
        "Organisation und Koordination"
    } else {
        "Leistungen der Agentur"
    }
}

pub fn payer_estimate_category(
    item: &GeneratedContractLineItem,
    catalog: &[(String, String)],
) -> &'static str {
    if item.is_cost_passthrough {
        return "Auslagen (durchlaufende Posten)";
    }
    let description = item.description.trim().to_lowercase();
    catalog
        .iter()
        .find(|(name, _)| !name.is_empty() && *name == description)
        .map(|(_, key)| payer_estimate_catalog_label(key))
        .unwrap_or_else(
            || match item.vat_rate.as_deref().and_then(parse_eur_decimal) {
                Some(rate) if rate.is_zero() => "Medizinische Leistungen",
                Some(_) => "Leistungen der Agentur",
                None => "Leistungen",
            },
        )
}

pub fn payer_estimate_line_amount(item: &GeneratedContractLineItem) -> Decimal {
    if let Some(amount) = parse_eur_decimal(&item.line_gross) {
        return money::round_cents(amount);
    }
    let Some(unit_price) = parse_eur_decimal(&item.unit_price) else {
        return Decimal::ZERO;
    };
    let quantity = parse_eur_decimal(&item.quantity)
        .filter(|value| *value > Decimal::ZERO)
        .unwrap_or(Decimal::ONE);
    money::round_cents(unit_price * quantity)
}

pub fn payer_estimate_rows(
    items: &[GeneratedContractLineItem],
    catalog: &[(String, String)],
) -> Vec<(&'static str, Decimal)> {
    let mut rows: Vec<(&'static str, Decimal)> = Vec::new();
    for item in items.iter().filter(|item| !is_estimated_outlays_item(item)) {
        let category = payer_estimate_category(item, catalog);
        let amount = payer_estimate_line_amount(item);
        match rows.iter_mut().find(|(label, _)| *label == category) {
            Some((_, sum)) => *sum += amount,
            None => rows.push((category, amount)),
        }
    }
    rows
}

pub fn build_payer_cost_estimate_pdf(
    context: &GeneratedSingleOrderContext,
    catalog: &[(String, String)],
    fallback_document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    build_payer_cost_estimate_pdf_with_terms(context, catalog, fallback_document_reference, None)
}

pub fn build_payer_cost_estimate_pdf_with_terms(
    context: &GeneratedSingleOrderContext,
    catalog: &[(String, String)],
    fallback_document_reference: &str,
    payment_terms: Option<&KvPaymentTerms>,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let document_reference = payer_cost_estimate_number(context.quote_number.as_deref())
        .unwrap_or_else(|| legal_document_reference(None, fallback_document_reference));
    let mut layout = legal_document_pdf_layout(&document_reference, &context.agency, regular, bold);

    layout.text_block_centered(
        "Anlage zur Kostenübernahmeerklärung",
        11.0,
        true,
        TreatmentPlanPdfColor::Primary,
        0.0,
        1.0,
    );
    layout.text_block_centered(
        "KOSTENVORANSCHLAG",
        18.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.5,
    );
    layout.text_block_centered(
        &format!("ZUM {}. EINZELAUFTRAG", context.order_sequence),
        13.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    layout.text_block_centered(
        "Ausfertigung für die zahlende Person (Zahler/in)",
        9.5,
        false,
        TreatmentPlanPdfColor::Muted,
        0.0,
        3.0,
    );
    let placeholder = "____________________";
    let filled = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(placeholder)
            .to_string()
    };
    legal_meta_grid(
        &mut layout,
        &[
            (
                "Kostenvoranschlag Nr. :",
                filled(context.quote_number.as_deref()),
            ),
            (
                "Datum:",
                fmt_de_date(context.document_date.or(context.order_date)),
            ),
            (
                "Auftraggeber:",
                context.contracting.debtor_name(&context.party),
            ),
            (
                "Rahmendienstleistungsvertrag Nr.:",
                filled(context.contract_number.as_deref()),
            ),
            (
                "Einzelauftrag Nr.:",
                filled(Some(context.order_number.as_str())),
            ),
        ],
    );
    let payer_name = context
        .payer
        .as_ref()
        .map(|payer| payer.name.trim().to_string())
        .filter(|name| !name.is_empty());
    if let Some(payer) = &context.payer {
        let address = gwg_address_line(
            payer.address_supplement.as_deref(),
            payer.street.as_deref(),
            payer.zip.as_deref(),
            payer.city.as_deref(),
            payer.country.as_deref(),
        );
        let line = match (payer_name.as_deref(), address.is_empty()) {
            (Some(name), false) => format!("Zahler/in: {name}, {address}"),
            (Some(name), true) => format!("Zahler/in: {name}"),
            (None, _) => format!("Zahler/in: {placeholder}"),
        };
        layout.text_block(
            &line,
            10.5,
            true,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            3.0,
        );
    }
    admin_block(&mut layout, "Sehr geehrte Damen und Herren,", 0.0, 3.0);
    admin_block(
        &mut layout,
        "hiermit erhalten Sie eine Übersicht über die zu erwartenden Kosten, die im Zusammenhang mit der Erbringung unserer Leistungen anfallen können, nach Leistungsarten zusammengefasst.",
        0.0,
        3.0,
    );
    admin_block(
        &mut layout,
        "Bitte beachten Sie, dass es sich lediglich um eine vorläufige Berechnung handelt, die auf den vorliegenden Daten beruht. Eine endgültige Berechnung der anfallenden Kosten für von uns erbrachte Leistungen ist erst mit Abschluss des Einzelauftrags möglich. Höhere Kosten können sich z. B. bei zusätzlichem organisatorischen Aufwand ergeben.",
        0.0,
        0.0,
    );
    const TYPE_WIDTH_MM: f32 = 134.0;
    const TOTAL_WIDTH_MM: f32 = 40.0;
    const LABEL_WIDTH_MM: f32 = 70.0;
    layout.spacer(6.0);
    layout.table_header_row(&[
        ("Leistungsart", TYPE_WIDTH_MM, PdfCellAlign::Left),
        ("Summe", TOTAL_WIDTH_MM, PdfCellAlign::Right),
    ]);
    for (label, amount) in payer_estimate_rows(&context.line_items, catalog) {
        let amount = format_eur_decimal(amount);
        layout.table_row_aligned_middle(
            &[
                (label, TYPE_WIDTH_MM, PdfCellAlign::Left),
                (amount.as_str(), TOTAL_WIDTH_MM, PdfCellAlign::Right),
            ],
            false,
            false,
        );
    }
    layout.spacer(4.0);
    let estimated_outlays = estimated_outlays_total(&context.line_items);
    let displayed_net =
        net_without_estimated_outlays(context.total_net.as_deref(), estimated_outlays);
    let displayed_outlays = estimated_outlays.map(format_eur);
    let vat_rows = contract_vat_total_rows(
        &context.line_items.iter().collect::<Vec<_>>(),
        context.total_vat.as_deref(),
    )
    .into_iter()
    .map(|(label, value)| (format!("{label}:"), value))
    .collect::<Vec<_>>();
    let zero_vat = contract_zero_vat_total(&context.line_items.iter().collect::<Vec<_>>());
    let zero_vat_label = zero_vat
        .as_ref()
        .map(|(label, _)| format!("{label}:"))
        .unwrap_or_default();
    let totals = std::iter::once(("Nettowert:", displayed_net.as_deref(), false, false))
        .chain(
            vat_rows
                .iter()
                .map(|(label, value)| (label.as_str(), Some(value.as_str()), false, false)),
        )
        .chain([
            (
                zero_vat_label.as_str(),
                zero_vat.as_ref().map(|(_, value)| *value),
                false,
                false,
            ),
            (
                "Voraussichtliche Auslagen:",
                displayed_outlays.as_deref(),
                false,
                false,
            ),
            ("Gesamtsumme:", context.total_gross.as_deref(), true, true),
        ])
        .filter_map(|(label, value, bold, shaded)| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| (label, value, bold, shaded))
        })
        .collect::<Vec<_>>();
    for (index, (label, value, bold, shaded)) in totals.iter().copied().enumerate() {
        if shaded {
            layout.spacer(1.5);
        }
        let summary = format!("{label} {value}");
        let cells = [
            (
                "",
                TYPE_WIDTH_MM + TOTAL_WIDTH_MM - LABEL_WIDTH_MM,
                PdfCellAlign::Left,
            ),
            (summary.as_str(), LABEL_WIDTH_MM, PdfCellAlign::Right),
        ];
        if totals
            .get(index + 1)
            .is_some_and(|(_, _, _, next_shaded)| *next_shaded)
        {
            layout.table_row_aligned_middle_compact_without_rule(&cells, bold, shaded);
        } else {
            layout.table_row_aligned_middle_compact(&cells, bold, shaded);
        }
    }
    admin_block(&mut layout, PAYER_COST_ESTIMATE_PRIVACY_SENTENCE, 6.0, 0.0);
    let listed = context
        .line_items
        .iter()
        .filter(|item| !is_estimated_outlays_item(item))
        .collect::<Vec<_>>();
    if contract_vat_groups(&listed).len() > 1 {
        admin_block(&mut layout, PAYER_MIXED_VAT_SENTENCE, 2.0, 0.0);
    }
    let bank_lines = [
        ("Kontoinhaber", context.agency.bank_holder.as_deref()),
        ("Bank", context.agency.bank_name.as_deref()),
        ("SWIFT-Code", context.agency.bank_swift.as_deref()),
        ("IBAN", context.agency.bank_iban.as_deref()),
    ];
    let bank_rows = bank_lines
        .iter()
        .filter_map(|(label, value)| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| (*label, value))
        })
        .collect::<Vec<_>>();
    if !bank_rows.is_empty() {
        layout.ensure_space(42.0);
        layout.spacer(6.0);
        let payment_lead_in = payment_terms
            .map(order_document_texts::kv_payment_lead_in)
            .unwrap_or_else(|| {
                "Der angegebene Gesamtbetrag ist vor Auftragsbeginn zu überweisen an:".to_string()
            });
        admin_block(&mut layout, &payment_lead_in, 0.0, 0.8);
        layout.spacer(2.5);
        layout.key_value_rows_centered(&bank_rows, 10.0, 0.0, 0.4);
        layout.spacer(2.5);
        if let Some(note) = payment_terms.and_then(order_document_texts::kv_remainder_note) {
            admin_block(&mut layout, note, 1.0, 1.0);
        }
        admin_block(
            &mut layout,
            "Ggf. fordern wir während der Durchführung des Auftrages zu weiteren Vorauszahlungen auf. Überschreiten die Vorauszahlungen die endgültigen Gesamtauftragskosten, erstatten wir den Restbetrag selbstverständlich zurück.",
            1.0,
            1.0,
        );
    }
    let agency_signature_name = agency_legal_name(&context.agency);
    admin_signature_grid(
        &mut layout,
        AdminSignatureParty {
            place: context
                .payer
                .as_ref()
                .and_then(|payer| payer.city.as_deref()),
            date: None,
            name: payer_name.as_deref().unwrap_or(placeholder),
            role: "Zahler/in",
            anchor: Some("payer"),
        },
        AdminSignatureParty {
            place: context.agency_sign_place.as_deref(),
            date: context.agency_sign_date,
            name: &agency_signature_name,
            role: "Auftragnehmer",
            anchor: Some("agency"),
        },
    );
    Ok(finalize_generated_pdf(document, layout))
}

pub fn payer_signer_line(
    first_name: Option<&str>,
    last_name: Option<&str>,
    acting_for: Option<&str>,
    role: Option<&str>,
) -> Option<String> {
    let name = [first_name, last_name]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let acting_for = acting_for.map(str::trim).filter(|value| !value.is_empty());
    let role = role.map(str::trim).filter(|value| !value.is_empty());
    match (acting_for, name.is_empty()) {
        (Some(organisation), false) => Some(match role {
            Some(role) => format!("Für {organisation}: {name}, {role}"),
            None => format!("Für {organisation}: {name}"),
        }),
        (Some(organisation), true) => Some(format!("Für {organisation}")),
        (None, false) => Some(name),
        (None, true) => None,
    }
}

pub fn payer_relationship_label(kind: Option<&str>, words: Option<&str>) -> Option<String> {
    let words = words.map(str::trim).filter(|value| !value.is_empty());
    let label = match kind {
        Some("spouse") => "Ehepartner/in",
        Some("parent") => "Elternteil",
        Some("child") => "Kind",
        Some("sibling") => "Bruder/Schwester",
        Some("grandparent") => "Großmutter/Großvater",
        Some("relative") => "Verwandte/r",
        Some("employer") => "Arbeitgeber",
        Some("friend") => "Freund/in",
        Some("business_partner") => "Geschäftspartner/in",
        _ => return words.map(str::to_string),
    };
    Some(label.to_string())
}

pub fn payer_type_label(payer_type: &str) -> &'static str {
    match payer_type {
        "company" => "Unternehmen",
        "organisation" => "Organisation",
        "insurance" => "Versicherung",
        _ => "Person",
    }
}

pub const PAPER_FORM_BLANK: &str = "________________________________________";
pub const PAPER_FORM_YES_NO: &str = "[  ] ja     [  ] nein";

pub fn payer_yes_no(answer: Option<bool>, details: Option<&str>) -> String {
    match answer {
        Some(true) => match details.map(str::trim).filter(|value| !value.is_empty()) {
            Some(details) => format!("ja – {details}"),
            None => "ja".to_string(),
        },
        Some(false) => "nein".to_string(),
        None => "keine Angabe".to_string(),
    }
}

pub fn privacy_version_label(version: &str) -> String {
    version
        .len()
        .checked_sub(10)
        .and_then(|start| version.get(start..))
        .and_then(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
        .map(|day| format!("vom {}", day.format("%d.%m.%Y")))
        .unwrap_or_else(|| version.to_string())
}

pub fn payer_date_time(at: chrono::DateTime<chrono::Utc>) -> (String, String) {
    let local = app_time::local(at);
    (
        local.format("%d.%m.%Y").to_string(),
        local.format("%H:%M").to_string(),
    )
}

pub fn payer_signature_block(
    layout: &mut TreatmentPlanPdfLayout,
    signer: &str,
    organisation: Option<&str>,
) {
    let representative = organisation
        .map(str::trim)
        .filter(|organisation| !organisation.is_empty())
        .and_then(|organisation| signer.strip_prefix(&format!("Für {organisation}: ")));
    if representative.is_some() {
        admin_block(layout, signer, 0.0, 2.0);
    }
    admin_signature_rows(
        layout,
        vec![AdminSignatureParty {
            place: None,
            date: None,
            name: representative.unwrap_or(signer),
            role: "Zahlende Person (Zahler/in)",
            anchor: Some("payer"),
        }],
    );
}

pub fn build_patient_payer_statement_pdf(
    statement: &PatientPayerStatement,
    patient_name: &str,
    agency: &AgencyContractSettings,
    order_number: Option<&str>,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    layout.text_block_centered(
        "Erklärung zur Kostenübernahme durch Dritte",
        16.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    layout.text_block_centered(
        "Angaben der Patientenseite zur zahlenden Person und Bestätigung der zahlenden Person",
        10.0,
        false,
        TreatmentPlanPdfColor::Muted,
        0.0,
        3.0,
    );
    legal_meta_grid(
        &mut layout,
        &[
            (
                "Patient/in",
                aml_binding_value(Some(patient_name)).to_string(),
            ),
            (
                "Anfrage gesendet am",
                statement
                    .request_sent_at
                    .map(|at| payer_date_time(at).0)
                    .unwrap_or_else(|| "—".to_string()),
            ),
            ("Auftrags-Nr.", aml_binding_value(order_number).to_string()),
        ],
    );
    admin_heading(&mut layout, "1. Angaben in der Anfrage");
    aml_labeled_value(
        &mut layout,
        "Wer zahlt?",
        Some("Eine andere Person oder Organisation"),
    );
    aml_labeled_value(
        &mut layout,
        "Art des Zahlers",
        Some(payer_type_label(&statement.payer_type)),
    );
    aml_labeled_value(
        &mut layout,
        if statement.organisation {
            "Firma"
        } else {
            "Name"
        },
        statement.payer_name.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "Beziehung zur Patientin / zum Patienten",
        statement.relationship.as_deref(),
    );
    let consent = match statement.contact_consent_at {
        Some(at) => format!("erteilt am {}", payer_date_time(at).0),
        None => "nicht erteilt".to_string(),
    };
    aml_labeled_value(
        &mut layout,
        "Einverständnis zur Kontaktaufnahme mit der zahlenden Person",
        Some(consent.as_str()),
    );
    if statement.organisation {
        aml_labeled_value(
            &mut layout,
            "Warum zahlt diese Person?",
            Some(
                statement
                    .payment_background
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("keine Angabe"),
            ),
        );
    }
    admin_heading(&mut layout, "2. Bestätigung der zahlenden Person");
    admin_block(
        &mut layout,
        if statement.organisation {
            "Wir haben die vorstehenden Angaben gelesen; sie treffen zu. Wir übernehmen die Kosten aus eigenem Entschluss. Einzelheiten regelt die Kostenübernahmeerklärung."
        } else {
            "Ich habe die vorstehenden Angaben gelesen; sie treffen zu. Ich übernehme die Kosten aus eigenem Entschluss. Einzelheiten regelt die Kostenübernahmeerklärung."
        },
        0.0,
        2.0,
    );
    payer_signature_block(
        &mut layout,
        statement
            .signer
            .as_deref()
            .unwrap_or("____________________"),
        statement
            .payer_name
            .as_deref()
            .filter(|_| statement.organisation),
    );
    Ok(finalize_generated_pdf(document, layout))
}
