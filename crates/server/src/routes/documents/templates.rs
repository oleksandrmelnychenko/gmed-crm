use super::*;

pub(super) const PROVIDER_TEMPLATE_ID_PREFIX: &str = "provider_template:";
pub(super) const MAX_GENERATED_MANUAL_TEXT_LEN: usize = 30_000;

#[derive(Clone, Copy)]
pub(super) struct DocumentTemplateDefinition {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    pub(super) art: &'static str,
    pub(super) category: &'static str,
    pub(super) default_auto_name: &'static str,
    pub(super) default_status: &'static str,
    pub(super) default_visibility: &'static str,
    pub(super) mime_type: &'static str,
    pub(super) file_extension: &'static str,
    pub(super) is_medical: bool,
    pub(super) languages: &'static [&'static str],
    pub(super) text_block_keys: &'static [&'static str],
}

#[derive(Clone)]
pub(super) struct ProviderDocumentTemplate {
    pub(super) id: Uuid,
    pub(super) provider_id: Uuid,
    pub(super) provider_name: String,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) doctor_name: Option<String>,
    pub(super) label: String,
    pub(super) description: Option<String>,
    pub(super) art: String,
    pub(super) category: String,
    pub(super) default_auto_name: String,
    pub(super) default_status: String,
    pub(super) default_visibility: String,
    pub(super) is_medical: bool,
    pub(super) supported_languages: Vec<String>,
    pub(super) body_de: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) struct TextBlockDefinition {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    pub(super) de: &'static str,
    pub(super) en: &'static str,
    pub(super) uk: &'static str,
}

#[derive(Clone)]
pub(super) struct GeneratedAppointmentLine {
    pub(super) date: NaiveDate,
    pub(super) time_start: Option<NaiveTime>,
    pub(super) end_date: Option<NaiveDate>,
    pub(super) time_end: Option<NaiveTime>,
    pub(super) kind: TreatmentPlanLineKind,
    pub(super) title: String,
    pub(super) category: Option<String>,
    pub(super) specialization: Option<String>,
    pub(super) patient_plan_text: Option<String>,
    pub(super) patient_preparation_note: Option<String>,
    pub(super) private_names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TreatmentPlanLineKind {
    MedicalVisit,
    OtherAppointment,
    ConciergeService(&'static str),
}

#[derive(Clone)]
pub(super) struct GeneratedMedicationLine {
    pub(super) trade_name: String,
    pub(super) ingredient: Option<String>,
    pub(super) dose: Option<String>,
    pub(super) dose_unit: Option<String>,
    pub(super) schedule: Option<String>,
    pub(super) dosage_form: Option<String>,
    pub(super) unit: Option<String>,
    pub(super) note: Option<String>,
    pub(super) reason: Option<String>,
    pub(super) since: Option<String>,
    pub(super) expiry_date: Option<NaiveDate>,
    pub(super) prescribing_doctor: Option<String>,
    pub(super) medication_type: String,
    pub(super) source_case_id: String,
    pub(super) source_case_reason: Option<String>,
}

pub(super) struct GeneratedTreatmentPlanContext {
    pub(super) patient_pid: String,
    pub(super) patient_name: String,
    pub(super) patient_title: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) order_number: Option<String>,
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) introduction: Option<String>,
    pub(super) closing_note: Option<String>,
    pub(super) treatment_plan_note: Option<String>,
    pub(super) weekday_second_language: Option<String>,
    pub(super) machine_translated: bool,
    pub(super) appointments: Vec<GeneratedAppointmentLine>,
    pub(super) text_blocks: Vec<String>,
    pub(super) agency: AgencyContractSettings,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

pub(super) struct GeneratedMedicationSummaryContext {
    pub(super) patient_pid: String,
    pub(super) patient_name: String,
    pub(super) patient_title: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) introduction: Option<String>,
    pub(super) closing_note: Option<String>,
    pub(super) scope_note: String,
    pub(super) medications: Vec<GeneratedMedicationLine>,
    pub(super) text_blocks: Vec<String>,
    pub(super) agency: AgencyContractSettings,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone)]
pub(super) struct GeneratedContractLineItem {
    pub(super) description_items: Option<Vec<crate::service_description::ServiceDescriptionItem>>,
    pub(super) localized_sections: Vec<(String, String)>,
    pub(super) description: String,
    pub(super) quantity: String,
    pub(super) unit_price: String,
    pub(super) line_gross: String,
    pub(super) vat_rate: Option<String>,
    pub(super) is_cost_passthrough: bool,
    pub(super) notes: Option<String>,
    pub(super) tax_profile_id: Option<Uuid>,
    pub(super) vat_category: Option<String>,
    pub(super) exemption_reason: Option<String>,
}

pub(super) async fn exemption_reasons_or_500(
    state: &AppState,
    items: &mut [GeneratedContractLineItem],
) -> Result<(), axum::response::Response> {
    let result = match state.db.acquire().await {
        Ok(mut conn) => apply_contract_exemption_reasons(&mut conn, items).await,
        Err(error) => Err(error),
    };
    result.map_err(|error| {
        tracing::error!(%error, "load the exemption reasons of the tax profiles");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load tax profiles",
        )
    })
}

pub(super) async fn apply_contract_exemption_reasons(
    conn: &mut sqlx::PgConnection,
    items: &mut [GeneratedContractLineItem],
) -> Result<(), sqlx::Error> {
    if items.is_empty() {
        return Ok(());
    }
    let catalog = crate::tax_exemptions::ExemptionCatalog::load(conn).await?;
    for item in items {
        item.exemption_reason = catalog
            .resolve(
                contract_line_vat_rate(item),
                item.is_cost_passthrough || is_estimated_outlays_item(item),
                item.tax_profile_id,
                item.vat_category.as_deref(),
            )
            .map(|exemption| exemption.reason);
    }
    Ok(())
}

pub(super) struct GeneratedCostEstimateCatalogSelection {
    pub(super) work_type_ids: Vec<Uuid>,
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) total_range: String,
}

pub(super) const COST_ESTIMATE_WORK_TYPE_IDS_BINDING_KEY: &str = "_cost_estimate_work_type_ids";
pub(super) const COST_ESTIMATE_WORK_TYPES_REQUIRED: &str =
    "Select medical work types before creating the preliminary cost calculation";
pub(super) const COST_ESTIMATE_MEDICAL_LINES_REQUIRED: &str =
    "Enter the medical services before creating the preliminary cost calculation";

pub(super) struct CostEstimateLines {
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) total_range: Option<String>,
    pub(super) work_type_ids: Vec<Uuid>,
}

pub(super) fn resolve_cost_estimate_lines(
    selection: Option<GeneratedCostEstimateCatalogSelection>,
    work_types_are_the_source: bool,
    bindings: &DocumentBindingOverrides,
) -> Result<CostEstimateLines, &'static str> {
    if let Some(selection) = selection.filter(|selection| !selection.line_items.is_empty()) {
        return Ok(CostEstimateLines {
            line_items: selection.line_items,
            total_range: Some(selection.total_range),
            work_type_ids: selection.work_type_ids,
        });
    }
    if work_types_are_the_source {
        return Err(COST_ESTIMATE_WORK_TYPES_REQUIRED);
    }
    let line_items = service_lines_to_items(&bindings.service_lines);
    if line_items.is_empty() {
        return Err(COST_ESTIMATE_MEDICAL_LINES_REQUIRED);
    }
    Ok(CostEstimateLines {
        line_items,
        total_range: bindings
            .estimate_total
            .clone()
            .filter(|value| !value.trim().is_empty()),
        work_type_ids: Vec::new(),
    })
}

#[allow(dead_code)]
pub(super) struct GeneratedFrameworkContractContext {
    pub(super) patient_pid: String,
    pub(super) patient_name: String,
    pub(super) patient_title: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) patient_address: Option<String>,
    pub(super) patient_email: Option<String>,
    pub(super) patient_phone: Option<String>,
    pub(super) patient_salutation: Option<String>,
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) introduction: Option<String>,
    pub(super) closing_note: Option<String>,
    pub(super) agency: AgencyContractSettings,
    pub(super) party_sign_place: Option<String>,
    pub(super) party_sign_date: Option<NaiveDate>,
    pub(super) agency_sign_place: Option<String>,
    pub(super) agency_sign_date: Option<NaiveDate>,
    pub(super) effective_date: Option<NaiveDate>,
    pub(super) cost_threshold: Option<String>,
    pub(super) order_sequence: i64,
    pub(super) extra_release_recipients: Option<String>,
    pub(super) contract_number: String,
    pub(super) contract_status: String,
    pub(super) valid_from: Option<NaiveDate>,
    pub(super) signed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) order_number: Option<String>,
    pub(super) quote_number: Option<String>,
    pub(super) quote_valid_until: Option<NaiveDate>,
    pub(super) quote_total_net: Option<String>,
    pub(super) quote_total_vat: Option<String>,
    pub(super) quote_total_gross: Option<String>,
    pub(super) quote_notes: Option<String>,
    pub(super) conditions: Vec<(String, String)>,
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) text_blocks: Vec<String>,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
    pub(super) contracting: ContractingDoc,
}

pub(super) struct GeneratedVisaInvitationContext {
    pub(super) patient_pid: String,
    pub(super) patient_name: String,
    pub(super) patient_title: Option<String>,
    pub(super) patient: DocPartyBlock,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) introduction: Option<String>,
    pub(super) closing_note: Option<String>,
    pub(super) agency: AgencyContractSettings,
    pub(super) nationality: Option<String>,
    pub(super) residence_country: Option<String>,
    pub(super) passport_number: Option<String>,
    pub(super) passport_valid_until: Option<NaiveDate>,
    pub(super) recipient_block: Option<String>,
    pub(super) clinics: Vec<ClinicInput>,
    pub(super) contact_phones: Option<String>,
    pub(super) sign_place: Option<String>,
    pub(super) sign_date: Option<NaiveDate>,
    pub(super) provider_name: Option<String>,
    pub(super) doctor_name: Option<String>,
    pub(super) appointment_title: Option<String>,
    pub(super) appointment_date: Option<NaiveDate>,
    pub(super) appointment_time: Option<NaiveTime>,
    pub(super) location: Option<String>,
    pub(super) order_number: Option<String>,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

#[allow(dead_code)]
pub(super) struct GeneratedPatientStickerContext {
    pub(super) patient_pid: String,
    pub(super) patient_title: Option<String>,
    pub(super) patient_salutation: String,
    pub(super) patient_first_name: String,
    pub(super) patient_last_name: String,
    pub(super) birth_date: NaiveDate,
    pub(super) country_code: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) kt1: Option<String>,
    pub(super) kt2: Option<String>,
    pub(super) cost_code: Option<String>,
    pub(super) agency: PatientLabelAgencySettings,
    pub(super) format: PatientLabelFormat,
    pub(super) auto_name: String,
    pub(super) language: String,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

pub(super) struct GeneratedProviderTemplateContext {
    pub(super) patient_pid: String,
    pub(super) patient_name: String,
    pub(super) patient_title: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title: String,
    pub(super) description: Option<String>,
    pub(super) provider_name: String,
    pub(super) doctor_name: Option<String>,
    pub(super) appointment_title: Option<String>,
    pub(super) appointment_date: Option<NaiveDate>,
    pub(super) appointment_time: Option<NaiveTime>,
    pub(super) location: Option<String>,
    pub(super) order_number: Option<String>,
    pub(super) body_paragraphs: Vec<String>,
    pub(super) agency: AgencyContractSettings,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone, Default)]
pub(super) struct DocPartyBlock {
    pub(super) name: String,
    pub(super) title: Option<String>,
    pub(super) salutation: Option<String>,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
}

pub(super) fn german_iso_country_name(code: &str) -> Option<&'static str> {
    match code {
        "AD" => Some("Andorra"),
        "AE" => Some("Vereinigte Arabische Emirate"),
        "AF" => Some("Afghanistan"),
        "AG" => Some("Antigua und Barbuda"),
        "AI" => Some("Anguilla"),
        "AL" => Some("Albanien"),
        "AM" => Some("Armenien"),
        "AO" => Some("Angola"),
        "AQ" => Some("Antarktis"),
        "AR" => Some("Argentinien"),
        "AS" => Some("Amerikanisch-Samoa"),
        "AT" => Some("Österreich"),
        "AU" => Some("Australien"),
        "AW" => Some("Aruba"),
        "AX" => Some("Ålandinseln"),
        "AZ" => Some("Aserbaidschan"),
        "BA" => Some("Bosnien und Herzegowina"),
        "BB" => Some("Barbados"),
        "BD" => Some("Bangladesch"),
        "BE" => Some("Belgien"),
        "BF" => Some("Burkina Faso"),
        "BG" => Some("Bulgarien"),
        "BH" => Some("Bahrain"),
        "BI" => Some("Burundi"),
        "BJ" => Some("Benin"),
        "BL" => Some("St. Barthélemy"),
        "BM" => Some("Bermuda"),
        "BN" => Some("Brunei Darussalam"),
        "BO" => Some("Bolivien"),
        "BQ" => Some("Karibische Niederlande"),
        "BR" => Some("Brasilien"),
        "BS" => Some("Bahamas"),
        "BT" => Some("Bhutan"),
        "BV" => Some("Bouvetinsel"),
        "BW" => Some("Botsuana"),
        "BY" => Some("Belarus"),
        "BZ" => Some("Belize"),
        "CA" => Some("Kanada"),
        "CC" => Some("Kokosinseln"),
        "CD" => Some("Kongo-Kinshasa"),
        "CF" => Some("Zentralafrikanische Republik"),
        "CG" => Some("Kongo-Brazzaville"),
        "CH" => Some("Schweiz"),
        "CI" => Some("Côte d’Ivoire"),
        "CK" => Some("Cookinseln"),
        "CL" => Some("Chile"),
        "CM" => Some("Kamerun"),
        "CN" => Some("China"),
        "CO" => Some("Kolumbien"),
        "CR" => Some("Costa Rica"),
        "CU" => Some("Kuba"),
        "CV" => Some("Cabo Verde"),
        "CW" => Some("Curaçao"),
        "CX" => Some("Weihnachtsinsel"),
        "CY" => Some("Zypern"),
        "CZ" => Some("Tschechien"),
        "DE" => Some("Deutschland"),
        "DJ" => Some("Dschibuti"),
        "DK" => Some("Dänemark"),
        "DM" => Some("Dominica"),
        "DO" => Some("Dominikanische Republik"),
        "DZ" => Some("Algerien"),
        "EC" => Some("Ecuador"),
        "EE" => Some("Estland"),
        "EG" => Some("Ägypten"),
        "EH" => Some("Westsahara"),
        "ER" => Some("Eritrea"),
        "ES" => Some("Spanien"),
        "ET" => Some("Äthiopien"),
        "FI" => Some("Finnland"),
        "FJ" => Some("Fidschi"),
        "FK" => Some("Falklandinseln"),
        "FM" => Some("Mikronesien"),
        "FO" => Some("Färöer"),
        "FR" => Some("Frankreich"),
        "GA" => Some("Gabun"),
        "GB" => Some("Vereinigtes Königreich"),
        "GD" => Some("Grenada"),
        "GE" => Some("Georgien"),
        "GF" => Some("Französisch-Guayana"),
        "GG" => Some("Guernsey"),
        "GH" => Some("Ghana"),
        "GI" => Some("Gibraltar"),
        "GL" => Some("Grönland"),
        "GM" => Some("Gambia"),
        "GN" => Some("Guinea"),
        "GP" => Some("Guadeloupe"),
        "GQ" => Some("Äquatorialguinea"),
        "GR" => Some("Griechenland"),
        "GS" => Some("Südgeorgien und die Südlichen Sandwichinseln"),
        "GT" => Some("Guatemala"),
        "GU" => Some("Guam"),
        "GW" => Some("Guinea-Bissau"),
        "GY" => Some("Guyana"),
        "HK" => Some("Sonderverwaltungsregion Hongkong"),
        "HM" => Some("Heard und McDonaldinseln"),
        "HN" => Some("Honduras"),
        "HR" => Some("Kroatien"),
        "HT" => Some("Haiti"),
        "HU" => Some("Ungarn"),
        "ID" => Some("Indonesien"),
        "IE" => Some("Irland"),
        "IL" => Some("Israel"),
        "IM" => Some("Isle of Man"),
        "IN" => Some("Indien"),
        "IO" => Some("Britisches Territorium im Indischen Ozean"),
        "IQ" => Some("Irak"),
        "IR" => Some("Iran"),
        "IS" => Some("Island"),
        "IT" => Some("Italien"),
        "JE" => Some("Jersey"),
        "JM" => Some("Jamaika"),
        "JO" => Some("Jordanien"),
        "JP" => Some("Japan"),
        "KE" => Some("Kenia"),
        "KG" => Some("Kirgisistan"),
        "KH" => Some("Kambodscha"),
        "KI" => Some("Kiribati"),
        "KM" => Some("Komoren"),
        "KN" => Some("St. Kitts und Nevis"),
        "KP" => Some("Nordkorea"),
        "KR" => Some("Südkorea"),
        "KW" => Some("Kuwait"),
        "KY" => Some("Kaimaninseln"),
        "KZ" => Some("Kasachstan"),
        "LA" => Some("Laos"),
        "LB" => Some("Libanon"),
        "LC" => Some("St. Lucia"),
        "LI" => Some("Liechtenstein"),
        "LK" => Some("Sri Lanka"),
        "LR" => Some("Liberia"),
        "LS" => Some("Lesotho"),
        "LT" => Some("Litauen"),
        "LU" => Some("Luxemburg"),
        "LV" => Some("Lettland"),
        "LY" => Some("Libyen"),
        "MA" => Some("Marokko"),
        "MC" => Some("Monaco"),
        "MD" => Some("Republik Moldau"),
        "ME" => Some("Montenegro"),
        "MF" => Some("St. Martin"),
        "MG" => Some("Madagaskar"),
        "MH" => Some("Marshallinseln"),
        "MK" => Some("Nordmazedonien"),
        "ML" => Some("Mali"),
        "MM" => Some("Myanmar"),
        "MN" => Some("Mongolei"),
        "MO" => Some("Sonderverwaltungsregion Macau"),
        "MP" => Some("Nördliche Marianen"),
        "MQ" => Some("Martinique"),
        "MR" => Some("Mauretanien"),
        "MS" => Some("Montserrat"),
        "MT" => Some("Malta"),
        "MU" => Some("Mauritius"),
        "MV" => Some("Malediven"),
        "MW" => Some("Malawi"),
        "MX" => Some("Mexiko"),
        "MY" => Some("Malaysia"),
        "MZ" => Some("Mosambik"),
        "NA" => Some("Namibia"),
        "NC" => Some("Neukaledonien"),
        "NE" => Some("Niger"),
        "NF" => Some("Norfolkinsel"),
        "NG" => Some("Nigeria"),
        "NI" => Some("Nicaragua"),
        "NL" => Some("Niederlande"),
        "NO" => Some("Norwegen"),
        "NP" => Some("Nepal"),
        "NR" => Some("Nauru"),
        "NU" => Some("Niue"),
        "NZ" => Some("Neuseeland"),
        "OM" => Some("Oman"),
        "PA" => Some("Panama"),
        "PE" => Some("Peru"),
        "PF" => Some("Französisch-Polynesien"),
        "PG" => Some("Papua-Neuguinea"),
        "PH" => Some("Philippinen"),
        "PK" => Some("Pakistan"),
        "PL" => Some("Polen"),
        "PM" => Some("St. Pierre und Miquelon"),
        "PN" => Some("Pitcairninseln"),
        "PR" => Some("Puerto Rico"),
        "PS" => Some("Palästinensische Autonomiegebiete"),
        "PT" => Some("Portugal"),
        "PW" => Some("Palau"),
        "PY" => Some("Paraguay"),
        "QA" => Some("Katar"),
        "RE" => Some("Réunion"),
        "RO" => Some("Rumänien"),
        "RS" => Some("Serbien"),
        "RU" => Some("Russland"),
        "RW" => Some("Ruanda"),
        "SA" => Some("Saudi-Arabien"),
        "SB" => Some("Salomonen"),
        "SC" => Some("Seychellen"),
        "SD" => Some("Sudan"),
        "SE" => Some("Schweden"),
        "SG" => Some("Singapur"),
        "SH" => Some("St. Helena"),
        "SI" => Some("Slowenien"),
        "SJ" => Some("Spitzbergen und Jan Mayen"),
        "SK" => Some("Slowakei"),
        "SL" => Some("Sierra Leone"),
        "SM" => Some("San Marino"),
        "SN" => Some("Senegal"),
        "SO" => Some("Somalia"),
        "SR" => Some("Suriname"),
        "SS" => Some("Südsudan"),
        "ST" => Some("São Tomé und Príncipe"),
        "SV" => Some("El Salvador"),
        "SX" => Some("Sint Maarten"),
        "SY" => Some("Syrien"),
        "SZ" => Some("Eswatini"),
        "TC" => Some("Turks- und Caicosinseln"),
        "TD" => Some("Tschad"),
        "TF" => Some("Französische Süd- und Antarktisgebiete"),
        "TG" => Some("Togo"),
        "TH" => Some("Thailand"),
        "TJ" => Some("Tadschikistan"),
        "TK" => Some("Tokelau"),
        "TL" => Some("Timor-Leste"),
        "TM" => Some("Turkmenistan"),
        "TN" => Some("Tunesien"),
        "TO" => Some("Tonga"),
        "TR" => Some("Türkei"),
        "TT" => Some("Trinidad und Tobago"),
        "TV" => Some("Tuvalu"),
        "TW" => Some("Taiwan"),
        "TZ" => Some("Tansania"),
        "UA" => Some("Ukraine"),
        "UG" => Some("Uganda"),
        "UM" => Some("Amerikanische Überseeinseln"),
        "US" => Some("Vereinigte Staaten"),
        "UY" => Some("Uruguay"),
        "UZ" => Some("Usbekistan"),
        "VA" => Some("Vatikanstadt"),
        "VC" => Some("St. Vincent und die Grenadinen"),
        "VE" => Some("Venezuela"),
        "VG" => Some("Britische Jungferninseln"),
        "VI" => Some("Amerikanische Jungferninseln"),
        "VN" => Some("Vietnam"),
        "VU" => Some("Vanuatu"),
        "WF" => Some("Wallis und Futuna"),
        "WS" => Some("Samoa"),
        "YE" => Some("Jemen"),
        "YT" => Some("Mayotte"),
        "ZA" => Some("Südafrika"),
        "ZM" => Some("Sambia"),
        "ZW" => Some("Simbabwe"),
        _ => None,
    }
}

pub(crate) fn is_iso_country_code(code: &str) -> bool {
    german_iso_country_name(code).is_some()
}

pub(crate) fn german_document_country(value: &str) -> String {
    let value = value.trim();
    let normalized = value.to_ascii_uppercase();
    if let Some(german) = german_iso_country_name(&normalized) {
        return german.to_string();
    }
    let german = match normalized.as_str() {
        "DE" | "DEU" | "GERMANY" | "DEUTSCHLAND" => "Deutschland",
        "UA" | "UKR" | "UKRAINE" => "Ukraine",
        "AT" | "AUT" | "AUSTRIA" => "Österreich",
        "CH" | "CHE" | "SWITZERLAND" => "Schweiz",
        "PL" | "POL" | "POLAND" => "Polen",
        "CZ" | "CZE" | "CZECH REPUBLIC" | "CZECHIA" => "Tschechien",
        "DK" | "DNK" | "DENMARK" => "Dänemark",
        "LV" | "LVA" | "LATVIA" => "Lettland",
        "GR" | "GRC" | "GREECE" => "Griechenland",
        "TR" | "TUR" | "TURKEY" => "Türkei",
        "AE" | "ARE" | "UAE" | "UNITED ARAB EMIRATES" => "Vereinigte Arabische Emirate",
        "SA" | "SAU" | "SAUDI ARABIA" => "Saudi-Arabien",
        "EG" | "EGY" | "EGYPT" => "Ägypten",
        "NG" | "NGA" | "NIGERIA" => "Nigeria",
        "GH" | "GHA" | "GHANA" => "Ghana",
        "BR" | "BRA" | "BRAZIL" => "Brasilien",
        "CN" | "CHN" | "CHINA" => "China",
        "RU" | "RUS" | "RUSSIA" => "Russland",
        "PK" | "PAK" | "PAKISTAN" => "Pakistan",
        "GB" | "GBR" | "UK" | "UNITED KINGDOM" => "Vereinigtes Königreich",
        "US" | "USA" | "UNITED STATES" | "UNITED STATES OF AMERICA" => "Vereinigte Staaten",
        _ => value,
    };
    german.to_string()
}

pub(super) fn german_country_names(value: Option<&str>) -> Option<String> {
    let names = value
        .unwrap_or_default()
        .split([',', ';', '/'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(german_document_country)
        .collect::<Vec<_>>();
    (!names.is_empty()).then(|| names.join(", "))
}

#[allow(dead_code)]
impl DocPartyBlock {
    pub(super) fn payer_fingerprint(&self) -> String {
        use sha2::Digest;
        let mut snapshot = json!({
            "name": self.name, "birth_date": self.birth_date, "street": self.street,
            "zip": self.zip, "city": self.city, "country": self.country,
            "email": self.email, "phone": self.phone,
        });
        if let Some(supplement) = self
            .address_supplement
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            snapshot["address_supplement"] = json!(supplement);
        }
        hex::encode(sha2::Sha256::digest(snapshot.to_string().as_bytes()))
    }

    pub(super) fn address_lines(&self) -> Vec<String> {
        let text = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let locality = [text(&self.zip), text(&self.city)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        [
            text(&self.address_supplement),
            text(&self.street),
            (!locality.is_empty()).then_some(locality),
            text(&self.country).map(|country| german_document_country(&country)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub(super) fn address_line(&self) -> Option<String> {
        let supplement = self
            .address_supplement
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let street = self
            .street
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let city = {
            let zip = self.zip.as_deref().map(str::trim).filter(|v| !v.is_empty());
            let city = self
                .city
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty());
            match (zip, city) {
                (Some(zip), Some(city)) => Some(format!("{zip} {city}")),
                (Some(zip), None) => Some(zip.to_string()),
                (None, Some(city)) => Some(city.to_string()),
                (None, None) => None,
            }
        };
        let country = self
            .country
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(german_document_country);
        let parts: Vec<String> = [
            supplement.map(ToOwned::to_owned),
            street.map(ToOwned::to_owned),
            city,
            country,
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" | "))
        }
    }

    pub(super) fn name_with_title(&self) -> String {
        match self
            .title
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(title) => format!("{title} {}", self.name).trim().to_string(),
            None => self.name.clone(),
        }
    }

    pub(super) fn clean_salutation(&self) -> Option<&str> {
        self.salutation
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
    }

    pub(super) fn address_salutation(&self) -> Option<&str> {
        if crate::services::contracting_party::is_minor_on(
            self.birth_date,
            crate::app_time::today(),
        ) {
            return None;
        }
        self.clean_salutation()
    }

    pub(super) fn name_with_salutation(&self) -> String {
        match self.address_salutation() {
            Some(salutation) => format!("{salutation} {}", self.name).trim().to_string(),
            None => self.name.clone(),
        }
    }

    pub(super) fn name_with_salutation_declined(&self) -> String {
        match self.address_salutation() {
            Some("Herr") => format!("Herrn {}", self.name).trim().to_string(),
            _ => self.name_with_salutation(),
        }
    }

    pub(super) fn name_last_comma_first(&self) -> String {
        let first = self
            .first_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let last = self
            .last_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        match (last, first) {
            (Some(last), Some(first)) => format!("{last}, {first}"),
            (Some(last), None) => last.to_string(),
            _ => {
                let trimmed = self.name.trim();
                match trimmed.rsplit_once(' ') {
                    Some((first, last)) => format!("{}, {}", last.trim(), first.trim()),
                    None => trimmed.to_string(),
                }
            }
        }
    }
}

#[derive(Clone, Default)]
#[allow(dead_code)]
pub(super) struct AgencyContractSettings {
    pub(super) name: String,
    pub(super) care_of: Option<String>,
    pub(super) principal_birth_date: Option<NaiveDate>,
    pub(super) address: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) email: Option<String>,
    pub(super) website: Option<String>,
    pub(super) privacy_email: Option<String>,
    pub(super) sign_place: String,
    pub(super) data_system_name: String,
    pub(super) data_controller_statement: String,
    pub(super) data_processor_notice: Option<String>,
    pub(super) bank_holder: Option<String>,
    pub(super) bank_name: Option<String>,
    pub(super) bank_swift: Option<String>,
    pub(super) bank_iban: Option<String>,
}

#[allow(dead_code)]
pub(super) struct GeneratedSingleOrderContext {
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) patient_pid: String,
    pub(super) party: DocPartyBlock,
    pub(super) agency: AgencyContractSettings,
    pub(super) order_number: String,
    pub(super) contract_number: Option<String>,
    pub(super) order_sequence: i64,
    pub(super) order_date: Option<NaiveDate>,
    pub(super) document_date: Option<NaiveDate>,
    pub(super) contract_date: Option<NaiveDate>,
    pub(super) specialties: Option<String>,
    pub(super) examination_purpose: Option<String>,
    pub(super) treatment_purpose: Option<String>,
    pub(super) order_components: Option<String>,
    pub(super) period_from: Option<NaiveDate>,
    pub(super) period_to: Option<NaiveDate>,
    pub(super) payer: Option<DocPartyBlock>,
    pub(super) quote_number: Option<String>,
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) total_net: Option<String>,
    pub(super) total_vat: Option<String>,
    pub(super) total_gross: Option<String>,
    pub(super) party_sign_place: Option<String>,
    pub(super) party_sign_date: Option<NaiveDate>,
    pub(super) agency_sign_place: Option<String>,
    pub(super) agency_sign_date: Option<NaiveDate>,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
    pub(super) contracting: ContractingDoc,
    pub(super) has_flat_fee: bool,
}

pub(super) async fn order_has_flat_fee(state: &AppState, order_id: Option<Uuid>) -> bool {
    let Some(order_id) = order_id else {
        return true;
    };
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM order_leistungen line
               JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
               WHERE line.order_id = $1
                 AND line.status <> 'cancelled'
                 AND catalog.due_in_full_on_termination)"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_else(|error| {
        tracing::error!(%error, %order_id, "check the flat fee of an order");
        false
    })
}

#[allow(dead_code)]
pub(super) struct GeneratedCostCoverageContext {
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) patient: DocPartyBlock,
    pub(super) payer: DocPartyBlock,
    pub(super) agency: AgencyContractSettings,
    pub(super) order_number: String,
    pub(super) order_sequence: i64,
    pub(super) order_date: Option<NaiveDate>,
    pub(super) document_date: Option<NaiveDate>,
    pub(super) contract_date: Option<NaiveDate>,
    pub(super) quote_number: Option<String>,
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) service_catalog: Vec<(String, String)>,
    pub(super) total_net: Option<String>,
    pub(super) total_vat: Option<String>,
    pub(super) total_gross: Option<String>,
    pub(super) payer_sign_place: Option<String>,
    pub(super) payer_sign_date: Option<NaiveDate>,
    pub(super) agency_sign_place: Option<String>,
    pub(super) agency_sign_date: Option<NaiveDate>,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
    pub(super) contracting: ContractingDoc,
}

#[allow(dead_code)]
pub(super) struct GeneratedCostEstimateContext {
    pub(super) language: String,
    pub(super) auto_name: String,
    pub(super) title_override: Option<String>,
    pub(super) patient: DocPartyBlock,
    pub(super) patient_pid: String,
    pub(super) order_number: Option<String>,
    pub(super) estimate_date: Option<NaiveDate>,
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) total_range: Option<String>,
    pub(super) agency: AgencyContractSettings,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
    pub(super) contracting: ContractingDoc,
}

pub(super) struct GeneratedAppointmentConfirmationContext {
    pub(super) language: String,
    pub(super) title_override: Option<String>,
    pub(super) doc_id: Option<String>,
    pub(super) patient: DocPartyBlock,
    pub(super) passport_number: Option<String>,
    pub(super) passport_valid_until: Option<NaiveDate>,
    pub(super) recipient_block: Option<String>,
    pub(super) clinics: Vec<ClinicInput>,
    pub(super) first_examination: Option<NaiveDate>,
    pub(super) examination_weeks: Option<String>,
    pub(super) continuation_statement: Option<String>,
    pub(super) contact_phones: Option<String>,
    pub(super) agency: AgencyContractSettings,
    pub(super) sign_place: Option<String>,
    pub(super) sign_date: Option<NaiveDate>,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

#[allow(dead_code)]
pub(super) struct GeneratedConsentContext {
    pub(super) sole_guardian: bool,
    pub(super) court_guardian: bool,
    pub(super) auto_name: String,
    pub(super) document_reference: String,
    pub(super) child_name: Option<String>,
    pub(super) child_birth_date: Option<NaiveDate>,
    pub(super) child_address: Option<String>,
    pub(super) guardian_name: Option<String>,
    pub(super) guardian_label: Option<String>,
    pub(super) guardian_birth_date: Option<NaiveDate>,
    pub(super) guardian_address: Option<String>,
    pub(super) guardian2_name: Option<String>,
    pub(super) guardian2_label: Option<String>,
    pub(super) guardian2_birth_date: Option<NaiveDate>,
    pub(super) extra_release_recipients: Option<String>,
    pub(super) own_choice: Option<crate::consent_choices::OwnConsentChoice>,
    pub(super) agency: AgencyContractSettings,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ConsentGuardian {
    pub(super) name: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) address: Option<String>,
    pub(super) email: Option<String>,
}

pub(super) async fn lead_consent_guardians(
    state: &AppState,
    lead_id: Uuid,
    choice: Option<&crate::consent_choices::OwnConsentChoice>,
) -> Result<Vec<ConsentGuardian>, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(loaded) = crate::routes::lead_representatives::load(&mut conn, lead_id).await? else {
        return Ok(Vec::new());
    };
    let mut people = loaded
        .representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .collect::<Vec<_>>();
    if let Some(choice) = choice
        && let Some(position) = people.iter().position(|person| {
            person.email.as_deref().is_some_and(|email| {
                choice
                    .chosen_by_emails
                    .contains(&email.trim().to_lowercase())
            })
        })
    {
        let chooser = people.remove(position);
        people.insert(0, chooser);
    }
    Ok(people
        .into_iter()
        .map(|person| ConsentGuardian {
            name: Some(person.name()).filter(|name| !name.is_empty()),
            birth_date: person.date_of_birth,
            address: DocPartyBlock {
                address_supplement: person.extras.address_supplement.clone(),
                street: person.extras.street.clone(),
                zip: person.extras.zip.clone(),
                city: person.extras.city.clone(),
                country: person.extras.country.clone(),
                ..Default::default()
            }
            .address_line(),
            email: person.email.clone(),
        })
        .collect())
}

#[derive(Clone, Copy)]
pub(super) struct PatientUploadPreset {
    pub(super) kind: &'static str,
    pub(super) art: &'static str,
    pub(super) category: &'static str,
    pub(super) default_title: &'static str,
    pub(super) is_medical: bool,
}

pub(super) const DOCUMENT_TEMPLATES: &[DocumentTemplateDefinition] = &[
    DocumentTemplateDefinition {
        id: "free_text_document",
        label: "Freies Dokument",
        description: "Individuelles PDF mit frei definierbarem Titel und Text.",
        art: "free_text_document",
        category: "administrative",
        default_auto_name: "Freies Dokument",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de", "en", "ru"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "treatment_plan",
        label: "Untersuchungsplan",
        description: "Druckfertiges Programm der medizinischen Untersuchungen nach Tagen mit wiederverwendbaren Hinweisblöcken.",
        art: "treatment_plan",
        category: "treatment_plan",
        default_auto_name: "Untersuchungsplan",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: true,
        languages: &["de"],
        text_block_keys: &[
            "fasting",
            "bring_documents",
            "morning_medication",
            "payment_clearance",
            "interpreter_briefing",
        ],
    },
    DocumentTemplateDefinition {
        id: "medication_summary",
        label: "Medikamentenübersicht",
        description: "Konsolidierte Medikamentenübersicht für den ausgewählten Patientenkontext.",
        art: "medication_summary",
        category: "medication_summary",
        default_auto_name: "Medikamentenübersicht",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: true,
        languages: &["de"],
        text_block_keys: &[
            "doctor_changes_only",
            "carry_updated_list",
            "temporary_medication_review",
        ],
    },
    DocumentTemplateDefinition {
        id: "framework_contract",
        label: "Rahmendienstleistungsvertrag",
        description: "Patientenseitiger Rahmendienstleistungsvertrag aus Vertragsdaten und Klauseln.",
        art: "framework_contract",
        category: "contract",
        default_auto_name: "Rahmendienstleistungsvertrag",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[
            "contract_scope_clause",
            "quote_reference_clause",
            "cost_passthrough_clause",
            "privacy_contract_clause",
        ],
    },
    DocumentTemplateDefinition {
        id: "visa_invitation_letter",
        label: "Einladungsschreiben (Visum)",
        description: "Formelles Einladungsschreiben für Botschaft oder Konsulat aus Patient- und Terminkontext.",
        art: "visa_invitation",
        category: "visa_invitation_letter",
        default_auto_name: "Einladungsschreiben (Visum)",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_sticker_compact",
        label: "Patientenetikett · Kompakt 90 x 48 mm",
        description: "Kompaktes Patientenetikett mit Kontaktblock der Agentur.",
        art: "patient_sticker",
        category: "administrative",
        default_auto_name: "Patientenetikett",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_sticker_standard",
        label: "Patientenetikett · Standard 105 x 74 mm",
        description: "Standard-Patientenetikett mit Kontaktblock der Agentur.",
        art: "patient_sticker",
        category: "administrative",
        default_auto_name: "Patientenetikett",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_sticker_sheet",
        label: "Patientenetikett · Bogen 70 x 36 mm (HERMA 4360)",
        description: "Kleines Patientenetikett im Bogenformat mit Kontaktblock der Agentur.",
        art: "patient_sticker",
        category: "administrative",
        default_auto_name: "Patientenetikett",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "single_order",
        label: "Einzelauftrag",
        description: "Einzelauftrag zum Rahmendienstleistungsvertrag mit Leistungsumfang und optionaler Kostenübernahme durch Dritte.",
        art: "single_order",
        category: "administrative_single_order",
        default_auto_name: "Einzelauftrag",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "order_cost_estimate",
        label: "Kostenvoranschlag zum Einzelauftrag",
        description: "Separate Anlage 1 zum Einzelauftrag mit Leistungen, Preisen, Summen, Bankverbindung und Unterschriften.",
        art: "order_cost_estimate",
        category: "finance_order_cost_estimate",
        default_auto_name: "Kostenvoranschlag zum Einzelauftrag",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "cost_coverage_declaration",
        label: "Kostenübernahmeerklärung",
        description: "Kostenübernahmeerklärung durch Dritte mit Vergütung, Kostenvoranschlag und Bankdaten der Agentur.",
        art: "cost_coverage_declaration",
        category: "finance_cost_coverage",
        default_auto_name: "Kostenübernahmeerklärung",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "cost_estimate",
        label: "Vorläufige Kostenkalkulation",
        description: "Unverbindlicher vorläufiger Kostenrahmen für medizinische Untersuchungen und Leistungen.",
        art: "cost_estimate",
        category: "finance_cost_estimate",
        default_auto_name: "Vorläufige Kostenkalkulation",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de", "ru", "de-ru"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "appointment_confirmation",
        label: "Terminbestätigung",
        description: "Formelle Terminbestätigung mit Kliniken, Untersuchungsdaten und Ansprechpartnern.",
        art: "appointment_confirmation",
        category: "administrative_appointment_confirmation",
        default_auto_name: "Terminbestätigung",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "confidentiality_release",
        label: "Schweigepflichtsentbindung",
        description: "Schweigepflichtsentbindung für volljährige Patientinnen und Patienten.",
        art: "confidentiality_release",
        category: "consent",
        default_auto_name: "Schweigepflichtsentbindung",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "privacy_consents",
        label: "Einverständniserklärung zur Datenübermittlung",
        description: "Einverständnis zur Verarbeitung und Übermittlung personenbezogener und medizinischer Daten.",
        art: "privacy_consents",
        category: "consent",
        default_auto_name: "Einverständniserklärung zur Datenübermittlung",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "privacy_information",
        label: "Informationsblatt zum Datenschutz",
        description: "Rechtlich festes Informationsblatt zur Verarbeitung personenbezogener Daten und zu Betroffenenrechten.",
        art: "privacy_information",
        category: "consent",
        default_auto_name: "Informationsblatt zum Datenschutz",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "enhanced_due_diligence",
        label: "Verstärkte AML-Prüfung (Orientierung § 15 GwG)",
        description: "Interner Dokumentationsbogen der verstärkten Prüfung bei erhöhtem Geldwäscherisiko (freiwillige Anwendung, GMED ist kein Verpflichteter nach § 2 GwG).",
        art: "enhanced_due_diligence",
        category: "compliance_aml",
        default_auto_name: "Durchführung verstärkter Sorgfaltspflichten",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "gwg_identification",
        label: "Dokumentationsbogen natürliche Personen (GwG)",
        description: "Interner Dokumentationsbogen zur Identifizierung des Vertragspartners nach dem Geldwäschegesetz, aus den Angaben der Anfrage ausgefüllt.",
        art: "gwg_identification",
        category: "compliance_aml",
        default_auto_name: "Dokumentationsbogen natürliche Personen",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "lead_self_disclosure",
        label: "Patientenformular – Angaben und Erklärungen",
        description: "Angaben der Patientin / des Patienten aus dem gesendeten Patientenformular nach dem Geldwäschegesetz, ohne medizinische Angaben; unterschreibt die Patientenseite.",
        art: "lead_self_disclosure",
        category: "compliance_aml",
        default_auto_name: "Patientenformular – Angaben und Erklärungen",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "payer_self_disclosure",
        label: "Selbstauskunft der zahlenden Person",
        description: "Angaben der zahlenden Person (Zahler/in) für die freiwilligen GwG-Sorgfaltsmaßnahmen von GMED, aus ihrem gesendeten Fragebogen; unterschreibt die zahlende Person.",
        art: "payer_self_disclosure",
        category: "compliance_aml",
        default_auto_name: "Selbstauskunft der zahlenden Person",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_payer_statement",
        label: "Erklärung zur Kostenübernahme durch Dritte",
        description: "Angaben der Patientenseite zur zahlenden Person und Bestätigung der zahlenden Person.",
        art: "patient_payer_statement",
        category: "compliance_aml",
        default_auto_name: "Erklärung zur Kostenübernahme durch Dritte",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "payer_cost_estimate",
        label: "Kostenvoranschlag für die zahlende Person",
        description: "Ausfertigung des Kostenvoranschlags für die zahlende Person: Leistungsarten und Beträge, ohne Angaben zu Diagnosen oder Behandlungen.",
        art: "payer_cost_estimate",
        category: "finance_payer_cost_estimate",
        default_auto_name: "Kostenvoranschlag (Ausfertigung Zahler/in)",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "consent_data_release_child",
        label: "Einverständniserklärung · Kind (zwei Sorgeberechtigte)",
        description: "DSGVO-Datenübermittlung und Schweigepflichtsentbindung für ein minderjähriges Kind mit zwei Sorgeberechtigten.",
        art: "consent_data_release",
        category: "consent",
        default_auto_name: "Einverständniserklärung (Kind)",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "consent_data_release_single",
        label: "Einverständniserklärung · Alleiniges Sorgerecht",
        description: "DSGVO-Datenübermittlung und Schweigepflichtsentbindung für ein minderjähriges Kind mit alleinigem Sorgerecht.",
        art: "consent_data_release",
        category: "consent",
        default_auto_name: "Einverständniserklärung (alleiniges Sorgerecht)",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
];

pub(super) const LEAD_ONLY_DOCUMENT_TEMPLATES: &[&str] = &[
    "gwg_identification",
    "lead_self_disclosure",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
];

pub(super) const DOCUMENT_TEXT_BLOCKS: &[TextBlockDefinition] = &[
    TextBlockDefinition {
        key: "fasting",
        label: "Fasting required",
        description: "Use when the patient must remain fasting before diagnostics or intervention.",
        de: "Hinweis: Bitte nüchtern bleiben und vor dem Termin weder essen noch trinken, falls die Klinik keine andere Anweisung gegeben hat.",
        en: "Note: Please remain fasting before the appointment and do not eat or drink unless the clinic instructed otherwise.",
        uk: "Увага: перед візитом залишайтеся натще та не їжте і не пийте, якщо клініка не надала інших вказівок.",
    },
    TextBlockDefinition {
        key: "bring_documents",
        label: "Bring original documents",
        description: "Reminder to carry passport, prior findings and insurance/payment proofs.",
        de: "Bitte bringen Sie Reisepass, vorhandene Befunde, Medikamentenliste sowie Kostenübernahme- oder Zahlungsnachweise im Original mit.",
        en: "Please bring your passport, previous findings, medication list and any insurance approval or payment proof in original form.",
        uk: "Будь ласка, візьміть із собою паспорт, попередні висновки, список ліків та оригінали підтвердження оплати або страхового покриття.",
    },
    TextBlockDefinition {
        key: "morning_medication",
        label: "Morning medication note",
        description: "Reminder to coordinate usual medication intake before the visit.",
        de: "Falls Sie morgens regelmäßig Medikamente einnehmen, stimmen Sie die Einnahme bitte vorab mit Ihrem behandelnden Arzt oder unserem Team ab.",
        en: "If you take regular morning medication, please coordinate the intake in advance with your treating physician or our team.",
        uk: "Якщо ви постійно приймаєте ранкові ліки, будь ласка, заздалегідь узгодьте їх прийом із вашим лікарем або нашою командою.",
    },
    TextBlockDefinition {
        key: "payment_clearance",
        label: "Payment or coverage clearance",
        description: "Reminder about prepayment, insurance approval or quote confirmation.",
        de: "Vor dem Termin prüfen wir nochmals die Freigabe der Kostenübernahme oder den Eingang einer erforderlichen Vorauszahlung.",
        en: "Before the appointment we will verify coverage approval or receipt of any required prepayment once again.",
        uk: "Перед візитом ми додатково перевіримо погодження покриття витрат або надходження необхідної передоплати.",
    },
    TextBlockDefinition {
        key: "interpreter_briefing",
        label: "Interpreter coordination",
        description: "Reminder that an interpreter or coordinator will brief the patient before the visit.",
        de: "Ein Dolmetscher oder Koordinator wird Sie vor dem Termin separat briefen, falls für den Termin eine sprachliche Begleitung vorgesehen ist.",
        en: "An interpreter or coordinator will brief you separately before the appointment if language support is planned.",
        uk: "Перекладач або координатор окремо проведе для вас брифінг перед візитом, якщо для нього заплановано мовний супровід.",
    },
    TextBlockDefinition {
        key: "contract_scope_clause",
        label: "Agency scope",
        description: "Defines the agency's coordination scope under the framework contract.",
        de: "Die Agentur koordiniert Organisation, Kommunikation und administrative Vorbereitung der vereinbarten Leistungen im dokumentierten Auftragskontext.",
        en: "The agency coordinates organization, communication and administrative preparation of the agreed services in the documented order context.",
        uk: "Агенція координує організацію, комунікацію та адміністративну підготовку погоджених послуг у задокументованому контексті замовлення.",
    },
    TextBlockDefinition {
        key: "quote_reference_clause",
        label: "Quote reference",
        description: "Clarifies that concrete commercial positions are governed by the linked quote.",
        de: "Konkrete kommerzielle Positionen, Preise und Gültigkeiten richten sich nach dem jeweils verknüpften Kostenvoranschlag beziehungsweise dessen aktualisierter Version.",
        en: "Concrete commercial positions, prices and validity periods are governed by the linked quote and its latest approved revision.",
        uk: "Конкретні комерційні позиції, ціни та строки дії визначаються прив’язаним кошторисом і його актуальною погодженою версією.",
    },
    TextBlockDefinition {
        key: "cost_passthrough_clause",
        label: "Cost passthrough",
        description: "Explains external pass-through costs and reimbursement logic.",
        de: "Externe Kostenübernahmen oder Fremdleistungen werden transparent, nachvollziehbar und entsprechend der zugrunde liegenden Belege weitergegeben.",
        en: "External pass-through costs and third-party services are passed on transparently and in line with the underlying supporting documents.",
        uk: "Зовнішні витрати, що передаються далі, та сторонні послуги відображаються прозоро й відповідно до підтвердних документів.",
    },
    TextBlockDefinition {
        key: "privacy_contract_clause",
        label: "Data processing notice",
        description: "Short contractual privacy and confidentiality notice.",
        de: "Personen- und Gesundheitsdaten werden nur im erforderlichen Umfang, zweckgebunden und gemäß den jeweils geltenden Datenschutz- und Vertraulichkeitsregeln verarbeitet.",
        en: "Personal and health data are processed only to the required extent, for a defined purpose and in line with applicable privacy and confidentiality rules.",
        uk: "Персональні та медичні дані обробляються лише в необхідному обсязі, для визначеної мети та відповідно до чинних правил конфіденційності й захисту даних.",
    },
    TextBlockDefinition {
        key: "doctor_changes_only",
        label: "Changes only by physician",
        description: "Reminds the patient that medication changes require medical confirmation.",
        de: "Bitte ändern oder beenden Sie Medikamente nur nach Rücksprache mit dem behandelnden Arzt oder der Klinik.",
        en: "Please change or stop medication only after confirming this with the treating physician or clinic.",
        uk: "Будь ласка, змінюйте або припиняйте прийом ліків лише після погодження з лікуючим лікарем або клінікою.",
    },
    TextBlockDefinition {
        key: "carry_updated_list",
        label: "Carry this list",
        description: "Reminder to keep the current medication list available during visits and travel.",
        de: "Bitte führen Sie diese aktuelle Medikamentenliste zu jedem Termin sowie bei Reisen und Krankenhausaufenthalten mit sich.",
        en: "Please keep this current medication list with you for every visit, trip and hospital stay.",
        uk: "Будь ласка, майте цей актуальний список ліків із собою на кожному візиті, під час подорожей і госпіталізацій.",
    },
    TextBlockDefinition {
        key: "temporary_medication_review",
        label: "Temporary medication review",
        description: "Reminder to re-check temporary prescriptions and stop dates.",
        de: "Zeitlich begrenzte Medikamente sollten mit Arzt oder Klinik regelmäßig auf Enddatum, Nutzen und Nebenwirkungen überprüft werden.",
        en: "Temporary medication should be reviewed with the physician or clinic for stop date, benefit and side effects.",
        uk: "Тимчасові препарати слід регулярно переглядати з лікарем або клінікою щодо дати завершення, користі та побічних ефектів.",
    },
];
