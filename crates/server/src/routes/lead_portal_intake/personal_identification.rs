use super::*;

pub(super) const PERSONAL_DATA_COLUMNS: &str = "l.first_name, l.middle_name, l.last_name, l.date_of_birth, \
     l.legal_sex, l.citizenships, l.address_supplement, l.street_address, l.zip_code, l.city, l.country, l.phone, \
     l.primary_language, l.has_insurance, l.insurance_type, l.insurance_provider, \
     l.insurance_number, l.insurance_covers_germany";

pub(super) const EDITABLE_FIELDS: [&str; 18] = [
    "first_name",
    "middle_name",
    "last_name",
    "date_of_birth",
    "legal_sex",
    "citizenships",
    "address_supplement",
    "street_address",
    "zip_code",
    "city",
    "country",
    "phone",
    "primary_language",
    "has_insurance",
    "insurance_type",
    "insurance_provider",
    "insurance_number",
    "insurance_covers_germany",
];

pub(crate) const PAYER_MARKER: &str = "payer";

pub(crate) const BILLING_MARKER: &str = "billing";

pub(crate) const INVOICE_RECIPIENT_MARKER: &str = "invoice_recipient";

pub(crate) const ENHANCED_DETAILS_MARKER: &str = "enhanced_details";

pub(super) const TRUSTED_PERSONS_MARKER: &str = "trusted_persons";

pub(crate) const PROGRESS_FIELDS: [&str; 12] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "legal_sex",
    "citizenships",
    "street_address",
    "zip_code",
    "city",
    "country",
    "phone",
    "primary_language",
    "has_insurance",
];

pub(super) const SUBMIT_REQUIRED_FIELDS: [&str; 10] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "legal_sex",
    "citizenships",
    "street_address",
    "zip_code",
    "city",
    "country",
    "phone",
];

pub(super) const LEGAL_SEX_VALUES: [&str; 4] = ["female", "male", "diverse", "no_entry"];

pub(crate) fn name_needs_latin_spelling(value: &str) -> bool {
    static NAME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[\p{Latin}\p{M}\s'’.-]*$").expect("passport name regex")
    });
    static LETTER: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\p{L}").expect("passport letter regex"));
    let trimmed = value.trim();
    !trimmed.is_empty() && (!NAME.is_match(trimmed) || !LETTER.is_match(trimmed))
}

pub(super) const INSURANCE_TYPE_VALUES: [&str; 4] = ["private", "public", "foreign", "self_pay"];

pub(super) const INSURANCE_COVERAGE_VALUES: [&str; 3] = ["yes", "no", "not_sure"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PersonalData {
    pub(super) first_name: String,
    pub(super) middle_name: Option<String>,
    pub(super) last_name: String,
    pub(super) date_of_birth: Option<NaiveDate>,
    pub(super) legal_sex: Option<String>,
    pub(super) citizenships: Vec<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street_address: Option<String>,
    pub(super) zip_code: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) primary_language: Option<String>,
    pub(super) has_insurance: Option<bool>,
    pub(super) insurance_type: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) insurance_number: Option<String>,
    pub(super) insurance_covers_germany: Option<String>,
}

pub(crate) fn insurance_details_missing(
    insurance_type: Option<&str>,
    provider_given: bool,
    number_given: bool,
) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if insurance_type.is_none() {
        missing.push("insurance_type");
    }
    if insurance_type == Some("self_pay") {
        return missing;
    }
    if !provider_given {
        missing.push("insurance_provider");
    }
    if !number_given {
        missing.push("insurance_number");
    }
    missing
}

pub(super) fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

impl PersonalData {
    pub(crate) fn from_row(row: &PgRow) -> Self {
        let text =
            |column: &str| non_empty(row.try_get::<Option<String>, _>(column).ok().flatten());
        PersonalData {
            first_name: row.try_get::<String, _>("first_name").unwrap_or_default(),
            middle_name: text("middle_name"),
            last_name: row.try_get::<String, _>("last_name").unwrap_or_default(),
            date_of_birth: row
                .try_get::<Option<NaiveDate>, _>("date_of_birth")
                .ok()
                .flatten(),
            legal_sex: text("legal_sex"),
            citizenships: row
                .try_get::<Vec<String>, _>("citizenships")
                .unwrap_or_default(),
            address_supplement: text("address_supplement"),
            street_address: text("street_address"),
            zip_code: text("zip_code"),
            city: text("city"),
            country: text("country"),
            phone: text("phone"),
            primary_language: text("primary_language"),
            has_insurance: row
                .try_get::<Option<bool>, _>("has_insurance")
                .ok()
                .flatten(),
            insurance_type: text("insurance_type"),
            insurance_provider: text("insurance_provider"),
            insurance_number: text("insurance_number"),
            insurance_covers_germany: text("insurance_covers_germany"),
        }
    }

    pub(super) fn value(&self, field: &str) -> Option<String> {
        let value = match field {
            "first_name" => Some(self.first_name.clone()),
            "middle_name" => self.middle_name.clone(),
            "last_name" => Some(self.last_name.clone()),
            "date_of_birth" => self
                .date_of_birth
                .map(|value| value.format("%Y-%m-%d").to_string()),
            "legal_sex" => self.legal_sex.clone(),
            "citizenships" => Some(self.citizenships.join(",")),
            "address_supplement" => self.address_supplement.clone(),
            "street_address" => self.street_address.clone(),
            "zip_code" => self.zip_code.clone(),
            "city" => self.city.clone(),
            "country" => self.country.clone(),
            "phone" => self.phone.clone(),
            "primary_language" => self.primary_language.clone(),
            "has_insurance" => self
                .has_insurance
                .map(|value| if value { "yes" } else { "no" }.to_string()),
            "insurance_type" => self.insurance_type.clone(),
            "insurance_provider" => self.insurance_provider.clone(),
            "insurance_number" => self.insurance_number.clone(),
            "insurance_covers_germany" => self.insurance_covers_germany.clone(),
            _ => None,
        };
        value.filter(|value| !value.trim().is_empty())
    }

    pub(crate) fn filled_count(&self) -> usize {
        PROGRESS_FIELDS
            .iter()
            .filter(|field| self.value(field).is_some())
            .count()
    }

    pub(super) fn missing_for_submit(&self) -> Vec<&'static str> {
        let mut missing: Vec<_> = SUBMIT_REQUIRED_FIELDS
            .iter()
            .copied()
            .filter(|field| self.value(field).is_none())
            .collect();
        if [
            &self.first_name,
            &self.last_name,
            self.middle_name.as_deref().unwrap_or(""),
        ]
        .into_iter()
        .any(name_needs_latin_spelling)
        {
            missing.push("name_latin");
        }
        if self.has_insurance == Some(true) {
            missing.extend(insurance_details_missing(
                self.value("insurance_type").as_deref(),
                self.value("insurance_provider").is_some(),
                self.value("insurance_number").is_some(),
            ));
        }
        missing
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "first_name": self.first_name,
            "middle_name": self.middle_name,
            "last_name": self.last_name,
            "date_of_birth": self.date_of_birth.map(|value| value.format("%Y-%m-%d").to_string()),
            "legal_sex": self.legal_sex,
            "citizenships": self.citizenships,
            "address_supplement": self.address_supplement,
            "street_address": self.street_address,
            "zip_code": self.zip_code,
            "city": self.city,
            "country": self.country,
            "phone": self.phone,
            "primary_language": self.primary_language,
            "has_insurance": self.has_insurance,
            "insurance_type": self.insurance_type,
            "insurance_provider": self.insurance_provider,
            "insurance_number": self.insurance_number,
            "insurance_covers_germany": self.insurance_covers_germany,
        })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersonalDataPatch {
    pub(super) first_name: Option<String>,
    pub(super) middle_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) date_of_birth: Option<String>,
    pub(super) legal_sex: Option<String>,
    pub(super) citizenships: Option<Vec<String>>,
    pub(super) address_supplement: Option<String>,
    pub(super) street_address: Option<String>,
    pub(super) zip_code: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) primary_language: Option<String>,
    pub(super) has_insurance: Option<String>,
    pub(super) insurance_type: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) insurance_number: Option<String>,
    pub(super) insurance_covers_germany: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FieldError {
    pub(crate) code: &'static str,
    pub(crate) field: &'static str,
    pub(crate) message: &'static str,
}

pub(crate) fn field_error(field: &'static str, message: &'static str) -> FieldError {
    FieldError {
        code: "invalid_field",
        field,
        message,
    }
}

impl FieldError {
    pub(crate) fn into_response(self) -> axum::response::Response {
        coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            self.code,
            self.message,
            json!({ "field": self.field }),
        )
    }
}

pub(crate) fn clean_text(
    value: &str,
    field: &'static str,
    max_chars: usize,
) -> Result<Option<String>, FieldError> {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.chars().count() > max_chars {
        return Err(field_error(field, "Too long"));
    }
    if value.chars().any(char::is_control) {
        return Err(field_error(field, "Invalid characters"));
    }
    Ok((!value.is_empty()).then_some(value))
}

pub(crate) fn clean_phone(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    let phone = clean_text(value, field, crate::services::person_fields::PHONE_MAX)?;
    if let Some(phone) = &phone
        && !crate::services::person_fields::is_valid_phone(phone)
    {
        return Err(field_error(field, "Invalid phone number"));
    }
    Ok(phone)
}

pub(crate) fn clean_name(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    clean_text(value, field, crate::services::person_fields::NAME_MAX)
}

pub(crate) fn clean_city(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    clean_text(value, field, crate::services::person_fields::CITY_MAX)
}

pub(crate) fn one_of(
    value: &str,
    field: &'static str,
    allowed: &[&str],
) -> Result<Option<String>, FieldError> {
    let value = value.trim().to_lowercase();
    if value.is_empty() {
        Ok(None)
    } else if allowed.contains(&value.as_str()) {
        Ok(Some(value))
    } else {
        Err(field_error(field, "Invalid value"))
    }
}

pub(super) fn required_name(value: &str, field: &'static str) -> Result<String, FieldError> {
    clean_name(value, field)?.ok_or_else(|| field_error(field, "Required"))
}

pub(super) fn country_code(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    let code = value.trim().to_uppercase();
    if code.is_empty() {
        return Ok(None);
    }
    if crate::services::citizenships::is_country_code(&code) {
        Ok(Some(code))
    } else {
        Err(field_error(field, "Use an ISO 3166-1 alpha-2 country code"))
    }
}

pub(crate) fn apply_personal_data_patch(
    current: &PersonalData,
    patch: &PersonalDataPatch,
    today: NaiveDate,
) -> Result<PersonalData, FieldError> {
    let mut next = current.clone();
    if let Some(value) = &patch.first_name {
        next.first_name = required_name(value, "first_name")?;
    }
    if let Some(value) = &patch.middle_name {
        next.middle_name = clean_name(value, "middle_name")?;
    }
    if let Some(value) = &patch.last_name {
        next.last_name = required_name(value, "last_name")?;
    }
    if let Some(value) = &patch.date_of_birth {
        next.date_of_birth = match value.trim() {
            "" => None,
            value => {
                let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")
                    .map_err(|_| field_error("date_of_birth", "Use YYYY-MM-DD"))?;
                if date > today {
                    return Err(field_error(
                        "date_of_birth",
                        "Date of birth is in the future",
                    ));
                }
                if date < NaiveDate::from_ymd_opt(1900, 1, 1).unwrap_or(date) {
                    return Err(field_error("date_of_birth", "Date of birth is too early"));
                }
                Some(date)
            }
        };
    }
    if let Some(value) = &patch.legal_sex {
        let value = value.trim().to_lowercase();
        next.legal_sex = if value.is_empty() {
            None
        } else if LEGAL_SEX_VALUES.contains(&value.as_str()) {
            Some(value)
        } else {
            return Err(field_error("legal_sex", "Invalid value"));
        };
    }
    if let Some(values) = &patch.citizenships {
        let mut codes = Vec::new();
        for value in values {
            if let Some(code) = country_code(value, "citizenships")?
                && !codes.contains(&code)
            {
                codes.push(code);
            }
        }
        if codes.len() > 5 {
            return Err(field_error("citizenships", "At most five citizenships"));
        }
        next.citizenships = codes;
    }
    if let Some(value) = &patch.address_supplement {
        next.address_supplement = clean_text(value, "address_supplement", 200)?;
    }
    if let Some(value) = &patch.street_address {
        next.street_address = clean_text(value, "street_address", 200)?;
    }
    if let Some(value) = &patch.zip_code {
        next.zip_code = clean_text(value, "zip_code", 20)?;
    }
    if let Some(value) = &patch.city {
        next.city = clean_city(value, "city")?;
    }
    if let Some(value) = &patch.country {
        next.country = country_code(value, "country")?;
    }
    if let Some(value) = &patch.phone {
        next.phone = clean_phone(value, "phone")?;
    }
    if let Some(value) = &patch.primary_language {
        let value = value.trim().to_lowercase();
        next.primary_language = if value.is_empty() {
            None
        } else if (2..=3).contains(&value.len()) && value.chars().all(|ch| ch.is_ascii_lowercase())
        {
            Some(value)
        } else {
            return Err(field_error("primary_language", "Use a language code"));
        };
    }
    if let Some(value) = &patch.has_insurance {
        next.has_insurance = match value.trim().to_lowercase().as_str() {
            "" => None,
            "yes" => Some(true),
            "no" => Some(false),
            _ => return Err(field_error("has_insurance", "Invalid value")),
        };
    }
    if let Some(value) = &patch.insurance_type {
        next.insurance_type = one_of(value, "insurance_type", &INSURANCE_TYPE_VALUES)?;
    }
    if let Some(value) = &patch.insurance_provider {
        next.insurance_provider = clean_text(value, "insurance_provider", 200)?;
    }
    if let Some(value) = &patch.insurance_number {
        next.insurance_number = clean_text(value, "insurance_number", 100)?;
    }
    if let Some(value) = &patch.insurance_covers_germany {
        next.insurance_covers_germany = one_of(
            value,
            "insurance_covers_germany",
            &INSURANCE_COVERAGE_VALUES,
        )?;
    }
    if next.has_insurance == Some(false) {
        next.insurance_type = Some("self_pay".to_string());
        next.insurance_provider = None;
        next.insurance_number = None;
        next.insurance_covers_germany = None;
    }
    Ok(next)
}

pub(super) fn changed_fields(before: &PersonalData, after: &PersonalData) -> Vec<&'static str> {
    EDITABLE_FIELDS
        .iter()
        .copied()
        .filter(|field| before.value(field) != after.value(field))
        .collect()
}

pub(crate) fn value_marker(lead_id: Uuid, field: &str, value: Option<&str>) -> String {
    let digest = hex::encode(Sha256::digest(
        format!("{lead_id}:{field}:{}", value.unwrap_or_default()).as_bytes(),
    ));
    digest[..24].to_string()
}

pub(super) fn patient_field_markers(lead_id: Uuid, data: &PersonalData, updates: &Value) -> Value {
    let mut markers = Map::new();
    let Some(updates) = updates.as_object() else {
        return Value::Object(markers);
    };
    for field in EDITABLE_FIELDS {
        let Some(update) = updates.get(field) else {
            continue;
        };
        let current = value_marker(lead_id, field, data.value(field).as_deref());
        if update.get("hash").and_then(Value::as_str) == Some(current.as_str()) {
            markers.insert(
                field.to_string(),
                json!({
                    "at": update.get("at").cloned().unwrap_or(Value::Null),
                    "access_kind": update.get("kind").cloned().unwrap_or(Value::Null),
                }),
            );
        }
    }
    Value::Object(markers)
}

pub(super) fn marker_kinds(updates: &Value) -> Value {
    let Some(updates) = updates.as_object() else {
        return json!({});
    };
    Value::Object(
        updates
            .iter()
            .filter_map(|(key, update)| {
                update
                    .get("kind")
                    .and_then(Value::as_str)
                    .map(|kind| (key.clone(), json!(kind)))
            })
            .collect(),
    )
}

pub(crate) fn marker_time(marker: Option<&Value>) -> Option<DateTime<Utc>> {
    marker
        .and_then(|marker| marker.get("at"))
        .and_then(Value::as_str)
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.with_timezone(&Utc))
}

pub(crate) async fn unsent_personal_fields(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    sent_at: Option<DateTime<Utc>>,
    fields: &[&'static str],
) -> Result<Vec<&'static str>, sqlx::Error> {
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {PERSONAL_DATA_COLUMNS}, l.portal_field_updates FROM leads l WHERE l.id = $1"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Vec::new());
    };
    let data = PersonalData::from_row(&row);
    let updates: Value = row
        .try_get("portal_field_updates")
        .unwrap_or_else(|_| json!({}));
    let markers = patient_field_markers(lead_id, &data, &updates);
    Ok(fields
        .iter()
        .copied()
        .filter(|field| {
            let marker = markers.get(*field);
            marker
                .and_then(|marker| marker.get("access_kind"))
                .and_then(Value::as_str)
                != Some(AccessKind::Staff.as_str())
                && marker_time(marker).is_some_and(|at| sent_at.is_none_or(|sent_at| at > sent_at))
        })
        .collect())
}

pub(super) const IDENTIFICATION_MARKER: &str = "identification";

pub(crate) const STATEMENTS_MARKER: &str = "statements";

pub(super) const SALUTATION_VALUES: [&str; 3] = ["mr", "ms", "none"];

pub(super) const CONTACT_CHANNEL_VALUES: [&str; 3] = ["email", "phone", "messenger"];

pub(crate) const ID_DOCUMENT_TYPE_VALUES: [&str; 3] = ["passport", "id_card", "residence_permit"];

pub(super) const STATEMENT_TEXT_MAX: usize = 2000;

pub(super) const IDENTIFICATION_FIELDS: [&str; 21] = [
    "salutation",
    "former_names",
    "birth_place",
    "birth_country",
    "habitual_residence_country",
    "contact_channels",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
    "pep_self",
    "pep_self_details",
    "pep_related",
    "pep_related_details",
    "high_risk_country",
    "high_risk_country_code",
    "sanctions_links",
    "sanctions_links_details",
    "payment_background",
];

pub(super) const BASE_FORM_IDENTIFICATION_FIELDS: [&str; 8] = [
    "salutation",
    "contact_channels",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Identification {
    pub(crate) salutation: Option<String>,
    pub(crate) former_names: Option<String>,
    pub(crate) birth_place: Option<String>,
    pub(crate) birth_country: Option<String>,
    pub(crate) habitual_residence_country: Option<String>,
    pub(crate) contact_channels: Vec<String>,
    pub(crate) id_document_type: Option<String>,
    pub(crate) id_document_number: Option<String>,
    pub(crate) id_issuing_authority: Option<String>,
    pub(crate) id_issuing_country: Option<String>,
    pub(crate) id_issued_on: Option<NaiveDate>,
    pub(crate) id_valid_until: Option<NaiveDate>,
    pub(crate) pep_self: Option<bool>,
    pub(crate) pep_self_details: Option<String>,
    pub(crate) pep_related: Option<bool>,
    pub(crate) pep_related_details: Option<String>,
    pub(crate) high_risk_country: Option<bool>,
    pub(crate) high_risk_country_code: Option<String>,
    pub(crate) sanctions_links: Option<bool>,
    pub(crate) sanctions_links_details: Option<String>,
    pub(crate) payment_background: Option<String>,
    pub(crate) occupation: Option<String>,
    pub(crate) sector: Option<String>,
    pub(crate) declared_correct_at: Option<DateTime<Utc>>,
}

impl Identification {
    pub(super) fn from_row(row: &PgRow) -> Self {
        let text =
            |column: &str| non_empty(row.try_get::<Option<String>, _>(column).ok().flatten());
        let date = |column: &str| row.try_get::<Option<NaiveDate>, _>(column).ok().flatten();
        let answer = |column: &str| row.try_get::<Option<bool>, _>(column).ok().flatten();
        Identification {
            salutation: text("salutation"),
            former_names: text("former_names"),
            birth_place: text("birth_place"),
            birth_country: text("birth_country"),
            habitual_residence_country: text("habitual_residence_country"),
            contact_channels: row
                .try_get::<Vec<String>, _>("contact_channels")
                .unwrap_or_default(),
            id_document_type: text("id_document_type"),
            id_document_number: text("id_document_number"),
            id_issuing_authority: text("id_issuing_authority"),
            id_issuing_country: text("id_issuing_country"),
            id_issued_on: date("id_issued_on"),
            id_valid_until: date("id_valid_until"),
            pep_self: answer("pep_self"),
            pep_self_details: text("pep_self_details"),
            pep_related: answer("pep_related"),
            pep_related_details: text("pep_related_details"),
            high_risk_country: answer("high_risk_country"),
            high_risk_country_code: text("high_risk_country_code"),
            sanctions_links: answer("sanctions_links"),
            sanctions_links_details: text("sanctions_links_details"),
            payment_background: text("payment_background"),
            occupation: text("occupation"),
            sector: text("sector"),
            declared_correct_at: row
                .try_get::<Option<DateTime<Utc>>, _>("declared_correct_at")
                .ok()
                .flatten(),
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        let date = |value: Option<NaiveDate>| value.map(|date| date.format("%Y-%m-%d").to_string());
        json!({
            "salutation": self.salutation,
            "former_names": self.former_names,
            "birth_place": self.birth_place,
            "birth_country": self.birth_country,
            "habitual_residence_country": self.habitual_residence_country,
            "contact_channels": self.contact_channels,
            "id_document_type": self.id_document_type,
            "id_document_number": self.id_document_number,
            "id_issuing_authority": self.id_issuing_authority,
            "id_issuing_country": self.id_issuing_country,
            "id_issued_on": date(self.id_issued_on),
            "id_valid_until": date(self.id_valid_until),
            "pep_self": self.pep_self,
            "pep_self_details": self.pep_self_details,
            "pep_related": self.pep_related,
            "pep_related_details": self.pep_related_details,
            "high_risk_country": self.high_risk_country,
            "high_risk_country_code": self.high_risk_country_code,
            "sanctions_links": self.sanctions_links,
            "sanctions_links_details": self.sanctions_links_details,
            "payment_background": self.payment_background,
            "declared_correct_at": self.declared_correct_at,
        })
    }

    pub(super) fn marker_value(&self) -> String {
        let statements = self.to_json();
        IDENTIFICATION_FIELDS
            .iter()
            .map(|field| statements[*field].to_string())
            .collect::<Vec<_>>()
            .join("|")
    }

    pub(super) fn missing_identity(&self, today: NaiveDate) -> Vec<&'static str> {
        let mut missing = Vec::new();
        for (field, filled) in [
            ("birth_place", self.birth_place.is_some()),
            ("birth_country", self.birth_country.is_some()),
            ("id_document_type", self.id_document_type.is_some()),
            ("id_document_number", self.id_document_number.is_some()),
            ("id_issuing_authority", self.id_issuing_authority.is_some()),
            ("id_issuing_country", self.id_issuing_country.is_some()),
            (
                "id_valid_until",
                self.id_valid_until.is_some_and(|date| date >= today),
            ),
        ] {
            if !filled {
                missing.push(field);
            }
        }
        missing
    }

    pub(super) fn missing_legal(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        for (question, answer, details, has_details) in [
            (
                "pep_self",
                self.pep_self,
                "pep_self_details",
                self.pep_self_details.is_some(),
            ),
            (
                "pep_related",
                self.pep_related,
                "pep_related_details",
                self.pep_related_details.is_some(),
            ),
            (
                "sanctions_links",
                self.sanctions_links,
                "sanctions_links_details",
                self.sanctions_links_details.is_some(),
            ),
        ] {
            match answer {
                None => missing.push(question),
                Some(true) if !has_details => missing.push(details),
                Some(_) => {}
            }
        }
        missing
    }
}

pub(super) fn sent<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IdentificationPatch {
    #[serde(default, deserialize_with = "sent")]
    pub(super) salutation: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) former_names: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) birth_place: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) birth_country: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) habitual_residence_country: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) contact_channels: Option<Option<Vec<String>>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) id_document_type: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) id_document_number: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) id_issuing_authority: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) id_issuing_country: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) id_issued_on: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) id_valid_until: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) pep_self: Option<Option<bool>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) pep_self_details: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) pep_related: Option<Option<bool>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) pep_related_details: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) high_risk_country: Option<Option<bool>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) high_risk_country_code: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) sanctions_links: Option<Option<bool>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) sanctions_links_details: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) payment_background: Option<Option<String>>,
}

pub(crate) fn clean_long_text(
    value: &str,
    field: &'static str,
    max_chars: usize,
) -> Result<Option<String>, FieldError> {
    let value = value.replace("\r\n", "\n").replace('\r', "\n");
    let value = value.trim();
    if value.chars().count() > max_chars {
        return Err(field_error(field, "Too long"));
    }
    if value
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(field_error(field, "Invalid characters"));
    }
    Ok((!value.is_empty()).then(|| value.to_string()))
}

pub(crate) fn optional_date(
    value: &str,
    field: &'static str,
) -> Result<Option<NaiveDate>, FieldError> {
    match value.trim() {
        "" => Ok(None),
        value => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| field_error(field, "Use YYYY-MM-DD")),
    }
}

pub(crate) fn apply_identification_patch(
    current: &Identification,
    patch: &IdentificationPatch,
    today: NaiveDate,
) -> Result<Identification, FieldError> {
    fn text(value: &Option<String>) -> &str {
        value.as_deref().unwrap_or_default()
    }
    let mut next = current.clone();
    if let Some(value) = &patch.salutation {
        next.salutation = one_of(text(value), "salutation", &SALUTATION_VALUES)?;
    }
    if let Some(value) = &patch.former_names {
        next.former_names = clean_text(text(value), "former_names", 200)?;
    }
    if let Some(value) = &patch.birth_place {
        next.birth_place = clean_text(text(value), "birth_place", 200)?;
    }
    if let Some(value) = &patch.birth_country {
        next.birth_country = country_code(text(value), "birth_country")?;
    }
    if let Some(value) = &patch.habitual_residence_country {
        next.habitual_residence_country = country_code(text(value), "habitual_residence_country")?;
    }
    if let Some(values) = &patch.contact_channels {
        let mut chosen = Vec::new();
        for value in values.iter().flatten() {
            match one_of(value, "contact_channels", &CONTACT_CHANNEL_VALUES)? {
                Some(channel) if !chosen.contains(&channel) => chosen.push(channel),
                _ => {}
            }
        }
        next.contact_channels = CONTACT_CHANNEL_VALUES
            .iter()
            .filter(|channel| chosen.iter().any(|value| value == *channel))
            .map(|channel| channel.to_string())
            .collect();
    }
    if let Some(value) = &patch.id_document_type {
        next.id_document_type = one_of(text(value), "id_document_type", &ID_DOCUMENT_TYPE_VALUES)?;
    }
    if let Some(value) = &patch.id_document_number {
        next.id_document_number =
            crate::services::identity_document::document_number(text(value), "id_document_number")?;
    }
    if let Some(value) = &patch.id_issuing_authority {
        next.id_issuing_authority = clean_text(text(value), "id_issuing_authority", 200)?;
    }
    if let Some(value) = &patch.id_issuing_country {
        next.id_issuing_country = country_code(text(value), "id_issuing_country")?;
    }
    if let Some(value) = &patch.id_issued_on {
        let issued_on = optional_date(text(value), "id_issued_on")?;
        if issued_on.is_some_and(|date| date > today) {
            return Err(field_error(
                "id_issued_on",
                "Date of issue is in the future",
            ));
        }
        if issued_on.is_some_and(|date| date < NaiveDate::from_ymd_opt(1900, 1, 1).unwrap_or(date))
        {
            return Err(field_error("id_issued_on", "Date of issue is too early"));
        }
        next.id_issued_on = issued_on;
    }
    if let Some(value) = &patch.id_valid_until {
        let valid_until = optional_date(text(value), "id_valid_until")?;
        if valid_until.is_some_and(|date| date < today) {
            return Err(FieldError {
                code: "id_document_expired",
                field: "id_valid_until",
                message: "The identity document has expired",
            });
        }
        next.id_valid_until = valid_until;
    }
    if patch.id_issued_on.is_some() || patch.id_valid_until.is_some() {
        crate::services::identity_document::check_dates(
            next.id_issued_on,
            next.id_valid_until,
            None,
            today,
        )?;
    }
    if let Some(value) = patch.pep_self {
        next.pep_self = value;
    }
    if let Some(value) = &patch.pep_self_details {
        next.pep_self_details =
            clean_long_text(text(value), "pep_self_details", STATEMENT_TEXT_MAX)?;
    }
    if let Some(value) = patch.pep_related {
        next.pep_related = value;
    }
    if let Some(value) = &patch.pep_related_details {
        next.pep_related_details =
            clean_long_text(text(value), "pep_related_details", STATEMENT_TEXT_MAX)?;
    }
    if let Some(value) = patch.high_risk_country {
        next.high_risk_country = value;
    }
    if let Some(value) = &patch.high_risk_country_code {
        next.high_risk_country_code = country_code(text(value), "high_risk_country_code")?;
    }
    if let Some(value) = patch.sanctions_links {
        next.sanctions_links = value;
    }
    if let Some(value) = &patch.sanctions_links_details {
        next.sanctions_links_details =
            clean_long_text(text(value), "sanctions_links_details", STATEMENT_TEXT_MAX)?;
    }
    if let Some(value) = &patch.payment_background {
        next.payment_background =
            clean_long_text(text(value), "payment_background", STATEMENT_TEXT_MAX)?;
    }
    if next.pep_self != Some(true) {
        next.pep_self_details = None;
    }
    if next.pep_related != Some(true) {
        next.pep_related_details = None;
    }
    if next.high_risk_country != Some(true) {
        next.high_risk_country_code = None;
    }
    if next.sanctions_links != Some(true) {
        next.sanctions_links_details = None;
    }
    Ok(next)
}

pub(super) fn changed_identification_fields(
    before: &Identification,
    after: &Identification,
) -> Vec<&'static str> {
    let (before, after) = (before.to_json(), after.to_json());
    IDENTIFICATION_FIELDS
        .iter()
        .copied()
        .filter(|field| before[*field] != after[*field])
        .collect()
}

pub(crate) async fn load_identification<'e, E>(
    executor: E,
    lead_id: Uuid,
) -> Result<(Identification, Option<DateTime<Utc>>), sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let row = sqlx::query("SELECT * FROM lead_gwg_declarations WHERE lead_id = $1")
        .bind(lead_id)
        .fetch_optional(executor)
        .await?;
    Ok(match row {
        Some(row) => (
            Identification::from_row(&row),
            row.try_get::<Option<Uuid>, _>("updated_by")
                .ok()
                .flatten()
                .and_then(|_| row.try_get::<DateTime<Utc>, _>("updated_at").ok()),
        ),
        None => (Identification::default(), None),
    })
}

pub(super) async fn store_identification(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    statements: &Identification,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_gwg_declarations (
               lead_id, salutation, former_names, birth_place, birth_country,
               habitual_residence_country, contact_channels, id_document_type,
               id_document_number, id_issuing_authority, id_issuing_country, id_issued_on,
               id_valid_until, pep_self, pep_self_details, pep_related, pep_related_details,
               high_risk_country, high_risk_country_code, sanctions_links,
               sanctions_links_details, payment_background, updated_by, occupation, sector)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                   $17, $18, $19, $20, $21, $22, $23, $24, $25)
           ON CONFLICT (lead_id) DO UPDATE SET
               salutation = EXCLUDED.salutation,
               former_names = EXCLUDED.former_names,
               birth_place = EXCLUDED.birth_place,
               birth_country = EXCLUDED.birth_country,
               habitual_residence_country = EXCLUDED.habitual_residence_country,
               contact_channels = EXCLUDED.contact_channels,
               id_document_type = EXCLUDED.id_document_type,
               id_document_number = EXCLUDED.id_document_number,
               id_issuing_authority = EXCLUDED.id_issuing_authority,
               id_issuing_country = EXCLUDED.id_issuing_country,
               id_issued_on = EXCLUDED.id_issued_on,
               id_valid_until = EXCLUDED.id_valid_until,
               pep_self = EXCLUDED.pep_self,
               pep_self_details = EXCLUDED.pep_self_details,
               pep_related = EXCLUDED.pep_related,
               pep_related_details = EXCLUDED.pep_related_details,
               high_risk_country = EXCLUDED.high_risk_country,
               high_risk_country_code = EXCLUDED.high_risk_country_code,
               sanctions_links = EXCLUDED.sanctions_links,
               sanctions_links_details = EXCLUDED.sanctions_links_details,
               payment_background = EXCLUDED.payment_background,
               occupation = EXCLUDED.occupation,
               sector = EXCLUDED.sector,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(&statements.salutation)
    .bind(&statements.former_names)
    .bind(&statements.birth_place)
    .bind(&statements.birth_country)
    .bind(&statements.habitual_residence_country)
    .bind(&statements.contact_channels)
    .bind(&statements.id_document_type)
    .bind(&statements.id_document_number)
    .bind(&statements.id_issuing_authority)
    .bind(&statements.id_issuing_country)
    .bind(statements.id_issued_on)
    .bind(statements.id_valid_until)
    .bind(statements.pep_self)
    .bind(&statements.pep_self_details)
    .bind(statements.pep_related)
    .bind(&statements.pep_related_details)
    .bind(statements.high_risk_country)
    .bind(&statements.high_risk_country_code)
    .bind(statements.sanctions_links)
    .bind(&statements.sanctions_links_details)
    .bind(&statements.payment_background)
    .bind(actor)
    .bind(&statements.occupation)
    .bind(&statements.sector)
    .execute(&mut **tx)
    .await
    .map(|_| ())
}

pub(crate) async fn portal_update_time(
    conn: &mut sqlx::PgConnection,
) -> Result<DateTime<Utc>, sqlx::Error> {
    let clock: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(conn)
        .await?;
    Ok(monotonic_portal_time(clock))
}

pub(super) static LAST_PORTAL_TIME_MICROS: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(i64::MIN);

pub(super) fn monotonic_portal_time(clock: DateTime<Utc>) -> DateTime<Utc> {
    use std::sync::atomic::Ordering;
    let micros = clock.timestamp_micros();
    let mut previous = LAST_PORTAL_TIME_MICROS.load(Ordering::SeqCst);
    loop {
        let next = micros.max(previous.saturating_add(1));
        match LAST_PORTAL_TIME_MICROS.compare_exchange(
            previous,
            next,
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            Ok(_) => return DateTime::from_timestamp_micros(next).unwrap_or(clock),
            Err(current) => previous = current,
        }
    }
}

pub(super) fn only_own_interest_changed(
    before: &lead_payer::Declaration,
    after: &lead_payer::Declaration,
) -> bool {
    let strip = |declaration: &lead_payer::Declaration| {
        let mut value: Value = serde_json::from_str(&lead_payer::portal_marker_value(declaration))
            .unwrap_or(Value::Null);
        if let Some(object) = value.as_object_mut() {
            object.remove("acts_on_own_account");
            object.remove("beneficial_owner");
        }
        value
    };
    strip(before) == strip(after)
}

pub(super) async fn add_field_times(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    key: &str,
    marker: &mut Value,
    fields: &[&str],
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let staff = |marker: &Value| marker.get("kind").and_then(Value::as_str) == Some("staff");
    let mut times = previous_marker(conn, lead_id, key)
        .await?
        .filter(|previous| staff(previous) == staff(marker))
        .and_then(|previous| previous.get("fields").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    for field in fields {
        times.insert((*field).to_string(), json!(now));
    }
    marker["fields"] = Value::Object(times);
    Ok(())
}

pub(super) async fn previous_marker(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    key: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<Value>>(
        "SELECT portal_field_updates -> $2 FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .bind(key)
    .fetch_one(conn)
    .await
    .map(|value| value.filter(Value::is_object))
}

pub(super) fn payer_answer_open_after_send(
    before: &lead_payer::Declaration,
    after: &lead_payer::Declaration,
) -> bool {
    let strip = |declaration: &lead_payer::Declaration| {
        let mut value: Value = serde_json::from_str(&lead_payer::portal_marker_value(declaration))
            .unwrap_or(Value::Null);
        if let Some(object) = value.as_object_mut() {
            object.remove("acts_on_own_account");
            object.remove("beneficial_owner");
            if after.contact_consent_at.is_none() {
                object.remove("contact_consent_at");
                object.remove("cost_estimate_consent_at");
            }
        }
        value
    };
    strip(before) == strip(after)
}

pub(super) async fn billing_marker(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    kind: AccessKind,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(declaration) = lead_payer::load_declaration(&mut *conn, lead_id).await? else {
        return Ok(None);
    };
    let now = portal_update_time(conn).await?;
    Ok(Some(json!({
        "at": now,
        "by": actor,
        "kind": kind.as_str(),
        "hash": value_marker(
            lead_id,
            BILLING_MARKER,
            Some(&declaration.billing_marker_value()),
        ),
    })))
}
