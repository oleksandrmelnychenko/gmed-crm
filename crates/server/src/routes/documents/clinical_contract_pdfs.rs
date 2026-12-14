use super::*;

pub(super) fn build_framework_contract_html(context: &GeneratedFrameworkContractContext) -> String {
    let title = context.title_override.clone().unwrap_or_else(|| {
        format!(
            "{} {}",
            translated_label(&context.language, "framework_contract_title"),
            context.patient_name
        )
    });
    let intro = context
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let closing = context
        .closing_note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let birth_date = context
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "n/a".to_string());
    let patient_title = context
        .patient_title
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("{} ", escape_html(value.trim())))
        .unwrap_or_default();

    let intro_section = intro
        .map(|value| {
            format!(
                "<section class=\"intro\"><h2>{}</h2><p>{}</p></section>",
                escape_html(translated_label(&context.language, "intro_heading")),
                escape_html(value)
            )
        })
        .unwrap_or_default();

    let conditions_markup = if context.conditions.is_empty() {
        String::new()
    } else {
        let mut markup = format!(
            "<section class=\"notes\"><h2>{}</h2><ul>",
            escape_html(translated_label(
                &context.language,
                "contract_conditions_heading"
            ))
        );
        for (key, value) in &context.conditions {
            markup.push_str(&format!(
                "<li><strong>{}:</strong> {}</li>",
                escape_html(key),
                escape_html(value)
            ));
        }
        markup.push_str("</ul></section>");
        markup
    };

    let terms_markup = if context.text_blocks.is_empty() && closing.is_none() {
        String::new()
    } else {
        let mut markup = format!(
            "<section class=\"notes\"><h2>{}</h2><ul>",
            escape_html(translated_label(
                &context.language,
                "contract_terms_heading"
            ))
        );
        for block in &context.text_blocks {
            markup.push_str(&format!("<li>{}</li>", escape_html(block)));
        }
        if let Some(closing) = closing {
            markup.push_str(&format!("<li>{}</li>", escape_html(closing)));
        }
        markup.push_str("</ul></section>");
        markup
    };

    let quote_section = if context.quote_number.is_none()
        && context.quote_total_gross.is_none()
        && context.line_items.is_empty()
        && context
            .quote_notes
            .as_deref()
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        String::new()
    } else {
        let services = if context.line_items.is_empty() {
            format!(
                "<p class=\"empty\">{}</p>",
                escape_html(translated_label(&context.language, "no_services"))
            )
        } else {
            let mut rows = String::new();
            for item in &context.line_items {
                let detail_line = [
                    Some(format!(
                        "{}: {}",
                        translated_label(&context.language, "service_quantity"),
                        item.quantity
                    )),
                    (!item.unit_price.trim().is_empty()).then(|| {
                        format!(
                            "{}: {}",
                            translated_label(&context.language, "service_unit_price"),
                            item.unit_price
                        )
                    }),
                    (!item.line_gross.trim().is_empty()).then(|| {
                        format!(
                            "{}: {}",
                            translated_label(&context.language, "service_total"),
                            item.line_gross
                        )
                    }),
                    item.vat_rate.as_ref().map(|vat| {
                        format!(
                            "{}: {}%",
                            translated_label(&context.language, "total_vat"),
                            vat
                        )
                    }),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
                rows.push_str(&format!(
                    "<article class=\"entry\"><div class=\"content\"><div class=\"headline\">{}</div>{}{}</div></article>",
                    escape_html(&item.description),
                    if detail_line.is_empty() {
                        String::new()
                    } else {
                        format!("<div class=\"meta\">{}</div>", escape_html(&detail_line))
                    },
                    item.notes
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(|value| {
                            format!(
                                "<div class=\"note\"><span>{}:</span> {}</div>",
                                escape_html(translated_label(&context.language, "appointment_notes")),
                                escape_html(value)
                            )
                        })
                        .unwrap_or_default()
                ));
            }
            format!("<div class=\"entries\">{rows}</div>")
        };

        format!(
            "<section class=\"day\"><h2>{quote_heading}</h2><div class=\"meta-grid\">
              <div class=\"meta-card\"><span class=\"label\">{quote_number_label}</span><strong>{quote_number}</strong></div>
              <div class=\"meta-card\"><span class=\"label\">{quote_valid_until_label}</span><strong>{quote_valid_until}</strong></div>
              <div class=\"meta-card\"><span class=\"label\">{total_net_label}</span><strong>{total_net}</strong></div>
              <div class=\"meta-card\"><span class=\"label\">{total_vat_label}</span><strong>{total_vat}</strong></div>
              <div class=\"meta-card\"><span class=\"label\">{total_gross_label}</span><strong>{total_gross}</strong></div>
            </div>
            {quote_notes}
            <section class=\"day\"><h3>{services_heading}</h3>{services}</section></section>",
            quote_heading = escape_html(translated_label(&context.language, "quote_heading")),
            quote_number_label = escape_html(translated_label(&context.language, "quote_number")),
            quote_number = escape_html(context.quote_number.as_deref().unwrap_or("n/a")),
            quote_valid_until_label = escape_html(translated_label(&context.language, "quote_valid_until")),
            quote_valid_until = escape_html(
                &context
                    .quote_valid_until
                    .map(|value| value.format("%d.%m.%Y").to_string())
                    .unwrap_or_else(|| "n/a".to_string()),
            ),
            total_net_label = escape_html(translated_label(&context.language, "total_net")),
            total_net = escape_html(context.quote_total_net.as_deref().unwrap_or("n/a")),
            total_vat_label = escape_html(translated_label(&context.language, "total_vat")),
            total_vat = escape_html(context.quote_total_vat.as_deref().unwrap_or("n/a")),
            total_gross_label = escape_html(translated_label(&context.language, "total_gross")),
            total_gross = escape_html(context.quote_total_gross.as_deref().unwrap_or("n/a")),
            quote_notes = context
                .quote_notes
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| format!("<div class=\"note\">{}</div>", escape_html(value)))
                .unwrap_or_default(),
            services_heading = escape_html(translated_label(&context.language, "services_heading")),
            services = services,
        )
    };

    format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><meta charset=\"utf-8\" /><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" /><title>{title}</title><style>
        :root {{ color-scheme: light; }}
        * {{ box-sizing: border-box; }}
        body {{ margin: 0; background: #e8eef5; color: #0f172a; font-family: Georgia, 'Times New Roman', serif; }}
        main {{ max-width: 960px; margin: 0 auto; padding: 28px; }}
        .sheet {{ background: #fff; border-radius: 24px; padding: 32px; box-shadow: 0 18px 60px rgba(15, 23, 42, 0.12); }}
        .badge {{ display: inline-block; border-radius: 999px; background: #dbeafe; color: #1d4ed8; padding: 6px 12px; font: 600 12px/1.2 Arial, sans-serif; text-transform: uppercase; letter-spacing: 0.08em; }}
        h1 {{ margin: 18px 0 10px; font-size: 34px; line-height: 1.15; }}
        h2 {{ margin: 0 0 10px; font-size: 18px; line-height: 1.3; }}
        h3 {{ margin: 0 0 14px; font-size: 22px; line-height: 1.25; }}
        p {{ margin: 0; line-height: 1.6; }}
        .meta-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 14px; margin-top: 22px; }}
        .meta-card {{ border: 1px solid #d7dee7; border-radius: 18px; padding: 14px 16px; background: #f8fafc; }}
        .meta-card .label {{ display: block; margin-bottom: 6px; color: #475569; font: 600 11px/1.2 Arial, sans-serif; text-transform: uppercase; letter-spacing: 0.08em; }}
        .intro, .notes {{ margin-top: 24px; padding: 20px 22px; border-radius: 20px; background: #f8fafc; border: 1px solid #d7dee7; }}
        .notes ul {{ margin: 0; padding-left: 22px; }}
        .notes li + li {{ margin-top: 10px; }}
        .day {{ margin-top: 28px; padding-top: 20px; border-top: 1px solid #e2e8f0; }}
        .entries {{ display: grid; gap: 14px; }}
        .entry {{ padding: 16px 18px; border-radius: 18px; background: #f8fafc; border: 1px solid #d7dee7; }}
        .headline {{ font-weight: 700; font-size: 18px; line-height: 1.35; }}
        .meta {{ margin-top: 8px; color: #475569; font: 500 13px/1.5 Arial, sans-serif; }}
        .note {{ margin-top: 10px; color: #334155; font: 400 14px/1.55 Arial, sans-serif; }}
        .note span {{ font-weight: 700; }}
        .footer {{ margin-top: 28px; color: #64748b; font: 500 12px/1.5 Arial, sans-serif; }}
        .empty {{ margin-top: 18px; color: #64748b; font: 500 15px/1.5 Arial, sans-serif; }}
        @media print {{
          body {{ background: #fff; }}
          main {{ max-width: none; padding: 0; }}
          .sheet {{ box-shadow: none; border-radius: 0; padding: 0; }}
        }}
        </style></head><body><main><div class=\"sheet\"><div class=\"badge\">{draft_badge}</div><h1>{title}</h1><div class=\"meta-grid\">
        <div class=\"meta-card\"><span class=\"label\">{created_on}</span><strong>{created_value}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{patient_id_label}</span><strong>{patient_pid}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{birth_date_label}</span><strong>{birth_date}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{contract_number_label}</span><strong>{contract_number}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{contract_status_label}</span><strong>{contract_status}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{valid_from_label}</span><strong>{valid_from}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">{signed_at_label}</span><strong>{signed_at}</strong></div>
        </div>
        <div class=\"meta-grid\">
        <div class=\"meta-card\"><span class=\"label\">Patient</span><strong>{patient_title}{patient_name}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">Order</span><strong>{order_number}</strong></div>
        <div class=\"meta-card\"><span class=\"label\">Template</span><strong>{auto_name}</strong></div>
        </div>
        {intro_section}
        <section class=\"day\"><h2>{contract_data_heading}</h2></section>
        {quote_section}
        {conditions_markup}
        {terms_markup}
        <div class=\"footer\">{generated_footer}: {generated_at}</div>
        </div></main></body></html>",
        lang = escape_html(&context.language),
        title = escape_html(&title),
        draft_badge = escape_html(translated_label(&context.language, "draft_badge")),
        created_on = escape_html(translated_label(&context.language, "created_on")),
        created_value = escape_html(&crate::app_time::local(context.generated_at).format("%d.%m.%Y").to_string()),
        patient_id_label = escape_html(translated_label(&context.language, "patient_id")),
        patient_pid = escape_html(&context.patient_pid),
        birth_date_label = escape_html(translated_label(&context.language, "birth_date")),
        birth_date = escape_html(&birth_date),
        contract_number_label = escape_html(translated_label(&context.language, "contract_number")),
        contract_number = escape_html(&context.contract_number),
        contract_status_label = escape_html(translated_label(&context.language, "contract_status")),
        contract_status = escape_html(&context.contract_status),
        valid_from_label = escape_html(translated_label(&context.language, "valid_from")),
        valid_from = escape_html(&context.valid_from.map(|value| value.format("%d.%m.%Y").to_string()).unwrap_or_else(|| "n/a".to_string())),
        signed_at_label = escape_html(translated_label(&context.language, "signed_at")),
        signed_at = escape_html(&context.signed_at.map(|value| value.format("%d.%m.%Y %H:%M UTC").to_string()).unwrap_or_else(|| "n/a".to_string())),
        patient_title = patient_title,
        patient_name = escape_html(&context.patient_name),
        order_number = escape_html(context.order_number.as_deref().unwrap_or("n/a")),
        auto_name = escape_html(&context.auto_name),
        intro_section = intro_section,
        contract_data_heading = escape_html(translated_label(&context.language, "contract_data_heading")),
        quote_section = quote_section,
        conditions_markup = conditions_markup,
        terms_markup = terms_markup,
        generated_footer = escape_html(translated_label(&context.language, "generated_footer")),
        generated_at = escape_html(&context.generated_at.to_rfc3339()),
    )
}

pub(super) fn fc_paragraph_heading(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block(text, 13.0, true, 0.0, TreatmentPlanPdfColor::Body, 4.0, 2.0);
}

pub(super) fn fc_body(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block_justified(
        text,
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        2.0,
    );
}

pub(super) fn fc_subhead(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block(text, 11.0, true, 4.0, TreatmentPlanPdfColor::Body, 1.5, 0.5);
}

pub(super) fn fc_bullet(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block_justified(
        &format!("•  {text}"),
        11.0,
        false,
        8.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
}

pub(super) fn fc_patient_salutation_name(context: &GeneratedFrameworkContractContext) -> String {
    DocPartyBlock {
        name: context.patient_name.clone(),
        salutation: context.patient_salutation.clone(),
        birth_date: context.birth_date,
        ..DocPartyBlock::default()
    }
    .name_with_salutation_declined()
}

pub(super) fn fc_agency_person(agency: &AgencyContractSettings) -> String {
    agency_responsible_person(agency).to_string()
}

pub(super) fn agency_legal_identity(agency: &AgencyContractSettings) -> String {
    let mut parts = vec![adult_legal_agency_identity(agency)];
    if let Some(birth_date) = agency.principal_birth_date {
        parts.push(format!("geb. am {}", birth_date.format("%d.%m.%Y")));
    }
    if let Some(address) = agency
        .address
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(address.to_string());
    }
    parts.join(", ")
}

pub(super) fn fc_body_tight(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block(
        text,
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.5,
    );
}

pub(super) fn build_framework_contract_pdf(
    context: &GeneratedFrameworkContractContext,
    fallback_document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let document_reference = legal_document_reference(
        Some(context.contract_number.as_str()),
        fallback_document_reference,
    );
    let mut layout = legal_document_pdf_layout(&document_reference, &context.agency, regular, bold);

    let effective_date_str = fmt_de_date(context.effective_date);

    layout.text_block_centered(
        "RAHMENDIENSTLEISTUNGSVERTRAG",
        20.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        4.0,
    );

    fc_body(&mut layout, "zwischen");
    if context.contracting.parents_contract() {
        for (index, representative) in context.contracting.representatives.iter().enumerate() {
            if index > 0 {
                fc_body_tight(&mut layout, "und");
            }
            layout.text_block(
                &representative.name_with_salutation_declined(),
                11.0,
                true,
                0.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                0.5,
            );
            if let Some(birth) = representative.birth_date {
                fc_body_tight(
                    &mut layout,
                    &format!("geb. am {}", birth.format("%d.%m.%Y")),
                );
            }
            for line in representative.address_lines() {
                fc_body_tight(&mut layout, &line);
            }
            if let Some(email) = representative.email.as_deref() {
                fc_body_tight(&mut layout, &format!("Email: {email}"));
            }
            if let Some(phone) = representative
                .phone
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                fc_body_tight(&mut layout, &format!("Tel.: {phone}"));
            }
        }
        let patient = DocPartyBlock {
            name: context.patient_name.clone(),
            salutation: context.patient_salutation.clone(),
            birth_date: context.birth_date,
            ..DocPartyBlock::default()
        };
        for line in context.contracting.beneficiary_lines(&patient) {
            fc_body_tight(&mut layout, &line);
        }
    } else {
        layout.text_block(
            &fc_patient_salutation_name(context),
            11.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            0.5,
        );
        if let Some(birth) = context.birth_date {
            fc_body_tight(
                &mut layout,
                &format!("geb. am {}", birth.format("%d.%m.%Y")),
            );
        }
        if let Some(address) = context
            .patient_address
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            fc_body_tight(&mut layout, address);
        }
        if let Some(email) = context
            .patient_email
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            fc_body_tight(&mut layout, &format!("Email: {email}"));
        }
        if let Some(phone) = context
            .patient_phone
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            fc_body_tight(&mut layout, &format!("Tel.: {phone}"));
        }
        if let Some(line) = context.contracting.represented_by_line() {
            fc_body_tight(&mut layout, &line);
        }
    }
    layout.text_block(
        context.contracting.role_line(),
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.5,
        2.0,
    );

    fc_body(&mut layout, "und");
    for (index, line) in agency_identity_profile_lines(&context.agency)
        .into_iter()
        .enumerate()
    {
        layout.text_block(
            &line,
            11.0,
            index == 0,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            0.5,
        );
    }
    if let Some(address) = agency_document_address(&context.agency).and_then(agency_address_line) {
        fc_body_tight(&mut layout, &address);
    }
    if let Some(email) = context
        .agency
        .email
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        fc_body_tight(&mut layout, &format!("Email: {email}"));
    }
    layout.text_block(
        "– nachfolgend „Auftragnehmer“ genannt –",
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.5,
        0.5,
    );
    layout.text_block(
        "– nachfolgend „Auftraggeber“ und „Auftragnehmer“ gemeinsam „Vertragsparteien“ genannt –",
        11.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.5,
        3.0,
    );

    layout.page_break();
    fc_paragraph_heading(&mut layout, "Präambel");
    fc_body(
        &mut layout,
        "Der Auftragnehmer bietet als Vermittler umfassende Service-Dienstleistungen im Bereich der Gesundheitsfürsorge und des Gesundheitstourismus für Patienten aus dem Ausland an, die eine medizinische Behandlung in Deutschland wünschen.",
    );
    fc_body(
        &mut layout,
        "Die nachfolgenden Bestimmungen regeln die Zusammenarbeit zwischen den Parteien.",
    );
    fc_body(
        &mut layout,
        "Zur besseren Lesbarkeit dieses Vertrages wird in diesem Vertrag das generische Maskulinum verwendet. Sämtliche Personenbezeichnungen gelten gleichermaßen für alle Geschlechter.",
    );

    fc_paragraph_heading(&mut layout, "§ 1 Vertragsgegenstand");
    let purpose = if context.contracting.parents_contract() {
        let child = context.patient_name.trim();
        let born = context
            .birth_date
            .map(|date| format!(", geb. am {},", date.format("%d.%m.%Y")))
            .unwrap_or_else(|| ",".to_string());
        if context.contracting.representatives.len() > 1 {
            format!(
                "Die Auftraggeber beabsichtigen, ihr Kind {child}{born} in Deutschland medizinisch untersuchen und behandeln zu lassen."
            )
        } else {
            format!(
                "Der Auftraggeber beabsichtigt, das Kind {child}{born} in Deutschland medizinisch untersuchen und behandeln zu lassen."
            )
        }
    } else {
        "Der Auftraggeber beabsichtigt, sich in Deutschland einer medizinischen Untersuchung und Behandlung zu unterziehen.".to_string()
    };
    fc_body(&mut layout, &purpose);
    fc_body(
        &mut layout,
        "Zu diesem Zweck schließen die Vertragsparteien diesen Vertrag. Dieser Vertrag gilt als Rahmendienstleistungsvertrag für alle künftigen Einzelaufträge.",
    );
    fc_body(
        &mut layout,
        "Die Beratungs- und Leistungspflichten im Rahmen dieses Dienstleistungsvertrags bestehen ausschließlich aufgrund und in den Grenzen der abgeschlossenen Einzelaufträge zu den jeweiligen Einzelsachverhalten. Die Einzelsachverhalte sind vom Auftraggeber, ausdrücklich mitzuteilen und fallweise inhaltlich – soweit erforderlich gemeinsam mit dem Auftragnehmer – zu definieren.",
    );
    fc_body(
        &mut layout,
        "Für das Zustandekommen eines Einzelauftrags ist die Annahme des Auftrags durch den Auftragnehmer erforderlich. Der Auftragnehmer behält sich vor, einen Einzelauftrag auch ohne Benennung des Grundes abzulehnen.",
    );
    layout.ensure_space(26.0);
    fc_body(
        &mut layout,
        "Die Erteilung und Annahme eines Einzelauftrags kann schriftlich unter Einbeziehung dieses Rahmendienstleistungsvertrags erfolgen. Die entsprechende Vorlage des Einzelauftrags wird separat als eigenes Dokument generiert und diesem Rahmendienstleistungsvertrag zugeordnet.",
    );
    fc_body(
        &mut layout,
        "Die Vertragsparteien sind darüber einig, dass die Beratungs- und Leistungspflichten von dem Auftragnehmer insbesondere wie folgt eingeschränkt sind:",
    );

    fc_subhead(
        &mut layout,
        "Individuelle Beratung und Informationsvermittlung:",
    );
    fc_bullet(
        &mut layout,
        "Ausführliche Beratungsgespräche zur Erfassung individueller Bedürfnisse und Wünsche",
    );
    fc_bullet(
        &mut layout,
        "Bereitstellung fundierter Informationen zu Behandlungsmöglichkeiten, Kliniken und Fachärzten",
    );

    fc_subhead(&mut layout, "Vermittlung und Koordination:");
    fc_bullet(
        &mut layout,
        "Herstellung von Kontakten zu führenden Kliniken, Laboren und spezialisierten Fachärzten",
    );
    fc_bullet(
        &mut layout,
        "Terminvereinbarungen und Koordination der Abläufe",
    );
    fc_bullet(
        &mut layout,
        "administrative Unterstützung bei der Zusammenstellung und Übermittlung medizinischer Unterlagen",
    );
    fc_bullet(
        &mut layout,
        "Koordination und Gewährleistung einer interdisziplinären Zusammenarbeit zwischen unterschiedlichen medizinischen Dienstleistern",
    );

    fc_subhead(&mut layout, "Concierge- und Lifestyle-Service");
    fc_bullet(&mut layout, "Reservierung in ausgewählten Restaurants");
    fc_bullet(&mut layout, "Organisation kultureller Aktivitäten");
    fc_bullet(&mut layout, "Stadtführungen und Freizeitangebote");
    fc_bullet(
        &mut layout,
        "Persönliche Betreuung rund um die Uhr, um individuelle Wünsche und Sonderanforderungen zu erfüllen",
    );

    fc_subhead(
        &mut layout,
        "Unterstützung bei der Einrichtung der digitalen Infrastruktur",
    );
    fc_bullet(
        &mut layout,
        "Unterstützung bei der Einrichtung der digitalen Infrastruktur, z.B. Mikrofon, Kamera, zur Teilnahme an einer Videosprechstunde",
    );
    fc_bullet(
        &mut layout,
        "Unterstützung beim Einwahlvorgang auf der Plattform der medizinischen Leistungserbringer",
    );

    fc_subhead(&mut layout, "Übersetzungs- und Dolmetscherdienste");
    fc_bullet(
        &mut layout,
        "Professionelle sprachliche Unterstützung zur Überwindung von Sprachbarrieren",
    );
    fc_bullet(
        &mut layout,
        "Bereitstellung von Übersetzern und Dolmetschern für den reibungslosen Informationsaustausch zwischen internationalen Patienten und medizinischem Fachpersonal",
    );
    fc_bullet(
        &mut layout,
        "Übersetzung von Arztbriefen, Befunden und anderen Unterlagen",
    );

    fc_subhead(&mut layout, "Nachbetreuung und Rehabilitationsmanagement");
    fc_bullet(
        &mut layout,
        "Koordination von Nachsorgeterminen und Rehabilitationsmaßnahmen",
    );
    fc_bullet(
        &mut layout,
        "Organisation von Follow-up-Beratungen zur nachhaltigen Unterstützung des Genesungsprozesses (auch bei unseren Kooperationspartnern im Heimatland)",
    );

    fc_subhead(&mut layout, "Kostenkontrolle");
    fc_bullet(&mut layout, "Überwachung der Abrechnungsrichtigkeit;");
    fc_bullet(
        &mut layout,
        "Kostenübernahmen und Zahlungsabwicklung bei unterschiedlichen medizinischen Anbietern",
    );
    fc_bullet(
        &mut layout,
        "Kalkulation und Planung von voraussichtlichen Behandlungskosten, Anfrage von Kostenvoranschlägen bei den medizinischen Leistungserbringern",
    );

    fc_subhead(
        &mut layout,
        "Zeit- und kosteneffiziente Organisation der Behandlung",
    );
    fc_bullet(
        &mut layout,
        "Optimierung der Prozesse, um Wartezeiten zu minimieren und den Untersuchungs- und Behandlungsablauf zeit- und kosteneffizient zu gestalten",
    );
    fc_bullet(&mut layout, "Effizientes Ressourcenmanagement");

    fc_subhead(&mut layout, "Logistik und Reiseorganisation");
    fc_bullet(
        &mut layout,
        "Planung und Buchung von Flügen, Unterkünften und Transfers vor Ort",
    );
    fc_bullet(
        &mut layout,
        "Organisation eines kompletten Reise- und Transferservices für einen reibungslosen Ablauf",
    );

    layout.spacer(2.0);
    fc_body(
        &mut layout,
        "Die Vertragsparteien können jederzeit die Erbringung weiterer Leistungen vereinbaren. Sofern hierdurch weitere Kosten entstehen, wird der Auftragnehmer dem Auftraggeber einen neuen Kostenvoranschlag übermitteln, der der schriftlichen Annahme durch den Auftraggeber bedarf.",
    );
    fc_body(
        &mut layout,
        "Vorbehaltlich der Regelungen gemäß § 4 Abs. 4 wird der Auftragnehmer im Falle unvorhergesehener Umstände oder Hindernisse bei der Umsetzung der geplanten Abläufe auch dabei unterstützen, bedarfs- und situationsgerecht umzuplanen.",
    );
    fc_body(
        &mut layout,
        "Es wird klargestellt, dass es sich bei den Leistungen des Auftragnehmers nicht um medizinische Beratung zum Zwecke der Befunderhebung oder um sonstige medizinische Behandlungsleistungen handelt.",
    );
    fc_body(
        &mut layout,
        "Die Beratungsleistungen des Auftragnehmers beschränken sich auf die Bedarfsermittlung und die Beratung hinsichtlich der Erreichung der gemäß § 1 Absatz 6 definierten Leistungen damit die medizinische Versorgung in Deutschland für den Auftraggeber bestmöglich in die Wege geleitet werden kann.",
    );
    fc_body(
        &mut layout,
        "Die Organisation- und Koordination von Terminen erfolgt in Abstimmung mit dem Auftragnehmer entsprechend der jeweiligen Verfügbarkeiten der medizinischen Leistungserbringer und Einrichtungen. Eine Gewähr für die Einhaltung von Wunschterminen kann nicht übernommen werden; auf die Dauer von Wartezeiten hat der Auftragnehmer keinen Einfluss.",
    );

    fc_paragraph_heading(&mut layout, "§ 2 Vergütung");
    fc_body(
        &mut layout,
        "Die Vergütung für die erbrachten Leistungen richtet sich nach den tatsächlich angefallenen Kosten nach Maßgabe des in jedem neuen Auftrag (Einzelauftrag) zur Verfügung gestellten Vergütungsvereinbarungs und Kostenvoranschlags.",
    );
    fc_body(
        &mut layout,
        &framework_contract_additional_costs_clause(context.cost_threshold.as_deref()),
    );
    fc_body(
        &mut layout,
        "Kosten für Leistungen Dritter sind entweder direkt gegenüber den Dritten oder -im Fall der Kostenübernahme durch den Auftragnehmer- in der Höhe der jeweiligen Rechnungsbeträge an den Auftraggeber zu zahlen.",
    );
    fc_body(
        &mut layout,
        "Nach Beendigung des Auftrags (Einzelauftrags) stellt der Auftragnehmer eine Rechnung über die fällige Vergütung. Der Auftraggeber ist mit der Erstellung der Rechnung in Textform und mit der Versendung der Rechnung auf digitalem Wege einverstanden.",
    );
    fc_body(
        &mut layout,
        "Die Vergütung und Auslagen sind nach Rechnungszugang binnen 14 Tagen zur Zahlung fällig. Eingehende Geldbeträge werden vorab zur Deckung der jeweils fälligen Vergütung und Auslagen verrechnet.",
    );
    fc_body(
        &mut layout,
        "Eine Aufrechnung mit Gegenansprüchen ist nur zulässig, wenn diese Ansprüche unstreitig oder rechtskräftig festgestellt sind. Das Recht des Auftraggebers zur Aufrechnung besteht uneingeschränkt, soweit die aufgerechnete Forderung mit der Hauptforderung synallagmatisch verknüpft ist.",
    );
    fc_body(
        &mut layout,
        "Macht der Auftraggeber von einem Leistungsverweigerungsrecht bzw. Zurückbehaltungsrecht Gebrauch, so ist der Auftragnehmer berechtigt, die Geltendmachung dieses Zurückbehaltungsrechts durch Sicherheitsleistung in Höhe des geforderten Betrags abzuwenden. Die Kosten der Sicherheit sind vom Auftragnehmer zu tragen, wenn die Ausübung des Zurückbehaltungsrechts nicht berechtigt war.",
    );

    fc_paragraph_heading(&mut layout, "§ 3 Vertraulichkeit");
    fc_body(
        &mut layout,
        "Die Vertragsparteien verpflichten sich, sämtliche im Rahmen dieses Vertrages bekannt gewordenen vertraulichen Informationen streng vertraulich zu behandeln und nicht ohne ausdrückliche Zustimmung der informationsgebenden Vertragspartei an Dritte weiterzugeben. Mitarbeitende des Auftragnehmers sind keine Dritten im Sinne dieses Vertrags.",
    );
    fc_body(
        &mut layout,
        "Die Vertragsparteien sind sich einig, dass es im Rahmen der Leistungserbringung erforderlich sein kann, dass der Auftraggeber dem Auftragnehmer personenbezogene und medizinische Daten wie Personalausweiskopien, Reisepasskopien, Vorbefunde, Laborbefunde, Bilddaten, ärztliche und medizinische Dokumentation, Kostenvoranschläge, Rechnungen, Quittungen, Behandlungsverträge, Leistungsverträge, Arzt- und Krankenhausberichte zur Verfügung stellt und der Auftragnehmer diese Informationen im Rahmen und zum Zwecke des Vertrages bearbeitet, speichert, und insbesondere an behandelnde Ärzte, Krankenhäuser, Labore und andere medizinische Einrichtungen, Dolmetscher, Übersetzer oder Gutachter übermittelt. Die Vertragsparteien sind sich darüber bewusst, dass die vorgenannten Informationen Rückschlüsse auf Diagnosen, medizinische Untersuchungen, medizinische Zustände abgeschlossene oder noch andauernde Behandlungen zulassen oder solche Informationen enthalten können und daher besonders sensibel sind und der Umgang besonderer Sorgfalt bedarf.",
    );
    fc_body(
        &mut layout,
        "Der Auftraggeber erklärt gegenüber dem Auftragnehmer sein Einverständnis zur Übermittlung der erforderlichen Informationen an die Ärzte, Krankenhäuser, Labore, medizinische Einrichtungen, Apotheken sowie die beauftragten Dolmetscher, Übersetzer oder Gutachter.",
    );
    fc_body(
        &mut layout,
        "Der Auftraggeber wird die schweigepflichtigen Personen, insbesondere Ärzte, Angehörige anderer Heilberufe sowie andere Personen, die im Rahmen der Durchführung dieses Vertrags mit der Verarbeitung vertraulicher Informationen betraut sind, gegenüber dem Auftragnehmer von ihrer Schweigepflicht entbinden. Gleichzeitig wird er den Auftragnehmer gegenüber den Leistungserbringern und Einrichtungen von seiner Verschwiegenheitspflicht entbinden.",
    );
    fc_body(
        &mut layout,
        "Die in den vorherigen Absätzen genannten Erklärungen erfolgen schriftlich in einem separaten Dokument und sind jederzeit widerrufbar.",
    );

    fc_paragraph_heading(&mut layout, "§ 4 Gewährleistung & Haftung");
    fc_body(
        &mut layout,
        "Der Auftragnehmer übernimmt keine Gewähr für die Qualität, Richtigkeit oder die Wirksamkeit der vermittelten Behandlungs- und Gesundheitsleistungen. Alle Informationen und Empfehlungen, die im Rahmen der Vermittlung gegeben werden, dienen ausschließlich Informationszwecken und stellen keine medizinische Beratung dar.",
    );
    fc_body(
        &mut layout,
        "Die Haftung des Auftragnehmers für Schäden, die aus oder im Zusammenhang mit den geschuldeten Leistungen entstehen, ist, außer in Fällen der Verletzung des Lebens und der Gesundheit sowie in sonstigen Fällen zwingender gesetzlicher Haftung, auf Vorsatz und grobe Fahrlässigkeit beschränkt. Eine weitergehende Haftung, insbesondere für mittelbare Schäden, Folgeschäden oder entgangenen Gewinn, ist ausgeschlossen.",
    );
    fc_body(
        &mut layout,
        "Der Auftragnehmer haftet nicht für Handlungen oder Unterlassungen der vermittelten Ärzte, Therapeuten und sonstiger Dritter, die an der medizinischen Behandlung und Betreuung des Auftraggebers beteiligt werden oder sonst im Rahmen der Vertragsdurchführung tätig werden. Der Auftraggeber stellt den Auftragnehmer ferner von allen Ansprüchen Dritter frei, die im Zusammenhang mit den vermittelten Behandlungsleistungen entstehen.",
    );
    fc_body(
        &mut layout,
        "Der Auftragnehmer haftet nicht für Ausfälle der medizinischen Leistungserbringer und Einrichtungen oder für Hindernisse in der Durchführung der vermittelten Leistungen gemäß § 1 Abs. 6 dieses Vertrags. Dies umfasst insbesondere, aber nicht ausschließlich, Schäden durch Verspätungen, Ausfälle, Änderungen der Reiseroute oder sonstige Unannehmlichkeiten, die durch Reiseveranstalter, Transportunternehmen oder andere Dritte verursacht werden. Der Auftragnehmer haftet nicht für Schäden oder Verluste, die durch Umstände verursacht werden, auf die der Auftragnehmer keinen Einfluss hat. Dazu gehören unter anderem höhere Gewalt, Naturkatastrophen, politische Unruhen, Streiks, Epidemien oder behördliche Maßnahmen.",
    );

    fc_paragraph_heading(
        &mut layout,
        "§ 5 Nutzung von Online-Diensten und Telemedien",
    );
    fc_body(
        &mut layout,
        "Zur Durchführung einer störungsfreien Videosprechstunde hat der Auftraggeber sicherzustellen, dass er sich zu diesem Zweck in einem geschlossenen und ruhigen Raum mit guten Lichtverhältnissen befindet sowie über geeignete Technik, insbesondere über einen sicheren und schnellen Internetzugang verfügt. Sind die Bedingungen nicht geeignet, kann der Auftragnehmer oder die behandelnde Person die Videosprechstunde abbrechen. Die Kosten, die hierdurch und bei einem etwaigen erneuten Durchführungsversuch entstehen, hat der Auftraggeber zu tragen.",
    );
    fc_body(
        &mut layout,
        "Im Falle der Vermittlung von telemedizinischen Diensten wie Videosprechstunden, übernimmt der Auftragnehmer keine Gewähr dafür, dass die Nutzung des vermittelten Dienstes oder Teile davon immer und vollumfänglich von jedem Ort gleichermaßen verfügbar ist. Auf die Qualität der durch den Auftraggeber genutzten Internetverbindung oder dessen technische Ausstattung hat der Auftragnehmer keinen Einfluss. Für Hindernisse, die aus der Risikosphäre des Auftraggebers stammen, steht der Auftragnehmer nicht ein. Der Auftragnehmer wird sich im Bedarfsfalle bemühen, den Auftragnehmer bei der Problemanalyse und -behebung zu unterstützen.",
    );
    fc_body(
        &mut layout,
        "Die Entscheidung, ob die Behandlung im Rahmen einer Videosprechstunde oder mithilfe sonstiger Telemedien durchgeführt werden kann, obliegt ausschließlich dem medizinischen Leistungserbringer oder der Einrichtung.",
    );
    fc_body(
        &mut layout,
        "Ton- und Videoaufnahmen durch die an der Videosprechstunde Teilnehmenden dürfen nur mit vorheriger schriftlicher Genehmigung aller teilnehmenden Personen angefertigt werden. Es wird darauf hingewiesen, dass ein Zuwiderhandeln rechtliche Konsequenzen nach sich ziehen kann. Hierfür übernimmt der Auftragnehmer keine Verantwortung.",
    );
    fc_body(
        &mut layout,
        "Im Übrigen gelten die Nutzungsbedingungen des jeweiligen Plattformbetreibers ergänzend.",
    );

    fc_paragraph_heading(&mut layout, "§ 6 Vertragslaufzeit & Kündigung");
    fc_body(
        &mut layout,
        &format!(
            "Der Vertrag tritt zum {} mit Unterzeichnung der Vertragsparteien in Kraft und wird auf unbefristete Dauer geschlossen.",
            effective_date_str
        ),
    );
    fc_body(
        &mut layout,
        "Der Vertrag kann von beiden Seiten jederzeit fristlos gekündigt werden.",
    );
    fc_body(
        &mut layout,
        "Eine Kündigung bedarf zu ihrer Wirksamkeit der Schriftform i.S.d. § 126 BGB bzw. der elektronischen Form i.S.d. § 126a BGB Die Kündigung in Textform gem. § 126b BGB ist ausgeschlossen.",
    );
    fc_body(
        &mut layout,
        "Im Falle einer Kündigung erfolgt eine Abrechnung über die tatsächlich angefallenen Leistungen und Nebenkosten/Aufwendungen. Als Abrechnungsgrundlage dient hierbei der dem Vertrag bzw. Einzelauftrag zugrundeliegende Kostenvoranschlag sowie die Rechnungsunterlagen der zum Zwecke des Vertrags bzw. Einzelauftrags eingebundenen Dritten.",
    );

    fc_paragraph_heading(&mut layout, "§ 7 Sprache & anwendbares Recht");
    fc_body(
        &mut layout,
        "Dieser Vertrag unterliegt ausschließlich deutschem Recht.",
    );
    fc_body(
        &mut layout,
        "Die deutsche Fassung dieses Vertrags ist die einzig verbindliche Version für die Auslegung und Anwendung dieses Vertrags. Übersetzungen in andere Sprachen dienen lediglich zu Informationszwecken und entfalten keine rechtliche Wirkung. Im Falle von Unstimmigkeiten oder Auslegungsfragen ist ausschließlich die deutsche Version maßgeblich.",
    );

    fc_paragraph_heading(&mut layout, "§ 8 Erfüllungsort");
    fc_body(
        &mut layout,
        "Erfüllungsort für sämtliche Leistungen des Auftragsnehmers ist der Sitz des Auftragnehmers, München, sofern der Vertrag nichts Abweichendes vorsieht. Sofern die vereinbarten Leistungen ein Tätigwerden des Auftragnehmers außerhalb seiner Geschäftsräume erfordert, so ist der Erfüllungsort gleichwohl am Sitz des Auftragnehmers.",
    );

    fc_paragraph_heading(&mut layout, "§ 9 Änderungen & Ergänzungen");
    fc_body(
        &mut layout,
        "Änderungen und Ergänzungen dieses Vertrags bedürfen der Schriftform. Dies gilt auch für diese Schriftformvereinbarung.",
    );

    fc_paragraph_heading(&mut layout, "§ 10 Salvatorische Klausel");
    fc_body(
        &mut layout,
        "Sollten einzelne Bestimmungen dieses Vertrages ganz oder teilweise unwirksam sein oder werden, so wird hierdurch die Wirksamkeit der übrigen Bestimmungen nicht berührt. Anstelle der unwirksamen Bestimmung gilt diejenige wirksame Bestimmung als vereinbart, die dem Sinn und Zweck der unwirksamen Bestimmung am nächsten kommt.",
    );

    fc_paragraph_heading(&mut layout, "§ 11 Bestandteile des Vertrages und Rangfolge");
    fc_body(
        &mut layout,
        "Die nachfolgenden Anlagen sind integraler Bestandteil des Vertrags:",
    );
    let minor = context.contracting.for_child();
    let annexes: &[&str] = if minor {
        &[
            "Anlage 1 und 2:  Einverständniserklärung zur Datenübermittlung und Schweigepflichtsentbindung (eine gemeinsame Erklärung für das Kind)",
            "Anlage 3:  Informationsblatt zum Datenschutz",
        ]
    } else {
        &[
            "Anlage 1:  Einverständnis zur Datenübermittlung",
            "Anlage 2:  Schweigepflichtsentbindung",
            "Anlage 3:  Informationsblatt zum Datenschutz",
        ]
    };
    for line in annexes {
        layout.text_block(
            line,
            11.0,
            false,
            8.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            1.0,
        );
    }
    fc_body(
        &mut layout,
        "Im Falle von Widersprüchen gelten die Vertragsdokumente in oben genannter Rangfolge.",
    );

    layout.spacer(4.0);
    let agency_signature_name = agency_legal_name(&context.agency);
    contract_signature_rows(
        &mut layout,
        &context.contracting.signers(&context.patient_name),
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

    Ok(finalize_generated_pdf(document, layout))
}

pub(super) fn visa_invitation_patient_reference(
    context: &GeneratedVisaInvitationContext,
) -> String {
    let name = context.patient.name_last_comma_first();
    let salutation = appointment_nominative_salutation(&context.patient);
    if salutation.is_empty() {
        name
    } else {
        format!("{salutation} {name}")
    }
}

pub(super) async fn resolved_passport(
    state: &AppState,
    patient_id: Uuid,
    bindings: &DocumentBindingOverrides,
) -> Result<(Option<String>, Option<NaiveDate>), axum::response::Response> {
    let stored = sqlx::query_as::<_, (Option<String>, Option<NaiveDate>)>(
        "SELECT passport_number, passport_expiry FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %patient_id, "load patient passport");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the patient's passport",
        )
    })?
    .unwrap_or_default();
    let number = bindings
        .passport_number
        .clone()
        .filter(|value| !value.trim().is_empty());
    Ok((
        number.or(stored.0),
        bindings.passport_valid_until.or(stored.1),
    ))
}

pub(super) fn visa_invitation_birth_clause(context: &GeneratedVisaInvitationContext) -> String {
    context
        .birth_date
        .map(|value| format!(", geb. am {}", value.format("%d.%m.%Y")))
        .unwrap_or_default()
}

pub(super) fn visa_invitation_passport_clause(context: &GeneratedVisaInvitationContext) -> String {
    let passport_number = context
        .passport_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("____________");
    let passport_valid_until = context
        .passport_valid_until
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "____________".to_string());
    format!(", Reisepass Nr.: {passport_number}, gültig bis {passport_valid_until}")
}

pub(super) fn visa_invitation_clinic_list(clinics: &[ClinicInput]) -> Option<String> {
    let items = clinics
        .iter()
        .filter_map(|clinic| {
            let name = clinic.name.trim();
            if name.is_empty() {
                return None;
            }
            let address = clinic
                .address
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            Some(match address {
                Some(address) => format!("{name} ({address})"),
                None => name.to_string(),
            })
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        None
    } else {
        Some(items.join(", "))
    }
}

pub(super) fn visa_invitation_contact_line(context: &GeneratedVisaInvitationContext) -> String {
    let phones = context
        .contact_phones
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            context
                .agency
                .phone
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        });
    match phones {
        Some(phones) => {
            format!("Für Rückfragen stehen wir Ihnen gerne zur Verfügung unter {phones}.")
        }
        None => "Für Rückfragen stehen wir Ihnen gerne zur Verfügung.".to_string(),
    }
}

pub(super) fn visa_invitation_summary_lines(
    context: &GeneratedVisaInvitationContext,
) -> Vec<String> {
    let mut lines = Vec::new();
    let patient_line = match context.language.as_str() {
        "uk" | "en" => match context
            .patient_title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(title_prefix) => format!("{title_prefix} {}", context.patient_name),
            None => context.patient_name.clone(),
        },
        _ => visa_invitation_patient_reference(context),
    };

    match context.language.as_str() {
        "uk" => {
            lines.push(format!(
                "Цим листом підтверджується, що {patient_line} запрошено до медичної координації та консультації{}.",
                context
                    .provider_name
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .map(|value| format!(" з {}", value))
                    .unwrap_or_default()
            ));
            if let Some(appointment_date) = context.appointment_date {
                let mut appointment_line = format!(
                    "Запланований візит: {}",
                    format_localized_date(appointment_date, &context.language)
                );
                if let Some(appointment_time) = context.appointment_time {
                    appointment_line.push_str(&format!(" о {}", appointment_time.format("%H:%M")));
                }
                if let Some(location) = context
                    .location
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    appointment_line.push_str(&format!(" у {location}"));
                }
                lines.push(appointment_line);
            }
            if let Some(appointment_title) = context
                .appointment_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("Мета поїздки: {appointment_title}."));
            }
            if let Some(order_number) = context
                .order_number
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("Внутрішній номер координації: {order_number}."));
            }
            lines.push(
                "Лист призначений для подання до посольства або консульства в межах візової заяви."
                    .to_string(),
            );
        }
        "en" => {
            lines.push(format!(
                "This letter confirms that {patient_line} is invited for medical coordination and consultation{}.",
                context
                    .provider_name
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .map(|value| format!(" with {}", value))
                    .unwrap_or_default()
            ));
            if let Some(appointment_date) = context.appointment_date {
                let mut appointment_line = format!(
                    "Planned appointment: {}",
                    format_localized_date(appointment_date, &context.language)
                );
                if let Some(appointment_time) = context.appointment_time {
                    appointment_line.push_str(&format!(" at {}", appointment_time.format("%H:%M")));
                }
                if let Some(location) = context
                    .location
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    appointment_line.push_str(&format!(" in {location}"));
                }
                lines.push(appointment_line);
            }
            if let Some(appointment_title) = context
                .appointment_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("Purpose of travel: {appointment_title}."));
            }
            if let Some(order_number) = context
                .order_number
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("Internal coordination reference: {order_number}."));
            }
            lines.push(
                "This document is intended for submission to the embassy or consulate as part of the visa application."
                    .to_string(),
            );
        }
        _ => {
            lines.push(format!(
                "Hiermit bestätigen wir, dass {patient_line}{}{} zur medizinischen Koordination und Vorstellung{} eingeladen ist.",
                visa_invitation_birth_clause(context),
                visa_invitation_passport_clause(context),
                context
                    .provider_name
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .map(|value| format!(" bei {}", value))
                    .unwrap_or_default()
            ));
            if let Some(appointment_date) = context.appointment_date {
                let mut appointment_line = format!(
                    "Geplanter Termin: {}",
                    format_localized_date(appointment_date, &context.language)
                );
                if let Some(appointment_time) = context.appointment_time {
                    appointment_line.push_str(&format!(" um {}", appointment_time.format("%H:%M")));
                }
                if let Some(location) = context
                    .location
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    appointment_line.push_str(&format!(" in {location}"));
                }
                lines.push(appointment_line);
            }
            if let Some(appointment_title) = context
                .appointment_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("Zweck der Reise: {appointment_title}."));
            }
            if let Some(clinic_list) = visa_invitation_clinic_list(&context.clinics) {
                lines.push(format!("Vorgesehene Einrichtung(en): {clinic_list}."));
            }
            if let Some(order_number) = context
                .order_number
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("Interne Koordinationsnummer: {order_number}."));
            }
            lines.push(
                "Dieses Schreiben dient zur Vorlage bei Botschaft oder Konsulat im Rahmen des Visumantrags."
                    .to_string(),
            );
            lines.push(visa_invitation_contact_line(context));
        }
    }

    lines
}

pub(super) fn build_visa_invitation_html(context: &GeneratedVisaInvitationContext) -> String {
    let title = context.title_override.clone().unwrap_or_else(|| {
        format!(
            "{} {}",
            translated_label(&context.language, "visa_invitation_title"),
            context.patient_name
        )
    });
    let birth_date = context
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "n/a".to_string());
    let nationality = context
        .nationality
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "—".to_string());
    let residence_country = context
        .residence_country
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "—".to_string());
    let provider_name = context
        .provider_name
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "n/a".to_string());
    let doctor_name = context
        .doctor_name
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "n/a".to_string());

    let intro_section = context
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            format!(
                "<section class=\"intro\"><h2>{}</h2><p>{}</p></section>",
                escape_html(translated_label(&context.language, "intro_heading")),
                escape_html(value)
            )
        })
        .unwrap_or_default();

    let body_markup = visa_invitation_summary_lines(context)
        .into_iter()
        .map(|line| format!("<p>{}</p>", escape_html(&line)))
        .collect::<Vec<_>>()
        .join("");

    let closing_markup = context
        .closing_note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("<p>{}</p>", escape_html(value)))
        .unwrap_or_default();

    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\" /><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" /><title>{title}</title><style>
        :root {{ color-scheme: light; }}
        * {{ box-sizing: border-box; }}
        body {{ margin: 0; background: linear-gradient(180deg, #f8fafc 0%, #eef2ff 100%); color: #0f172a; font-family: Georgia, 'Times New Roman', serif; }}
        main {{ max-width: 900px; margin: 0 auto; padding: 28px; }}
        .sheet {{ background: white; border-radius: 26px; padding: 34px; box-shadow: 0 18px 60px rgba(15, 23, 42, 0.1); }}
        .badge {{ display: inline-block; border-radius: 999px; background: #e0f2fe; color: #075985; padding: 6px 12px; font: 700 12px/1.2 Arial, sans-serif; letter-spacing: 0.08em; text-transform: uppercase; }}
        h1 {{ margin: 16px 0 10px; font-size: 34px; line-height: 1.15; }}
        h2 {{ margin: 0 0 10px; font-size: 18px; line-height: 1.25; }}
        p {{ margin: 0; line-height: 1.65; }}
        .meta-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 14px; margin-top: 20px; }}
        .meta-card {{ border: 1px solid #dbe4ef; border-radius: 18px; background: #f8fafc; padding: 14px 16px; }}
        .meta-card .label {{ display: block; margin-bottom: 6px; color: #475569; font: 700 11px/1.2 Arial, sans-serif; text-transform: uppercase; letter-spacing: 0.08em; }}
        .intro, .body, .closing {{ margin-top: 24px; padding: 20px 22px; border-radius: 20px; border: 1px solid #dbe4ef; background: #ffffff; }}
        .body {{ display: grid; gap: 12px; background: #f8fafc; }}
        .footer {{ margin-top: 28px; color: #64748b; font: 500 12px/1.5 Arial, sans-serif; }}
        @media print {{
          body {{ background: #fff; }}
          main {{ max-width: none; padding: 0; }}
          .sheet {{ box-shadow: none; border-radius: 0; padding: 0; }}
        }}
        </style></head><body><main><div class=\"sheet\"><div class=\"badge\">{draft_badge}</div><h1>{title}</h1>
        <div class=\"meta-grid\">
          <div class=\"meta-card\"><span class=\"label\">{created_on}</span><strong>{created_value}</strong></div>
          <div class=\"meta-card\"><span class=\"label\">{patient_id_label}</span><strong>{patient_pid}</strong></div>
          <div class=\"meta-card\"><span class=\"label\">{birth_date_label}</span><strong>{birth_date}</strong></div>
          <div class=\"meta-card\"><span class=\"label\">{nationality_label}</span><strong>{nationality}</strong></div>
          <div class=\"meta-card\"><span class=\"label\">{residence_country_label}</span><strong>{residence_country}</strong></div>
          <div class=\"meta-card\"><span class=\"label\">{provider_label}</span><strong>{provider_name}</strong></div>
          <div class=\"meta-card\"><span class=\"label\">{doctor_label}</span><strong>{doctor_name}</strong></div>
        </div>
        {intro_section}
        <section class=\"body\">{body_markup}</section>
        {closing_section}
        <div class=\"footer\">{generated_footer}: {generated_at}</div>
        </div></main></body></html>",
        lang = escape_html(&context.language),
        title = escape_html(&title),
        draft_badge = escape_html(translated_label(&context.language, "draft_badge")),
        created_on = escape_html(translated_label(&context.language, "created_on")),
        created_value = escape_html(&crate::app_time::local(context.generated_at).format("%d.%m.%Y").to_string()),
        patient_id_label = escape_html(translated_label(&context.language, "patient_id")),
        patient_pid = escape_html(&context.patient_pid),
        birth_date_label = escape_html(translated_label(&context.language, "birth_date")),
        birth_date = escape_html(&birth_date),
        nationality_label = escape_html(translated_label(&context.language, "citizenship")),
        nationality = escape_html(&nationality),
        residence_country_label =
            escape_html(translated_label(&context.language, "residence_country")),
        residence_country = escape_html(&residence_country),
        provider_label = escape_html(translated_label(&context.language, "provider")),
        provider_name = escape_html(&provider_name),
        doctor_label = escape_html(translated_label(&context.language, "doctor")),
        doctor_name = escape_html(&doctor_name),
        intro_section = intro_section,
        body_markup = body_markup,
        closing_section = if closing_markup.is_empty() {
            String::new()
        } else {
            format!("<section class=\"closing\">{closing_markup}</section>")
        },
        generated_footer = escape_html(translated_label(&context.language, "generated_footer")),
        generated_at = escape_html(&context.generated_at.to_rfc3339()),
    )
}

pub(super) fn build_visa_invitation_pdf(
    context: &GeneratedVisaInvitationContext,
    document_reference: &str,
) -> Result<Vec<u8>, &'static str> {
    let mut document = PdfDocument::new(&context.auto_name);
    let (regular_handle, bold_handle) = add_unicode_pdf_fonts(&mut document)?;

    let title = context.title_override.clone().unwrap_or_else(|| {
        format!(
            "{} {}",
            translated_label(&context.language, "visa_invitation_title"),
            context.patient_name
        )
    });
    let birth_date = context
        .birth_date
        .map(|value| value.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "n/a".to_string());
    let mut layout = legal_document_pdf_layout(
        document_reference,
        &context.agency,
        regular_handle,
        bold_handle,
    );

    for line in agency_block_lines(&context.agency) {
        admin_block(&mut layout, &line, 0.0, 0.3);
    }
    layout.spacer(2.0);

    let recipient = context
        .recipient_block
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("An die Botschaft / das Konsulat");
    for line in recipient
        .lines()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        admin_block(&mut layout, line, 0.0, 0.3);
    }
    layout.spacer(2.0);

    let sign_place = context
        .sign_place
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(context.agency.sign_place.as_str());
    admin_block(
        &mut layout,
        &format!("{sign_place}, {}", fmt_de_date(context.sign_date)),
        0.0,
        3.0,
    );

    layout.text_block(
        &title,
        22.0,
        true,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        6.0,
    );

    let optional_line = |key: &str, value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| format!("{}: {value}", translated_label(&context.language, key)))
    };
    let lines = [
        Some(format!(
            "{}: {}",
            translated_label(&context.language, "created_on"),
            crate::app_time::local(context.generated_at).format("%d.%m.%Y")
        )),
        Some(format!(
            "{}: {}",
            translated_label(&context.language, "patient_id"),
            context.patient_pid
        )),
        Some(format!(
            "{}: {}",
            translated_label(&context.language, "birth_date"),
            birth_date
        )),
        optional_line("citizenship", context.nationality.as_deref()),
        optional_line("residence_country", context.residence_country.as_deref()),
    ];
    for line in lines.into_iter().flatten() {
        layout.text_block(
            &line,
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }

    if let Some(provider_name) = context
        .provider_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            &format!(
                "{}: {}",
                translated_label(&context.language, "provider"),
                provider_name
            ),
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }
    if let Some(doctor_name) = context
        .doctor_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            &format!(
                "{}: {}",
                translated_label(&context.language, "doctor"),
                doctor_name
            ),
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }
    if let Some(order_number) = context
        .order_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            &format!(
                "{}: {}",
                translated_label(&context.language, "order_number"),
                order_number
            ),
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Muted,
            0.0,
            1.0,
        );
    }

    if let Some(introduction) = context
        .introduction
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            translated_label(&context.language, "intro_heading"),
            13.0,
            true,
            0.0,
            TreatmentPlanPdfColor::Body,
            4.0,
            2.0,
        );
        layout.text_block(
            introduction,
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            3.0,
        );
    }

    for paragraph in visa_invitation_summary_lines(context) {
        layout.text_block(
            &paragraph,
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            0.0,
            3.0,
        );
    }

    if let Some(closing) = context
        .closing_note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        layout.text_block(
            closing,
            11.0,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            3.0,
            0.0,
        );
    }

    admin_block(&mut layout, "Mit freundlichen Grüßen,", 3.0, 8.0);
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

    let pages = layout.finish();
    let mut save_warnings: Vec<PdfWarnMsg> = Vec::new();
    let save_options = pdf_text_save_options();
    Ok(document
        .with_pages(pages)
        .save(&save_options, &mut save_warnings))
}
