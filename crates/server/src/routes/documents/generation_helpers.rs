use super::*;

pub(super) fn apply_bank_overrides(
    agency: &mut AgencyContractSettings,
    bindings: &DocumentBindingOverrides,
) {
    for (slot, value) in [
        (&mut agency.bank_holder, &bindings.bank_holder),
        (&mut agency.bank_name, &bindings.bank_name),
        (&mut agency.bank_swift, &bindings.bank_swift),
        (&mut agency.bank_iban, &bindings.bank_iban),
    ] {
        if let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            *slot = Some(value.to_string());
        }
    }
}

pub(super) fn payer_block_from_bindings(bindings: &DocumentBindingOverrides) -> DocPartyBlock {
    DocPartyBlock {
        name: bindings.payer_name.clone().unwrap_or_default(),
        title: None,
        salutation: bindings.payer_salutation.clone(),
        first_name: None,
        last_name: None,
        birth_date: bindings.payer_birth_date,
        address_supplement: bindings.payer_address_supplement.clone(),
        street: bindings.payer_street.clone(),
        zip: bindings.payer_zip.clone(),
        city: bindings.payer_city.clone(),
        country: bindings.payer_country.clone(),
        email: bindings.payer_email.clone(),
        phone: None,
    }
}

pub(super) fn parse_eur_amount(value: &str) -> Option<f64> {
    normalized_eur_amount(value)?.parse::<f64>().ok()
}

pub(super) fn parse_eur_decimal(value: &str) -> Option<Decimal> {
    normalized_eur_amount(value)?.parse::<Decimal>().ok()
}

pub(super) fn normalized_eur_amount(value: &str) -> Option<String> {
    let mut cleaned = String::new();
    for ch in value.chars() {
        if ch.is_ascii_digit() || ch == ',' || ch == '.' {
            cleaned.push(ch);
        } else if !cleaned.is_empty() {
            break;
        }
    }
    let cleaned = cleaned.trim_matches(|c| c == ',' || c == '.');
    if cleaned.is_empty() {
        return None;
    }
    Some(if cleaned.contains(',') {
        cleaned.replace('.', "").replace(',', ".")
    } else {
        cleaned.to_string()
    })
}

pub(super) fn parse_single_eur_amount(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    let mut numeric_end = 0;
    for (index, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() || ch == ',' || ch == '.' {
            numeric_end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    if numeric_end == 0 {
        return None;
    }
    let suffix = trimmed[numeric_end..].trim();
    if !matches!(suffix, "" | "EUR" | "€") {
        return None;
    }
    parse_eur_amount(&trimmed[..numeric_end])
}

pub(super) fn framework_contract_additional_costs_clause(cost_threshold: Option<&str>) -> String {
    let threshold = cost_threshold
        .map(str::trim)
        .and_then(crate::money::parse_non_negative_amount)
        .map(format_eur_decimal);
    let condition = match threshold {
        Some(threshold) => format!(
            "Zusätzliche Kosten, die im Kostenvoranschlag nicht aufgeführt waren, und {threshold} der Gesamtsumme übersteigen,"
        ),
        None => "Zusätzliche Kosten, die im Kostenvoranschlag nicht aufgeführt waren,".to_string(),
    };
    format!(
        "{condition} bedürfen der schriftlichen Zustimmung des Auftraggebers. Schriftliche Zustimmung bedeutet, schriftlich gem. §126 BGB und Textform gem. §126 b BGB, sofern in dieser Vereinbarung nichts Abweichendes geregelt ist."
    )
}

pub(super) fn doc_salutation(gender: &str) -> Option<String> {
    match gender {
        "male" => Some("Herr".to_string()),
        "female" => Some("Frau".to_string()),
        _ => None,
    }
}

pub(super) fn format_eur(value: f64) -> String {
    format_eur_decimal(Decimal::from_f64(value).unwrap_or_default())
}

pub(super) fn format_eur_decimal(value: Decimal) -> String {
    crate::order_document_texts::format_money_de(value, "EUR")
}

pub(super) fn fmt_money_de(raw: &str) -> String {
    match parse_eur_decimal(raw) {
        Some(amount) => format_eur_decimal(amount),
        None => raw.trim().to_string(),
    }
}

pub(super) fn compute_line_item_totals(
    items: &[GeneratedContractLineItem],
) -> Option<(String, String, String)> {
    let mut net = Decimal::ZERO;
    let mut vat = Decimal::ZERO;
    for item in items {
        let line_net = if let Some(amount) = parse_eur_decimal(&item.line_gross) {
            money::round_cents(amount)
        } else if let Some(unit_price) = parse_eur_decimal(&item.unit_price) {
            let quantity = parse_eur_decimal(&item.quantity)
                .filter(|value| *value > Decimal::ZERO)
                .unwrap_or(Decimal::ONE);
            money::round_cents(unit_price * quantity)
        } else {
            continue;
        };
        let vat_rate = contract_line_vat_rate(item);
        net += line_net;
        vat += money::vat_amount(line_net, vat_rate);
    }
    if net <= Decimal::ZERO {
        return None;
    }
    Some((
        format_eur_decimal(net),
        format_eur_decimal(vat),
        format_eur_decimal(net + vat),
    ))
}

pub(super) fn quantity_text_de(raw: &str) -> String {
    let trimmed = raw.trim();
    let plain = !trimmed.is_empty()
        && trimmed.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        && trimmed.matches('.').count() <= 1;
    match plain.then(|| trimmed.parse::<Decimal>().ok()).flatten() {
        Some(value) => crate::order_document_texts::format_quantity_de(value),
        None => trimmed.to_string(),
    }
}

pub(super) fn service_lines_to_items(lines: &[ServiceLineInput]) -> Vec<GeneratedContractLineItem> {
    lines
        .iter()
        .filter(|line| !line.description.trim().is_empty())
        .map(|line| {
            let discounted = line.discounted_texts().ok().flatten();
            (line, discounted)
        })
        .map(|(line, discounted)| GeneratedContractLineItem {
            description_items: line.description_items.clone(),
            localized_sections: Vec::new(),
            description: line.description.trim().to_string(),
            quantity: quantity_text_de(line.quantity.as_deref().unwrap_or_default()),
            unit_price: discounted
                .as_ref()
                .map(|(fee, _)| fee.clone())
                .unwrap_or_else(|| line.fee.clone().unwrap_or_default()),
            line_gross: discounted
                .as_ref()
                .map(|(_, total)| total.clone())
                .unwrap_or_else(|| line.line_total.clone().unwrap_or_default()),
            vat_rate: line.vat_rate.clone(),
            is_cost_passthrough: line.is_cost_passthrough.unwrap_or(false),
            notes: line
                .note
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToOwned::to_owned),
            tax_profile_id: line.tax_profile_id,
            vat_category: None,
            exemption_reason: None,
        })
        .collect()
}

pub(super) async fn load_lead_cost_estimate_catalog_selection(
    state: &AppState,
    lead_id: Option<Uuid>,
) -> Result<Option<GeneratedCostEstimateCatalogSelection>, axum::response::Response> {
    let Some(lead_id) = lead_id else {
        return Ok(None);
    };

    let wizard_state = sqlx::query_scalar::<_, Value>(
        "SELECT wizard_state FROM leads WHERE id = $1 AND converted_patient_id IS NULL",
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %lead_id, "load lead estimate work type selection");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load selected specialization work types",
        )
    })?
    .unwrap_or_else(|| json!({}));

    let selected_values = wizard_state
        .get("selected_specialization_work_type_ids")
        .or_else(|| wizard_state.get("selectedSpecializationWorkTypeIds"))
        .and_then(Value::as_array);
    let Some(selected_values) = selected_values else {
        return Ok(None);
    };
    if selected_values.is_empty() {
        return Ok(None);
    }
    let additional_language = wizard_state
        .get("cost_estimate_additional_language")
        .or_else(|| wizard_state.get("costEstimateAdditionalLanguage"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|language| matches!(*language, "ru" | "en" | "es"));

    let mut seen = HashSet::new();
    let selected_ids = selected_values
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|value| Uuid::parse_str(value.trim()).ok())
        .filter(|id| seen.insert(*id))
        .collect::<Vec<_>>();
    if selected_ids.len() != selected_values.len() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Selected specialization work type IDs are invalid",
        ));
    }

    let rows = sqlx::query(
        r#"SELECT wt.id,
                   wt.name_de,
                   wt.name_ru,
                   wt.name_en,
                   wt.name_es,
                   wt.min_price_eur::text AS min_price_eur,
                   wt.max_price_eur::text AS max_price_eur,
                   wt.duration_hours
           FROM medical_specialization_work_types wt
           WHERE wt.id = ANY($1::uuid[])
             AND wt.deleted_at IS NULL
             AND wt.is_active = TRUE
             AND EXISTS (
                 SELECT 1
                 FROM medical_specialization_work_type_assignments assignment
                 JOIN medical_specializations specialization
                   ON specialization.id = assignment.specialization_id
                  AND specialization.deleted_at IS NULL
                  AND specialization.is_active = TRUE
                 WHERE assignment.work_type_id = wt.id
             )
           ORDER BY wt.sort_order, wt.name_de, wt.id"#,
    )
    .bind(&selected_ids)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %lead_id, "load lead estimate work types");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load selected specialization work types",
        )
    })?;

    if rows.len() != selected_ids.len() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "One or more selected specialization work types are no longer available",
        ));
    }

    let description_rows = sqlx::query(
        r#"SELECT work_type_id, language_code, body
           FROM medical_specialization_work_type_descriptions
           WHERE work_type_id = ANY($1::uuid[])
             AND deleted_at IS NULL
             AND is_active = TRUE
           ORDER BY work_type_id, sort_order, created_at, id"#,
    )
    .bind(&selected_ids)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %lead_id, "load lead estimate work type descriptions");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load selected specialization work type descriptions",
        )
    })?;

    let mut descriptions = BTreeMap::<Uuid, Vec<(String, String)>>::new();
    for row in description_rows {
        let Ok(work_type_id) = row.try_get::<Uuid, _>("work_type_id") else {
            continue;
        };
        let language_code = row
            .try_get::<String, _>("language_code")
            .unwrap_or_default();
        let body = row.try_get::<String, _>("body").unwrap_or_default();
        if !body.trim().is_empty() {
            descriptions
                .entry(work_type_id)
                .or_default()
                .push((language_code, body));
        }
    }

    let mut total_min = 0.0_f64;
    let mut total_max = 0.0_f64;
    let mut work_type_ids = Vec::with_capacity(rows.len());
    let mut line_items = Vec::with_capacity(rows.len());
    for row in rows {
        let work_type_id = row.try_get::<Uuid, _>("id").map_err(|error| {
            tracing::error!(%error, %lead_id, "decode lead estimate work type");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode selected specialization work type",
            )
        })?;
        let name_de = row.try_get::<String, _>("name_de").unwrap_or_default();
        let name_ru = row.try_get::<String, _>("name_ru").unwrap_or_default();
        let name_en = row
            .try_get::<Option<String>, _>("name_en")
            .unwrap_or_default()
            .unwrap_or_default();
        let name_es = row
            .try_get::<Option<String>, _>("name_es")
            .unwrap_or_default()
            .unwrap_or_default();
        let min_raw = row
            .try_get::<String, _>("min_price_eur")
            .unwrap_or_default();
        let max_raw = row
            .try_get::<String, _>("max_price_eur")
            .unwrap_or_default();
        let duration_hours = row.try_get::<i32, _>("duration_hours").unwrap_or(1);
        let Some(min_price) = parse_eur_amount(&min_raw) else {
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode specialization work type minimum price",
            ));
        };
        let Some(max_price) = parse_eur_amount(&max_raw) else {
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode specialization work type maximum price",
            ));
        };
        total_min += min_price;
        total_max += max_price;

        let localized_sections = localized_estimate_work_type_sections(
            additional_language,
            &name_de,
            &name_ru,
            &name_en,
            &name_es,
            descriptions
                .get(&work_type_id)
                .map(Vec::as_slice)
                .unwrap_or_default(),
        );
        let price_range = format_eur_range(min_price, max_price);
        let line_total_range = price_range.clone();
        work_type_ids.push(work_type_id);
        line_items.push(GeneratedContractLineItem {
            description_items: None,
            localized_sections,
            description: String::new(),
            quantity: duration_hours.to_string(),
            unit_price: price_range,
            line_gross: line_total_range,
            vat_rate: None,
            is_cost_passthrough: false,
            notes: None,
            tax_profile_id: None,
            vat_category: None,
            exemption_reason: None,
        });
    }

    Ok(Some(GeneratedCostEstimateCatalogSelection {
        work_type_ids,
        line_items,
        total_range: format_eur_range(total_min, total_max),
    }))
}

pub(super) fn estimate_work_type_language_parts(
    language: &str,
    name: &str,
    descriptions: &[(String, String)],
) -> (String, String) {
    let body = descriptions
        .iter()
        .filter(|(code, _)| {
            code.split(['-', '_'])
                .next()
                .is_some_and(|primary| primary.eq_ignore_ascii_case(language))
        })
        .map(|(_, body)| body.trim())
        .filter(|body| !body.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (name.trim().to_string(), body)
}

pub(super) fn localized_estimate_work_type_sections(
    additional_language: Option<&str>,
    name_de: &str,
    name_ru: &str,
    name_en: &str,
    name_es: &str,
    descriptions: &[(String, String)],
) -> Vec<(String, String)> {
    let mut sections = vec![estimate_work_type_language_parts(
        "de",
        name_de,
        descriptions,
    )];
    let additional = match additional_language {
        Some("ru") => Some(estimate_work_type_language_parts(
            "ru",
            name_ru,
            descriptions,
        )),
        Some("en") => Some(estimate_work_type_language_parts(
            "en",
            name_en,
            descriptions,
        )),
        Some("es") => Some(estimate_work_type_language_parts(
            "es",
            name_es,
            descriptions,
        )),
        _ => None,
    };
    if let Some(section) = additional {
        sections.push(section);
    }
    sections.retain(|(heading, body)| !heading.is_empty() || !body.is_empty());
    sections
}

pub(super) fn format_eur_range(minimum: f64, maximum: f64) -> String {
    let minimum = format_eur(minimum);
    let minimum = minimum.strip_suffix(" €").unwrap_or(&minimum);
    format!("{minimum} - {}", format_eur(maximum))
}

pub(super) struct OrderQuoteSummary {
    pub(super) quote_number: Option<String>,
    pub(super) total_net: Option<String>,
    pub(super) total_vat: Option<String>,
    pub(super) total_gross: Option<String>,
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) terms: CostEstimateQuoteTerms,
}

#[derive(Clone, Default)]
pub(super) struct CostEstimateQuoteTerms {
    pub(super) valid_until: Option<NaiveDate>,
    pub(super) client_note: Option<String>,
}

pub(super) fn berlin_business_date(
    signed_at: Option<chrono::DateTime<chrono::Utc>>,
    created_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Option<NaiveDate> {
    signed_at.or(created_at).map(crate::app_time::date_of)
}

#[derive(Default)]
pub(super) struct GeneratedOrderMetadata {
    pub(super) order_date: Option<NaiveDate>,
    pub(super) contract_date: Option<NaiveDate>,
    pub(super) contract_number: Option<String>,
    pub(super) order_sequence: i64,
}

#[derive(Default)]
pub(super) struct GeneratedAppointmentScope {
    pub(super) clinics: Vec<ClinicInput>,
    pub(super) first_date: Option<NaiveDate>,
    pub(super) last_date: Option<NaiveDate>,
    pub(super) specialties: Option<String>,
    pub(super) first_examination: Option<NaiveDate>,
    pub(super) examination_weeks: Option<String>,
}

pub(super) async fn load_generated_order_metadata(
    state: &AppState,
    order_id: Option<Uuid>,
) -> Result<GeneratedOrderMetadata, axum::response::Response> {
    let Some(order_id) = order_id else {
        return Ok(GeneratedOrderMetadata {
            order_sequence: 1,
            ..Default::default()
        });
    };
    let row = sqlx::query(
        r#"SELECT o.signed_at AS order_signed_at, o.created_at AS order_created_at,
                  fc.signed_at AS contract_signed_at, fc.valid_from AS contract_valid_from,
                  NULLIF(BTRIM(fc.contract_number), '') AS contract_number,
                  -- "N. Einzelauftrag" counts the single orders under this
                  -- framework contract. Drafts cancelled before confirmation
                  -- never existed as an order and leave no gap.
                  COALESCE((
                      SELECT COUNT(*)::BIGINT
                      FROM orders sibling
                      WHERE sibling.contract_id = o.contract_id
                        AND (
                            sibling.id = o.id
                            OR NOT (sibling.intake_state = 'draft' AND sibling.status = 'cancelled')
                        )
                        AND (
                            sibling.created_at < o.created_at
                            OR (sibling.created_at = o.created_at AND sibling.id <= o.id)
                        )
                  ), 1) AS order_sequence
           FROM orders o
           LEFT JOIN framework_contracts fc ON fc.id = o.contract_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, "load generated order metadata");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order document context",
        )
    })?;

    Ok(row
        .map(|row| GeneratedOrderMetadata {
            order_date: berlin_business_date(
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("order_signed_at")
                    .ok()
                    .flatten(),
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("order_created_at")
                    .ok()
                    .flatten(),
            ),
            contract_date: row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("contract_signed_at")
                .ok()
                .flatten()
                .map(crate::app_time::date_of)
                .or_else(|| {
                    row.try_get::<Option<NaiveDate>, _>("contract_valid_from")
                        .ok()
                        .flatten()
                }),
            contract_number: row
                .try_get::<Option<String>, _>("contract_number")
                .ok()
                .flatten(),
            order_sequence: row.try_get::<i64, _>("order_sequence").unwrap_or(1).max(1),
        })
        .unwrap_or(GeneratedOrderMetadata {
            order_sequence: 1,
            ..Default::default()
        }))
}

pub(super) async fn load_generated_appointment_scope(
    state: &AppState,
    patient_id: Uuid,
    order_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
) -> Result<GeneratedAppointmentScope, axum::response::Response> {
    if order_id.is_none() && appointment_id.is_none() {
        return Ok(GeneratedAppointmentScope::default());
    }

    let rows_fut = async {
        sqlx::query(
            r#"SELECT a.date, a.title, a.location,
                  (a.appointment_type = 'medical') AS is_medical,
                  p.name AS provider_name,
                  COALESCE(NULLIF(trim(pd.address_supplement), ''), NULLIF(trim(p.address_supplement), '')) AS address_supplement,
                  p.address_street, p.address_zip, p.address_city, p.address_country,
                  COALESCE(NULLIF(trim(pd.fachbereich), ''),
                           NULLIF(trim(p.fachbereich), ''),
                           NULLIF(trim(a.category), '')) AS specialty
           FROM appointments a
           LEFT JOIN providers p ON p.id = a.provider_id
           LEFT JOIN provider_doctors pd ON pd.id = a.doctor_id
           WHERE a.patient_id = $1
             AND a.status <> 'cancelled'
             AND (
                 ($2::UUID IS NOT NULL AND a.order_id = $2)
                 OR ($2::UUID IS NULL AND $3::UUID IS NOT NULL AND a.id = $3)
             )
           ORDER BY a.date, a.time_start NULLS LAST, a.created_at"#,
        )
        .bind(patient_id)
        .bind(order_id)
        .bind(appointment_id)
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, patient_id = %patient_id, ?order_id, ?appointment_id, "load generated appointment scope");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment document context",
            )
        })
    };
    let labels_fut = async {
        crate::services::specialization_labels::SpecializationLabels::load(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "load specialization labels for appointment scope");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load appointment document context",
                )
            })
    };
    let (rows, specialization_labels) = tokio::try_join!(rows_fut, labels_fut)?;
    let mut dates = BTreeSet::new();
    let mut medical_dates = BTreeSet::new();
    let mut specialties = BTreeSet::new();
    let mut clinics = BTreeMap::<String, Option<String>>::new();
    for row in rows {
        let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
        if let Ok(date) = row.try_get::<NaiveDate, _>("date") {
            dates.insert(date);
            if is_medical {
                medical_dates.insert(date);
            }
        }
        if !is_medical {
            continue;
        }
        if let Some(specialty) = row
            .try_get::<Option<String>, _>("specialty")
            .ok()
            .flatten()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            specialties.insert(specialization_labels.label(&specialty, "de"));
        }

        let provider_name = row
            .try_get::<Option<String>, _>("provider_name")
            .ok()
            .flatten()
            .or_else(|| row.try_get::<String, _>("title").ok())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if let Some(provider_name) = provider_name {
            let supplement = row
                .try_get::<Option<String>, _>("address_supplement")
                .ok()
                .flatten()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty());
            let street = row
                .try_get::<Option<String>, _>("address_street")
                .ok()
                .flatten()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty());
            let zip = row
                .try_get::<Option<String>, _>("address_zip")
                .ok()
                .flatten()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty());
            let city = row
                .try_get::<Option<String>, _>("address_city")
                .ok()
                .flatten()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty());
            let country = row
                .try_get::<Option<String>, _>("address_country")
                .ok()
                .flatten()
                .map(|value| german_document_country(&value))
                .filter(|value| !value.is_empty());
            let zip_city = match (zip, city) {
                (Some(zip), Some(city)) => Some(format!("{zip} {city}")),
                (Some(zip), None) => Some(zip),
                (None, Some(city)) => Some(city),
                (None, None) => None,
            };
            let address_parts = [supplement, street, zip_city, country]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
            let address = if address_parts.is_empty() {
                row.try_get::<Option<String>, _>("location")
                    .ok()
                    .flatten()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
            } else {
                Some(address_parts.join(", "))
            };
            clinics.entry(provider_name).or_insert(address);
        }
    }

    let first_date = dates.first().copied();
    let last_date = dates.last().copied();
    let first_examination = medical_dates.first().copied();
    let weeks = medical_dates
        .iter()
        .skip(1)
        .map(|date| {
            let week = date.iso_week();
            format!("{}/{}", week.week(), week.year())
        })
        .collect::<BTreeSet<_>>();
    Ok(GeneratedAppointmentScope {
        clinics: clinics
            .into_iter()
            .map(|(name, address)| ClinicInput { name, address })
            .collect(),
        first_date,
        last_date,
        specialties: (!specialties.is_empty())
            .then(|| specialties.into_iter().collect::<Vec<_>>().join(", ")),
        first_examination,
        examination_weeks: (!weeks.is_empty())
            .then(|| weeks.into_iter().collect::<Vec<_>>().join(", ")),
    })
}

pub(super) async fn quote_lines_without_staff_notes(
    state: &AppState,
    lines: &Value,
) -> Result<Value, axum::response::Response> {
    let Some(array) = lines.as_array() else {
        return Ok(lines.clone());
    };
    let source_id = |line: &Value| {
        line.get("source_order_leistung_id")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
    };
    let source_ids = array.iter().filter_map(source_id).collect::<Vec<_>>();
    let catalog_descriptions: HashMap<Uuid, String> = if source_ids.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, (Uuid, String)>(
            r#"SELECT id, btrim(agency_service_description_snapshot)
               FROM order_leistungen
               WHERE id = ANY($1)
                 AND NULLIF(btrim(agency_service_description_snapshot), '') IS NOT NULL"#,
        )
        .bind(&source_ids)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "load catalogue descriptions of quote lines");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load quote context",
            )
        })?
        .into_iter()
        .collect()
    };
    let mut cleaned = array.clone();
    for line in &mut cleaned {
        let catalog_description = source_id(line).and_then(|id| catalog_descriptions.get(&id));
        let Some(object) = line.as_object_mut() else {
            continue;
        };
        match catalog_description {
            Some(description) => {
                object.insert("notes".to_string(), Value::String(description.clone()));
            }
            None => {
                object.remove("notes");
            }
        }
    }
    Ok(Value::Array(cleaned))
}

pub(super) async fn load_order_quote_summary(
    state: &AppState,
    order_id: Uuid,
) -> Result<Option<OrderQuoteSummary>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT quote_number, total_net::TEXT AS total_net,
                  total_vat::TEXT AS total_vat, total_gross::TEXT AS total_gross,
                  line_items, valid_until, notes
           FROM quotes
           WHERE order_id = $1
             AND status <> 'superseded'
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "load order quote summary");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load quote context",
        )
    })?;

    let mut line_items = match row
        .as_ref()
        .and_then(|row| row.try_get::<Option<Value>, _>("line_items").ok().flatten())
    {
        Some(value) => {
            parse_quote_line_items(&quote_lines_without_staff_notes(state, &value).await?)
        }
        None => Vec::new(),
    };
    exemption_reasons_or_500(state, &mut line_items).await?;
    Ok(row.map(|row| OrderQuoteSummary {
        quote_number: row
            .try_get::<Option<String>, _>("quote_number")
            .ok()
            .flatten(),
        total_net: row
            .try_get::<Option<String>, _>("total_net")
            .ok()
            .flatten()
            .map(|v| fmt_money_de(&v)),
        total_vat: row
            .try_get::<Option<String>, _>("total_vat")
            .ok()
            .flatten()
            .map(|v| fmt_money_de(&v)),
        total_gross: row
            .try_get::<Option<String>, _>("total_gross")
            .ok()
            .flatten()
            .map(|v| fmt_money_de(&v)),
        terms: CostEstimateQuoteTerms {
            valid_until: row
                .try_get::<Option<NaiveDate>, _>("valid_until")
                .ok()
                .flatten(),
            client_note: row
                .try_get::<Option<String>, _>("notes")
                .ok()
                .flatten()
                .filter(|note| !note.trim().is_empty()),
        },
        line_items,
    }))
}

pub(super) async fn load_invoice_payer(
    state: &AppState,
    order_id: Option<Uuid>,
    patient_id: Uuid,
    with_default_payer: bool,
) -> Result<Option<DocPartyBlock>, axum::response::Response> {
    if order_id.is_none() && !with_default_payer {
        return Ok(None);
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %patient_id, ?order_id, "load invoice payer");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load payer context",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    let inherited =
        crate::routes::invoices::payer::inherited_cost_bearer(&mut conn, order_id, patient_id)
            .await
            .map_err(failed)?;
    let record = &inherited.record;
    if matches!(inherited.source, "head_order" | "order")
        && record.payer_role.as_deref()
            == Some(crate::routes::invoices::payer::PAYER_ROLE_CONTRACTING_PARTY)
    {
        return Ok(None);
    }
    let resolved_record = if matches!(inherited.source, "head_order" | "order")
        || (with_default_payer && inherited.source == "default_payer")
    {
        sqlx::query_scalar::<_, Option<Value>>(
            "SELECT invoice_recipient_resolve($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(patient_id)
        .bind(record.payer_patient_id)
        .bind(record.payer_patient_relation_id)
        .bind(&record.contact_name)
        .bind(&record.contact_email)
        .bind(&record.address_street)
        .bind(&record.address_zip)
        .bind(&record.address_city)
        .bind(&record.address_country)
        .bind(&record.address_supplement)
        .fetch_one(&mut *conn)
        .await
        .map_err(failed)?
    } else {
        None
    };
    let (recipient, phone) = if matches!(inherited.source, "head_order" | "order") {
        (resolved_record, record.contact_phone.clone())
    } else if let Some(order_id) = order_id {
        let row = sqlx::query(
            r#"SELECT COALESCE(invoice.recipient_snapshot, invoice_recipient_resolve(
                       invoice.patient_id, invoice.payer_patient_id,
                       invoice.payer_patient_relation_id, invoice.payer_contact_name,
                       invoice.payer_contact_email, invoice.payer_address_street,
                       invoice.payer_address_zip, invoice.payer_address_city,
                       invoice.payer_address_country, invoice.payer_address_supplement)) AS recipient,
                      invoice.payer_contact_phone
               FROM invoices invoice
               WHERE invoice.order_id = $1
                 AND invoice.patient_id = $2
                 AND invoice.status <> 'cancelled'
                 AND invoice.payer_role IS DISTINCT FROM 'invoice_address'
                 AND (invoice.payer_patient_id IS NOT NULL
                      OR invoice.payer_patient_relation_id IS NOT NULL
                      OR NULLIF(btrim(invoice.payer_contact_name), '') IS NOT NULL)
               ORDER BY invoice.released_at DESC NULLS LAST, invoice.created_at DESC
               LIMIT 1"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(failed)?;
        match row {
            Some(row) => (
                row.try_get::<Option<Value>, _>("recipient")
                    .unwrap_or_default(),
                row.try_get::<Option<String>, _>("payer_contact_phone")
                    .unwrap_or_default(),
            ),
            None => (resolved_record, record.contact_phone.clone()),
        }
    } else {
        (resolved_record, record.contact_phone.clone())
    };
    let Some(recipient) = recipient else {
        return Ok(None);
    };
    if !recipient
        .get("is_payer")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Ok(None);
    }
    let text = |key: &str| {
        recipient
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    };
    let Some(name) = text("name") else {
        return Ok(None);
    };
    Ok(Some(DocPartyBlock {
        name,
        email: text("email"),
        phone: phone.filter(|value| !value.trim().is_empty()),
        address_supplement: text("address_supplement"),
        street: text("street"),
        zip: text("zip"),
        city: text("city"),
        country: text("country"),
        ..DocPartyBlock::default()
    }))
}

pub(super) fn merge_payer(manual: DocPartyBlock, invoice: Option<DocPartyBlock>) -> DocPartyBlock {
    let Some(invoice) = invoice else {
        return manual;
    };
    let manual_named = !manual.name.trim().is_empty();
    let manual_address = manual.address_supplement.is_some()
        || manual.street.is_some()
        || manual.zip.is_some()
        || manual.city.is_some()
        || manual.country.is_some();
    if manual_named && manual.name.trim() != invoice.name.trim() {
        return manual;
    }
    let (address_supplement, street, zip, city, country) = if manual_address {
        (
            manual.address_supplement,
            manual.street,
            manual.zip,
            manual.city,
            manual.country,
        )
    } else {
        (
            invoice.address_supplement,
            invoice.street,
            invoice.zip,
            invoice.city,
            invoice.country,
        )
    };
    DocPartyBlock {
        name: if manual_named {
            manual.name
        } else {
            invoice.name
        },
        title: manual.title,
        salutation: manual.salutation,
        first_name: manual.first_name.or(invoice.first_name),
        last_name: manual.last_name.or(invoice.last_name),
        birth_date: manual.birth_date,
        address_supplement,
        street,
        zip,
        city,
        country,
        email: manual.email.or(invoice.email),
        phone: manual.phone.or(invoice.phone),
    }
}
