use super::*;

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(crate) const LEAD_CONVERTED: &str = "lead_converted";

pub(crate) fn lead_converted_response(patient_id: Uuid) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": LEAD_CONVERTED,
            "code": LEAD_CONVERTED,
            "message": "Lead already converted",
            "converted_patient_id": patient_id,
        })),
    )
        .into_response()
}

pub(super) fn aml_form_has_answers(form: &Value) -> bool {
    form.as_object().is_some_and(|fields| {
        fields
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "reviewDate" | "riskTier"))
            .any(|(_, value)| match value {
                Value::String(text) => !text.trim().is_empty(),
                Value::Bool(ticked) => *ticked,
                Value::Array(items) => !items.is_empty(),
                Value::Object(items) => !items.is_empty(),
                _ => false,
            })
    })
}

pub(crate) async fn refuse_if_converted<'e, E>(
    executor: E,
    lead_id: Uuid,
) -> Result<(), axum::response::Response>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT converted_patient_id FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .fetch_optional(executor)
    .await
    {
        Ok(Some(Some(patient_id))) => Err(lead_converted_response(patient_id)),
        Ok(_) => Ok(()),
        Err(error) => {
            tracing::error!(%error, %lead_id, "check lead conversion before write");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct StaffIdentityDocument {
    pub(super) document_type: Option<String>,
    pub(super) number: Option<String>,
    pub(super) issuing_authority: Option<String>,
    pub(super) issuing_country: Option<String>,
    pub(super) issued_on: Option<NaiveDate>,
    pub(super) valid_until: Option<NaiveDate>,
}

impl StaffIdentityDocument {
    pub(super) fn card_number(value: Option<&str>) -> Option<String> {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty() && value.chars().count() <= 60)
            .map(str::to_string)
    }
}

pub(super) async fn load_staff_identity_document(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    wizard_state: &Value,
) -> Result<StaffIdentityDocument, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT id_document_type, id_document_number, id_issuing_authority,
                  id_issuing_country, id_issued_on, id_valid_until
           FROM lead_gwg_declarations WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let text = |key: &str| {
        row.as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>(key).ok().flatten())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let date = |key: &str| {
        row.as_ref()
            .and_then(|row| row.try_get::<Option<NaiveDate>, _>(key).ok().flatten())
    };
    let number =
        StaffIdentityDocument::card_number(text("id_document_number").as_deref()).or_else(|| {
            StaffIdentityDocument::card_number(
                lead_wizard_text(wizard_state, "passport_number").as_deref(),
            )
        });
    Ok(StaffIdentityDocument {
        document_type: text("id_document_type"),
        number,
        issuing_authority: text("id_issuing_authority"),
        issuing_country: text("id_issuing_country"),
        issued_on: date("id_issued_on"),
        valid_until: date("id_valid_until")
            .or_else(|| lead_wizard_date(wizard_state, "passport_expiry")),
    })
}

pub(super) fn normalized_language_code(value: &str) -> Option<&'static str> {
    let normalized = value.trim().to_lowercase().replace('_', "-");
    let base = normalized.split('-').next().unwrap_or_default();
    match normalized.as_str() {
        "deutsch" | "german" => Some("de"),
        "englisch" | "english" => Some("en"),
        "russisch" | "russian" => Some("ru"),
        "ukrainisch" | "ukrainian" => Some("uk"),
        "arabisch" | "arabic" => Some("ar"),
        "portugiesisch" | "portuguese" => Some("pt"),
        "französisch" | "french" => Some("fr"),
        "spanisch" | "spanish" => Some("es"),
        "italienisch" | "italian" => Some("it"),
        "türkisch" | "turkish" => Some("tr"),
        "polnisch" | "polish" => Some("pl"),
        "tschechisch" | "czech" => Some("cs"),
        "dänisch" | "danish" => Some("da"),
        "griechisch" | "greek" => Some("el"),
        "lettisch" | "latvian" => Some("lv"),
        "chinesisch" | "chinese" => Some("zh"),
        "persisch" | "persian" | "farsi" => Some("fa"),
        "urdu" => Some("ur"),
        _ => match base {
            "de" => Some("de"),
            "uk" | "ua" => Some("uk"),
            "ru" => Some("ru"),
            "en" => Some("en"),
            "ar" => Some("ar"),
            "fa" => Some("fa"),
            "pt" => Some("pt"),
            "fr" => Some("fr"),
            "es" => Some("es"),
            "it" => Some("it"),
            "tr" => Some("tr"),
            "pl" => Some("pl"),
            "cs" | "cz" => Some("cs"),
            "da" => Some("da"),
            "el" | "gr" => Some("el"),
            "lv" => Some("lv"),
            "zh" => Some("zh"),
            "ur" => Some("ur"),
            _ => crate::routes::patients::ALLOWED_PATIENT_LANGUAGES
                .iter()
                .copied()
                .find(|candidate| *candidate == base),
        },
    }
}

pub(crate) fn normalize_intake_language(
    value: Option<&str>,
    locale: Option<&str>,
) -> Option<String> {
    value
        .and_then(normalized_language_code)
        .or_else(|| locale.and_then(normalized_language_code))
        .map(str::to_string)
}

pub(crate) fn converted_patient_languages(
    value: Option<&str>,
    locale: Option<&str>,
) -> Vec<String> {
    vec![normalize_intake_language(value, locale).unwrap_or_else(|| "de".to_string())]
}

#[derive(Deserialize)]
pub(super) struct CreateLeadRequest {
    pub(super) creation_key: Option<Uuid>,
    pub(super) repeat_patient_id: Option<Uuid>,
    #[serde(default)]
    pub(super) first_name: String,
    #[serde(default)]
    pub(super) last_name: String,
    #[serde(default)]
    pub(super) source_person: Option<crate::routes::lead_source_person::SourcePersonRequest>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) date_of_birth: Option<String>,
    pub(super) trusted_contacts: Option<Vec<TrustedContactRequest>>,
    pub(super) source: Option<String>,
    pub(super) country: Option<String>,
    #[serde(default)]
    pub(super) internal_note: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) citizenships: Option<Vec<String>>,
    #[serde(default)]
    pub(super) custody: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct QualifyRequest {
    pub(super) status: String,
    #[serde(default)]
    pub(super) reason: Option<String>,
}

pub(super) const NOT_QUALIFIED_REASON_MAX_CHARS: usize = 500;

#[derive(Deserialize)]
pub(super) struct FailedLeadResolutionRequest {
    pub(super) resolution: String,
    pub(super) reason: String,
    pub(super) note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct TrustedContactRequest {
    pub(super) id: Option<Uuid>,
    pub(super) related_patient_id: Option<Uuid>,
    pub(super) name: String,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) relation: Option<String>,
    pub(super) birth_date: Option<String>,
    pub(super) address: Option<String>,
    #[serde(default)]
    pub(super) scope_codes: Option<Vec<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) citizenships: Option<Option<Vec<String>>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) birth_place: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) birth_country: Option<Option<String>>,
}

impl TrustedContactRequest {
    pub(super) fn representative_details(&self) -> serde_json::Map<String, Value> {
        let mut values = serde_json::Map::new();
        if let Some(citizenships) = &self.citizenships {
            values.insert("citizenships".into(), json!(citizenships));
        }
        if let Some(birth_place) = &self.birth_place {
            values.insert("birth_place".into(), json!(birth_place));
        }
        if let Some(birth_country) = &self.birth_country {
            values.insert("birth_country".into(), json!(birth_country));
        }
        values
    }
}

pub(super) fn contact_details_edits(
    sent: &[TrustedContactRequest],
    normalized: &Value,
    base: Option<&[TrustedContactRequest]>,
) -> Vec<crate::routes::lead_representatives::ContactDetailsEdit> {
    sent.iter()
        .enumerate()
        .filter_map(|(index, contact)| {
            let values = contact.representative_details();
            if values.is_empty() {
                return None;
            }
            let contact_id =
                crate::routes::lead_representatives::entry_id(normalized.as_array()?.get(index)?)?;
            let base = base.map(|base| {
                base.iter()
                    .find(|loaded| loaded.id == Some(contact_id))
                    .map(TrustedContactRequest::representative_details)
                    .unwrap_or_default()
            });
            Some(crate::routes::lead_representatives::ContactDetailsEdit {
                index,
                contact_id,
                values,
                base,
            })
        })
        .collect()
}

pub(super) fn sent<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
pub(super) struct UpdateLeadRequest {
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) country: Option<String>,
    pub(super) primary_language: Option<String>,
    pub(super) date_of_birth: Option<String>,
    pub(super) legal_sex: Option<String>,
    pub(super) compliance_status: Option<String>,
    pub(super) consent_healthcare: Option<bool>,
    pub(super) consent_privacy_practices: Option<bool>,
    pub(super) notes: Option<String>,
    pub(super) first_name: Option<String>,
    pub(super) middle_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) suffix: Option<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street_address: Option<String>,
    pub(super) city: Option<String>,
    pub(super) state: Option<String>,
    pub(super) zip_code: Option<String>,
    pub(super) whatsapp_number: Option<String>,
    pub(super) needs_interpreter: Option<bool>,
    pub(super) primary_concern_text: Option<String>,
    pub(super) additional_concerns: Option<String>,
    pub(super) selected_program: Option<String>,
    pub(super) services: Option<Vec<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) has_insurance: Option<Option<bool>>,
    pub(super) insurance_covers_germany: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) insurance_number: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) insurance_type: Option<Option<String>>,
    pub(super) trusted_contact_name: Option<String>,
    pub(super) trusted_contact_phone: Option<String>,
    pub(super) trusted_contact_email: Option<String>,
    pub(super) trusted_contact_relation: Option<String>,
    pub(super) trusted_contact_birth_date: Option<String>,
    pub(super) trusted_contact_address: Option<String>,
    pub(super) trusted_contacts: Option<Vec<TrustedContactRequest>>,
    pub(super) trusted_contacts_base: Option<Vec<TrustedContactRequest>>,
    pub(super) requested_specialties: Option<serde_json::Value>,
    pub(super) wizard_state: Option<serde_json::Value>,
    pub(super) has_medical_records: Option<String>,
    pub(super) referrer_patient_id: Option<String>,
    pub(super) citizenships: Option<Vec<String>>,
    pub(super) services_internal_note: Option<String>,
}

pub(super) const SERVICES_INTERNAL_NOTE_MAX_CHARS: usize = 4000;

pub(super) fn normalized_contact_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(super) fn plausible_birth_date(
    date: NaiveDate,
    today: NaiveDate,
) -> Result<NaiveDate, &'static str> {
    if date > today {
        return Err("date_of_birth cannot be in the future");
    }
    if NaiveDate::from_ymd_opt(1900, 1, 1).is_some_and(|earliest| date < earliest) {
        return Err("date_of_birth is too early");
    }
    Ok(date)
}

pub(super) fn new_name_too_long<'a>(names: &[(&'a str, &str, Option<&str>)]) -> Option<&'a str> {
    names.iter().find_map(|(field, value, stored)| {
        (crate::services::person_fields::changed(value, *stored)
            && !crate::services::person_fields::name_fits(value))
        .then_some(*field)
    })
}

pub(super) fn new_city_too_long(value: Option<&str>, stored: Option<&str>) -> bool {
    value.is_some_and(|city| {
        crate::services::person_fields::changed(city, stored)
            && !crate::services::person_fields::city_fits(city)
    })
}

pub(super) fn field_err(field: &str, message: &str) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": StatusCode::UNPROCESSABLE_ENTITY.canonical_reason().unwrap_or("error"),
            "message": message,
            "field": field,
        })),
    )
        .into_response()
}

pub(super) const KNOWN_LEAD_SOURCES: &[&str] = &[
    "manual",
    "existing_patient",
    "agent",
    "website",
    "apply",
    "website_wizard",
    "wizard",
    "website_questionnaire",
    "questionnaire",
    "oprosnik",
    "website_contact",
    "website_contact_form",
    "website_form",
    "contact_form",
    "contact",
    "visitor_facade",
    "referral",
    "phone",
    "email",
    "whatsapp",
    "partner",
    "social_media",
    "google_ads",
    "facebook",
    "instagram",
    "walk_in",
    "other",
];

pub(super) fn normalize_lead_source(value: &str) -> String {
    let mut normalized = String::with_capacity(value.len());
    let mut separator = false;
    for character in value.trim().chars() {
        if character == '-' || character.is_whitespace() {
            separator = true;
            continue;
        }
        if separator {
            normalized.push('_');
            separator = false;
        }
        normalized.extend(character.to_lowercase());
    }
    normalized
}

pub(super) fn lead_source_known(value: Option<&str>) -> bool {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => true,
        Some(value) => KNOWN_LEAD_SOURCES.contains(&normalize_lead_source(value).as_str()),
    }
}

pub(super) fn normalize_trusted_contacts(
    contacts: &[TrustedContactRequest],
) -> Result<Value, &'static str> {
    if contacts.len() > 50 {
        return Err("Too many trusted contacts");
    }

    let mut ids = HashSet::with_capacity(contacts.len());
    let mut normalized = Vec::with_capacity(contacts.len());
    for contact in contacts {
        let name = contact.name.trim();
        if name.is_empty() {
            return Err("Trusted contact name cannot be empty");
        }

        let id = contact.id.unwrap_or_else(Uuid::new_v4);
        if !ids.insert(id) {
            return Err("Trusted contact ids must be unique");
        }

        let birth_date = match normalized_contact_text(contact.birth_date.as_deref()) {
            Some(value) => {
                let date = NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                    .map_err(|_| "Invalid trusted contact birth_date (YYYY-MM-DD)")?;
                if plausible_birth_date(date, crate::app_time::today()).is_err() {
                    return Err("Trusted contact birth_date is not plausible");
                }
                Some(date.format("%Y-%m-%d").to_string())
            }
            None => None,
        };

        let email = normalized_contact_text(contact.email.as_deref());
        if email
            .as_deref()
            .is_some_and(|value| !crate::email_address::has_valid_format(value))
        {
            return Err("Invalid trusted contact email");
        }

        let scope_codes = match contact.scope_codes.as_deref() {
            Some(codes) => crate::consent_choices::clean_scope_codes(codes)
                .map_err(|_| "Invalid trusted contact scope_codes")?,
            None => Vec::new(),
        };

        let mut entry = json!({
            "id": id,
            "related_patient_id": contact.related_patient_id,
            "name": name,
            "email": email,
            "phone": normalized_contact_text(contact.phone.as_deref()),
            "relation": normalized_contact_text(contact.relation.as_deref()),
            "birth_date": birth_date,
            "address": normalized_contact_text(contact.address.as_deref()),
        });
        if !scope_codes.is_empty() {
            entry["scope_codes"] = json!(scope_codes);
        }
        normalized.push(entry);
    }

    Ok(Value::Array(normalized))
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum TrustedContactIssue {
    InvalidPhone {
        index: usize,
        id: String,
        name: String,
    },
    GuardianRelation {
        index: usize,
        id: String,
        name: String,
    },
    ParentUnderGuardianship {
        index: usize,
        id: String,
        name: String,
    },
    MinorRepresentative {
        index: usize,
        id: String,
        name: String,
    },
    EmailNoMail {
        index: usize,
        id: String,
        name: String,
    },
    InvalidName {
        index: usize,
        id: String,
        name: String,
    },
}

pub(super) fn contact_text<'a>(contact: &'a Value, key: &str) -> Option<&'a str> {
    contact
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(super) fn stored_trusted_contact<'a>(stored: &'a Value, contact: &Value) -> Option<&'a Value> {
    let entries = stored.as_array()?;
    let id = contact_text(contact, "id");
    if let Some(found) = id.and_then(|id| {
        entries
            .iter()
            .find(|entry| contact_text(entry, "id") == Some(id))
    }) {
        return Some(found);
    }
    let name = contact_text(contact, "name")?.to_lowercase();
    entries.iter().find(|entry| {
        contact_text(entry, "id").is_none()
            && contact_text(entry, "name").is_some_and(|value| value.to_lowercase() == name)
    })
}

pub(super) fn renamed_trusted_contacts(
    stored: &Value,
    contacts: &Value,
) -> Vec<(Uuid, String, String)> {
    contacts
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|contact| {
            let id = contact_text(contact, "id").and_then(|id| Uuid::parse_str(id).ok())?;
            let name = contact_text(contact, "name")?;
            let previous = contact_text(stored_trusted_contact(stored, contact)?, "name")?;
            crate::services::person_fields::changed(name, Some(previous))
                .then(|| (id, previous.to_string(), name.to_string()))
        })
        .collect()
}

pub(super) fn changed_trusted_contact_issue(
    contacts: &Value,
    stored: &Value,
    minor: bool,
) -> Option<TrustedContactIssue> {
    for (index, contact) in contacts.as_array()?.iter().enumerate() {
        let previous = stored_trusted_contact(stored, contact);
        let id = contact_text(contact, "id").unwrap_or_default().to_string();
        let name = contact_text(contact, "name")
            .unwrap_or_default()
            .to_string();
        if let Some(phone) = contact_text(contact, "phone")
            && previous.and_then(|entry| contact_text(entry, "phone")) != Some(phone)
            && !crate::services::person_fields::is_valid_phone(phone)
        {
            return Some(TrustedContactIssue::InvalidPhone { index, id, name });
        }
        if let Some(email) = contact_text(contact, "email")
            && crate::email_address::no_mail_domain_of_change(
                previous.and_then(|entry| contact_text(entry, "email")),
                email,
            )
            .is_some()
        {
            return Some(TrustedContactIssue::EmailNoMail { index, id, name });
        }
        let relation = contact_text(contact, "relation");
        if minor
            && is_legal_guardian_relation(relation)
            && !previous
                .is_some_and(|entry| is_legal_guardian_relation(contact_text(entry, "relation")))
        {
            return Some(TrustedContactIssue::GuardianRelation { index, id, name });
        }
        let acts_for = |relation: Option<&str>| {
            is_parent_or_guardian_relation(relation)
                || relation.is_some_and(|relation| relation.eq_ignore_ascii_case("representative"))
        };
        let birth_date = contact_text(contact, "birth_date");
        let changed = previous.is_none_or(|entry| {
            contact_text(entry, "birth_date") != birth_date
                || acts_for(contact_text(entry, "relation")) != acts_for(relation)
        });
        if changed
            && acts_for(relation)
            && birth_date
                .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
                .is_some_and(|date| is_minor_on(Some(date), crate::app_time::today()))
        {
            return Some(TrustedContactIssue::MinorRepresentative { index, id, name });
        }
        let name_changed = previous.is_none_or(|entry| {
            crate::services::person_fields::changed(&name, contact_text(entry, "name"))
                || !acts_for(contact_text(entry, "relation"))
        });
        if name_changed
            && acts_for(relation)
            && crate::routes::lead_portal_intake::name_needs_latin_spelling(&name)
        {
            return Some(TrustedContactIssue::InvalidName { index, id, name });
        }
    }
    None
}

pub(super) fn trusted_contact_issue_response(
    issue: &TrustedContactIssue,
) -> axum::response::Response {
    let (code, message, index, id, name, contact_field) = match issue {
        TrustedContactIssue::InvalidPhone { index, id, name } => (
            "trusted_contact_phone_invalid",
            "Invalid trusted contact phone",
            index,
            id,
            name,
            "phone",
        ),
        TrustedContactIssue::ParentUnderGuardianship { index, id, name } => (
            RELATION_PARENT_UNDER_GUARDIANSHIP,
            "Under a court-ordered guardianship only the guardian (Vormund) represents the child; record a parent as another relation",
            index,
            id,
            name,
            "relation",
        ),
        TrustedContactIssue::GuardianRelation { index, id, name } => (
            RELATION_GUARDIAN_NEEDS_CUSTODY,
            "A guardian (Vormund) is possible only under a court-ordered guardianship; choose mother or father for a parent",
            index,
            id,
            name,
            "relation",
        ),
        TrustedContactIssue::MinorRepresentative { index, id, name } => (
            "trusted_contact_representative_minor",
            "A parent or representative is of full age",
            index,
            id,
            name,
            "birth_date",
        ),
        TrustedContactIssue::EmailNoMail { index, id, name } => (
            "trusted_contact_email_no_mail",
            "The domain of this e-mail address accepts no mail",
            index,
            id,
            name,
            "email",
        ),
        TrustedContactIssue::InvalidName { index, id, name } => (
            "trusted_contact_name_invalid",
            "Latin letters only, as in the passport",
            index,
            id,
            name,
            "name",
        ),
    };
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": code,
            "code": code,
            "message": message,
            "field": "trusted_contacts",
            "contact_index": index,
            "contact_id": id,
            "contact_name": name,
            "contact_field": contact_field,
        })),
    )
        .into_response()
}

pub(crate) const RELATION_GUARDIAN_NEEDS_CUSTODY: &str = "relation_guardian_needs_custody";

pub(crate) const RELATION_PARENT_UNDER_GUARDIANSHIP: &str = "relation_parent_under_guardianship";

pub(super) fn parent_under_guardianship_issue(
    contacts: &Value,
    stored: &Value,
) -> Option<TrustedContactIssue> {
    let parent = |relation: Option<&str>| {
        is_parent_or_guardian_relation(relation) && !is_legal_guardian_relation(relation)
    };
    for (index, contact) in contacts.as_array()?.iter().enumerate() {
        let relation = contact_text(contact, "relation");
        if !parent(relation) {
            continue;
        }
        let previous = stored_trusted_contact(stored, contact);
        if previous
            .is_some_and(|entry| is_parent_or_guardian_relation(contact_text(entry, "relation")))
        {
            continue;
        }
        return Some(TrustedContactIssue::ParentUnderGuardianship {
            index,
            id: contact_text(contact, "id").unwrap_or_default().to_string(),
            name: contact_text(contact, "name")
                .unwrap_or_default()
                .to_string(),
        });
    }
    None
}

pub(super) fn new_lead_custody(value: Option<&str>, minor: bool) -> Result<Option<String>, ()> {
    use crate::routes::lead_representatives::{
        CUSTODY_GUARDIAN, CUSTODY_JOINT, CUSTODY_SOLE_PARENT,
    };
    let Some(value) = value.map(|value| value.trim().to_lowercase()) else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    if minor && [CUSTODY_JOINT, CUSTODY_SOLE_PARENT, CUSTODY_GUARDIAN].contains(&value.as_str()) {
        Ok(Some(value))
    } else {
        Err(())
    }
}

pub(super) async fn check_changed_trusted_contacts(
    state: &AppState,
    lead_id: Option<Uuid>,
    contacts: &Value,
    stored: &Value,
    minor: bool,
) -> Result<(), axum::response::Response> {
    if minor
        && let Some(lead_id) = lead_id
        && let Some(issue) = parent_under_guardianship_issue(contacts, stored)
    {
        let custody = sqlx::query_scalar::<_, Option<String>>(
            "SELECT custody FROM lead_gwg_declarations WHERE lead_id = $1",
        )
        .bind(lead_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %lead_id, "load lead custody");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?
        .flatten();
        if custody.as_deref() == Some(crate::routes::lead_representatives::CUSTODY_GUARDIAN) {
            return Err(trusted_contact_issue_response(&issue));
        }
    }
    let Some(issue) = changed_trusted_contact_issue(contacts, stored, minor) else {
        return Ok(());
    };
    if matches!(issue, TrustedContactIssue::GuardianRelation { .. })
        && let Some(lead_id) = lead_id
    {
        let custody = sqlx::query_scalar::<_, Option<String>>(
            "SELECT custody FROM lead_gwg_declarations WHERE lead_id = $1",
        )
        .bind(lead_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %lead_id, "load lead custody");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?
        .flatten();
        if custody.as_deref() == Some(crate::routes::lead_representatives::CUSTODY_GUARDIAN) {
            let phones_only = changed_trusted_contact_issue(contacts, stored, false);
            return match phones_only {
                Some(issue) => Err(trusted_contact_issue_response(&issue)),
                None => Ok(()),
            };
        }
    }
    Err(trusted_contact_issue_response(&issue))
}

#[derive(Deserialize)]
pub(super) struct ListLeadsQuery {
    pub(super) search: Option<String>,
    pub(super) status: Option<String>,
    pub(super) source: Option<String>,
    pub(super) country: Option<String>,
    pub(super) intake_source: Option<String>,
    pub(super) lead_type: Option<String>,
    pub(super) flow: Option<String>,
    pub(super) include_archived: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct ReferrerPatientsQuery {
    pub(super) search: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct GuardianCandidatesQuery {
    pub(super) search: Option<String>,
    pub(super) exclude_lead_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct PreviousRequestsQuery {
    pub(super) exclude_lead_id: Option<Uuid>,
}
