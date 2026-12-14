use super::*;

pub(super) const AML_AUTOMATIC_BLACKLIST_REASON: &str =
    "Bezug zu einem Land der FATF-Liste der Hochrisiko-Jurisdiktionen";

pub(super) fn aml_country_ticks_of_uncounted_parents(
    aml: &AmlEnhancedDueDiligenceBindings,
    uncounted_parent_countries: &[String],
) -> bool {
    if uncounted_parent_countries.is_empty() || !aml.triggered_countries.is_empty() {
        return false;
    }
    let named: Vec<String> = aml
        .affected_third_country
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .filter_map(crate::risk::country_value_code)
        .collect();
    !named.is_empty()
        && named
            .iter()
            .all(|code| uncounted_parent_countries.contains(code))
}

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct AmlEnhancedDueDiligenceBindings {
    pub(super) risk_tier: Option<String>,
    #[serde(default)]
    pub(super) triggered_countries: Vec<String>,
    pub(super) internal_risk_analysis: bool,
    pub(super) individual_review: bool,
    pub(super) risk_reason: Option<String>,
    pub(super) asset_origin: Option<String>,
    #[serde(default)]
    pub(super) asset_origin_evidence: Vec<AmlAssetOriginEvidence>,
    pub(super) pep_contract_partner: bool,
    pub(super) pep_beneficial_owner: bool,
    pub(super) pep_office_function: Option<String>,
    pub(super) pep_asset_origin: Option<String>,
    #[serde(default)]
    pub(super) sanctions_links: Option<String>,
    pub(super) high_risk_country_transaction: bool,
    pub(super) high_risk_country_resident: bool,
    pub(super) affected_third_country: Option<String>,
    pub(super) additional_contract_partner_info: Option<String>,
    pub(super) additional_beneficial_owner_info: Option<String>,
    pub(super) intended_business_relationship_info: Option<String>,
    pub(super) contract_partner_asset_info: Option<String>,
    pub(super) beneficial_owner_asset_info: Option<String>,
    pub(super) transaction_reasons: Option<String>,
    pub(super) planned_asset_use: Option<String>,
    pub(super) manager_approval_name: Option<String>,
    pub(super) unusual_complex_or_large: bool,
    pub(super) unusual_pattern: bool,
    pub(super) no_lawful_purpose: bool,
    pub(super) investigation_results: Option<String>,
    pub(super) continuous_monitoring: Option<String>,
    pub(super) additional_measures: Option<String>,
    pub(super) reviewer_name: Option<String>,
    pub(super) review_date: Option<NaiveDate>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct AmlAssetOriginEvidence {
    pub(super) document_id: Uuid,
    #[serde(default)]
    pub(super) filename: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) uploaded_on: Option<NaiveDate>,
}

pub(super) const AML_ASSET_ORIGIN_EVIDENCE_ART: &str = "aml_asset_origin_evidence";
pub(super) const AML_ASSET_ORIGIN_EVIDENCE_ARTS: [&str; 3] = [
    AML_ASSET_ORIGIN_EVIDENCE_ART,
    crate::routes::lead_portal_intake::SELF_FUNDS_PROOF_KIND,
    crate::routes::lead_portal_intake::PAYER_UPLOAD_KINDS[1],
];
pub(super) const MAX_AML_ASSET_ORIGIN_EVIDENCE: usize = 20;

pub(super) async fn resolve_aml_asset_origin_evidence(
    state: &AppState,
    evidence: &mut Vec<AmlAssetOriginEvidence>,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    if evidence.is_empty() {
        return Ok(());
    }
    let mut ids: Vec<Uuid> = Vec::with_capacity(evidence.len());
    for item in evidence.iter() {
        if !ids.contains(&item.document_id) {
            ids.push(item.document_id);
        }
    }
    if ids.len() > MAX_AML_ASSET_ORIGIN_EVIDENCE {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many asset origin evidence documents",
        ));
    }
    let rows = sqlx::query(
        r#"SELECT id,
                  COALESCE(NULLIF(BTRIM(original_filename), ''), auto_name) AS filename,
                  created_at
           FROM documents
           WHERE id = ANY($1)
             AND art = ANY($4)
             AND file_deleted_at IS NULL
             AND (($2::uuid IS NOT NULL AND patient_id = $2)
               OR ($3::uuid IS NOT NULL AND lead_id = $3))"#,
    )
    .bind(&ids)
    .bind(patient_id)
    .bind(lead_id)
    .bind(&AML_ASSET_ORIGIN_EVIDENCE_ARTS[..])
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, ?patient_id, ?lead_id, "load asset origin evidence");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load asset origin evidence",
        )
    })?;
    let mut resolved = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(row) = rows
            .iter()
            .find(|row| row.try_get::<Uuid, _>("id").ok() == Some(id))
        else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Asset origin evidence document not found",
            ));
        };
        resolved.push(AmlAssetOriginEvidence {
            document_id: id,
            filename: row
                .try_get::<Option<String>, _>("filename")
                .ok()
                .flatten()
                .unwrap_or_default(),
            uploaded_on: row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .ok()
                .map(|created_at| crate::app_time::local(created_at).date_naive()),
        });
    }
    *evidence = resolved;
    Ok(())
}

#[derive(Deserialize, Serialize, Default, Clone)]
pub(super) struct ServiceLineInput {
    #[serde(default)]
    pub(super) description_items: Option<Vec<crate::service_description::ServiceDescriptionItem>>,
    pub(super) description: String,
    #[serde(default)]
    pub(super) fee: Option<String>,
    #[serde(default)]
    pub(super) quantity: Option<String>,
    #[serde(default)]
    pub(super) line_total: Option<String>,
    #[serde(default)]
    pub(super) vat_rate: Option<String>,
    #[serde(default)]
    pub(super) is_cost_passthrough: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) tax_profile_id: Option<Uuid>,
    #[serde(default)]
    pub(super) note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) unit_price: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) discount_percent: Option<Value>,
}

impl ServiceLineInput {
    pub(super) fn discounted_texts(&self) -> Result<Option<(String, String)>, &'static str> {
        let discount = money::discount_percent_input(self.discount_percent.as_ref())?;
        if discount <= Decimal::ZERO {
            return Ok(None);
        }
        if self.is_cost_passthrough == Some(true) {
            return Err("A pass-through cost cannot have a discount");
        }
        let price = match self.unit_price.as_ref() {
            Some(Value::String(text)) => parse_eur_decimal(text),
            Some(Value::Number(number)) => number.to_string().parse::<Decimal>().ok(),
            _ => None,
        }
        .filter(|price| *price >= Decimal::ZERO)
        .ok_or("A discounted service line needs its unit price")?;
        let quantity = self
            .quantity
            .as_deref()
            .and_then(|text| text.split_whitespace().next())
            .and_then(parse_eur_decimal)
            .filter(|quantity| *quantity > Decimal::ZERO)
            .ok_or("A discounted service line needs its quantity")?;
        let price = money::round_cents(price);
        let net = money::line_list_net(quantity, price)
            - money::line_discount_amount(quantity, price, discount);
        Ok(Some((
            crate::order_document_texts::discounted_line_price_label_de(
                price,
                "EUR",
                self.unit.as_deref().unwrap_or_default(),
                discount,
                Some(quantity),
            ),
            format_eur_decimal(net),
        )))
    }
}

#[derive(Deserialize, Serialize, Default, Clone)]
pub(super) struct ClinicInput {
    pub(super) name: String,
    #[serde(default)]
    pub(super) address: Option<String>,
}

pub(super) async fn gwg_sheet_signature_details(
    state: &AppState,
    document_id: Uuid,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let row = sqlx::query(
        "SELECT generated_template_id, art, generated_bindings FROM documents WHERE id = $1",
    )
    .bind(document_id)
    .fetch_one(&mut *conn)
    .await?;
    let template = row.try_get::<Option<String>, _>("generated_template_id")?;
    let art = row.try_get::<String, _>("art").unwrap_or_default();
    let bindings = row.try_get::<Option<Value>, _>("generated_bindings")?;
    let details = crate::routes::lead_representatives::SignatureDetails::of_document(
        template.as_deref(),
        &art,
        bindings.as_ref(),
    );
    let missing = crate::routes::lead_representatives::signature_details_missing(
        &mut conn,
        details,
        bindings.as_ref(),
        lead_id,
        patient_id,
        order_id,
    )
    .await?;
    let scope = match details {
        crate::routes::lead_representatives::SignatureDetails::PayerOrganisation => "payer",
        crate::routes::lead_representatives::SignatureDetails::PayerPerson => "payer_person",
        crate::routes::lead_representatives::SignatureDetails::Representative(_)
        | crate::routes::lead_representatives::SignatureDetails::Patient => "person",
        crate::routes::lead_representatives::SignatureDetails::Contract
        | crate::routes::lead_representatives::SignatureDetails::FormParent
        | crate::routes::lead_representatives::SignatureDetails::ConsentBothParents
        | crate::routes::lead_representatives::SignatureDetails::Nobody => "contract",
    };
    Ok(if missing.is_empty() {
        json!({ "missing": [] })
    } else {
        json!({ "missing": missing, "scope": scope })
    })
}

pub(super) fn aml_affected_country_text(value: &str) -> String {
    let parts = value
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    let names = parts
        .iter()
        .map(|part| {
            (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_alphabetic()))
                .then(|| german_iso_country_name(&part.to_ascii_uppercase()))
                .flatten()
        })
        .collect::<Option<Vec<_>>>();
    match names {
        Some(names) if !names.is_empty() => names.join(", "),
        _ => value.trim().to_string(),
    }
}

pub(super) fn aml_required_fields_missing(
    aml: &AmlEnhancedDueDiligenceBindings,
) -> Vec<&'static str> {
    let empty = |value: Option<&str>| value.map(str::trim).is_none_or(str::is_empty);
    let country_risk = matches!(aml.risk_tier.as_deref(), Some("blacklist" | "high_risk"))
        || !aml.triggered_countries.is_empty();
    let pep_risk = aml.pep_contract_partner || aml.pep_beneficial_owner;
    let mut fields = vec![
        ("riskReason", aml.risk_reason.as_deref(), true),
        (
            "managerApprovalName",
            aml.manager_approval_name.as_deref(),
            true,
        ),
        (
            "continuousMonitoring",
            aml.continuous_monitoring.as_deref(),
            true,
        ),
        ("reviewerName", aml.reviewer_name.as_deref(), true),
    ];
    fields.extend([
        (
            "affectedThirdCountry",
            aml.affected_third_country.as_deref(),
            country_risk,
        ),
        (
            "additionalContractPartnerInfo",
            aml.additional_contract_partner_info.as_deref(),
            country_risk,
        ),
        (
            "intendedBusinessRelationshipInfo",
            aml.intended_business_relationship_info.as_deref(),
            country_risk,
        ),
        (
            "contractPartnerAssetInfo",
            aml.contract_partner_asset_info.as_deref(),
            country_risk,
        ),
        (
            "transactionReasons",
            aml.transaction_reasons.as_deref(),
            country_risk,
        ),
        (
            "plannedAssetUse",
            aml.planned_asset_use.as_deref(),
            country_risk,
        ),
        (
            "pepOfficeFunction",
            aml.pep_office_function.as_deref(),
            pep_risk,
        ),
        ("pepAssetOrigin", aml.pep_asset_origin.as_deref(), pep_risk),
    ]);
    let mut missing = fields
        .into_iter()
        .filter(|(_, value, required)| *required && empty(*value))
        .map(|(key, _, _)| key)
        .collect::<Vec<_>>();
    if aml.review_date.is_none() {
        missing.push("reviewDate");
    }
    missing
}

pub(super) fn aml_binding_value(value: Option<&str>) -> &str {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("—")
}

pub(super) fn generated_order_reference<'a>(
    binding_override: Option<&'a str>,
    crm_order_number: Option<&'a str>,
) -> Option<&'a str> {
    binding_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            crm_order_number
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
}

pub(super) const AML_KEEP_TOGETHER_MAX_LINES: usize = 6;

pub(super) fn aml_keep_lines_together(
    layout: &mut TreatmentPlanPdfLayout,
    lines: usize,
    size_pt: f32,
    extra_mm: f32,
) {
    if lines <= AML_KEEP_TOGETHER_MAX_LINES {
        layout.ensure_space(lines as f32 * pdf_line_height_mm(size_pt, 1.45) + extra_mm);
    }
}

pub(super) fn aml_checkbox_line(layout: &mut TreatmentPlanPdfLayout, checked: bool, text: &str) {
    let text = format!("[{}]  {text}", if checked { "X" } else { " " });
    let lines = wrap_text_to_width_precise(&text, 10.0, layout.available_width(3.0)).len();
    aml_keep_lines_together(layout, lines, 10.0, 1.0);
    layout.text_block_justified(
        &text,
        10.0,
        false,
        3.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
}

pub(super) fn aml_labeled_value(
    layout: &mut TreatmentPlanPdfLayout,
    label: &str,
    value: Option<&str>,
) {
    let label_lines = wrap_text_to_width(label, 9.0, layout.available_width(4.0)).len();
    aml_keep_lines_together(
        layout,
        label_lines,
        9.0,
        1.0 + 0.3 + pdf_line_height_mm(10.5, 1.45),
    );
    layout.text_block(
        label,
        9.0,
        true,
        4.0,
        TreatmentPlanPdfColor::Muted,
        1.0,
        0.3,
    );
    layout.text_block_justified(
        aml_binding_value(value),
        10.5,
        false,
        4.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.3,
    );
}

pub(super) fn aml_asset_origin_evidence_line(
    number: usize,
    evidence: &AmlAssetOriginEvidence,
) -> String {
    let filename = evidence.filename.trim();
    let filename = if filename.is_empty() {
        "Dokument"
    } else {
        filename
    };
    match evidence.uploaded_on {
        Some(date) => format!(
            "{number}. {filename} (hochgeladen am {})",
            date.format("%d.%m.%Y")
        ),
        None => format!("{number}. {filename}"),
    }
}

pub(super) fn aml_risk_finding_boxes(
    aml: &AmlEnhancedDueDiligenceBindings,
    check_required: bool,
) -> (bool, bool) {
    if aml.risk_tier.as_deref() == Some("individual") && !check_required {
        (false, true)
    } else {
        (aml.internal_risk_analysis, aml.individual_review)
    }
}

pub(super) async fn lead_enhanced_check_required(
    state: &AppState,
    lead_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %lead_id, "load enhanced check for the EDD sheet");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the enhanced check",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id)
        .await
        .map(|check| check.required)
        .map_err(failed)
}

pub(super) fn build_enhanced_due_diligence_pdf(
    party: &DocPartyBlock,
    contract_partners: &[String],
    agency: &AgencyContractSettings,
    aml: &AmlEnhancedDueDiligenceBindings,
    check_required: bool,
    order_number: Option<&str>,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let affected_country = aml
        .affected_third_country
        .as_deref()
        .map(aml_affected_country_text);
    let countries = aml
        .triggered_countries
        .iter()
        .map(|country| german_document_country(country))
        .collect::<Vec<_>>()
        .join(", ");
    let risk_tier = match aml.risk_tier.as_deref() {
        Some("blacklist") => "Blacklist / besonders hohes Risiko",
        Some("pep") => "Politisch exponierte Person (PeP)",
        Some("sanctions") => "Bestätigter Treffer auf einer Sanktionsliste",
        Some("individual") if check_required => "Risikobewertung Stufe 2 oder höher",
        Some("individual") => "Einzelfallprüfung",
        _ => "Drittstaat mit hohem Risiko",
    };
    let review_date = aml
        .review_date
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "—".to_string());

    adult_legal_document_header(
        &mut layout,
        "Anlage zu Dokumentationsbogen",
        "Durchführung verstärkter Sorgfaltspflichten",
    );
    layout.text_block_centered(
        "nach § 15 Geldwäschegesetz (GwG) ohne die Pflichten bei Korrespondenzbeziehungen (§ 15 Abs. 7 GwG). Freiwillige Anwendung – GMED ist kein Verpflichteter nach § 2 GwG",
        9.5,
        false,
        TreatmentPlanPdfColor::Muted,
        0.0,
        2.0,
    );
    let mut meta = if contract_partners.is_empty() {
        vec![("Vertragspartner", party.name_with_salutation())]
    } else {
        vec![
            ("Vertragspartner", contract_partners.join(", ")),
            ("Patient/in", party.name_with_salutation()),
        ]
    };
    meta.extend([
        (
            "Auftrags-/Rechnungs-Nr.",
            order_number
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("—")
                .to_string(),
        ),
        (
            "Bearbeiter/in",
            aml_binding_value(aml.reviewer_name.as_deref()).to_string(),
        ),
        ("Prüfdatum", review_date),
        ("Risikostufe", risk_tier.to_string()),
        (
            "Auslösende Länder",
            if countries.is_empty() {
                aml_binding_value(affected_country.as_deref()).to_string()
            } else {
                countries
            },
        ),
    ]);
    legal_meta_grid(&mut layout, &meta);

    admin_heading(
        &mut layout,
        "1. Feststellung eines erhöhten Geldwäscherisikos",
    );
    let (internal_risk_analysis, individual_review) = aml_risk_finding_boxes(aml, check_required);
    aml_checkbox_line(
        &mut layout,
        internal_risk_analysis,
        "Feststellung aufgrund der internen Risikoanalyse",
    );
    aml_checkbox_line(
        &mut layout,
        individual_review,
        "Feststellung aufgrund der individuellen Prüfung des konkreten Einzelfalls",
    );
    aml_labeled_value(&mut layout, "Begründung", aml.risk_reason.as_deref());
    aml_labeled_value(
        &mut layout,
        "Herkunft der eingesetzten Vermögenswerte",
        aml.asset_origin.as_deref(),
    );
    if !aml.asset_origin_evidence.is_empty() {
        layout.text_block(
            "Nachweise zur Herkunft der Vermögenswerte (in der Akte abgelegt)",
            9.0,
            true,
            4.0,
            TreatmentPlanPdfColor::Muted,
            1.0,
            0.3,
        );
        for (position, evidence) in aml.asset_origin_evidence.iter().enumerate() {
            layout.text_block(
                &aml_asset_origin_evidence_line(position + 1, evidence),
                10.5,
                false,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.0,
                0.5,
            );
        }
    }

    fc_subhead(&mut layout, "Politisch exponierte Person (PeP)");
    aml_checkbox_line(
        &mut layout,
        aml.pep_contract_partner,
        "Der Vertragspartner ist eine politisch exponierte Person.",
    );
    aml_checkbox_line(
        &mut layout,
        aml.pep_beneficial_owner,
        "Der wirtschaftlich Berechtigte ist eine politisch exponierte Person.",
    );
    aml_labeled_value(
        &mut layout,
        "Amt / Funktion",
        aml.pep_office_function.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "Herkunft der Vermögenswerte der PeP",
        aml.pep_asset_origin.as_deref(),
    );

    fc_subhead(&mut layout, "Verbindungen zu sanktionierten Personen");
    aml_labeled_value(
        &mut layout,
        "Angaben zu Verbindungen zu sanktionierten Personen",
        aml.sanctions_links.as_deref(),
    );

    fc_subhead(&mut layout, "Drittstaat mit hohem Risiko");
    aml_checkbox_line(
        &mut layout,
        aml.high_risk_country_transaction,
        "Die Transaktion steht im Zusammenhang mit einem Drittstaat mit hohem Risiko.",
    );
    aml_checkbox_line(
        &mut layout,
        aml.high_risk_country_resident,
        "Der Vertragspartner ist in einem Drittstaat mit hohem Risiko niedergelassen oder wohnhaft.",
    );
    aml_labeled_value(
        &mut layout,
        "a. Betroffener Drittstaat",
        affected_country.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "b. Zusätzliche Informationen zum Vertragspartner",
        aml.additional_contract_partner_info.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "c. Zusätzliche Informationen zum wirtschaftlich Berechtigten",
        aml.additional_beneficial_owner_info.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "d. Zusätzliche Informationen über die angestrebte Art der Geschäftsbeziehung",
        aml.intended_business_relationship_info.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "e. Zusätzliche Informationen zu den Vermögenswerten des Vertragspartners",
        aml.contract_partner_asset_info.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "f. Zusätzliche Informationen zu den Vermögenswerten des wirtschaftlich Berechtigten",
        aml.beneficial_owner_asset_info.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "g. Gründe der konkreten Transaktion",
        aml.transaction_reasons.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "h. Geplante Verwendung der eingesetzten Vermögenswerte",
        aml.planned_asset_use.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "Zustimmende Führungskraft",
        aml.manager_approval_name.as_deref(),
    );

    fc_subhead(&mut layout, "Ungewöhnliche Transaktion");
    aml_checkbox_line(
        &mut layout,
        aml.unusual_complex_or_large,
        "Komplexe oder ungewöhnlich große Transaktion",
    );
    aml_checkbox_line(
        &mut layout,
        aml.unusual_pattern,
        "Ungewöhnliches Transaktionsmuster",
    );
    aml_checkbox_line(
        &mut layout,
        aml.no_lawful_purpose,
        "Kein offensichtlicher wirtschaftlicher oder rechtmäßiger Zweck",
    );
    aml_labeled_value(
        &mut layout,
        "Ergebnisse der Untersuchung",
        aml.investigation_results.as_deref(),
    );

    admin_heading(&mut layout, "2. Verstärkte kontinuierliche Überwachung");
    aml_labeled_value(
        &mut layout,
        "Festgelegte Maßnahmen",
        aml.continuous_monitoring.as_deref(),
    );
    admin_heading(&mut layout, "3. Weitere verstärkte Sorgfaltspflichten");
    aml_labeled_value(
        &mut layout,
        "Zusätzlich getroffene Maßnahmen",
        aml.additional_measures.as_deref(),
    );
    gwg_reviewer_signature_line(
        &mut layout,
        &aml.review_date
            .map(|date| date.format("%d.%m.%Y").to_string())
            .unwrap_or_else(|| "____________".to_string()),
        aml_binding_value(aml.reviewer_name.as_deref()),
    );

    Ok(finalize_generated_pdf(document, layout))
}

pub(super) fn gwg_yes_no_line(layout: &mut TreatmentPlanPdfLayout, question: &str, yes: bool) {
    gwg_answer_line(layout, question, Some(yes));
}

pub(super) fn gwg_answer_line(
    layout: &mut TreatmentPlanPdfLayout,
    question: &str,
    answer: Option<bool>,
) {
    let (yes, no) = match answer {
        Some(true) => ("X", " "),
        Some(false) => (" ", "X"),
        None => (" ", " "),
    };
    let lines = wrap_text_to_width_precise(question, 10.0, layout.available_width(3.0)).len();
    aml_keep_lines_together(layout, lines + 1, 10.0, 1.8);
    layout.text_block_justified(
        question,
        10.0,
        false,
        3.0,
        TreatmentPlanPdfColor::Body,
        1.0,
        0.0,
    );
    layout.text_block(
        &format!("[{yes}]  Ja      [{no}]  Nein"),
        10.0,
        true,
        9.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.8,
    );
}

pub(super) fn build_gwg_identification_pdf(
    sheet: &GwgIdentificationSheet,
    agency: &AgencyContractSettings,
    order_number: Option<&str>,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let date = |value: Option<NaiveDate>| value.map(|date| date.format("%d.%m.%Y").to_string());
    let full_name = format!("{} {}", sheet.first_name.trim(), sheet.last_name.trim())
        .trim()
        .to_string();
    let listed_name = match (sheet.last_name.trim(), sheet.first_name.trim()) {
        ("", "") => "—".to_string(),
        (last, "") => last.to_string(),
        ("", first) => first.to_string(),
        (last, first) => format!("{last}, {first}"),
    };
    let review_date = sheet.review_date.format("%d.%m.%Y").to_string();
    let reviewer = aml_binding_value(Some(sheet.reviewer_name.as_str()));

    adult_legal_document_header(
        &mut layout,
        "Dokumentationsbogen",
        "Identifizierung natürlicher Personen nach dem Geldwäschegesetz (GwG)",
    );
    layout.text_block_centered(
        "Freiwillige Anwendung – GMED ist kein Verpflichteter nach § 2 GwG",
        9.5,
        false,
        TreatmentPlanPdfColor::Muted,
        0.0,
        2.0,
    );
    let mut meta = vec![
        ("Name, Vorname", listed_name),
        ("Rolle in der Geschäftsbeziehung", sheet.role.to_string()),
        ("Aufzeichnende Stelle", agency.name.clone()),
        ("Bearbeiter/in", reviewer.to_string()),
        (
            "Auftrags-/Rechnungs-Nr.",
            order_number
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("—")
                .to_string(),
        ),
        ("Datum", review_date.clone()),
    ];
    if let Some(treated_person) = &sheet.treated_person {
        let label = if sheet.acts_for_adult {
            "Vertretene Person"
        } else {
            "Behandelte Person"
        };
        meta.push((label, treated_person.clone()));
        if sheet.also_payer {
            meta.push(("Zugleich Zahler/in", "ja".to_string()));
        }
    }
    legal_meta_grid(&mut layout, &meta);

    admin_heading(&mut layout, "1. Identifizierung des Vertragspartners");
    let today = crate::app_time::today();
    aml_checkbox_line(
        &mut layout,
        gwg_identity_copy_valid(
            sheet.identity_document_on_file,
            sheet.identity_document_valid_until,
            today,
        ),
        "Die erforderliche Kopie/Fotografie bzw. der Scan des Ausweisdokuments des Vertragspartners wurde erstellt und ist beigefügt; das Dokument ist gültig.",
    );
    aml_labeled_value(
        &mut layout,
        "Vor- und Nachname",
        Some(full_name.as_str()).filter(|name| !name.is_empty()),
    );
    let birth_place = match (
        sheet
            .birth_place
            .as_deref()
            .map(str::trim)
            .filter(|place| !place.is_empty()),
        sheet.birth_country.as_deref().map(german_document_country),
    ) {
        (Some(place), Some(country)) => Some(format!("{place} ({country})")),
        (Some(place), None) => Some(place.to_string()),
        (None, country) => country,
    };
    let birth = match (date(sheet.birth_date), birth_place) {
        (Some(day), Some(place)) => Some(format!("{day}, {place}")),
        (Some(day), None) => Some(format!("{day}, Geburtsort: —")),
        (None, Some(place)) => Some(format!("—, {place}")),
        (None, None) => None,
    };
    aml_labeled_value(&mut layout, "Geburtsdatum, Geburtsort", birth.as_deref());
    let citizenships = sheet
        .citizenships
        .iter()
        .map(|code| german_document_country(code))
        .collect::<Vec<_>>()
        .join(", ");
    aml_labeled_value(
        &mut layout,
        "Staatsangehörigkeit(en)",
        Some(citizenships.as_str()).filter(|value| !value.is_empty()),
    );
    let address = gwg_address_line(
        sheet.address_supplement.as_deref(),
        sheet.street.as_deref(),
        sheet.zip.as_deref(),
        sheet.city.as_deref(),
        sheet.country.as_deref(),
    );
    aml_labeled_value(
        &mut layout,
        "Wohnanschrift",
        Some(address.as_str()).filter(|value| !value.is_empty()),
    );
    let identity_document = gwg_identity_document_line(GwgIdentityDocument {
        kind: sheet.identity_document_type.as_deref(),
        number: sheet.identity_document_number.as_deref(),
        authority: sheet.identity_document_authority.as_deref(),
        country: sheet.identity_document_country.as_deref(),
        issued_on: sheet.identity_document_issued_on,
        valid_until: sheet.identity_document_valid_until,
    });
    aml_labeled_value(
        &mut layout,
        "Ausweisdokument (Art, Nummer, ausstellende Behörde)",
        Some(identity_document.as_str()).filter(|value| !value.is_empty()),
    );
    aml_checkbox_line(
        &mut layout,
        sheet.qualified_signature.is_some(),
        "Oder: Die Überprüfung der Identität erfolgte anhand eines elektronischen Identitätsnachweises, einer qualifizierten elektronischen Signatur oder eines notifizierten elektronischen Identifizierungssystems (Nachweis ist beigefügt).",
    );
    if let Some((signed_on, test_mode)) = sheet.qualified_signature {
        let signed_on = signed_on.format("%d.%m.%Y");
        let signature = if test_mode {
            format!(
                "Qualifizierte elektronische Signatur vom {signed_on} (Testmodus, kein rechtswirksamer Nachweis)"
            )
        } else {
            format!("Qualifizierte elektronische Signatur vom {signed_on}")
        };
        aml_labeled_value(
            &mut layout,
            "Elektronische Überprüfung der Identität",
            Some(signature.as_str()),
        );
        let payment = match sheet.own_account_payment_confirmed_on {
            Some(day) => format!("bestätigt am {}", day.format("%d.%m.%Y")),
            None => "ausstehend".to_string(),
        };
        aml_labeled_value(
            &mut layout,
            "Zahlung von einem Konto auf den Namen des Vertragspartners (§ 12 Abs. 1 GwG)",
            Some(payment.as_str()),
        );
    }
    if let Some(route) = &sheet.payment_route {
        aml_labeled_value(&mut layout, route.label(), Some(route.line().as_str()));
        if route.via_third_party.is_some() {
            aml_labeled_value(
                &mut layout,
                "Zahlung über Dritte / Zahlungsdienstleister",
                Some(route.third_party_line().as_str()),
            );
        }
        if let Some(hint) = route.hint() {
            aml_labeled_value(&mut layout, "Hinweis", Some(hint.as_str()));
        }
    }
    if sheet.treated_person.is_none() {
        aml_checkbox_line(
            &mut layout,
            sheet.acting_persons.iter().any(|person| {
                person.legal_guardian
                    && person.identity_document_on_file
                    && person.authority_on_file
            }),
            "Bei Betreuten: Kopie der Bestellungsurkunde des Betreuers sowie eine Kopie des Ausweisdokuments des Betreuers sind beigefügt.",
        );
    }
    aml_checkbox_line(
        &mut layout,
        false,
        "Oder: Der Vertragspartner wurde bereits identifiziert am ____________; die Daten wurden aufgezeichnet und treffen ohne ersichtliche Zweifel weiterhin zu.",
    );

    admin_heading(
        &mut layout,
        "2. Für den Vertragspartner auftretende Person (Vertreter/Bote)",
    );
    if sheet.acting_persons.is_empty() {
        aml_labeled_value(
            &mut layout,
            "Vor- und Nachname",
            Some("Keine – der Vertragspartner handelt selbst."),
        );
    }
    if sheet.treated_person.is_some() {
        let (other_label, authority_line) = if sheet.acts_for_adult {
            (
                "Weitere für die vertretene Person auftretende Person",
                if sheet.legal_guardian {
                    "Der Nachweis der Vertretungsberechtigung für die vertretene Person (Bestellungsurkunde bzw. Betreuerausweis) liegt vor und ist beigefügt."
                } else {
                    "Der Nachweis der Vertretungsberechtigung für die vertretene Person (Vollmacht) liegt vor und ist beigefügt."
                },
            )
        } else {
            (
                "Weitere/r gesetzliche/r Vertreter/in des Kindes",
                "Der Nachweis der Vertretungsberechtigung für das Kind (Sorgerechtsnachweis bzw. Bestallungsurkunde) liegt vor und ist beigefügt.",
            )
        };
        for name in &sheet.other_representatives {
            aml_labeled_value(
                &mut layout,
                other_label,
                Some(format!("{name} (eigener Bogen)").as_str()),
            );
        }
        aml_checkbox_line(&mut layout, sheet.authority_on_file, authority_line);
    }
    for person in &sheet.acting_persons {
        aml_labeled_value(
            &mut layout,
            "Vor- und Nachname",
            Some(format!("{} ({})", person.name, person.role).as_str()),
        );
        aml_labeled_value(
            &mut layout,
            "Geburtsdatum",
            date(person.birth_date).as_deref(),
        );
        aml_labeled_value(&mut layout, "Anschrift", person.address.as_deref());
        aml_labeled_value(
            &mut layout,
            "Ausweisdokument (Art, Nummer, ausstellende Behörde)",
            person.identity_document.as_deref(),
        );
        aml_checkbox_line(
            &mut layout,
            gwg_identity_copy_valid(
                person.identity_document_on_file,
                person.identity_document_valid_until,
                today,
            ),
            "Die erforderliche Kopie/Fotografie bzw. der Scan des Ausweisdokuments der auftretenden Person wurde erstellt und ist beigefügt; das Dokument ist gültig.",
        );
        aml_labeled_value(
            &mut layout,
            "Nachweis der Vertretungsberechtigung",
            person
                .authority_on_file
                .then_some(if person.legal_guardian {
                    "liegt vor (Bestellungsurkunde bzw. Betreuerausweis)"
                } else {
                    "liegt vor (Vollmacht)"
                }),
        );
    }

    admin_heading(
        &mut layout,
        "3. Feststellung und Identifizierung des wirtschaftlich Berechtigten (wB)",
    );
    aml_checkbox_line(
        &mut layout,
        sheet.acts_on_own_account == Some(true),
        "Der Vertragspartner handelt im eigenen wirtschaftlichen Interesse und nicht auf fremde Veranlassung.",
    );
    aml_checkbox_line(
        &mut layout,
        sheet.acts_on_own_account == Some(false),
        "Der Vertragspartner handelt auf Veranlassung oder im wirtschaftlichen Interesse der nachfolgend aufgeführten natürlichen Person.",
    );
    if sheet.acts_on_own_account == Some(false) {
        aml_labeled_value(
            &mut layout,
            "Name, Vorname des wirtschaftlich Berechtigten",
            sheet.beneficial_owner_name.as_deref(),
        );
        aml_labeled_value(
            &mut layout,
            "Weitere Angaben (Geburtsdatum, Geburtsort, Anschrift)",
            sheet.beneficial_owner_note.as_deref(),
        );
    }
    aml_labeled_value(
        &mut layout,
        "Getroffene Maßnahmen zur Ermittlung des wB",
        sheet.beneficial_owner_measures.as_deref().or_else(|| {
            sheet
                .acts_on_own_account
                .map(|_| "Befragung des Vertragspartners (Erklärung zum Zahler in der Anfrage)")
        }),
    );
    if let Some(payer) = sheet.third_party_payer.as_deref() {
        aml_labeled_value(&mut layout, "Zahlung durch Dritte", Some(payer));
    }
    if let Some(funds) = sheet.funds_source.as_deref() {
        aml_labeled_value(&mut layout, "Herkunft der Mittel", Some(funds));
    }

    admin_heading(&mut layout, "4. Hintergrund der Geschäftsbeziehung");
    aml_checkbox_line(
        &mut layout,
        true,
        "Der Zweck und die Art der angestrebten Geschäftsbeziehung ergeben sich zweifelsfrei aus dem Typ der Geschäftsbeziehung: Organisation und Koordination medizinischer Behandlungen in Deutschland.",
    );
    aml_checkbox_line(
        &mut layout,
        false,
        "Der Zweck und die Art der angestrebten Geschäftsbeziehung wurden wie folgt ermittelt: ____________",
    );

    admin_heading(
        &mut layout,
        "5. Prüfung der Anwendung von verstärkten Sorgfaltspflichten",
    );
    gwg_yes_no_line(
        &mut layout,
        "a) Besteht bei der Geschäftsbeziehung aufgrund der unternehmensinternen Risikoanalyse bzw. einer Einzelfallprüfung ein erhöhtes Risiko?",
        sheet.increased_risk,
    );
    gwg_answer_line(
        &mut layout,
        "b) Handelt es sich bei dem Vertragspartner oder dem wirtschaftlich Berechtigten um eine politisch exponierte Person, ein unmittelbares Familienmitglied dieser Person oder eine ihr bekanntermaßen nahestehende Person?",
        sheet.politically_exposed.then_some(true).or_else(|| {
            crate::services::pep_review::politically_exposed_answer(
                &sheet.person_answers,
                &sheet.pep_review,
            )
        }),
    );
    aml_labeled_value(
        &mut layout,
        "Angabe der Person",
        Some(sheet.person_answers.pep_line().as_str()),
    );
    aml_labeled_value(
        &mut layout,
        "Prüfung durch GMED",
        Some(sheet.gmed_review_line().as_str()),
    );
    aml_labeled_value(
        &mut layout,
        "Verbindungen zu sanktionierten Personen (Angabe der Person)",
        Some(sheet.person_answers.sanctions_line().as_str()),
    );
    gwg_yes_no_line(
        &mut layout,
        "c) Ist an der Geschäftsbeziehung ein von der EU-Kommission gelisteter Drittstaat mit hohem Risiko oder eine in diesem Drittstaat ansässige natürliche oder juristische Person beteiligt?",
        sheet.high_risk_third_country,
    );
    gwg_yes_no_line(
        &mut layout,
        "d) Handelt es sich um eine Transaktion, die besonders komplex oder ungewöhnlich groß ist, einem ungewöhnlichen Transaktionsmuster folgt oder keinen offensichtlichen wirtschaftlichen oder rechtmäßigen Zweck hat?",
        sheet.unusual_transaction,
    );
    let other_yes =
        sheet.politically_exposed || sheet.high_risk_third_country || sheet.unusual_transaction;
    layout.text_block_justified(
        if sheet.increased_risk {
            "Frage a) ist mit „Ja“ beantwortet: Der Dokumentationsbogen „Durchführung verstärkter Sorgfaltspflichten“ ist zusätzlich auszufüllen."
        } else if other_yes {
            "Frage a) ist mit „Nein“ beantwortet: Der Dokumentationsbogen „Durchführung verstärkter Sorgfaltspflichten“ ist nach der unternehmensinternen Risikoanalyse nicht erforderlich; die Antworten zu b) bis d) sind oben festgehalten."
        } else {
            "Keine Frage ist mit „Ja“ beantwortet: Der Dokumentationsbogen „Durchführung verstärkter Sorgfaltspflichten“ ist nicht erforderlich."
        },
        9.5,
        true,
        3.0,
        TreatmentPlanPdfColor::Body,
        1.0,
        1.0,
    );

    admin_heading(&mut layout, "6. Grund der Aufzeichnung");
    aml_checkbox_line(&mut layout, true, "Begründung einer Geschäftsbeziehung");
    aml_checkbox_line(
        &mut layout,
        false,
        "Transaktion im Wert von 15.000 € oder mehr außerhalb einer bestehenden Geschäftsbeziehung",
    );
    aml_checkbox_line(&mut layout, false, "Zweifel an den Identitätsangaben");
    aml_checkbox_line(
        &mut layout,
        false,
        "Verdacht auf Geldwäsche oder Terrorismusfinanzierung",
    );
    layout.text_block_justified(
        "Die Identifizierungspflichten für Güterhändler, Kunstvermittler, Kunstlagerhalter und Immobilienmakler treffen auf diese Geschäftsbeziehung nicht zu. Grundlage: bundeseinheitlicher Vordruck der Geldwäscheaufsichtsbehörden (Stand Mai 2025); für jede natürliche Person wird ein gesonderter Bogen geführt.",
        8.5,
        false,
        3.0,
        TreatmentPlanPdfColor::Muted,
        1.5,
        1.0,
    );

    gwg_reviewer_signature_line(&mut layout, &review_date, reviewer);

    Ok(finalize_generated_pdf(document, layout))
}

pub(crate) const GWG_STAFF_TRAINING_TEMPLATE_ID: &str = "gwg_staff_training";
pub(crate) const GWG_STAFF_TRAINING_LABEL: &str =
    "GwG-Unterweisung und Zuverlässigkeit (§ 6 Abs. 2 GwG)";

pub(crate) const GWG_STAFF_INSTRUCTIONS: [(&str, &str); 6] = [
    (
        "identify_partner",
        "den Geschäfts-/Vertragspartner zu identifizieren (§ 10 Abs. 1 Nr. 1 GwG).",
    ),
    (
        "identify_acting_person",
        "die ggf. für den Vertragspartner auftretende Person zu identifizieren und zu prüfen, ob diese dazu berechtigt ist.",
    ),
    (
        "beneficial_owner",
        "den wirtschaftlich Berechtigten zu ermitteln (§ 10 Abs. 1 Nr. 2 GwG).",
    ),
    (
        "enhanced_due_diligence",
        "verstärkte Sorgfaltspflichten zu erfüllen (§ 15 GwG), wenn",
    ),
    (
        "suspicious_activity_report",
        "bei ungewöhnlichen Geschäftsvorfällen eine Verdachtsmeldung abzugeben (§ 43 GwG).",
    ),
    (
        "record_keeping",
        "die erhobenen Angaben und eingeholten Informationen aufzuzeichnen und 5 Jahre aufzubewahren (§ 8 GwG).",
    ),
];

pub(super) const GWG_STAFF_ENHANCED_DUE_DILIGENCE_CASES: [&str; 4] = [
    "im Rahmen der Risikoanalyse oder im Einzelfall ein erhöhtes Risiko festzustellen ist,",
    "der Vertragspartner oder der wirtschaftlich Berechtigte eine „Politisch exponierte Person“ ist,",
    "der Vertragspartner in einem Drittstaat mit hohem Risiko niedergelassen ist,",
    "es sich um eine, im Verhältnis zu vergleichbaren Fällen, außergewöhnliche Transaktion handelt.",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GwgStaffReliability {
    LongStanding,
    NewEmployee {
        interview: bool,
        certificate: bool,
        other: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct GwgStaffTrainingSheet {
    pub(crate) last_name: String,
    pub(crate) first_name: String,
    pub(crate) employment_start: Option<NaiveDate>,
    pub(crate) position: String,
    pub(crate) department: String,
    pub(crate) instructed_on: NaiveDate,
    pub(crate) delivered_by_other: Option<String>,
    pub(crate) form_oral: bool,
    pub(crate) form_material: bool,
    pub(crate) form_other: Option<String>,
    pub(crate) instructions: Vec<String>,
    pub(crate) reliability: GwgStaffReliability,
    pub(crate) management_name: String,
}

pub(super) fn gwg_staff_listed_name(last_name: &str, first_name: &str) -> String {
    match (last_name.trim(), first_name.trim()) {
        ("", "") => "—".to_string(),
        (last, "") => last.to_string(),
        ("", first) => first.to_string(),
        (last, first) => format!("{last}, {first}"),
    }
}

pub(super) fn gwg_staff_signature_block(
    layout: &mut TreatmentPlanPdfLayout,
    signature_caption: &str,
    printed_name: &str,
) {
    const UNDERLINE: &str = "________________________________";
    const RIGHT_COLUMN_X_MM: f32 = 122.0;
    layout.spacer(5.0);
    layout.ensure_space(24.0);
    let place_y = layout.y_mm;
    append_pdf_text_line(
        &mut layout.page_ops,
        "Ort, Datum: ________________________________",
        PDF_LEFT_MARGIN_MM,
        place_y,
        10.0,
        &layout.regular_font,
        TreatmentPlanPdfColor::Body,
    );
    let line_y = place_y - 13.0;
    append_pdf_text_line(
        &mut layout.page_ops,
        UNDERLINE,
        PDF_LEFT_MARGIN_MM,
        line_y,
        10.0,
        &layout.regular_font,
        TreatmentPlanPdfColor::Body,
    );
    append_pdf_text_line(
        &mut layout.page_ops,
        &truncate_text_to_width(printed_name, 10.0, 62.0),
        RIGHT_COLUMN_X_MM,
        line_y + 1.5,
        10.0,
        &layout.bold_font,
        TreatmentPlanPdfColor::Body,
    );
    append_pdf_text_line(
        &mut layout.page_ops,
        UNDERLINE,
        RIGHT_COLUMN_X_MM,
        line_y,
        10.0,
        &layout.regular_font,
        TreatmentPlanPdfColor::Body,
    );
    for (text, x) in [
        (signature_caption, PDF_LEFT_MARGIN_MM),
        ("Name, Vorname in Druckbuchstaben", RIGHT_COLUMN_X_MM),
    ] {
        append_pdf_text_line(
            &mut layout.page_ops,
            text,
            x,
            line_y - 4.5,
            8.5,
            &layout.regular_font,
            TreatmentPlanPdfColor::Muted,
        );
    }
    layout.y_mm = line_y - 8.0;
}

pub(super) fn gwg_staff_heading(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block(text, 11.5, true, 0.0, TreatmentPlanPdfColor::Body, 2.5, 1.0);
}

pub(super) fn gwg_staff_lead_in(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    layout.text_block(text, 10.0, true, 0.0, TreatmentPlanPdfColor::Body, 1.0, 0.3);
}

pub(super) fn gwg_staff_checkbox(
    layout: &mut TreatmentPlanPdfLayout,
    checked: bool,
    text: &str,
    indent_mm: f32,
) {
    layout.text_block_justified(
        &format!("[{}]  {text}", if checked { "X" } else { " " }),
        9.5,
        false,
        3.0 + indent_mm,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.6,
    );
}

pub(super) fn gwg_staff_other_text(label: &str, value: Option<&str>) -> String {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => format!("{label}: {value}"),
        None => format!("{label}: ____________________"),
    }
}

pub(super) fn build_gwg_staff_training_pdf(
    sheet: &GwgStaffTrainingSheet,
    agency: &AgencyContractSettings,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let date = |value: NaiveDate| value.format("%d.%m.%Y").to_string();
    let text_or_dash = |value: &str| {
        let value = value.trim();
        if value.is_empty() {
            "—".to_string()
        } else {
            value.to_string()
        }
    };
    let listed_name = gwg_staff_listed_name(&sheet.last_name, &sheet.first_name);
    let instructed_on = date(sheet.instructed_on);

    adult_legal_document_header(
        &mut layout,
        "Risikomanagement (§ 6 Abs. 2 GwG)",
        "Dokumentation interner Sicherungsmaßnahmen",
    );
    legal_meta_grid(
        &mut layout,
        &[
            ("Name, Vorname", listed_name.clone()),
            (
                "Im Unternehmen beschäftigt seit",
                sheet
                    .employment_start
                    .map(date)
                    .unwrap_or_else(|| "—".to_string()),
            ),
            ("als", text_or_dash(&sheet.position)),
            ("im Bereich", text_or_dash(&sheet.department)),
        ],
    );

    gwg_staff_heading(&mut layout, "1. Unterrichtung der Beschäftigten");
    layout.text_block_justified(
        &format!(
            "Die/Der Beschäftigte wurde über Typologien und aktuelle Methoden und die zur Verhinderung der Geldwäsche und Terrorismusfinanzierung bestehenden Pflichten unterrichtet am {instructed_on}."
        ),
        10.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        0.0,
        0.8,
    );
    gwg_staff_lead_in(&mut layout, "Die Unterrichtung erfolgte");
    gwg_staff_checkbox(
        &mut layout,
        sheet.delivered_by_other.is_none(),
        "betriebsintern",
        0.0,
    );
    gwg_staff_checkbox(
        &mut layout,
        sheet.delivered_by_other.is_some(),
        &gwg_staff_other_text("durch Sonstige", sheet.delivered_by_other.as_deref()),
        0.0,
    );
    gwg_staff_lead_in(&mut layout, "in Form");
    gwg_staff_checkbox(
        &mut layout,
        sheet.form_oral,
        "einer mündlichen Unterweisung",
        0.0,
    );
    gwg_staff_checkbox(
        &mut layout,
        sheet.form_material,
        "der Aushändigung des von der zuständigen Aufsichtsbehörde bereitgestellten Informationsmaterials, insbesondere des Dokumentationsbogens.",
        0.0,
    );
    gwg_staff_checkbox(
        &mut layout,
        sheet.form_other.is_some(),
        &gwg_staff_other_text("Sonstiges", sheet.form_other.as_deref()),
        0.0,
    );

    gwg_staff_heading(
        &mut layout,
        "2. Die/Der Beschäftigte wurde gleichzeitig angewiesen,",
    );
    for (code, text) in GWG_STAFF_INSTRUCTIONS {
        let given = sheet.instructions.iter().any(|value| value == code);
        gwg_staff_checkbox(&mut layout, given, text, 0.0);
        if code == "enhanced_due_diligence" {
            for case in GWG_STAFF_ENHANCED_DUE_DILIGENCE_CASES {
                layout.text_block_justified(
                    &format!("–  {case}"),
                    9.0,
                    false,
                    12.0,
                    TreatmentPlanPdfColor::Body,
                    0.0,
                    0.3,
                );
            }
        }
    }
    gwg_staff_signature_block(
        &mut layout,
        "Unterschrift der/des Beschäftigten",
        &listed_name,
    );

    if layout.page_number == 1 {
        layout.page_break();
    }
    gwg_staff_heading(
        &mut layout,
        "3. Risikoangemessene Kontrolle auf Zuverlässigkeit der Beschäftigten",
    );
    let (interview, certificate, other) = match &sheet.reliability {
        GwgStaffReliability::LongStanding => (false, false, None),
        GwgStaffReliability::NewEmployee {
            interview,
            certificate,
            other,
        } => (*interview, *certificate, other.as_deref()),
    };
    let new_employee = matches!(sheet.reliability, GwgStaffReliability::NewEmployee { .. });
    gwg_staff_checkbox(
        &mut layout,
        !new_employee,
        "a) Nach erfolgter Überprüfung der/des Beschäftigten bestehen keine Zweifel an der Zuverlässigkeit, da es sich um eine langjährige Mitarbeiterin/einen langjährigen Mitarbeiter handelt, die/der die Gewähr dafür bietet, dass sie/er die gesetzlichen und vertraglichen Pflichten jederzeit sorgfältig beachtet und in vollem Umfang erfüllt.",
        0.0,
    );
    gwg_staff_checkbox(
        &mut layout,
        new_employee,
        "b) Die Zuverlässigkeit neu eingestellter Mitarbeiterinnen/Mitarbeiter wurde überprüft durch",
        0.0,
    );
    gwg_staff_checkbox(
        &mut layout,
        interview,
        "die gezielte Nachfrage nach evtl. vorhandenen geldwäscherelevanten Vorstrafen im Vorstellungsgespräch bzw. Personalfragebogen und/oder durch",
        9.0,
    );
    gwg_staff_checkbox(
        &mut layout,
        certificate,
        "die Vorlage und Aufbewahrung eines Führungszeugnisses in den Personalunterlagen.",
        9.0,
    );
    gwg_staff_checkbox(
        &mut layout,
        other.is_some(),
        &gwg_staff_other_text("Sonstiges", other),
        9.0,
    );
    layout.text_block_justified(
        "Die Zuverlässigkeit ist mit geeigneten Personalkontrollsystemen kontinuierlich zu überwachen.",
        10.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Body,
        3.0,
        1.0,
    );
    gwg_staff_signature_block(
        &mut layout,
        "Unterschrift der Geschäftsleitung",
        &text_or_dash(&sheet.management_name),
    );

    Ok(finalize_generated_pdf(document, layout))
}

pub(crate) async fn render_gwg_staff_training_pdf(
    state: &AppState,
    sheet: &GwgStaffTrainingSheet,
    record_id: Uuid,
    generated_at: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<u8>, axum::response::Response> {
    let agency = load_agency_contract_settings(state).await?;
    let reference = generated_document_number_for_template(
        GWG_STAFF_TRAINING_TEMPLATE_ID,
        record_id,
        generated_at,
    );
    let sheet_owned = sheet.clone();
    spawn_pdf_build("gwg_staff_training", move || {
        build_gwg_staff_training_pdf(&sheet_owned, &agency, &reference)
            .map(|generated| generated.bytes)
    })
    .await
    .map_err(|error| {
        tracing::error!(error, "build GwG instruction sheet");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to generate the GwG instruction sheet",
        )
    })
}
