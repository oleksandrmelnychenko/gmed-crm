use gmed_doc_engine::app_time;
use gmed_doc_engine::order_document_texts::{self, KvPaymentTerms};
use gmed_shared::money;
use rust_decimal::Decimal;

use super::formatting::{
    format_eur, format_eur_decimal, parse_eur_amount, parse_eur_decimal, parse_single_eur_amount,
    translated_label,
};
use super::legal_forms_patient::{
    agency_legal_name, agency_responsible_person, legal_document_pdf_layout,
    legal_document_reference,
};
use super::payer_pdfs::payer_estimate_rows;
use super::pdf_admin_layout::{
    AdminSignatureParty, GeneratedPdf, admin_block, admin_doc_label, admin_heading,
    admin_signature_grid, agency_block_lines, finalize_admin_pdf, finalize_generated_pdf,
    fmt_de_date, legal_meta_grid, new_admin_pdf, party_block_lines,
};
use super::pdf_layout::{PdfCellAlign, TreatmentPlanPdfColor};
use super::single_order_pdf::contract_signature_rows;
use super::types::{
    ContractingDoc, CostEstimateQuoteTerms, DocPartyBlock, GeneratedAppointmentConfirmationContext,
    GeneratedContractLineItem, GeneratedCostCoverageContext, GeneratedCostEstimateContext,
    GeneratedSingleOrderContext,
};
use crate::country::german_document_country;
use crate::invoices::types::line_exemption_reason;

pub fn build_order_cost_estimate_pdf(
    context: &GeneratedSingleOrderContext,
    fallback_document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    build_order_cost_estimate_pdf_with_terms(
        context,
        fallback_document_reference,
        None,
        &CostEstimateQuoteTerms::default(),
    )
}

pub fn cost_estimate_contracting_cells(
    context: &GeneratedSingleOrderContext,
) -> Vec<(&'static str, String)> {
    if !context.contracting.parents_contract() {
        let mut cells = vec![(
            "Auftraggeber:",
            context.contracting.debtor_name(&context.party),
        )];
        if context.contracting.represented() {
            cells.push((
                "Gesetzlich vertreten durch:",
                context.contracting.representation_label(false),
            ));
        }
        return cells;
    }
    let mut cells = Vec::new();
    for person in &context.contracting.representatives {
        cells.push(("Auftraggeber:", person.name_with_salutation()));
        cells.push((
            "Geburtsdatum des Auftraggebers:",
            fmt_de_date(person.birth_date),
        ));
        let text = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let locality = [text(&person.zip), text(&person.city)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(supplement) = text(&person.address_supplement) {
            cells.push(("Adresszusatz:", supplement));
        }
        cells.push(("Straße:", text(&person.street).unwrap_or_default()));
        cells.push(("PLZ, Ort:", locality));
        cells.push((
            "Land:",
            text(&person.country)
                .map(|country| german_document_country(&country))
                .unwrap_or_default(),
        ));
    }
    cells
}

pub fn build_order_cost_estimate_pdf_with_terms(
    context: &GeneratedSingleOrderContext,
    fallback_document_reference: &str,
    payment_terms: Option<&KvPaymentTerms>,
    quote_terms: &CostEstimateQuoteTerms,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let document_reference =
        legal_document_reference(context.quote_number.as_deref(), fallback_document_reference);
    let mut layout = legal_document_pdf_layout(&document_reference, &context.agency, regular, bold);

    layout.text_block_centered(
        "Anlage 1 zum Einzelauftrag",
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
        3.0,
    );

    let quote_number = context
        .quote_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("____________________");
    let contract_number = context
        .contract_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("____________________");
    let order_number = context.order_number.trim();
    let order_number = if order_number.is_empty() {
        "____________________"
    } else {
        order_number
    };
    let mut meta_cells = vec![
        ("Kostenvoranschlag Nr. :", quote_number.to_string()),
        (
            "Datum:",
            fmt_de_date(context.document_date.or(context.order_date)),
        ),
    ];
    if let Some(valid_until) = quote_terms.valid_until {
        meta_cells.push(("Gültig bis:", fmt_de_date(Some(valid_until))));
    }
    meta_cells.extend(cost_estimate_contracting_cells(context));
    if context.contracting.parents_contract() {
        meta_cells.push(("Patient:", context.party.name_with_salutation()));
        meta_cells.push((
            "Geburtsdatum des Patienten:",
            fmt_de_date(context.party.birth_date),
        ));
    } else {
        meta_cells.push((
            "Geburtsdatum des Auftraggebers:",
            fmt_de_date(context.party.birth_date),
        ));
    }
    meta_cells.push((
        "Rahmendienstleistungsvertrag Nr.:",
        contract_number.to_string(),
    ));
    meta_cells.push(("Einzelauftrag Nr.:", order_number.to_string()));
    legal_meta_grid(&mut layout, &meta_cells);
    admin_block(&mut layout, "Sehr geehrte Damen und Herren,", 0.0, 3.0);
    admin_block(
        &mut layout,
        "hiermit erhalten Sie eine Übersicht über die zu erwartenden Kosten die im Zusammenhang mit der Erbringung von unseren Leistungen anfallen können.",
        0.0,
        3.0,
    );
    admin_block(
        &mut layout,
        "Bitte beachten Sie, dass es sich lediglich um eine vorläufige Berechnung handelt, die auf den vorliegenden Daten beruht. Eine endgültige Berechnung der anfallenden Kosten für von uns erbrachte Leistungen ist erst mit Abschluss des Einzelauftrags möglich.",
        0.0,
        3.0,
    );
    admin_block(
        &mut layout,
        "Höhere Kosten können sich z.B. bei Komplikationen oder bei zusätzlichem organisatorischen Aufwand entstehen.",
        0.0,
        0.0,
    );
    const SERVICE_WIDTH_MM: f32 = 70.0;
    const UNIT_PRICE_WIDTH_MM: f32 = 34.0;
    const QUANTITY_WIDTH_MM: f32 = 40.0;
    const TOTAL_WIDTH_MM: f32 = 30.0;

    layout.spacer(6.0);
    layout.table_header_row(&[
        ("Leistungen", SERVICE_WIDTH_MM, PdfCellAlign::Left),
        (
            "Honorar pro Einheit",
            UNIT_PRICE_WIDTH_MM,
            PdfCellAlign::Right,
        ),
        (
            "Voraussichtlicher Aufwand (in Einheiten)",
            QUANTITY_WIDTH_MM,
            PdfCellAlign::Right,
        ),
        ("Summe", TOTAL_WIDTH_MM, PdfCellAlign::Right),
    ]);
    let estimated_outlays = estimated_outlays_total(&context.line_items);
    let listed_items = context
        .line_items
        .iter()
        .filter(|item| estimated_outlays.is_none() || !is_estimated_outlays_item(item))
        .collect::<Vec<_>>();
    for item in &listed_items {
        let unit_price = cost_coverage_money_cell(&item.unit_price)
            .unwrap_or_else(|| "____________".to_string());
        let quantity = if item.quantity.trim().is_empty() {
            "1"
        } else {
            item.quantity.trim()
        };
        let line_gross = cost_coverage_money_cell(&item.line_gross)
            .unwrap_or_else(|| "____________".to_string());
        layout.table_row_aligned_middle(
            &[
                (
                    item.description.trim(),
                    SERVICE_WIDTH_MM,
                    PdfCellAlign::Left,
                ),
                (&unit_price, UNIT_PRICE_WIDTH_MM, PdfCellAlign::Right),
                (quantity, QUANTITY_WIDTH_MM, PdfCellAlign::Right),
                (&line_gross, TOTAL_WIDTH_MM, PdfCellAlign::Right),
            ],
            false,
            false,
        );
    }
    layout.spacer(4.0);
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
            ("", SERVICE_WIDTH_MM, PdfCellAlign::Left),
            ("", UNIT_PRICE_WIDTH_MM, PdfCellAlign::Left),
            (
                summary.as_str(),
                QUANTITY_WIDTH_MM + TOTAL_WIDTH_MM,
                PdfCellAlign::Right,
            ),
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
    if let Some(note) = mixed_contract_vat_note(&listed_items) {
        admin_block(&mut layout, &note, 3.0, 0.0);
    }
    if let Some(note) = quote_terms.client_note.as_deref() {
        let paragraphs = note
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        if !paragraphs.is_empty() {
            layout.text_block(
                "Hinweise",
                11.0,
                true,
                0.0,
                TreatmentPlanPdfColor::Body,
                5.0,
                1.0,
            );
            for paragraph in paragraphs {
                admin_block(&mut layout, paragraph, 0.0, 1.0);
            }
        }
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
                "Der angegebene Gesamtbetrag ist vor Behandlungs-/Auftragsbeginn zu überweisen an:"
                    .to_string()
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
        admin_block(
            &mut layout,
            "Die in der Endabrechnung angegebenen, angefallenen Kosten für von uns erbrachte Leistungen und Auslagen sind nach Zugang der Rechnung binnen 14 Tagen auf das oben genannte Konto zur Zahlung fällig.",
            0.0,
            1.0,
        );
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

pub fn cost_coverage_order_suffix(context: &GeneratedCostCoverageContext) -> String {
    let number = context.order_number.trim();
    let number = if number.is_empty() {
        String::new()
    } else {
        format!(" Nr. {number}")
    };
    format!("{number} vom {}", fmt_de_date(context.order_date))
}

pub fn cost_coverage_summary_lines(context: &GeneratedCostCoverageContext) -> Vec<String> {
    let mut lines = vec![
        format!(
            "Auftraggeber: {}",
            context.contracting.debtor_name(&context.patient)
        ),
        format!("Kostenübernehmer: {}", context.payer.name_with_title()),
        format!("Einzelauftrag vom: {}", fmt_de_date(context.order_date)),
    ];
    if context.contracting.parents_contract() {
        lines.insert(
            1,
            format!("Patient: {}", context.patient.name_with_salutation()),
        );
    }
    if let Some(total) = context.total_gross.as_deref() {
        lines.push(format!("Gesamtsumme: {total}"));
    }
    let _ = &context.order_number;
    lines
}

pub fn cost_estimate_summary_lines(context: &GeneratedCostEstimateContext) -> Vec<String> {
    let mut lines = party_block_lines(&context.patient);
    if let Some(item) = context.line_items.first() {
        lines.push(format!("Erste Leistung: {}", item.description));
    }
    if let Some(total) = context
        .total_range
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        lines.push(format!("Gesamt: {total}"));
    }
    lines
}

pub fn cost_coverage_party_accusative(party: &DocPartyBlock) -> String {
    match party.address_salutation() {
        Some(salutation) => {
            let declined = match salutation {
                "Herr" => "Herrn",
                other => other,
            };
            format!("{declined} {}", party.name).trim().to_string()
        }
        None => party.name.clone(),
    }
}

pub fn cost_coverage_payer_lines(party: &DocPartyBlock) -> Vec<String> {
    if party.name.trim().is_empty() {
        return vec![
            "Name / Firma: ____________________________________________".to_string(),
            "Anschrift: _______________________________________________".to_string(),
            "E-Mail / Telefon: ________________________________________".to_string(),
        ];
    }
    let mut lines = vec![party.name_with_salutation()];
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

pub fn cost_coverage_money_cell(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(
            parse_single_eur_amount(trimmed)
                .map(format_eur)
                .unwrap_or_else(|| trimmed.to_string()),
        )
    }
}

pub const ESTIMATED_OUTLAYS_DESCRIPTION: &str = "Voraussichtliche Auslagen";

pub fn is_estimated_outlays_item(item: &GeneratedContractLineItem) -> bool {
    item.description.trim() == ESTIMATED_OUTLAYS_DESCRIPTION
}

pub fn estimated_outlays_total(items: &[GeneratedContractLineItem]) -> Option<f64> {
    let outlays = items
        .iter()
        .filter(|item| is_estimated_outlays_item(item))
        .collect::<Vec<_>>();
    if outlays.is_empty() {
        return None;
    }

    outlays
        .into_iter()
        .map(|item| {
            parse_eur_amount(&item.line_gross).or_else(|| {
                let unit_price = parse_eur_amount(&item.unit_price)?;
                let quantity = parse_eur_amount(&item.quantity)
                    .filter(|value| *value > 0.0)
                    .unwrap_or(1.0);
                Some(unit_price * quantity)
            })
        })
        .sum()
}

pub fn net_without_estimated_outlays(
    total_net: Option<&str>,
    estimated_outlays: Option<f64>,
) -> Option<String> {
    let total_net = total_net.map(str::trim).filter(|value| !value.is_empty())?;
    match (parse_eur_amount(total_net), estimated_outlays) {
        (Some(total_net), Some(estimated_outlays)) => {
            Some(format_eur(total_net - estimated_outlays))
        }
        _ => Some(total_net.to_string()),
    }
}

pub fn contract_line_vat_rate(item: &GeneratedContractLineItem) -> Decimal {
    item.vat_rate
        .as_deref()
        .and_then(parse_eur_decimal)
        .unwrap_or(Decimal::new(19, 0))
        .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContractLineVat {
    Taxed(Decimal),
    Exempt,
    Passthrough,
}

impl ContractLineVat {
    pub fn of(item: &GeneratedContractLineItem) -> Self {
        let rate = contract_line_vat_rate(item);
        if rate > Decimal::ZERO {
            Self::Taxed(rate.normalize())
        } else if item.is_cost_passthrough || is_estimated_outlays_item(item) {
            Self::Passthrough
        } else {
            Self::Exempt
        }
    }

    pub fn sort_key(self) -> (u8, std::cmp::Reverse<Decimal>) {
        match self {
            Self::Taxed(rate) => (0, std::cmp::Reverse(rate)),
            Self::Exempt => (1, std::cmp::Reverse(Decimal::ZERO)),
            Self::Passthrough => (2, std::cmp::Reverse(Decimal::ZERO)),
        }
    }
}

pub fn fmt_vat_rate(rate: Decimal) -> String {
    rate.normalize().to_string().replace('.', ",")
}

pub fn contract_vat_groups<'a>(
    items: &[&'a GeneratedContractLineItem],
) -> Vec<(ContractLineVat, Vec<&'a str>)> {
    let mut groups: Vec<(ContractLineVat, Vec<&'a str>)> = Vec::new();
    for &item in items {
        let treatment = ContractLineVat::of(item);
        let index = match groups.iter().position(|(group, _)| *group == treatment) {
            Some(index) => index,
            None => {
                groups.push((treatment, Vec::new()));
                groups.len() - 1
            }
        };
        let name = item.description.trim();
        let names = &mut groups[index].1;
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    groups.sort_by_key(|(treatment, _)| treatment.sort_key());
    groups
}

pub fn contract_vat_total_label(items: &[&GeneratedContractLineItem]) -> String {
    let taxed_rates = contract_vat_groups(items)
        .into_iter()
        .filter_map(|(treatment, _)| match treatment {
            ContractLineVat::Taxed(rate) => Some(rate),
            ContractLineVat::Exempt | ContractLineVat::Passthrough => None,
        })
        .collect::<Vec<_>>();
    match taxed_rates.as_slice() {
        [rate] => format!("MwSt. {}%", fmt_vat_rate(*rate)),
        _ => "MwSt.".to_string(),
    }
}

pub fn contract_vat_total_rows(
    items: &[&GeneratedContractLineItem],
    total_vat: Option<&str>,
) -> Vec<(String, String)> {
    let Some(total_text) = total_vat.map(str::trim).filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    let single = vec![(contract_vat_total_label(items), total_text.to_string())];
    let mut per_rate: Vec<(Decimal, Decimal)> = Vec::new();
    for item in items {
        let ContractLineVat::Taxed(rate) = ContractLineVat::of(item) else {
            continue;
        };
        let amount = item.line_gross.trim();
        let Some(net) = parse_eur_decimal(amount) else {
            return single;
        };
        let net = if amount.starts_with(['-', '−']) {
            -net
        } else {
            net
        };
        let vat = money::vat_amount(net, rate);
        match per_rate.iter_mut().find(|(known, _)| *known == rate) {
            Some((_, sum)) => *sum += vat,
            None => per_rate.push((rate, vat)),
        }
    }
    if per_rate.len() < 2
        || parse_eur_decimal(total_text)
            != Some(per_rate.iter().map(|(_, vat)| *vat).sum::<Decimal>())
    {
        return single;
    }
    per_rate.sort_by_key(|(rate, _)| std::cmp::Reverse(*rate));
    per_rate
        .into_iter()
        .map(|(rate, vat)| {
            (
                format!("MwSt. {}%", fmt_vat_rate(rate)),
                format_eur_decimal(vat),
            )
        })
        .collect()
}

pub fn contract_zero_vat_total(
    items: &[&GeneratedContractLineItem],
) -> Option<(String, &'static str)> {
    let in_table = items
        .iter()
        .copied()
        .filter(|item| !is_estimated_outlays_item(item))
        .collect::<Vec<_>>();
    let groups = contract_vat_groups(&in_table);
    let exempt = groups.iter().any(|(treatment, _)| {
        matches!(
            treatment,
            ContractLineVat::Exempt | ContractLineVat::Passthrough
        )
    });
    let taxed = groups
        .iter()
        .any(|(treatment, _)| matches!(treatment, ContractLineVat::Taxed(_)));
    (exempt && taxed).then(|| ("MwSt. 0%".to_string(), "0,00 €"))
}

pub fn mixed_contract_vat_note(items: &[&GeneratedContractLineItem]) -> Option<String> {
    let groups = contract_vat_groups(items);
    if matches!(groups.as_slice(), [] | [(ContractLineVat::Taxed(_), _)]) {
        return None;
    }
    let mut reasoned: Vec<(ContractLineVat, Option<String>, Vec<&str>)> = Vec::new();
    for &item in items {
        let treatment = ContractLineVat::of(item);
        let reason = match treatment {
            ContractLineVat::Taxed(_) => None,
            ContractLineVat::Exempt | ContractLineVat::Passthrough => {
                item.exemption_reason.clone().or_else(|| {
                    line_exemption_reason(Decimal::ZERO, treatment == ContractLineVat::Passthrough)
                        .map(str::to_string)
                })
            }
        };
        let index = match reasoned
            .iter()
            .position(|(group, group_reason, _)| *group == treatment && *group_reason == reason)
        {
            Some(index) => index,
            None => {
                reasoned.push((treatment, reason, Vec::new()));
                reasoned.len() - 1
            }
        };
        let name = item.description.trim();
        let names = &mut reasoned[index].2;
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    reasoned.sort_by_key(|(treatment, _, _)| treatment.sort_key());
    let parts = reasoned
        .iter()
        .map(|(treatment, reason, names)| {
            let rate = match treatment {
                ContractLineVat::Taxed(rate) => *rate,
                ContractLineVat::Exempt | ContractLineVat::Passthrough => Decimal::ZERO,
            };
            let mut part = format!("{} %", fmt_vat_rate(rate));
            if !names.is_empty() {
                part.push_str(" – ");
                part.push_str(&names.join(", "));
            }
            if let Some(reason) = reason {
                part.push_str(&format!(" ({reason})"));
            }
            part
        })
        .collect::<Vec<_>>();
    Some(format!(
        "Alle angegebenen Preise zzgl. MwSt. nach dem für die jeweilige Leistung geltenden Steuersatz: {}.",
        parts.join("; ")
    ))
}

pub const PAYER_MIXED_VAT_SENTENCE: &str = "Alle angegebenen Beträge verstehen sich netto; die Umsatzsteuer richtet sich nach dem für die jeweilige Leistungsart geltenden Steuersatz, durchlaufende Posten sind nicht umsatzsteuerbar.";

pub fn payer_vat_note(items: &[&GeneratedContractLineItem]) -> String {
    match contract_vat_groups(items).as_slice() {
        [(ContractLineVat::Taxed(rate), _)] => format!(
            "Alle angegebenen Preise zzgl. MwSt. {} %.",
            fmt_vat_rate(*rate)
        ),
        _ => PAYER_MIXED_VAT_SENTENCE.to_string(),
    }
}

pub fn contract_vat_note(items: &[&GeneratedContractLineItem]) -> String {
    mixed_contract_vat_note(items).unwrap_or_else(|| {
        let rate = items
            .first()
            .map(|&item| contract_line_vat_rate(item))
            .unwrap_or(Decimal::new(19, 0));
        format!(
            "Alle angegebenen Preise zzgl. MwSt. {} %.",
            fmt_vat_rate(rate)
        )
    })
}

pub fn build_cost_coverage_pdf(
    context: &GeneratedCostCoverageContext,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, &context.agency, regular, bold);

    let ordinal = context.order_sequence.max(1);

    let title = context
        .title_override
        .clone()
        .unwrap_or_else(|| admin_doc_label(&context.language, "cost_coverage_title").to_string());
    layout.text_block_centered(
        &title.to_uppercase(),
        18.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        3.0,
    );
    let order_suffix = cost_coverage_order_suffix(context);
    admin_block(
        &mut layout,
        &format!(
            "bezüglich des {ordinal}. Einzelauftrags{order_suffix} zwischen dem Auftragnehmer und dem Auftraggeber – {} – im Rahmen des bestehenden Rahmendienstleistungsvertrags vom {}.",
            if context.contracting.parents_contract() {
                context.contracting.debtor_name(&context.patient)
            } else if let Some(represented_by) = context.contracting.represented_by_line() {
                format!(
                    "{}, {represented_by}",
                    cost_coverage_party_accusative(&context.patient)
                )
            } else {
                cost_coverage_party_accusative(&context.patient)
            },
            fmt_de_date(context.contract_date)
        ),
        0.0,
        3.0,
    );

    admin_block(&mut layout, "zwischen", 0.0, 1.0);
    for line in cost_coverage_payer_lines(&context.payer) {
        admin_block(&mut layout, &line, 0.0, 0.5);
    }
    admin_block(
        &mut layout,
        "– nachfolgend „Kostenübernehmer“ genannt –",
        0.5,
        2.0,
    );
    admin_block(&mut layout, "und", 0.0, 1.0);
    for line in agency_block_lines(&context.agency) {
        admin_block(&mut layout, &line, 0.0, 0.5);
    }
    admin_block(
        &mut layout,
        "– nachfolgend „Auftragnehmer“ genannt –",
        0.5,
        3.0,
    );

    let debtor = context.contracting.debtor_name(&context.patient);
    admin_heading(&mut layout, "1. Übernahme sämtlicher Kosten");
    admin_block(
        &mut layout,
        &format!(
            "Der Kostenübernehmer verpflichtet sich gegenüber dem Auftragnehmer, sämtliche Kosten, \
             die aus dem {ordinal}. Einzelauftrag{order_suffix} (Auftraggeber: {debtor}) im Rahmen des \
             Rahmendienstleistungsvertrags vom {} entstehen, in voller Höhe zu tragen. Dies umfasst \
             insbesondere alle Vergütungen, Auslagen, Spesen sowie sonstige vertraglich vereinbarte \
             Leistungen aus diesem Einzelauftrag.",
            fmt_de_date(context.contract_date)
        ),
        0.0,
        2.0,
    );

    admin_heading(
        &mut layout,
        "2. Schuldbeitritt und gesamtschuldnerische Haftung",
    );
    admin_block(
        &mut layout,
        "Der Kostenübernehmer tritt den Zahlungsverpflichtungen des Auftraggebers aus diesem \
         Einzelauftrag als weiterer Schuldner bei (Schuldbeitritt). Kostenübernehmer und \
         Auftraggeber haften dem Auftragnehmer als Gesamtschuldner (§ 421 BGB); der \
         Auftragnehmer kann die Zahlung nach seiner Wahl von jedem von ihnen ganz oder teilweise \
         verlangen. Die Zahlungspflicht des Auftraggebers bleibt unverändert bestehen; eine \
         befreiende Schuldübernahme ist nicht vereinbart.",
        0.0,
        2.0,
    );

    admin_heading(&mut layout, "3. Keine Bürgschaft");
    admin_block(
        &mut layout,
        "Diese Erklärung begründet eine eigene, unmittelbare Zahlungspflicht des \
         Kostenübernehmers. Sie ist keine Bürgschaft im Sinne der §§ 765 ff. BGB; der \
         Kostenübernehmer kann den Auftragnehmer nicht auf eine vorherige Inanspruchnahme des \
         Auftraggebers verweisen.",
        0.0,
        2.0,
    );

    admin_heading(&mut layout, "4. Stellung des Auftraggebers");
    admin_block(
        &mut layout,
        &format!(
            "Der Kostenübernehmer wird nicht Vertragspartei des Einzelauftrags. Die übrigen Rechte \
             und Pflichten des Auftraggebers aus § 2 des Rahmendienstleistungsvertrages vom {} und \
             aus dem Einzelauftrag, insbesondere seine Mitwirkungs- und Informationspflichten, \
             bleiben unberührt.",
            fmt_de_date(context.contract_date)
        ),
        0.0,
        2.0,
    );

    admin_heading(&mut layout, "5. Vergütungsvereinbarung");
    admin_block(
        &mut layout,
        "Für diese Auftragserfüllung wird folgende Vergütung vereinbart:",
        0.0,
        1.5,
    );
    let estimated_outlays = estimated_outlays_total(&context.line_items);
    let service_rows = payer_estimate_rows(&context.line_items, &context.service_catalog);
    if service_rows.is_empty() && estimated_outlays.is_none() {
        admin_block(
            &mut layout,
            "Die Vergütung richtet sich nach dem Kostenvoranschlag zum Einzelauftrag.",
            0.0,
            1.0,
        );
    } else {
        const TYPE_WIDTH_MM: f32 = 134.0;
        const TOTAL_WIDTH_MM: f32 = 40.0;
        layout.table_header_row(&[
            ("Leistungsart", TYPE_WIDTH_MM, PdfCellAlign::Left),
            ("Summe*", TOTAL_WIDTH_MM, PdfCellAlign::Right),
        ]);
        for (label, amount) in service_rows {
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
        let outlays = estimated_outlays.map(format_eur);
        if let Some(outlays) = outlays.as_deref() {
            layout.table_row_aligned_middle(
                &[
                    (
                        "Voraussichtliche Auslagen (Durchlaufender Posten)",
                        TYPE_WIDTH_MM,
                        PdfCellAlign::Left,
                    ),
                    (outlays, TOTAL_WIDTH_MM, PdfCellAlign::Right),
                ],
                false,
                false,
            );
        }
        let gross = context
            .total_gross
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if gross.is_some()
            && let Some(vat) = context
                .total_vat
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        {
            let vat_label =
                contract_vat_total_label(&context.line_items.iter().collect::<Vec<_>>());
            layout.table_row_aligned_middle(
                &[
                    (vat_label.as_str(), TYPE_WIDTH_MM, PdfCellAlign::Left),
                    (vat, TOTAL_WIDTH_MM, PdfCellAlign::Right),
                ],
                false,
                false,
            );
        }
        if let Some(gross) = gross {
            layout.table_row_aligned_middle(
                &[
                    ("Gesamtsumme", TYPE_WIDTH_MM, PdfCellAlign::Left),
                    (gross, TOTAL_WIDTH_MM, PdfCellAlign::Right),
                ],
                true,
                true,
            );
        }
        let listed = context
            .line_items
            .iter()
            .filter(|item| !is_estimated_outlays_item(item))
            .collect::<Vec<_>>();
        admin_block(
            &mut layout,
            &format!("*{}", payer_vat_note(&listed)),
            4.5,
            2.0,
        );
    }

    for (heading, body) in [
        (
            "6. Rechtsverbindlichkeit",
            "Diese Erklärung wird mit ihrer Unterzeichnung durch den Kostenübernehmer rechtsverbindlich. Der Auftragnehmer bestätigt den Einzelauftrag erst, nachdem ihm der vom Auftraggeber unterzeichnete Einzelauftrag und diese unterzeichnete Kostenübernahmeerklärung vorliegen; der Einzelauftrag entfaltet seine Rechtswirkung gegenüber dem Auftragnehmer erst mit Zugang dieser Kostenübernahmeerklärung.",
        ),
        (
            "7. Anwendbares Recht",
            "Auf diesen Vertrag ist ausschließlich das deutsche Recht anzuwenden.",
        ),
        (
            "8. Erfüllungsort",
            "Erfüllungsort für sämtliche Leistungen ist München.",
        ),
        (
            "9. Gerichtsstand",
            "Ausschließlicher Gerichtsstand für alle aus dem Vertragsverhältnis entstehenden Streitigkeiten ist München, Deutschland.",
        ),
    ] {
        admin_heading(&mut layout, heading);
        admin_block(&mut layout, body, 0.0, 1.0);
    }

    admin_heading(
        &mut layout,
        "10. Datenschutz: Information nach Art. 14 DSGVO und Einverständnis",
    );
    for paragraph in [
        "Der Auftragnehmer (Verantwortlicher, Kontaktdaten siehe oben) hat die personenbezogenen \
         Daten des Kostenübernehmers – Name, Geburtsdatum, Anschrift, Staatsangehörigkeiten, \
         Kontaktdaten, Beziehung zum Auftraggeber und Angaben zur Herkunft der Mittel – vom \
         Auftraggeber oder dessen Vertretern erhalten.",
        "Er verarbeitet diese Daten zur Durchführung und Abrechnung des genannten Einzelauftrags \
         (Art. 6 Abs. 1 lit. b DSGVO), zur Erfüllung der handels- und steuerrechtlichen \
         Aufbewahrungspflichten (Art. 6 Abs. 1 lit. c DSGVO) sowie für die Sorgfaltsmaßnahmen \
         zur Prüfung der Identität der zahlenden Person und der Herkunft der Zahlung einschließlich \
         des Abgleichs mit Sanktionslisten, die der Auftragnehmer freiwillig nach seinen eigenen \
         Compliance-Regeln anwendet – er ist kein Verpflichteter nach § 2 GwG – (Art. 6 Abs. 1 \
         lit. f DSGVO, berechtigtes Interesse an der Vermeidung von Geldwäsche- und \
         Sanktionsrisiken). Empfänger sind, soweit erforderlich, die mit der Leistung befassten \
         Leistungserbringer, die steuerliche Beratung sowie Dienstleister, die der Auftragnehmer \
         als Auftragsverarbeiter einsetzt.",
        "Die Daten werden gelöscht, sobald sie für diese Zwecke nicht mehr erforderlich sind und \
         keine gesetzlichen Aufbewahrungsfristen (insbesondere § 147 AO, § 257 HGB) \
         entgegenstehen; die Unterlagen der freiwilligen Sorgfaltsmaßnahmen bewahrt der \
         Auftragnehmer nach seinen Regeln fünf Jahre nach dem Ende der Geschäftsbeziehung auf. \
         Der Kostenübernehmer hat das Recht auf Auskunft, Berichtigung, Löschung, Einschränkung \
         der Verarbeitung und Widerspruch sowie das Recht auf Beschwerde bei einer \
         Datenschutz-Aufsichtsbehörde.",
        "Mit seiner Unterschrift bestätigt der Kostenübernehmer, diese Information erhalten zu \
         haben, und erklärt sich mit der beschriebenen Verarbeitung seiner Daten einverstanden.",
    ] {
        admin_block(&mut layout, paragraph, 0.0, 1.0);
    }

    admin_heading(&mut layout, "11. Salvatorische Klausel");
    admin_block(
        &mut layout,
        "Sollten einzelne Bestimmungen dieser Erklärung ganz oder teilweise unwirksam sein oder \
         werden, so wird hierdurch die Wirksamkeit der übrigen Bestimmungen nicht berührt. \
         Anstelle der unwirksamen Bestimmung gilt diejenige wirksame Bestimmung als vereinbart, \
         die dem Sinn und Zweck der unwirksamen Bestimmung am nächsten kommt.",
        0.0,
        1.0,
    );

    admin_heading(
        &mut layout,
        "12. Bestandteile der Kostenübernahmeerklärung und Rangfolge",
    );
    let quote_label = context
        .quote_number
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("________");
    for line in [
        format!(
            "Anlage 1: Kostenvoranschlag zum {ordinal}. Einzelauftrag Nr. {quote_label} (Ausfertigung für die zahlende Person, nach Leistungsarten zusammengefasst);"
        ),
        format!(
            "Bezugnahme: {ordinal}. Einzelauftrag vom {} zum Rahmendienstleistungsvertrag vom {} - Auftraggeber: {}; er ist nicht Anlage dieser Erklärung und wird dem Kostenübernehmer nicht ausgehändigt.",
            fmt_de_date(context.order_date),
            fmt_de_date(context.contract_date),
            context.contracting.debtor_name(&context.patient)
        ),
    ] {
        admin_block(&mut layout, &line, 0.0, 0.5);
    }
    layout.spacer(1.0);

    admin_heading(
        &mut layout,
        &format!("Anlage: Kostenvoranschlag zum {ordinal}. Einzelauftrag"),
    );
    if let Some(quote) = context
        .quote_number
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        admin_block(
            &mut layout,
            &format!("Kostenvoranschlag Nr.: {quote}"),
            0.0,
            0.5,
        );
    }
    admin_block(
        &mut layout,
        &format!(
            "Datum: {}",
            fmt_de_date(context.document_date.or(context.order_date))
        ),
        0.0,
        0.5,
    );
    admin_block(
        &mut layout,
        &format!(
            "Auftraggeber: {}",
            context.contracting.debtor_name(&context.patient)
        ),
        0.0,
        0.5,
    );
    if context.contracting.parents_contract() {
        admin_block(
            &mut layout,
            &format!("Patient: {}", context.patient.name_with_salutation()),
            0.0,
            0.5,
        );
    }
    admin_block(
        &mut layout,
        &format!("Kostenübernehmer: {}", context.payer.name_with_salutation()),
        0.0,
        1.0,
    );

    let displayed_net =
        net_without_estimated_outlays(context.total_net.as_deref(), estimated_outlays);
    let displayed_outlays = estimated_outlays.map(format_eur);
    let vat_label = contract_vat_total_label(&context.line_items.iter().collect::<Vec<_>>());
    let zero_vat = contract_zero_vat_total(&context.line_items.iter().collect::<Vec<_>>());
    let zero_vat_label = zero_vat
        .as_ref()
        .map(|(label, _)| label.clone())
        .unwrap_or_default();
    for (label, value) in [
        ("Nettowert", displayed_net.as_deref()),
        (vat_label.as_str(), context.total_vat.as_deref()),
        (
            zero_vat_label.as_str(),
            zero_vat.as_ref().map(|(_, value)| *value),
        ),
        (ESTIMATED_OUTLAYS_DESCRIPTION, displayed_outlays.as_deref()),
        ("Gesamtsumme", context.total_gross.as_deref()),
    ] {
        if let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) {
            let is_gross = label == "Gesamtsumme";
            layout.text_block(
                &format!("{label}: {value}"),
                if is_gross { 12.0 } else { 11.0 },
                is_gross,
                0.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                0.5,
            );
        }
    }

    let bank_lines: Vec<(&str, Option<&str>)> = vec![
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
        admin_block(
            &mut layout,
            "Die in der Endabrechnung angegebenen, angefallenen Kosten für von uns erbrachte Leistungen und Auslagen sind nach Zugang der Rechnung binnen 14 Tagen auf das folgende Konto zur Zahlung fällig:",
            1.5,
            1.0,
        );
        layout.spacer(2.5);
        layout.key_value_rows_centered(&bank_rows, 10.0, 0.0, 0.5);
        layout.spacer(2.5);
    }

    let agency_signature_name = agency_legal_name(&context.agency);
    admin_signature_grid(
        &mut layout,
        AdminSignatureParty {
            place: context.payer_sign_place.as_deref(),
            date: context.payer_sign_date,
            name: &context.payer.name,
            role: "Kostenübernehmer",
            anchor: Some("payer"),
        },
        AdminSignatureParty {
            place: context.agency_sign_place.as_deref(),
            date: context.agency_sign_date,
            name: &agency_signature_name,
            role: "Auftragnehmer",
            anchor: None,
        },
    );

    let _ = &context.order_number;
    Ok(finalize_generated_pdf(document, layout))
}

pub fn cost_estimate_price_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "____________".to_string();
    }
    match parse_single_eur_amount(trimmed) {
        Some(amount) => format_eur(amount),
        None => trimmed.to_string(),
    }
}

pub fn cost_estimate_default_title(language: &str) -> &'static str {
    match language {
        "ru" => "Ориентировочный расчёт стоимости медицинских услуг диагностики",
        "de-ru" => {
            "Unverbindliche voraussichtliche Kostenschätzung für medizinische Untersuchungen / \
             Ориентировочный расчёт стоимости медицинских услуг диагностики"
        }
        _ => "Unverbindliche voraussichtliche Kostenschätzung für medizinische Untersuchungen",
    }
}

pub fn cost_estimate_total_label(language: &str) -> &'static str {
    match language {
        "ru" => "Ориентировочный расчёт стоимости медицинских услуг диагностики (общий):",
        "de-ru" => {
            "Unverbindliche voraussichtliche Kostenschätzung für medizinische Untersuchungen \
             (gesamt) / Ориентировочный расчёт стоимости медицинских услуг диагностики (общий):"
        }
        _ => {
            "Unverbindliche voraussichtliche Kostenschätzung für medizinische Untersuchungen \
             (gesamt):"
        }
    }
}

pub fn cost_estimate_legal_notice(language: &str) -> Vec<(&'static str, &'static str)> {
    let german = "Die Kosten für medizinische Diagnostik und/oder Behandlung können von \
     angegebenen Preisen/Kosten abweichen und dienen ausschließlich Informationszwecken. \
     Dementsprechend geben wir keine Gewährleistungen oder Zusicherungen hinsichtlich der \
     Genauigkeit, Vollständigkeit oder Richtigkeit der hierin enthaltenen Informationen oder \
     Meinungen ab. Wir übernehmen keine Haftung für unmittelbare oder mittelbare Schäden, die \
     durch die Verteilung und/oder Verwendung dieses Dokuments verursacht und/oder mit der \
     Verteilung und/oder Verwendung dieses Dokuments im Zusammenhang stehen. Die Aussagen \
     entsprechen dem Stand zum Zeitpunkt der Erstellung des Dokuments und entspricht den \
     Medianpreisen für aufgeführte medizinische Leistungen aufgrund unserer Erfahrung. Sie können \
     aufgrund künftiger Entwicklungen überholt sein, ohne dass das Dokument geändert wurde.";
    let russian = "Стоимость медицинской диагностики и/или лечения может \
         отличаться от заявленных цен/стоимостей и представлена исключительно в информационных \
         целях. Следовательно, мы не предоставляем никаких гарантий или заявлений относительно \
         точности, полноты или правильности любой информации или мнения, содержащихся здесь. Мы \
         не несем ответственности за прямые или косвенные убытки, вызванные и/или связанные с \
         распространением и/или использованием данного документа. Информация соответствует \
         статусу на момент создания документа и соответствует среднему диапазону цен за \
         указанные медицинские услуги исходя из нашего опыта. Дальнейшее развитие может сделать \
         предоставленную информацию устаревшей без внесения изменений в данный документ.";
    let german = ("Rechtliche Hinweise", german);
    let russian = ("Правовая информация", russian);
    match language {
        "ru" => vec![russian],
        "de-ru" => vec![german, russian],
        _ => vec![german],
    }
}

pub fn cost_estimate_settlement_parties(
    contracting: &ContractingDoc,
    patient: &DocPartyBlock,
) -> String {
    if contracting.parents_contract() {
        let child = patient.name.trim();
        let names = contracting.representative_names();
        return if contracting.representatives.len() > 1 {
            format!(
                "zwischen der jeweiligen Einrichtung und den Auftraggebern ({names}, gesetzliche Vertreter von {child})"
            )
        } else {
            format!(
                "zwischen der jeweiligen Einrichtung und dem Auftraggeber ({names}, gesetzliche Vertretung von {child})"
            )
        };
    }
    if let Some(represented_by) = contracting.represented_by_line() {
        return format!(
            "zwischen der jeweiligen Einrichtung und {}, {represented_by}",
            patient.name_with_salutation_declined()
        );
    }
    "zwischen dem Patienten und der jeweiligen Einrichtung".to_string()
}

pub fn build_cost_estimate_pdf(
    context: &GeneratedCostEstimateContext,
    fallback_document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let document_reference = fallback_document_reference.trim();
    let mut layout = legal_document_pdf_layout(document_reference, &context.agency, regular, bold);

    let title = context
        .title_override
        .clone()
        .unwrap_or_else(|| cost_estimate_default_title(&context.language).to_string());
    layout.text_block_centered(&title, 15.0, true, TreatmentPlanPdfColor::Body, 0.0, 4.0);

    let (date_label, patient_label, birth_label, order_label) = match context.language.as_str() {
        "ru" => ("Дата:", "Пациент:", "Дата рождения:", "Номер заказа:"),
        "de-ru" => (
            "Datum/Дата:",
            "Patient/Пациент:",
            "Geburtsdatum/Дата рождения:",
            "Einzelauftrag Nr./Номер заказа:",
        ),
        _ => ("Datum:", "Patient:", "Geburtsdatum:", "Einzelauftrag Nr.:"),
    };
    let order_number = context
        .order_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("____________________");
    let birth_date = context
        .patient
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "____________________".to_string());
    legal_meta_grid(
        &mut layout,
        &[
            (date_label, fmt_de_date(context.estimate_date)),
            (patient_label, context.patient.name_with_salutation()),
            (birth_label, birth_date),
            (order_label, order_number.to_string()),
        ],
    );

    const SERVICE_WIDTH_MM: f32 = 126.0;
    const PRICE_WIDTH_MM: f32 = 48.0;

    admin_block(
        &mut layout,
        &format!(
            "Die nachfolgende Aufstellung fasst die voraussichtlichen Kosten der medizinischen \
             Behandlung auf Grundlage der derzeit vorliegenden Daten zusammen. Es handelt sich \
             um eine unverbindliche Schätzung; die tatsächliche Abrechnung erfolgt direkt {}.",
            cost_estimate_settlement_parties(&context.contracting, &context.patient)
        ),
        8.0,
        4.0,
    );
    let (services_heading, estimate_heading) = match context.language.as_str() {
        "ru" => ("Медицинские услуги", "Ориентировочная стоимость"),
        "de-ru" => (
            "Medizinische Leistungen / Медицинские услуги",
            "Unverbindliche Kostenschätzung / Ориентировочная стоимость",
        ),
        _ => ("Medizinische Leistungen", "Unverbindliche Kostenschätzung"),
    };
    layout.table_header_row(&[
        (services_heading, SERVICE_WIDTH_MM, PdfCellAlign::Left),
        (estimate_heading, PRICE_WIDTH_MM, PdfCellAlign::Right),
    ]);
    if context.line_items.is_empty() {
        layout.table_row_aligned_middle(
            &[
                (
                    translated_label(&context.language, "no_services"),
                    SERVICE_WIDTH_MM,
                    PdfCellAlign::Left,
                ),
                ("____________", PRICE_WIDTH_MM, PdfCellAlign::Right),
            ],
            false,
            false,
        );
    } else {
        for item in &context.line_items {
            let raw_price = {
                let line_gross = item.line_gross.trim();
                if line_gross.is_empty() {
                    item.unit_price.trim()
                } else {
                    line_gross
                }
            };
            let price = cost_estimate_price_text(raw_price);
            if !item.localized_sections.is_empty() {
                layout.table_localized_service_row(
                    &item.localized_sections,
                    &price,
                    SERVICE_WIDTH_MM,
                    PRICE_WIDTH_MM,
                );
            } else {
                layout.table_row_aligned_middle(
                    &[
                        (
                            item.description.trim(),
                            SERVICE_WIDTH_MM,
                            PdfCellAlign::Left,
                        ),
                        (&price, PRICE_WIDTH_MM, PdfCellAlign::Right),
                    ],
                    false,
                    false,
                );
            }
        }
    }

    let total_text = context
        .total_range
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(cost_estimate_price_text)
        .unwrap_or_else(|| "____________".to_string());
    layout.spacer(1.5);
    layout.table_row_aligned_middle_compact(
        &[
            (
                cost_estimate_total_label(&context.language),
                SERVICE_WIDTH_MM,
                PdfCellAlign::Left,
            ),
            (&total_text, PRICE_WIDTH_MM, PdfCellAlign::Right),
        ],
        true,
        true,
    );

    layout.notice_box(&cost_estimate_legal_notice(&context.language), 6.0);

    let _ = &context.patient_pid;

    Ok(finalize_admin_pdf(document, layout))
}

pub fn appointment_dative_salutation(party: &DocPartyBlock) -> &'static str {
    match party.address_salutation() {
        Some(value) if value.eq_ignore_ascii_case("herr") => "Herrn",
        Some(value) if value.eq_ignore_ascii_case("frau") => "Frau",
        _ => "",
    }
}

pub fn appointment_nominative_salutation(party: &DocPartyBlock) -> &'static str {
    match party.address_salutation() {
        Some(value) if value.eq_ignore_ascii_case("herr") => "Herr",
        Some(value) if value.eq_ignore_ascii_case("frau") => "Frau",
        _ => "",
    }
}

pub fn appointment_patient_noun(party: &DocPartyBlock) -> (&'static str, &'static str) {
    match party.clean_salutation() {
        Some(value) if value.eq_ignore_ascii_case("frau") => ("die Patientin", "der Patientin"),
        Some(value) if value.eq_ignore_ascii_case("herr") => ("der Patient", "dem Patienten"),
        _ => (
            "die Patientin bzw. der Patient",
            "der Patientin bzw. dem Patienten",
        ),
    }
}

pub fn build_appointment_confirmation_pdf(
    context: &GeneratedAppointmentConfirmationContext,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, &context.agency, regular, bold);

    let meta_date = if context.sign_date.is_some() {
        fmt_de_date(context.sign_date)
    } else {
        app_time::local(context.generated_at)
            .format("%d.%m.%Y")
            .to_string()
    };
    let meta_doc_id = context
        .doc_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty() && *v != document_reference.trim())
        .map(ToOwned::to_owned);
    let meta_originator = agency_responsible_person(&context.agency).to_string();
    let meta_for = {
        let name = context.patient.name.trim();
        if name.is_empty() {
            "____________".to_string()
        } else {
            name.to_string()
        }
    };
    let mut meta_rows = vec![("Datum:", meta_date.as_str()), ("Seiten:", "1")];
    if let Some(doc_id) = meta_doc_id.as_deref() {
        meta_rows.push(("Doc.-ID:", doc_id));
    }
    meta_rows.push(("Ersteller:", meta_originator.as_str()));
    meta_rows.push(("Für:", meta_for.as_str()));
    for (label, value) in meta_rows {
        layout.text_block(
            &format!("{label} {value}"),
            9.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            0.6,
        );
    }
    layout.spacer(2.5);

    for line in agency_block_lines(&context.agency) {
        admin_block(&mut layout, &line, 0.0, 0.3);
    }
    layout.spacer(2.0);

    let recipient = context
        .recipient_block
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("An die Bundespolizei / Grenzschutz");
    for line in recipient.lines() {
        admin_block(&mut layout, line, 0.0, 0.3);
    }
    layout.spacer(2.0);

    let sign_place = context
        .sign_place
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(context.agency.sign_place.as_str());
    admin_block(
        &mut layout,
        &format!("{sign_place}, {}", fmt_de_date(context.sign_date)),
        0.0,
        3.0,
    );

    let heading = context.title_override.clone().unwrap_or_else(|| {
        let birth = context
            .patient
            .birth_date
            .map(|value| format!(", geb. am {}", value.format("%d.%m.%Y")))
            .unwrap_or_default();
        let address = context.patient.name_last_comma_first().to_uppercase();
        let salutation = appointment_dative_salutation(&context.patient);
        let addressee = if salutation.is_empty() {
            address
        } else {
            format!("{salutation} {address}")
        };
        format!("Terminbestätigung für {addressee}{birth}")
    });
    layout.text_block_centered(&heading, 13.0, true, TreatmentPlanPdfColor::Body, 0.0, 2.0);
    admin_block(&mut layout, "Sehr geehrte Damen und Herren,", 0.0, 1.5);

    let body_birth = context
        .patient
        .birth_date
        .map(|value| format!(", geb. am {}", value.format("%d.%m.%Y")))
        .unwrap_or_default();
    let passport_number = context
        .passport_number
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("____________");
    let passport_valid_until = context
        .passport_valid_until
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "____________".to_string());
    let passport = format!(", Reisepass Nr.: {passport_number}, gültig bis {passport_valid_until}");
    let clinics = if context.clinics.is_empty() {
        "den vereinbarten Kliniken".to_string()
    } else {
        context
            .clinics
            .iter()
            .map(|clinic| {
                match clinic
                    .address
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    Some(address) => format!("{} ({address})", clinic.name),
                    None => clinic.name.clone(),
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let nominative = appointment_nominative_salutation(&context.patient);
    let body_addressee = if nominative.is_empty() {
        context.patient.name_last_comma_first()
    } else {
        format!("{nominative} {}", context.patient.name_last_comma_first())
    };
    admin_block(
        &mut layout,
        &format!(
            "hiermit bestätigen wir, dass {body_addressee}{body_birth}{passport} sämtliche Termine für Diagnostik und Behandlung in {clinics} hat.",
        ),
        0.0,
        1.5,
    );

    let first = context
        .first_examination
        .map(|value| format!("am {}", value.format("%d.%m.%Y")))
        .unwrap_or_else(|| "in Kürze".to_string());
    let (patient_nominative, patient_dative) = appointment_patient_noun(&context.patient);
    let weeks = context
        .examination_weeks
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|value| {
            format!(" Weitere Untersuchungen sind für die Kalenderwochen {value} geplant.")
        })
        .unwrap_or_default();
    admin_block(
        &mut layout,
        &format!("Die ersten Untersuchungen finden {first} statt.{weeks}"),
        0.0,
        1.5,
    );
    let continuation_statement = context
        .continuation_statement
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Die Behandlung wurde in Deutschland begonnen und soll nun fortgesetzt werden.");
    admin_block(
        &mut layout,
        &format!(
            "{continuation_statement} In München wird {patient_nominative} von unserer Agentur betreut und begleitet. Dolmetscher und Transfer sind organisiert."
        ),
        0.0,
        1.5,
    );
    admin_block(
        &mut layout,
        &format!(
            "Die Kostenfrage wurde mit {patient_dative} geklärt. Es fallen keine Kosten für die Bundesrepublik Deutschland an."
        ),
        0.0,
        1.5,
    );

    let phones = context
        .contact_phones
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| {
            context
                .agency
                .phone
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        });
    let closing = match phones {
        Some(phones) => {
            format!("Für Rückfragen stehen wir Ihnen gerne zur Verfügung unter {phones}.")
        }
        None => "Für Rückfragen stehen wir Ihnen gerne zur Verfügung.".to_string(),
    };
    admin_block(&mut layout, &closing, 0.0, 2.0);

    admin_block(&mut layout, "Mit freundlichen Grüßen,", 2.0, 8.0);
    let signer = agency_responsible_person(&context.agency);
    layout.text_block(
        signer,
        11.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.5,
    );
    admin_block(&mut layout, "Geschäftsführer", 0.0, 1.0);

    Ok(finalize_admin_pdf(document, layout))
}
