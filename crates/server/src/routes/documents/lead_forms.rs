use super::*;

pub(super) const PAYER_COST_ESTIMATE_SOURCE_BINDING_KEY: &str = "_source_cost_estimate_id";

pub(super) const PAYER_COST_ESTIMATE_PRIVACY_SENTENCE: &str =
    "Diese Aufstellung enthält bewusst keine Angaben zu Diagnosen oder Behandlungen.";

pub(super) async fn load_payer_estimate_catalog(
    state: &AppState,
) -> Result<Vec<(String, String)>, axum::response::Response> {
    payer_estimate_catalog_rows(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "load agency service catalogue for the payer's estimate");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the service catalogue",
            )
        })
}

pub(crate) async fn payer_estimate_catalog_rows<'e>(
    executor: impl sqlx::PgExecutor<'e>,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as::<_, (String, String)>(
        "SELECT lower(btrim(service_name)), service_key FROM agency_service_catalog
         UNION ALL
         SELECT legacy.name, legacy.service_key FROM (VALUES
             ('treatment organization', 'treatment_organization'),
             ('interpreter support', 'interpreter_hours'),
             ('airport transfer coordination', 'airport_transfer'),
             ('companion support', 'concierge_companion')
         ) AS legacy(name, service_key)",
    )
    .fetch_all(executor)
    .await
}

pub(crate) fn payer_invoice_line_label(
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

pub(super) fn payer_estimate_catalog_label(service_key: &str) -> &'static str {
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

pub(super) fn payer_estimate_category(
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

pub(super) fn payer_estimate_line_amount(item: &GeneratedContractLineItem) -> Decimal {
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

pub(super) fn payer_estimate_rows(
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

#[cfg(test)]
pub(super) fn build_payer_cost_estimate_pdf(
    context: &GeneratedSingleOrderContext,
    catalog: &[(String, String)],
    fallback_document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    build_payer_cost_estimate_pdf_with_terms(context, catalog, fallback_document_reference, None)
}

pub(super) fn build_payer_cost_estimate_pdf_with_terms(
    context: &GeneratedSingleOrderContext,
    catalog: &[(String, String)],
    fallback_document_reference: &str,
    payment_terms: Option<&crate::order_document_texts::KvPaymentTerms>,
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
            .map(crate::order_document_texts::kv_payment_lead_in)
            .unwrap_or_else(|| {
                "Der angegebene Gesamtbetrag ist vor Auftragsbeginn zu überweisen an:".to_string()
            });
        admin_block(&mut layout, &payment_lead_in, 0.0, 0.8);
        layout.spacer(2.5);
        layout.key_value_rows_centered(&bank_rows, 10.0, 0.0, 0.4);
        layout.spacer(2.5);
        if let Some(note) = payment_terms.and_then(crate::order_document_texts::kv_remainder_note) {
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

pub(super) async fn lead_order_reference(
    state: &AppState,
    lead_id: Uuid,
    order_number: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    if let Some(number) = order_number
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(Some(number.to_string()));
    }
    sqlx::query_scalar::<_, String>(
        r#"SELECT order_number FROM orders
           WHERE source_lead_id = $1
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %lead_id, "load the lead's order for a payer document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the order of the lead",
        )
    })
}

pub(super) async fn load_payer_self_disclosure(
    state: &AppState,
    lead_id: Uuid,
    paper: bool,
) -> Result<Option<crate::routes::lead_payer_link::PayerSelfDisclosure>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %lead_id, "load the payer's self-disclosure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the payer's answers",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    if crate::routes::lead_payer::representative_pays(&mut conn, Some(lead_id), None)
        .await
        .map_err(failed)?
    {
        return Err(crate::routes::lead_payer::payer_is_representative());
    }
    if paper {
        return crate::routes::lead_payer_link::paper_self_disclosure(&mut conn, lead_id)
            .await
            .map_err(failed);
    }
    crate::routes::lead_payer_link::self_disclosure(&mut conn, lead_id)
        .await
        .map_err(failed)
}

pub(super) struct PatientPayerStatement {
    pub(super) organisation: bool,
    pub(super) payer_type: String,
    pub(super) payer_name: Option<String>,
    pub(super) relationship: Option<String>,
    pub(super) contact_consent_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) payment_background: Option<String>,
    pub(super) request_sent_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) signer: Option<String>,
}

pub(super) async fn load_patient_payer_statement(
    state: &AppState,
    lead_id: Uuid,
) -> Result<PatientPayerStatement, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %lead_id, "load the statement about the payer");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the statement about the payer",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    if crate::routes::lead_payer::representative_pays(&mut conn, Some(lead_id), None)
        .await
        .map_err(failed)?
    {
        return Err(crate::routes::lead_payer::payer_is_representative());
    }
    let declaration = crate::routes::lead_payer::load_declaration(&mut conn, lead_id)
        .await
        .map_err(failed)?
        .filter(crate::routes::lead_payer::Declaration::is_third_party)
        .ok_or_else(|| {
            gwg_sheet_refusal(
                "payer_declaration_not_third_party",
                "The payer declaration names no third-party payer",
            )
        })?;
    let subject = crate::routes::lead_payer_link::package_subject(&mut conn, lead_id)
        .await
        .map_err(failed)?;
    let request_sent_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT portal_submitted_at FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(failed)?
            .flatten();
    let legal_form = crate::routes::lead_payer::payer_legal_form(&mut conn, lead_id)
        .await
        .map_err(failed)?;
    drop(conn);
    let (statements, _) =
        crate::routes::lead_portal_intake::load_identification(&state.db, lead_id)
            .await
            .map_err(failed)?;
    let organisation = declaration.is_organisation();
    let payer_name = declaration.payer_full_name(legal_form.as_deref());
    let signer = subject.as_ref().and_then(|subject| {
        let acting_for = subject.acting_for.clone().map(|name| {
            crate::routes::lead_payer::organisation_full_name(name, legal_form.as_deref())
        });
        payer_signer_line(
            subject.signer_first_name.as_deref(),
            subject.signer_last_name.as_deref(),
            acting_for.as_deref(),
            subject.signer_role.as_deref(),
        )
    });
    Ok(PatientPayerStatement {
        organisation,
        payer_type: declaration
            .payer_type
            .clone()
            .unwrap_or_else(|| crate::routes::lead_payer::PAYER_TYPE_PERSON.to_string()),
        relationship: payer_relationship_label(
            declaration.relationship_kind.as_deref(),
            declaration.relationship.as_deref(),
        ),
        contact_consent_at: declaration.contact_consent_at,
        payment_background: statements.payment_background,
        request_sent_at,
        signer: signer.or_else(|| payer_name.clone()),
        payer_name,
    })
}

pub(super) fn payer_signer_line(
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

pub(super) fn payer_relationship_label(kind: Option<&str>, words: Option<&str>) -> Option<String> {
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

pub(super) fn payer_type_label(payer_type: &str) -> &'static str {
    match payer_type {
        "company" => "Unternehmen",
        "organisation" => "Organisation",
        "insurance" => "Versicherung",
        _ => "Person",
    }
}

pub(super) const PAPER_FORM_BLANK: &str = "________________________________________";
pub(super) const PAPER_FORM_YES_NO: &str = "[  ] ja     [  ] nein";

pub(super) fn payer_yes_no(answer: Option<bool>, details: Option<&str>) -> String {
    match answer {
        Some(true) => match details.map(str::trim).filter(|value| !value.is_empty()) {
            Some(details) => format!("ja – {details}"),
            None => "ja".to_string(),
        },
        Some(false) => "nein".to_string(),
        None => "keine Angabe".to_string(),
    }
}

pub(super) fn privacy_version_label(version: &str) -> String {
    version
        .len()
        .checked_sub(10)
        .and_then(|start| version.get(start..))
        .and_then(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
        .map(|day| format!("vom {}", day.format("%d.%m.%Y")))
        .unwrap_or_else(|| version.to_string())
}

pub(super) fn payer_date_time(at: chrono::DateTime<chrono::Utc>) -> (String, String) {
    let local = crate::app_time::local(at);
    (
        local.format("%d.%m.%Y").to_string(),
        local.format("%H:%M").to_string(),
    )
}

pub(super) struct PayerSectionCounter(pub(super) usize);

impl PayerSectionCounter {
    pub(super) fn heading(&mut self, layout: &mut TreatmentPlanPdfLayout, title: &str) {
        self.0 += 1;
        admin_heading(layout, &format!("{}. {title}", self.0));
    }
}

pub(super) fn payer_signature_block(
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

pub(super) fn build_payer_self_disclosure_pdf(
    data: &crate::routes::lead_payer_link::PayerSelfDisclosure,
    patient_name: &str,
    agency: &AgencyContractSettings,
    order_number: Option<&str>,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let date = |value: Option<NaiveDate>| value.map(|date| date.format("%d.%m.%Y").to_string());
    let country = |value: Option<&str>| value.map(german_document_country);
    let text = |value: Option<&String>| {
        value
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let organisation = data.organisation;
    let person_name = [data.first_name.as_deref(), data.last_name.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let representative = [
        data.representative_first_name.as_deref(),
        data.representative_last_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let payer_name = if organisation {
        text(data.organisation_name.as_ref()).unwrap_or_default()
    } else {
        person_name.clone()
    };
    let agency_name = Some(agency.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("GMED");
    let patient = Some(patient_name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("die Patientin / den Patienten");
    let (received_on, received_at) = payer_date_time(data.submitted_at);
    let email = text(data.confirmed_email.as_ref());
    let paper = data.paper;
    let field = |layout: &mut TreatmentPlanPdfLayout, label: &str, value: Option<&str>| {
        let value = value.map(str::trim).filter(|value| !value.is_empty());
        aml_labeled_value(
            layout,
            label,
            if paper {
                value.or(Some(PAPER_FORM_BLANK))
            } else {
                value
            },
        );
    };

    layout.text_block_centered(
        "Selbstauskunft",
        16.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    let (payer_party, payer_party_of) = if organisation {
        (
            "der zahlenden Organisation (Zahler)",
            "der zahlenden Organisation",
        )
    } else {
        ("der zahlenden Person (Zahler/in)", "der zahlenden Person")
    };
    layout.text_block_centered(
        &format!(
            "{payer_party} – freiwillige Anwendung der GwG-Sorgfaltsmaßnahmen durch GMED (kein Verpflichteter nach § 2 GwG)"
        ),
        10.0,
        false,
        TreatmentPlanPdfColor::Muted,
        0.0,
        3.0,
    );
    let channel = if data.mode == "cabinet" {
        "über das Patientenportal".to_string()
    } else if data.mode == crate::routes::lead_payer_link::SOURCE_STAFF {
        "auf Papier, von GMED erfasst".to_string()
    } else {
        match &email {
            Some(email) => {
                format!("über den gesicherten Fragebogen (bestätigte E-Mail: {email})")
            }
            None => "über den gesicherten Fragebogen".to_string(),
        }
    };
    admin_block(
        &mut layout,
        &if paper {
            format!(
                "Angaben {payer_party_of} zur Kostenübernahme für {patient} gegenüber {agency_name}, auf Papier ausgefüllt und eigenhändig unterschrieben. Bitte füllen Sie die leeren Felder aus und kreuzen Sie Zutreffendes an. Bitte legen Sie eine Kopie Ihres Ausweisdokuments bei."
            )
        } else {
            format!(
                "Angaben {payer_party_of} zur Kostenübernahme für {patient} gegenüber {agency_name}, übermittelt am {received_on} um {received_at} {channel}."
            )
        },
        0.0,
        3.0,
    );
    let payer_cell = if paper && payer_name.trim().is_empty() {
        PAPER_FORM_BLANK.to_string()
    } else {
        aml_binding_value(Some(payer_name.as_str())).to_string()
    };
    let (received_label, received_value, email_label, email_value) = if paper {
        (
            "Angaben",
            "auf Papier".to_string(),
            "E-Mail",
            PAPER_FORM_BLANK.to_string(),
        )
    } else {
        (
            "Eingang der Angaben",
            format!("{received_on} {received_at}"),
            "E-Mail (bestätigt)",
            aml_binding_value(email.as_deref()).to_string(),
        )
    };
    legal_meta_grid(
        &mut layout,
        &[
            (
                if organisation {
                    "Organisation"
                } else {
                    "Zahlende Person"
                },
                payer_cell,
            ),
            (
                "Patient/in",
                aml_binding_value(Some(patient_name)).to_string(),
            ),
            ("Auftrags-Nr.", aml_binding_value(order_number).to_string()),
            (received_label, received_value),
            (email_label, email_value),
        ],
    );

    let mut section = PayerSectionCounter(0);
    let address = gwg_address_line(
        data.address_supplement.as_deref(),
        data.street.as_deref(),
        data.zip.as_deref(),
        data.city.as_deref(),
        data.country.as_deref(),
    );
    let address = Some(address).filter(|line| !line.is_empty());
    if organisation {
        section.heading(&mut layout, "Angaben zur Organisation");
        field(&mut layout, "Firma", Some(payer_name.as_str()));
        field(&mut layout, "Art", Some(payer_type_label(&data.payer_type)));
        field(&mut layout, "Rechtsform", data.legal_form.as_deref());
        field(&mut layout, "USt-IdNr.", data.vat_id.as_deref());
        field(
            &mut layout,
            "Grund der Zahlung",
            data.payment_reason.as_deref(),
        );
        field(&mut layout, "Sitz", address.as_deref());
        field(
            &mut layout,
            "Registergericht",
            data.register_court.as_deref(),
        );
        field(
            &mut layout,
            "Registernummer",
            data.register_number.as_deref(),
        );
        field(&mut layout, "Branche", data.industry.as_deref());
        field(&mut layout, "Telefon", data.phone.as_deref());
        let representative_line = match (
            representative.is_empty(),
            text(data.representative_role.as_ref()),
        ) {
            (true, _) => None,
            (false, Some(role)) => Some(format!("{representative}, {role}")),
            (false, None) => Some(representative.clone()),
        };
        field(
            &mut layout,
            "Gesetzliche/r Vertreter/in (Funktion)",
            representative_line.as_deref(),
        );
        if !data.representative_citizenships.is_empty() {
            let citizenships = data
                .representative_citizenships
                .iter()
                .map(|code| german_document_country(code))
                .collect::<Vec<_>>()
                .join(", ");
            field(
                &mut layout,
                "Staatsangehörigkeit(en) der Vertreterin / des Vertreters",
                Some(citizenships.as_str()),
            );
        }
    } else {
        section.heading(&mut layout, "Angaben zur Person");
        field(
            &mut layout,
            "Anrede",
            data.salutation
                .as_deref()
                .map(|salutation| match salutation {
                    "mr" => "Herr",
                    "ms" => "Frau",
                    _ => "keine Angabe",
                })
                .or(paper.then_some("[  ] Herr     [  ] Frau")),
        );
        field(&mut layout, "Vor- und Nachname", Some(person_name.as_str()));
        field(&mut layout, "Frühere Namen", data.former_names.as_deref());
        field(
            &mut layout,
            "Geburtsdatum",
            date(data.date_of_birth).as_deref(),
        );
        let birth_place = match (
            text(data.birth_place.as_ref()),
            country(data.birth_country.as_deref()),
        ) {
            (Some(place), Some(country)) => Some(format!("{place} ({country})")),
            (Some(place), None) => Some(place),
            (None, country) => country,
        };
        field(&mut layout, "Geburtsort (Land)", birth_place.as_deref());
        let citizenships = data
            .citizenships
            .iter()
            .map(|code| german_document_country(code))
            .collect::<Vec<_>>()
            .join(", ");
        field(
            &mut layout,
            "Staatsangehörigkeit(en)",
            Some(citizenships.as_str()),
        );
        field(&mut layout, "Anschrift", address.as_deref());
        field(
            &mut layout,
            "Gewöhnlicher Aufenthalt (falls abweichend)",
            country(data.habitual_residence_country.as_deref()).as_deref(),
        );
        field(&mut layout, "Telefon", data.phone.as_deref());
        field(&mut layout, "Beruf", data.occupation.as_deref());
    }

    section.heading(
        &mut layout,
        if organisation {
            "Ausweisdokument der vertretungsberechtigten Person"
        } else {
            "Ausweisdokument"
        },
    );
    let register_extract = organisation && data.register_extract_on_file;
    field(
        &mut layout,
        "Art",
        if register_extract {
            Some("Handelsregisterauszug (statt Ausweis)")
        } else {
            data.id_document_type.as_deref().map(|kind| match kind {
                "passport" => "Reisepass",
                "id_card" => "Personalausweis",
                "residence_permit" => "Aufenthaltstitel",
                other => other,
            })
        },
    );
    field(&mut layout, "Nummer", data.id_document_number.as_deref());
    field(
        &mut layout,
        "Ausstellende Behörde",
        data.id_issuing_authority.as_deref(),
    );
    field(
        &mut layout,
        "Ausstellungsstaat",
        country(data.id_issuing_country.as_deref()).as_deref(),
    );
    field(
        &mut layout,
        "Ausgestellt am",
        date(data.id_issued_on).as_deref(),
    );
    field(
        &mut layout,
        "Gültig bis",
        date(data.id_valid_until).as_deref(),
    );
    field(
        &mut layout,
        if paper {
            "Kopie beigefügt"
        } else {
            "Kopie übermittelt"
        },
        Some(if register_extract {
            "ja"
        } else if paper && !data.id_copy_on_file {
            PAPER_FORM_YES_NO
        } else if data.id_copy_on_file {
            "ja"
        } else {
            "nein"
        }),
    );

    if organisation {
        section.heading(&mut layout, "Wirtschaftlich Berechtigte");
        if data.beneficial_owners.is_empty() {
            field(
                &mut layout,
                "Wirtschaftlich Berechtigte",
                (data.beneficial_owners_none == Some(true)).then_some(
                    "Keine natürliche Person hält mehr als 25 % der Anteile oder Stimmrechte.",
                ),
            );
        }
        for (index, owner) in data.beneficial_owners.iter().enumerate() {
            let address = gwg_address_line(
                owner.address_supplement.as_deref(),
                owner.street.as_deref(),
                owner.zip.as_deref(),
                owner.city.as_deref(),
                owner.country.as_deref(),
            );
            let line = [
                Some(owner.name.clone()).filter(|name| !name.is_empty()),
                date(owner.date_of_birth).map(|day| format!("geb. am {day}")),
                text(owner.birth_place.as_ref()).map(|place| format!("in {place}")),
                (!owner.citizenships.is_empty()).then(|| {
                    format!(
                        "Staatsangehörigkeit(en): {}",
                        owner
                            .citizenships
                            .iter()
                            .map(|code| german_document_country(code))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }),
                Some(address).filter(|line| !line.is_empty()),
                Some(format!(
                    "Anteil {} %",
                    owner.share_percent.replace('.', ",")
                )),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
            field(
                &mut layout,
                &format!("Wirtschaftlich Berechtigte/r {}", index + 1),
                Some(line.as_str()),
            );
        }
    }

    section.heading(&mut layout, "Beziehung zur Patientin / zum Patienten");
    field(
        &mut layout,
        "Beziehung",
        payer_relationship_label(
            data.relationship_kind.as_deref(),
            data.relationship.as_deref(),
        )
        .as_deref(),
    );

    section.heading(&mut layout, "Herkunft der Mittel");
    let sources = data.funds_sources.join(", ");
    field(&mut layout, "Herkunft der Mittel", Some(sources.as_str()));
    field(
        &mut layout,
        "Beschreibung",
        data.funds_description.as_deref(),
    );
    field(
        &mut layout,
        if paper {
            "Nachweis beigefügt"
        } else {
            "Nachweis übermittelt"
        },
        Some(if paper && !data.funds_proof_on_file {
            PAPER_FORM_YES_NO
        } else if data.funds_proof_on_file {
            "ja"
        } else {
            "nein"
        }),
    );

    section.heading(&mut layout, "Zahlungsweg");
    let route = GwgPaymentRoute::from_declaration(&data.payment_route);
    let unknown = |line: String| (!(paper && line == "keine Angabe")).then_some(line);
    let route_line = unknown(route.line());
    field(&mut layout, "Zahlungsweg", route_line.as_deref());
    let third_party_line = unknown(route.third_party_line())
        .or_else(|| paper.then(|| format!("{PAPER_FORM_YES_NO}     Angaben: {PAPER_FORM_BLANK}")));
    field(
        &mut layout,
        "Zahlung über Dritte / Zahlungsdienstleister",
        third_party_line.as_deref(),
    );

    section.heading(&mut layout, "Erklärungen");
    let high_risk_details = data
        .high_risk_country_code
        .as_deref()
        .map(|code| format!("Staat: {}", german_document_country(code)));
    let declarations: [(&str, Option<bool>, Option<&str>); 4] = if organisation {
        [
            (
                "Vertretungsberechtigte Personen oder wirtschaftlich Berechtigte sind politisch exponierte Personen",
                data.pep_self,
                data.pep_self_details.as_deref(),
            ),
            (
                "Vertretungsberechtigte Personen oder wirtschaftlich Berechtigte sind Familienmitglieder politisch exponierter Personen oder ihnen bekanntermaßen nahestehend",
                data.pep_related,
                data.pep_related_details.as_deref(),
            ),
            (
                "Bezug der vertretungsberechtigten Personen oder wirtschaftlich Berechtigten zu einem Drittstaat mit hohem Risiko",
                data.high_risk_country,
                high_risk_details.as_deref(),
            ),
            (
                "Bezug der vertretungsberechtigten Personen oder wirtschaftlich Berechtigten zu Sanktionen",
                data.sanctions_links,
                data.sanctions_links_details.as_deref(),
            ),
        ]
    } else {
        [
            (
                "Ich bin eine politisch exponierte Person",
                data.pep_self,
                data.pep_self_details.as_deref(),
            ),
            (
                "Ich bin Familienmitglied einer politisch exponierten Person oder ihr bekanntermaßen nahestehend",
                data.pep_related,
                data.pep_related_details.as_deref(),
            ),
            (
                "Bezug zu einem Drittstaat mit hohem Risiko",
                data.high_risk_country,
                high_risk_details.as_deref(),
            ),
            (
                "Bezug zu Sanktionen",
                data.sanctions_links,
                data.sanctions_links_details.as_deref(),
            ),
        ]
    };
    for (label, answer, details) in declarations {
        if answer.is_none() && label.contains("Drittstaat mit hohem Risiko") {
            continue;
        }
        let line = if paper && answer.is_none() {
            format!("{PAPER_FORM_YES_NO}     Angaben: {PAPER_FORM_BLANK}")
        } else {
            payer_yes_no(answer, details)
        };
        field(&mut layout, label, Some(line.as_str()));
    }
    admin_block(
        &mut layout,
        if organisation {
            "Wir bestätigen, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Uns ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        } else {
            "Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        },
        0.0,
        2.0,
    );

    section.heading(&mut layout, "Datenschutz");
    let acknowledged = data.privacy_ack_at.map(|at| {
        format!(
            "Datenschutzhinweise zur Kenntnis genommen am {} (Fassung {})",
            payer_date_time(at).0,
            privacy_version_label(
                data.privacy_text_version
                    .as_deref()
                    .unwrap_or(crate::routes::lead_payer_link::PRIVACY_TEXT_VERSION)
            )
        )
    });
    let acknowledged = acknowledged.or_else(|| {
        paper.then(|| {
            format!(
                "[  ] Die Datenschutzhinweise von GMED (Fassung {}) habe ich erhalten und zur Kenntnis genommen.",
                privacy_version_label(crate::routes::lead_payer_link::PRIVACY_TEXT_VERSION)
            )
        })
    });
    field(&mut layout, "Datenschutzhinweise", acknowledged.as_deref());
    let channels = data
        .contact_channels
        .iter()
        .map(|channel| match channel.as_str() {
            "email" => "E-Mail",
            "phone" => "Telefon",
            "messenger" => "Messenger",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(", ");
    let channels = if paper && channels.is_empty() {
        "[  ] E-Mail     [  ] Telefon     [  ] Messenger".to_string()
    } else {
        channels
    };
    field(&mut layout, "Kontaktwege", Some(channels.as_str()));

    section.heading(&mut layout, "Versicherung");
    admin_block(
        &mut layout,
        if organisation {
            "Wir versichern, dass die vorstehenden Angaben vollständig und richtig sind. Ändern sie sich während der Geschäftsbeziehung, teilen wir dies GMED unverzüglich mit. Uns ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        } else {
            "Ich versichere, dass die vorstehenden Angaben vollständig und richtig sind. Ändern sie sich während der Geschäftsbeziehung, teile ich dies GMED unverzüglich mit. Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        },
        0.0,
        2.0,
    );
    let signer = if organisation {
        payer_signer_line(
            data.representative_first_name.as_deref(),
            data.representative_last_name.as_deref(),
            Some(payer_name.as_str()),
            data.representative_role.as_deref(),
        )
    } else {
        Some(person_name).filter(|name| !name.is_empty())
    };
    payer_signature_block(
        &mut layout,
        signer.as_deref().unwrap_or("____________________"),
        organisation.then_some(payer_name.as_str()),
    );
    Ok(finalize_generated_pdf(document, layout))
}

pub(super) fn build_patient_payer_statement_pdf(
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
