use super::*;

#[derive(Deserialize)]
pub(super) struct CreatePatientRequest {
    pub(super) title: Option<String>,
    pub(super) first_name: String,
    pub(super) last_name: String,
    pub(super) birth_date: String,
    pub(super) gender: String,
    pub(super) nationality: Option<String>,
    pub(super) residence_country: Option<String>,
    pub(super) languages: Option<Vec<String>>,
    pub(super) functional_labels: Option<Vec<String>>,
    pub(super) phone_primary: Option<String>,
    pub(super) phone_secondary: Option<String>,
    pub(super) email: Option<String>,
    pub(super) contacts: Option<Vec<PatientContactRequest>>,
    pub(super) address_supplement: Option<String>,
    pub(super) address_street: Option<String>,
    pub(super) address_city: Option<String>,
    pub(super) address_zip: Option<String>,
    pub(super) address_country: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) insurance_number: Option<String>,
    pub(super) insurance_type: Option<String>,
    pub(super) emergency_contact_name: Option<String>,
    pub(super) emergency_contact_phone: Option<String>,
    pub(super) emergency_contact_relation: Option<String>,
    pub(super) patient_relations: Option<Vec<UpsertRelationRequest>>,
    pub(super) notes: Option<String>,
    pub(super) citizenships: Option<Vec<String>>,
    pub(super) check_duplicates: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct PatientContactRequest {
    pub(super) contact_kind: String,
    pub(super) contact_type: Option<String>,
    pub(super) value: String,
    pub(super) is_primary: Option<bool>,
    pub(super) notes: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct NormalizedPatientContact {
    pub(super) contact_kind: String,
    pub(super) contact_type: String,
    pub(super) value: String,
    pub(super) is_primary: bool,
    pub(super) notes: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct PatientContactInput {
    pub(super) id: Uuid,
    pub(super) contact_kind: String,
    pub(super) contact_type: String,
    pub(super) value: String,
    pub(super) is_primary: bool,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdatePatientRequest {
    pub(super) title: Option<Value>,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) birth_date: Option<String>,
    pub(super) gender: Option<String>,
    pub(super) phone_primary: Option<Value>,
    pub(super) phone_secondary: Option<Value>,
    pub(super) email: Option<Value>,
    pub(super) contacts: Option<Vec<PatientContactRequest>>,
    pub(super) nationality: Option<Value>,
    pub(super) residence_country: Option<Value>,
    pub(super) languages: Option<Vec<String>>,
    pub(super) functional_labels: Option<Vec<String>>,
    pub(super) address_supplement: Option<Value>,
    pub(super) address_street: Option<Value>,
    pub(super) address_city: Option<Value>,
    pub(super) address_zip: Option<Value>,
    pub(super) address_country: Option<Value>,
    pub(super) insurance_provider: Option<Value>,
    pub(super) insurance_number: Option<Value>,
    pub(super) insurance_type: Option<Value>,
    pub(super) emergency_contact_name: Option<Value>,
    pub(super) emergency_contact_phone: Option<Value>,
    pub(super) emergency_contact_relation: Option<Value>,
    pub(super) passport_number: Option<Value>,
    pub(super) passport_expiry: Option<String>,
    pub(super) id_document_type: Option<Value>,
    pub(super) id_issuing_authority: Option<Value>,
    pub(super) id_issuing_country: Option<Value>,
    pub(super) id_issued_on: Option<String>,
    pub(super) legal_status: Option<Value>,
    pub(super) clinical_warnings: Option<String>,
    pub(super) notes: Option<Value>,
    pub(super) citizenships: Option<Vec<String>>,
}

pub(super) const ALLOWED_PATIENT_FUNCTIONAL_LABELS: [&str; 5] = [
    "vip",
    "high_risk",
    "mobility_support",
    "fall_risk",
    "complex_coordination",
];

pub(super) const ALLOWED_PATIENT_COUNTRIES: [&str; 21] = [
    "Germany",
    "Ukraine",
    "Austria",
    "Switzerland",
    "Poland",
    "Czech Republic",
    "Denmark",
    "Latvia",
    "Greece",
    "Turkey",
    "United Arab Emirates",
    "Saudi Arabia",
    "Egypt",
    "Nigeria",
    "Ghana",
    "Brazil",
    "China",
    "Russia",
    "Pakistan",
    "United Kingdom",
    "United States",
];

pub(crate) const ISO_3166_ALPHA_2_COUNTRY_CODES: &[&str] = &[
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ",
    "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS",
    "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN",
    "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM", "DO", "DZ", "EC", "EE",
    "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF",
    "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM",
    "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM",
    "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC",
    "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK",
    "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA",
    "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG",
    "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW",
    "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS",
    "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO",
    "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
    "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];

pub(super) const ALLOWED_PATIENT_NATIONALITIES: [&str; 21] = [
    "German",
    "Ukrainian",
    "Austrian",
    "Swiss",
    "Polish",
    "Czech",
    "Danish",
    "Latvian",
    "Greek",
    "Turkish",
    "Emirati",
    "Saudi",
    "Egyptian",
    "Nigerian",
    "Ghanaian",
    "Brazilian",
    "Chinese",
    "Russian",
    "Pakistani",
    "British",
    "American",
];

pub(crate) const ALLOWED_PATIENT_LANGUAGES: &[&str] = &[
    "aa", "ab", "ae", "af", "ak", "am", "an", "ar", "as", "av", "ay", "az", "ba", "be", "bg", "bh",
    "bi", "bm", "bn", "bo", "br", "bs", "ca", "ce", "ch", "co", "cr", "cs", "cu", "cv", "cy", "da",
    "de", "dv", "dz", "ee", "el", "en", "eo", "es", "et", "eu", "fa", "ff", "fi", "fj", "fo", "fr",
    "fy", "ga", "gd", "gl", "gn", "gu", "gv", "ha", "he", "hi", "ho", "hr", "ht", "hu", "hy", "hz",
    "ia", "id", "ie", "ig", "ii", "ik", "io", "is", "it", "iu", "ja", "jv", "ka", "kg", "ki", "kj",
    "kk", "kl", "km", "kn", "ko", "kr", "ks", "ku", "kv", "kw", "ky", "la", "lb", "lg", "li", "ln",
    "lo", "lt", "lu", "lv", "mg", "mh", "mi", "mk", "ml", "mn", "mr", "ms", "mt", "my", "na", "nb",
    "nd", "ne", "ng", "nl", "nn", "no", "nr", "nv", "ny", "oc", "oj", "om", "or", "os", "pa", "pi",
    "pl", "ps", "pt", "qu", "rm", "rn", "ro", "ru", "rw", "sa", "sc", "sd", "se", "sg", "si", "sk",
    "sl", "sm", "sn", "so", "sq", "sr", "ss", "st", "su", "sv", "sw", "ta", "te", "tg", "th", "ti",
    "tk", "tl", "tn", "to", "tr", "ts", "tt", "tw", "ty", "ug", "uk", "ur", "uz", "ve", "vi", "vo",
    "wa", "wo", "xh", "yi", "yo", "za", "zh", "zu",
];

pub(super) const BIRTH_DATE_TOO_EARLY: &str = "birth_date cannot be before 1900-01-01";

pub(super) fn earliest_birth_date() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(1900, 1, 1).expect("valid date")
}

pub(super) const MINOR_GUARDIAN_REQUIRED: &str =
    "Minor patients require a guardian/parent relation or guardian emergency contact";

pub(super) fn validate_create(req: &CreatePatientRequest) -> Result<(), &'static str> {
    let first_name = req.first_name.trim();
    let last_name = req.last_name.trim();
    let birth_date = req.birth_date.trim();

    if first_name.is_empty() || first_name.len() > 200 {
        return Err("First name required (max 200)");
    }
    if last_name.is_empty() || last_name.len() > 200 {
        return Err("Last name required (max 200)");
    }
    if birth_date.is_empty() {
        return Err("Birth date required");
    }
    let parsed_birth_date = chrono::NaiveDate::parse_from_str(birth_date, "%Y-%m-%d")
        .map_err(|_| "Invalid birth_date format (YYYY-MM-DD)")?;
    if parsed_birth_date > crate::app_time::today() {
        return Err("birth_date cannot be in the future");
    }
    if parsed_birth_date < earliest_birth_date() {
        return Err(BIRTH_DATE_TOO_EARLY);
    }
    match req.gender.as_str() {
        "male" => {}
        "female" => {}
        "diverse" => {}
        _ => return Err("Gender must be male, female, or diverse"),
    }
    if let Some(ref it) = req.insurance_type {
        match it.as_str() {
            "private" => {}
            "public" => {}
            "self_pay" => {}
            "foreign" => {}
            _ => return Err("Invalid insurance type"),
        }
    }
    validate_optional_patient_select(
        req.nationality.as_deref(),
        &ALLOWED_PATIENT_NATIONALITIES,
        "nationality",
    )?;
    validate_optional_patient_select(
        req.residence_country.as_deref(),
        &ALLOWED_PATIENT_COUNTRIES,
        "residence_country",
    )?;
    validate_optional_patient_select(
        req.address_country.as_deref(),
        &ALLOWED_PATIENT_COUNTRIES,
        "address_country",
    )?;
    validate_patient_languages(req.languages.as_deref())?;
    if let Some(contacts) = req.contacts.as_ref() {
        for contact in contacts {
            validate_patient_contact_payload(contact)?;
        }
    } else {
        validate_optional_patient_phone(req.phone_primary.as_deref())?;
        validate_optional_patient_phone(req.phone_secondary.as_deref())?;
        validate_optional_patient_email(req.email.as_deref())?;
    }
    if let Some(relations) = req.patient_relations.as_ref() {
        for relation in relations {
            validate_relation_payload_fields(relation)?;
        }
    }
    if let Some(codes) = req.citizenships.as_deref() {
        crate::services::citizenships::normalize_citizenships(codes)?;
    }
    if is_minor_birth_date(parsed_birth_date, crate::app_time::today()) && !has_minor_guardian(req)
    {
        return Err(MINOR_GUARDIAN_REQUIRED);
    }
    Ok(())
}

pub(super) fn validate_patient_contact_payload(
    contact: &PatientContactRequest,
) -> Result<(), &'static str> {
    let kind = contact.contact_kind.trim();
    match kind {
        "phone" | "email" => {}
        _ => return Err("Invalid contact kind"),
    }
    match contact.contact_type.as_deref().unwrap_or("private").trim() {
        "work" | "private" | "other" => {}
        _ => return Err("Invalid contact type"),
    }
    if contact.value.trim().len() > 255 {
        return Err("Contact value max 255");
    }
    if contact.notes.as_deref().unwrap_or("").trim().len() > 1000 {
        return Err("Contact notes max 1000");
    }
    if kind == "email" {
        validate_optional_patient_email(Some(&contact.value))
    } else {
        validate_optional_patient_phone(Some(&contact.value))
    }
}

pub(crate) fn is_valid_contact_email(value: &str) -> bool {
    crate::email_address::is_valid_email(value)
}

pub(crate) fn is_valid_contact_phone(value: &str) -> bool {
    value.chars().filter(char::is_ascii_digit).count() >= 6
}

pub(super) fn validate_optional_patient_email(value: Option<&str>) -> Result<(), &'static str> {
    match value.map(str::trim) {
        Some(email) if !email.is_empty() && !is_valid_contact_email(email) => {
            Err("Enter a valid email address")
        }
        _ => Ok(()),
    }
}

pub(super) fn validate_optional_patient_phone(value: Option<&str>) -> Result<(), &'static str> {
    match value.map(str::trim) {
        Some(phone) if !phone.is_empty() && !is_valid_contact_phone(phone) => {
            Err("Enter a valid phone number")
        }
        _ => Ok(()),
    }
}

pub(super) fn normalize_patient_text(value: impl AsRef<str>, max_len: usize) -> Option<String> {
    let normalized = value.as_ref().trim();
    if normalized.is_empty() {
        return None;
    }
    Some(normalized.chars().take(max_len).collect())
}

pub(super) fn normalize_patient_contacts(
    contacts: Option<Vec<PatientContactRequest>>,
    phone_primary: Option<&str>,
    phone_secondary: Option<&str>,
    email: Option<&str>,
) -> Vec<NormalizedPatientContact> {
    let mut normalized = match contacts {
        Some(contacts) => contacts
            .into_iter()
            .flat_map(|contact| {
                let value = contact.value.trim().to_string();
                if value.is_empty() {
                    return None;
                }
                Some(NormalizedPatientContact {
                    contact_kind: match contact.contact_kind.trim() {
                        "email" => "email".to_string(),
                        _ => "phone".to_string(),
                    },
                    contact_type: match contact.contact_type.as_deref().unwrap_or("private").trim()
                    {
                        "work" => "work".to_string(),
                        "other" => "other".to_string(),
                        _ => "private".to_string(),
                    },
                    value,
                    is_primary: contact.is_primary.unwrap_or(false),
                    notes: contact
                        .notes
                        .and_then(|value| normalize_patient_text(value, 1000)),
                })
            })
            .collect::<Vec<_>>(),
        None => {
            let mut contacts = Vec::new();
            if let Some(value) = normalize_patient_text(phone_primary.unwrap_or_default(), 255) {
                contacts.push(NormalizedPatientContact {
                    contact_kind: "phone".to_string(),
                    contact_type: "private".to_string(),
                    value,
                    is_primary: true,
                    notes: None,
                });
            }
            if let Some(value) = normalize_patient_text(phone_secondary.unwrap_or_default(), 255) {
                contacts.push(NormalizedPatientContact {
                    contact_kind: "phone".to_string(),
                    contact_type: "private".to_string(),
                    value,
                    is_primary: false,
                    notes: None,
                });
            }
            if let Some(value) = normalize_patient_text(email.unwrap_or_default(), 255) {
                contacts.push(NormalizedPatientContact {
                    contact_kind: "email".to_string(),
                    contact_type: "private".to_string(),
                    value,
                    is_primary: true,
                    notes: None,
                });
            }
            contacts
        }
    };

    for kind in ["phone", "email"] {
        let mut first_index = None;
        let mut primary_seen = false;
        for (index, contact) in normalized.iter_mut().enumerate() {
            if contact.contact_kind != kind {
                continue;
            }
            if first_index.is_none() {
                first_index = Some(index);
            }
            if contact.is_primary && !primary_seen {
                primary_seen = true;
            } else if contact.is_primary {
                contact.is_primary = false;
            }
        }
        if !primary_seen && let Some(index) = first_index {
            normalized[index].is_primary = true;
        }
    }

    normalized
}

pub(super) fn patient_contact_legacy_values(
    contacts: &[NormalizedPatientContact],
) -> (Option<String>, Option<String>, Option<String>) {
    let phone_primary = contacts
        .iter()
        .find(|contact| contact.contact_kind == "phone" && contact.is_primary)
        .or_else(|| {
            contacts
                .iter()
                .find(|contact| contact.contact_kind == "phone")
        })
        .map(|contact| contact.value.clone());
    let phone_secondary = contacts
        .iter()
        .find(|contact| {
            contact.contact_kind == "phone"
                && Some(contact.value.as_str()) != phone_primary.as_deref()
        })
        .map(|contact| contact.value.clone());
    let email = contacts
        .iter()
        .find(|contact| contact.contact_kind == "email" && contact.is_primary)
        .or_else(|| {
            contacts
                .iter()
                .find(|contact| contact.contact_kind == "email")
        })
        .map(|contact| contact.value.clone());

    (phone_primary, phone_secondary, email)
}

pub(super) fn validate_optional_patient_select(
    value: Option<&str>,
    allowed_values: &[&str],
    field_name: &'static str,
) -> Result<(), &'static str> {
    let Some(value) = value else {
        return Ok(());
    };
    let value = value.trim();
    if value.is_empty()
        || allowed_values.contains(&value)
        || is_iso_3166_alpha_2_country_code(value)
    {
        return Ok(());
    }
    match field_name {
        "nationality" => Err("Invalid nationality"),
        "residence_country" => Err("Invalid residence_country"),
        "address_country" => Err("Invalid address_country"),
        _ => Err("Invalid select value"),
    }
}

pub(super) fn validate_optional_patient_select_update(
    value: Option<&str>,
    current: Option<&str>,
    allowed_values: &[&str],
    field_name: &'static str,
) -> Result<(), &'static str> {
    let Some(value) = value else {
        return Ok(());
    };
    let value = value.trim();
    if value.is_empty()
        || allowed_values.contains(&value)
        || is_iso_3166_alpha_2_country_code(value)
    {
        return Ok(());
    }
    if current.is_some_and(|current| current.trim() == value) {
        return Ok(());
    }
    match field_name {
        "nationality" => Err("Invalid nationality"),
        "residence_country" => Err("Invalid residence_country"),
        "address_country" => Err("Invalid address_country"),
        _ => Err("Invalid select value"),
    }
}

pub(super) fn is_iso_3166_alpha_2_country_code(value: &str) -> bool {
    let normalized = value.trim().to_ascii_uppercase();
    ISO_3166_ALPHA_2_COUNTRY_CODES.contains(&normalized.as_str())
}

pub(super) fn validate_patient_languages(languages: Option<&[String]>) -> Result<(), &'static str> {
    let Some(languages) = languages else {
        return Ok(());
    };
    for language in languages {
        let language = language.trim().to_ascii_lowercase();
        if !language.is_empty() && !ALLOWED_PATIENT_LANGUAGES.contains(&language.as_str()) {
            return Err("Invalid patient language");
        }
    }
    Ok(())
}

pub(super) fn normalize_patient_select_value(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

pub(super) fn normalize_patient_language_values(
    languages: Option<Vec<String>>,
) -> Result<Vec<String>, &'static str> {
    let mut normalized = Vec::new();
    for language in languages.unwrap_or_default() {
        let language = language.trim().to_ascii_lowercase();
        if language.is_empty() {
            continue;
        }
        if !ALLOWED_PATIENT_LANGUAGES.contains(&language.as_str()) {
            return Err("Invalid patient language");
        }
        if !normalized.iter().any(|item| item == &language) {
            normalized.push(language);
        }
    }
    Ok(normalized)
}

pub(super) fn normalize_patient_language_values_for_update(
    languages: Vec<String>,
    current: &[String],
) -> Result<Vec<String>, &'static str> {
    let mut normalized = Vec::new();
    for language in languages {
        let language = language.trim().to_ascii_lowercase();
        if language.is_empty() {
            continue;
        }
        let language = if ALLOWED_PATIENT_LANGUAGES.contains(&language.as_str()) {
            language
        } else if let Some(current) = current
            .iter()
            .find(|current| current.trim().eq_ignore_ascii_case(&language))
        {
            current.trim().to_string()
        } else {
            return Err("Invalid patient language");
        };
        if !normalized.iter().any(|item| item == &language) {
            normalized.push(language);
        }
    }
    Ok(normalized)
}

pub(super) fn is_minor_birth_date(birth_date: chrono::NaiveDate, today: chrono::NaiveDate) -> bool {
    let mut age = today.year() - birth_date.year();
    if (today.month(), today.day()) < (birth_date.month(), birth_date.day()) {
        age -= 1;
    }
    age < 18
}

pub(super) fn has_minor_guardian(req: &CreatePatientRequest) -> bool {
    if let Some(relations) = req.patient_relations.as_ref()
        && relations.iter().any(|relation| {
            is_guardian_or_parent_relation_type(&relation.relation_type)
                && !relation.related_name.trim().is_empty()
        })
    {
        return true;
    }

    has_guardian_or_parent_contact(
        req.emergency_contact_relation.as_deref(),
        req.emergency_contact_name.as_deref(),
        req.emergency_contact_phone.as_deref(),
    )
}

pub(super) fn has_guardian_or_parent_contact(
    relation: Option<&str>,
    name: Option<&str>,
    phone: Option<&str>,
) -> bool {
    is_guardian_or_parent_relation_type(relation.unwrap_or(""))
        && name.is_some_and(|value| !value.trim().is_empty())
        && phone.is_some_and(|value| !value.trim().is_empty())
}

pub(super) fn is_guardian_or_parent_relation_type(value: &str) -> bool {
    matches!(value.trim(), "guardian" | "parent" | "mother" | "father")
}

pub(super) fn generate_patient_id(seq: i64) -> String {
    let now = crate::app_time::local(chrono::Utc::now());
    format!("P-{}-{:04}", now.format("%Y%m%d"), seq)
}

pub(super) async fn load_patient_contacts(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<PatientContactInput>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, contact_kind, contact_type, value, is_primary, notes
           FROM patient_contacts
           WHERE patient_id = $1
           ORDER BY contact_kind DESC, is_primary DESC, created_at ASC, id ASC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "Failed to load patient contacts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient contacts",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| PatientContactInput {
            id: row.try_get("id").unwrap_or_default(),
            contact_kind: row.try_get("contact_kind").unwrap_or_default(),
            contact_type: row
                .try_get("contact_type")
                .unwrap_or_else(|_| "private".to_string()),
            value: row.try_get("value").unwrap_or_default(),
            is_primary: row.try_get("is_primary").unwrap_or(false),
            notes: row.try_get("notes").unwrap_or_default(),
        })
        .collect())
}

pub(super) async fn replace_patient_contacts_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    contacts: &[NormalizedPatientContact],
) -> Result<(), axum::response::Response> {
    sqlx::query("DELETE FROM patient_contacts WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to clear patient contacts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient contacts",
            )
        })?;

    if !contacts.is_empty() {
        let mut contact_kinds: Vec<String> = Vec::with_capacity(contacts.len());
        let mut contact_types: Vec<String> = Vec::with_capacity(contacts.len());
        let mut values: Vec<String> = Vec::with_capacity(contacts.len());
        let mut is_primaries: Vec<bool> = Vec::with_capacity(contacts.len());
        let mut notes: Vec<Option<String>> = Vec::with_capacity(contacts.len());

        for contact in contacts {
            contact_kinds.push(contact.contact_kind.clone());
            contact_types.push(contact.contact_type.clone());
            values.push(contact.value.clone());
            is_primaries.push(contact.is_primary);
            notes.push(contact.notes.clone());
        }

        sqlx::query(
            r#"INSERT INTO patient_contacts (
                    patient_id, contact_kind, contact_type, value, is_primary, notes
               )
               SELECT $1, u.contact_kind, u.contact_type, u.value, u.is_primary, u.notes
               FROM UNNEST($2::text[], $3::text[], $4::text[], $5::bool[], $6::text[])
                    AS u(contact_kind, contact_type, value, is_primary, notes)"#,
        )
        .bind(patient_id)
        .bind(&contact_kinds)
        .bind(&contact_types)
        .bind(&values)
        .bind(&is_primaries)
        .bind(&notes)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to insert patient contacts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient contacts",
            )
        })?;
    }

    Ok(())
}

pub(super) async fn possible_duplicate_patients(
    state: &AppState,
    auth: &AuthUser,
    first_name: &str,
    last_name: &str,
    birth_date: chrono::NaiveDate,
) -> Result<Vec<Value>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, "Failed to check patient duplicates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    };
    let rows = sqlx::query(
        r#"SELECT id, patient_id, first_name, last_name
           FROM patients
           WHERE lower(btrim(first_name)) = lower($1)
             AND lower(btrim(last_name)) = lower($2)
             AND birth_date = $3
             AND lifecycle_status <> 'deleted'
           ORDER BY created_at, id
           LIMIT 5"#,
    )
    .bind(first_name)
    .bind(last_name)
    .bind(birth_date)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;
    let mut duplicates = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(failed)?;
        let name = format!(
            "{} {}",
            row.try_get::<String, _>("first_name").unwrap_or_default(),
            row.try_get::<String, _>("last_name").unwrap_or_default()
        );
        let mut duplicate = json!({
            "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
            "name": name.trim(),
        });
        if has_patient_access(state, auth, id).await? {
            duplicate["id"] = json!(id);
        }
        duplicates.push(duplicate);
    }
    Ok(duplicates)
}

pub(super) async fn create_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreatePatientRequest>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsEdit)?;

    if let Err(msg) = validate_create(&body) {
        if msg == MINOR_GUARDIAN_REQUIRED {
            return Err(crate::routes::contracts::coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "minor_requires_guardian",
                msg,
            ));
        }
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, msg));
    }

    let CreatePatientRequest {
        title,
        first_name,
        last_name,
        birth_date,
        gender,
        nationality,
        residence_country,
        languages,
        functional_labels,
        phone_primary,
        phone_secondary,
        email,
        contacts,
        address_supplement,
        address_street,
        address_city,
        address_zip,
        address_country,
        insurance_provider,
        insurance_number,
        insurance_type,
        emergency_contact_name,
        emergency_contact_phone,
        emergency_contact_relation,
        patient_relations,
        notes,
        citizenships,
        check_duplicates,
    } = body;

    let first_name = first_name.trim().to_string();
    let last_name = last_name.trim().to_string();
    let birth_date =
        chrono::NaiveDate::parse_from_str(birth_date.trim(), "%Y-%m-%d").map_err(|_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid birth_date format (YYYY-MM-DD)",
            )
        })?;
    if check_duplicates.unwrap_or(false) {
        let duplicates =
            possible_duplicate_patients(&state, &auth, &first_name, &last_name, birth_date).await?;
        if !duplicates.is_empty() {
            return Err((
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "patient_possible_duplicate",
                    "message": "A patient with the same name and birth date already exists",
                    "duplicates": duplicates,
                })),
            )
                .into_response());
        }
    }

    let seq: i64 = sqlx::query_scalar!("SELECT nextval('patient_id_seq') AS \"val!\"")
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get patient sequence");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient",
            )
        })?;

    let pid = generate_patient_id(seq);
    let citizenships = match citizenships
        .as_deref()
        .map(crate::services::citizenships::normalize_citizenships)
        .transpose()
    {
        Ok(codes) => codes.unwrap_or_default(),
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
    };
    let nationality = citizenships
        .first()
        .cloned()
        .or_else(|| normalize_patient_select_value(nationality));
    let residence_country = normalize_patient_select_value(residence_country);
    let address_country = normalize_patient_select_value(address_country);
    let langs = match normalize_patient_language_values(languages) {
        Ok(values) => values,
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
    };
    let functional_labels = match normalize_functional_labels(functional_labels) {
        Ok(Some(labels)) => labels,
        Ok(None) => Vec::new(),
        Err(response) => return Err(response),
    };
    let normalized_contacts = normalize_patient_contacts(
        contacts,
        phone_primary.as_deref(),
        phone_secondary.as_deref(),
        email.as_deref(),
    );
    let derived_phone_primary = normalized_contacts
        .iter()
        .find(|contact| contact.contact_kind == "phone" && contact.is_primary)
        .or_else(|| {
            normalized_contacts
                .iter()
                .find(|contact| contact.contact_kind == "phone")
        })
        .map(|contact| contact.value.clone());
    let derived_phone_secondary = normalized_contacts
        .iter()
        .find(|contact| {
            contact.contact_kind == "phone"
                && Some(contact.value.as_str()) != derived_phone_primary.as_deref()
        })
        .map(|contact| contact.value.clone());
    let derived_email = normalized_contacts
        .iter()
        .find(|contact| contact.contact_kind == "email" && contact.is_primary)
        .or_else(|| {
            normalized_contacts
                .iter()
                .find(|contact| contact.contact_kind == "email")
        })
        .map(|contact| contact.value.clone());

    if let Some(relations) = patient_relations.as_ref() {
        for relation in relations {
            if let Some(related_patient_id) = relation.related_patient_id {
                ensure_related_patient_usable(&state, &auth, related_patient_id).await?;
            }
        }
    }

    let address_supplement = address_supplement
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let inserted = sqlx::query(
        r#"INSERT INTO patients (
            patient_id, title, first_name, last_name, birth_date, gender,
            nationality, residence_country, languages, functional_labels,
            phone_primary, phone_secondary, email,
            address_supplement, address_street, address_city, address_zip, address_country,
            insurance_provider, insurance_number, insurance_type,
            emergency_contact_name, emergency_contact_phone, emergency_contact_relation,
            notes, created_by
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9,
            $10, $11, $12, $13, $14, $15, $16, $17,
            $18, $19, $20, $21, $22, $23, $24, $25, $26
        ) RETURNING id, patient_id, created_at"#,
    )
    .bind(pid)
    .bind(title)
    .bind(first_name)
    .bind(last_name)
    .bind(birth_date)
    .bind(gender)
    .bind(nationality)
    .bind(residence_country)
    .bind(&langs)
    .bind(&functional_labels)
    .bind(derived_phone_primary)
    .bind(derived_phone_secondary)
    .bind(derived_email)
    .bind(address_supplement)
    .bind(address_street)
    .bind(address_city)
    .bind(address_zip)
    .bind(address_country)
    .bind(insurance_provider)
    .bind(insurance_number)
    .bind(insurance_type)
    .bind(emergency_contact_name)
    .bind(emergency_contact_phone)
    .bind(emergency_contact_relation)
    .bind(notes)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to create patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    })?;
    let row_id: Uuid = inserted.try_get("id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    })?;
    let row_patient_id: String = inserted.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    })?;
    let row_created_at: chrono::DateTime<chrono::Utc> =
        inserted.try_get("created_at").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient",
            )
        })?;
    struct CreatedPatientRow {
        id: Uuid,
        patient_id: String,
        created_at: chrono::DateTime<chrono::Utc>,
    }
    let row = CreatedPatientRow {
        id: row_id,
        patient_id: row_patient_id,
        created_at: row_created_at,
    };

    if !citizenships.is_empty() {
        sqlx::query("UPDATE patients SET citizenships = $2 WHERE id = $1")
            .bind(row.id)
            .bind(&citizenships)
            .execute(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %row.id, "Failed to store patient citizenships");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create patient",
                )
            })?;
    }

    for contact in &normalized_contacts {
        sqlx::query(
            r#"INSERT INTO patient_contacts (
                    patient_id, contact_kind, contact_type, value, is_primary, notes
               ) VALUES ($1, $2, $3, $4, $5, $6)"#,
        )
        .bind(row.id)
        .bind(&contact.contact_kind)
        .bind(&contact.contact_type)
        .bind(&contact.value)
        .bind(contact.is_primary)
        .bind(contact.notes.as_deref())
        .execute(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %row.id, "Failed to create patient contact");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient contact",
            )
        })?;
    }

    if let Some(relations) = patient_relations {
        for relation in relations {
            let identity = RelationIdentityFields::from_request(&relation)
                .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
            let billing = RelationBillingFields::from_request(&relation);
            sqlx::query(
                r#"INSERT INTO patient_relations (
                        patient_id, related_patient_id, related_name, relation_type,
                        is_emergency_contact, phone, notes, email, address_supplement,
                        address_street, address_zip, address_city, address_country,
                        birth_date, citizenships
                   ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)"#,
            )
            .bind(row.id)
            .bind(relation.related_patient_id)
            .bind(relation.related_name.trim())
            .bind(relation.relation_type.trim())
            .bind(relation.is_emergency_contact.unwrap_or(false))
            .bind(relation.phone.as_deref())
            .bind(relation.notes.as_deref())
            .bind(relation.email.as_deref())
            .bind(billing.address_supplement.1)
            .bind(billing.street.1)
            .bind(billing.zip.1)
            .bind(billing.city.1)
            .bind(billing.country.1)
            .bind(identity.birth_date.flatten())
            .bind(identity.citizenships.unwrap_or_default())
            .execute(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %row.id, "Failed to create initial patient relation");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create patient relation",
                )
            })?;
        }
    }

    sqlx::query!(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $2)",
        row.id,
        auth.user_id
    )
    .execute(&state.db)
    .await
    .ok();

    state.audit_sender.try_send(audit::domain_event(
        "create_patient",
        Some(auth.user_id),
        "patient",
        Some(row.id),
        serde_json::json!({ "patient_id": row.patient_id }),
    ));

    tracing::info!(by = %auth.user_id, patient = %row.patient_id, "Patient created");

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.created",
        row.id,
        serde_json::json!({}),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": row.id,
            "patient_id": row.patient_id,
            "created_at": row.created_at,
        })),
    ))
}
