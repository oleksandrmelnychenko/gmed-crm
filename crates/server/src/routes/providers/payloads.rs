use super::*;

pub(super) struct ProviderPayload {
    pub(super) name: String,
    pub(super) provider_type: String,
    pub(super) legal_name: Option<String>,
    pub(super) tax_id: Option<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) address_street: Option<String>,
    pub(super) address_city: Option<String>,
    pub(super) address_zip: Option<String>,
    pub(super) address_country: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) email: Option<String>,
    pub(super) contacts: Option<Vec<ProviderContactPayload>>,
    pub(super) website: Option<String>,
    pub(super) opening_hours: Option<String>,
    pub(super) fachbereich: Option<String>,
    pub(super) specializations: Option<Vec<String>>,
    pub(super) insurance_providers: Option<Vec<String>>,
    pub(super) parent_provider_id: Option<Uuid>,
    pub(super) organization_level: String,
    pub(super) taxonomy_node_ids: Option<Vec<Uuid>>,
    pub(super) primary_taxonomy_node_id: Option<Uuid>,
    pub(super) taxonomy_attributes: Option<Value>,
    pub(super) internal_rating: Option<f64>,
    pub(super) internal_rating_note: Option<String>,
    pub(super) kooperationsvertrag: Option<Value>,
    pub(super) notes: Option<String>,
}

pub(super) struct DoctorPayload {
    pub(super) name: String,
    pub(super) shared_identity_id: Option<Uuid>,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) display_name: Option<String>,
    pub(super) title: Option<String>,
    pub(super) role_code: Option<String>,
    pub(super) role_label: Option<String>,
    pub(super) subrole: Option<String>,
    pub(super) website: Option<String>,
    pub(super) schwerpunkt: Option<String>,
    pub(super) gender: String,
    pub(super) opening_hours: Option<String>,
    pub(super) fachbereich: Option<String>,
    pub(super) specializations: Option<Vec<String>>,
    pub(super) insurance_providers: Option<Vec<String>>,
    pub(super) languages: Vec<String>,
    pub(super) phone: Option<String>,
    pub(super) email: Option<String>,
    pub(super) contacts: Option<Vec<PersonContactPayload>>,
    pub(super) license_number: Option<String>,
    pub(super) licensing_country: Option<String>,
    pub(super) licensing_valid_until: Option<chrono::NaiveDate>,
    pub(super) address_supplement: Option<String>,
    pub(super) notes: Option<String>,
}

pub(super) struct ServicePayload {
    pub(super) service_name: String,
    pub(super) description: Option<String>,
    pub(super) price: rust_decimal::Decimal,
    pub(super) price_type: String,
    pub(super) price_from: Option<rust_decimal::Decimal>,
    pub(super) price_to: Option<rust_decimal::Decimal>,
    pub(super) price_note: Option<String>,
    pub(super) currency: String,
    pub(super) valid_from: chrono::NaiveDate,
    pub(super) valid_to: Option<chrono::NaiveDate>,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) taxonomy_attributes: Value,
}

#[derive(Clone)]
pub(super) struct PersonContactPayload {
    pub(super) contact_kind: String,
    pub(super) contact_type: String,
    pub(super) value: String,
    pub(super) is_primary: bool,
    pub(super) notes: Option<String>,
}

#[derive(Clone)]
pub(super) struct ProviderContactPayload {
    pub(super) contact_kind: String,
    pub(super) contact_type: String,
    pub(super) label: Option<String>,
    pub(super) department: Option<String>,
    pub(super) value: String,
    pub(super) is_primary: bool,
    pub(super) notes: Option<String>,
}

pub(super) struct ProviderStaffPayload {
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) display_name: String,
    pub(super) role: String,
    pub(super) department: Option<String>,
    pub(super) gender: String,
    pub(super) opening_hours: Option<String>,
    pub(super) status: String,
    pub(super) notes: Option<String>,
    pub(super) is_active: bool,
    pub(super) contacts: Option<Vec<PersonContactPayload>>,
}

pub(super) struct DoctorRelationshipPayload {
    pub(super) target_doctor_id: Uuid,
    pub(super) target_provider_id: Option<Uuid>,
    pub(super) relationship_type: String,
    pub(super) description: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) is_active: bool,
}

impl DoctorRelationshipPayload {
    pub(super) fn reciprocal(&self, target_doctor_id: Uuid) -> Self {
        Self {
            target_doctor_id,
            target_provider_id: None,
            relationship_type: self.relationship_type.clone(),
            description: self.description.clone(),
            notes: self.notes.clone(),
            is_active: self.is_active,
        }
    }
}

pub(super) struct ProviderStaffRolePayload {
    pub(super) code: Option<String>,
    pub(super) name_en: String,
    pub(super) name_de: Option<String>,
    pub(super) name_ru: Option<String>,
    pub(super) sort_order: i32,
    pub(super) is_active: bool,
}

pub(super) struct SpecializationPayload {
    pub(super) code: Option<String>,
    pub(super) name_en: String,
    pub(super) name_de: Option<String>,
    pub(super) name_ru: Option<String>,
    pub(super) name_es: Option<String>,
    pub(super) sort_order: i32,
    pub(super) is_active: bool,
    pub(super) anamnesis_template: Option<Option<String>>,
}

pub(super) struct SpecializationWorkTypeDescriptionPayload {
    pub(super) id: Option<Uuid>,
    pub(super) language_code: String,
    pub(super) body: String,
    pub(super) sort_order: i32,
    pub(super) is_active: bool,
}

pub(super) struct SpecializationWorkTypePayload {
    pub(super) code: Option<String>,
    pub(super) specialization_ids: Option<Vec<Uuid>>,
    pub(super) name_de: String,
    pub(super) name_ru: String,
    pub(super) name_en: Option<String>,
    pub(super) name_es: Option<String>,
    pub(super) min_price_eur: Decimal,
    pub(super) max_price_eur: Decimal,
    pub(super) duration_hours: i32,
    pub(super) sort_order: i32,
    pub(super) is_active: bool,
    pub(super) descriptions: Vec<SpecializationWorkTypeDescriptionPayload>,
}

pub(super) struct ProviderTemplatePayload {
    pub(super) label: String,
    pub(super) description: Option<String>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) art: String,
    pub(super) category: String,
    pub(super) default_auto_name: String,
    pub(super) default_status: String,
    pub(super) default_visibility: String,
    pub(super) is_medical: bool,
    pub(super) supported_languages: Vec<String>,
    pub(super) body_de: Option<String>,
    pub(super) body_en: Option<String>,
    pub(super) body_uk: Option<String>,
    pub(super) body_ru: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) is_active: bool,
    pub(super) auto_send_on_confirmed_appointment: bool,
}

pub(super) const DOCTOR_TITLE_PARSE_ORDER: [&str; 6] =
    ["Priv.-Doz.", "Dipl.-Med.", "Dr. med.", "Prof.", "Dr.", "PD"];

pub(super) const DOCTOR_TITLE_VALIDATION_MESSAGE: &str = "Arzttitel muss akademische Titel verwenden: Prof., Priv.-Doz., PD, Dr. med., Dr. oder Dipl.-Med. Herr/Frau bitte über Geschlecht pflegen.";

pub(super) fn normalize_provider_payload(
    body: UpsertProviderRequest,
) -> Result<ProviderPayload, &'static str> {
    let name = body.name.trim().to_string();
    if name.is_empty() || name.len() > 255 {
        return Err("Providername ist erforderlich (max. 255 Zeichen)");
    }

    let provider_type = body.provider_type.trim().to_string();
    if !is_valid_provider_type(&provider_type) {
        return Err("Providertyp muss medical oder non_medical sein");
    }
    let explicit_specializations = body.specializations.is_some();
    let mut specializations = normalize_string_list(body.specializations);
    let insurance_providers = normalize_insurance_provider_list(body.insurance_providers)?;
    let fachbereich = normalize_optional(body.fachbereich);
    if specializations.is_empty()
        && let Some(value) = fachbereich.clone()
    {
        specializations.push(value);
    }
    let fachbereich = fachbereich.or_else(|| specializations.first().cloned());
    if provider_type == "non_medical" && !specializations.is_empty() {
        return Err("Specializations are only allowed for medical providers");
    }
    if provider_type == "non_medical"
        && insurance_providers
            .as_ref()
            .is_some_and(|values| !values.is_empty())
    {
        return Err("Insurance providers are only allowed for medical providers");
    }

    let organization_level =
        normalize_optional(body.organization_level).unwrap_or_else(|| "organization".to_string());
    if !is_valid_organization_level(&organization_level) {
        return Err("Organization level is invalid");
    }

    let (taxonomy_node_ids, primary_taxonomy_node_id) = normalize_provider_taxonomy_input(
        body.taxonomy_node_id,
        body.taxonomy_node_ids,
        body.primary_taxonomy_node_id,
    );
    let taxonomy_attributes = normalize_taxonomy_attributes(body.taxonomy_attributes)?;
    let internal_rating = normalize_internal_rating(body.internal_rating)?;
    let internal_rating_note = normalize_optional(body.internal_rating_note);
    if internal_rating_note
        .as_ref()
        .is_some_and(|value| value.len() > 2000)
    {
        return Err("Internal rating note is too long");
    }

    let phone = normalize_optional(body.phone);
    let email = normalize_optional(body.email);
    if email
        .as_deref()
        .is_some_and(|value| !crate::email_address::is_valid_email(value))
    {
        return Err("Invalid email");
    }
    let opening_hours = normalize_optional(body.opening_hours);
    if opening_hours
        .as_ref()
        .is_some_and(|value| value.len() > 4000)
    {
        return Err("Opening hours are too long");
    }
    let contacts = match body.contacts {
        Some(raw) => Some(normalize_provider_contacts(raw)?),
        None => Some(legacy_provider_contacts_from_fields(
            phone.clone(),
            email.clone(),
        )),
    };

    Ok(ProviderPayload {
        name,
        provider_type,
        legal_name: normalize_optional(body.legal_name),
        tax_id: normalize_optional(body.tax_id),
        address_supplement: normalize_optional(body.address_supplement),
        address_street: normalize_optional(body.address_street),
        address_city: normalize_optional(body.address_city),
        address_zip: normalize_optional(body.address_zip),
        address_country: normalize_optional(body.address_country),
        phone,
        email,
        contacts,
        website: normalize_optional(body.website),
        opening_hours,
        fachbereich,
        specializations: if explicit_specializations || !specializations.is_empty() {
            Some(specializations)
        } else {
            None
        },
        insurance_providers,
        parent_provider_id: body.parent_provider_id,
        organization_level,
        taxonomy_node_ids,
        primary_taxonomy_node_id,
        taxonomy_attributes,
        internal_rating,
        internal_rating_note,
        kooperationsvertrag: normalize_json(body.kooperationsvertrag),
        notes: normalize_optional(body.notes),
    })
}

pub(super) fn normalize_doctor_payload(
    body: UpsertDoctorRequest,
) -> Result<DoctorPayload, &'static str> {
    let first_name = normalize_optional(body.first_name);
    let last_name = normalize_optional(body.last_name);
    let display_name = normalize_optional(body.display_name);
    let legacy_name = normalize_optional(body.name);
    let joined_name = [first_name.clone(), last_name.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let name = legacy_name
        .or(display_name.clone())
        .or({
            if joined_name.is_empty() {
                None
            } else {
                Some(joined_name)
            }
        })
        .ok_or("Doctor name is required (max 255)")?;
    if name.is_empty() || name.len() > 255 {
        return Err("Doctor name is required (max 255)");
    }

    let languages = normalize_string_list(body.languages);
    let licensing_valid_until = parse_date(body.licensing_valid_until, "licensing_valid_until")?;
    let title = normalize_doctor_title(body.title);
    let role_code = normalize_optional(body.role_code).map(|value| value.to_lowercase());
    if role_code
        .as_ref()
        .is_some_and(|value| !is_valid_doctor_role_code(value))
    {
        return Err("Doctor role is invalid");
    }
    let role_label = normalize_optional(body.role_label);
    if role_label.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Doctor role label is too long");
    }
    let subrole = normalize_optional(body.subrole);
    if subrole.as_ref().is_some_and(|value| value.len() > 255) {
        return Err("Doctor subrole is too long");
    }
    let website = normalize_optional(body.website);
    if website.as_ref().is_some_and(|value| value.len() > 500) {
        return Err("Doctor website is too long");
    }
    let schwerpunkt = normalize_optional(body.schwerpunkt);
    if schwerpunkt.as_ref().is_some_and(|value| value.len() > 255) {
        return Err("Doctor schwerpunkt is too long");
    }
    let gender = normalize_gender(body.gender)?;
    let opening_hours = normalize_optional(body.opening_hours);
    if opening_hours
        .as_ref()
        .is_some_and(|value| value.len() > 4000)
    {
        return Err("Opening hours are too long");
    }
    let explicit_specializations = body.specializations.is_some();
    let mut specializations = normalize_string_list(body.specializations);
    let insurance_providers = normalize_insurance_provider_list(body.insurance_providers)?;
    let fachbereich = normalize_optional(body.fachbereich);
    if specializations.is_empty()
        && let Some(value) = fachbereich.clone()
    {
        specializations.push(value);
    }
    let fachbereich = fachbereich.or_else(|| specializations.first().cloned());
    let phone = normalize_optional(body.phone);
    let email = normalize_optional(body.email);
    if email
        .as_deref()
        .is_some_and(|value| !crate::email_address::is_valid_email(value))
    {
        return Err("Invalid email");
    }
    let contacts = match body.contacts {
        Some(raw) => Some(normalize_person_contacts(raw)?),
        None => legacy_contacts_from_fields(phone.clone(), email.clone()),
    };
    let display_name = display_name.or_else(|| Some(name.clone()));

    Ok(DoctorPayload {
        name,
        shared_identity_id: body.shared_identity_id,
        first_name,
        last_name,
        display_name,
        title,
        role_code,
        role_label,
        subrole,
        website,
        schwerpunkt,
        gender,
        opening_hours,
        fachbereich,
        specializations: if explicit_specializations || !specializations.is_empty() {
            Some(specializations)
        } else {
            None
        },
        insurance_providers,
        languages,
        phone,
        email,
        contacts,
        license_number: normalize_optional(body.license_number),
        licensing_country: normalize_optional(body.licensing_country),
        licensing_valid_until,
        address_supplement: normalize_optional(body.address_supplement),
        notes: normalize_optional(body.notes),
    })
}

pub(super) fn service_payload_err(message: &'static str) -> axum::response::Response {
    let code = match message {
        "Service price_to must be greater than or equal to price_from" => {
            "provider_service_price_range_invalid"
        }
        "Service price_from is required for price range" => "provider_service_price_from_required",
        "Service name is required (max 255)" => "provider_service_name_required",
        "valid_to must be on or after valid_from" => "provider_service_validity_invalid",
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": code, "message": message })),
    )
        .into_response()
}

pub(super) fn normalize_service_payload(
    body: UpsertServiceRequest,
) -> Result<ServicePayload, &'static str> {
    let service_name = body.service_name.trim().to_string();
    if service_name.is_empty() || service_name.len() > 255 {
        return Err("Service name is required (max 255)");
    }

    let requested_price_type = normalize_optional(body.price_type);
    let price_type = requested_price_type.unwrap_or_else(|| {
        if body.price_from.is_some() || body.price_to.is_some() {
            "range".to_string()
        } else {
            "fixed".to_string()
        }
    });
    if !matches!(price_type.as_str(), "fixed" | "range" | "on_request") {
        return Err("Service price type is invalid");
    }

    let legacy_price = normalize_money(body.price)?;
    let requested_price_from = normalize_money(body.price_from)?;
    let requested_price_to = normalize_money(body.price_to)?;
    let (price, price_from, price_to) = match price_type.as_str() {
        "fixed" => {
            let price = legacy_price
                .or(requested_price_from)
                .or(requested_price_to)
                .unwrap_or(rust_decimal::Decimal::ZERO);
            (price, Some(price), Some(price))
        }
        "range" => {
            let price_from = requested_price_from
                .or(legacy_price)
                .ok_or("Service price_from is required for price range")?;
            let price_to = requested_price_to.unwrap_or(price_from);
            if price_to < price_from {
                return Err("Service price_to must be greater than or equal to price_from");
            }
            (price_from, Some(price_from), Some(price_to))
        }
        _ => (
            legacy_price.unwrap_or(rust_decimal::Decimal::ZERO),
            requested_price_from,
            requested_price_to,
        ),
    };

    let currency = normalize_optional(body.currency)
        .unwrap_or_else(|| "EUR".to_string())
        .to_uppercase();
    if currency.len() > 8 {
        return Err("Currency is too long");
    }

    let valid_from =
        parse_date(body.valid_from, "valid_from")?.unwrap_or_else(crate::app_time::today);
    let valid_to = parse_date(body.valid_to, "valid_to")?;

    if let Some(valid_to) = valid_to
        && valid_to < valid_from
    {
        return Err("valid_to must be on or after valid_from");
    }
    let taxonomy_attributes =
        normalize_taxonomy_attributes(body.taxonomy_attributes)?.unwrap_or_else(|| json!({}));

    Ok(ServicePayload {
        service_name,
        description: normalize_optional(body.description),
        price,
        price_type,
        price_from,
        price_to,
        price_note: normalize_optional(body.price_note),
        currency,
        valid_from,
        valid_to,
        taxonomy_node_id: body.taxonomy_node_id,
        taxonomy_attributes,
    })
}

pub(super) fn validate_new_doctor_title(title: Option<&str>) -> Result<(), &'static str> {
    validate_doctor_title_value(title)
}

pub(super) fn validate_updated_doctor_title(
    title: Option<&str>,
    current_title: Option<&str>,
) -> Result<(), &'static str> {
    if validate_doctor_title_value(title).is_ok() {
        return Ok(());
    }
    if let Some(title) = title
        && current_title.is_some_and(|current| current.trim() == title.trim())
    {
        return Ok(());
    }
    Err(DOCTOR_TITLE_VALIDATION_MESSAGE)
}

pub(super) fn validate_doctor_title_value(title: Option<&str>) -> Result<(), &'static str> {
    let Some(title) = title.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(());
    };

    let mut remaining = title;
    let mut seen: Vec<&'static str> = Vec::new();
    while !remaining.is_empty() {
        let Some(candidate) = DOCTOR_TITLE_PARSE_ORDER.iter().find(|candidate| {
            remaining
                .get(..candidate.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(candidate))
        }) else {
            return Err(DOCTOR_TITLE_VALIDATION_MESSAGE);
        };
        let candidate = *candidate;
        let remainder = remaining.get(candidate.len()..).unwrap_or_default();
        if !remainder.is_empty() && !remainder.chars().next().is_some_and(char::is_whitespace) {
            return Err(DOCTOR_TITLE_VALIDATION_MESSAGE);
        }
        if seen
            .iter()
            .any(|seen_title| seen_title.eq_ignore_ascii_case(candidate))
        {
            return Err(DOCTOR_TITLE_VALIDATION_MESSAGE);
        }
        seen.push(candidate);
        remaining = remainder.trim_start();
    }
    Ok(())
}

pub(super) fn normalize_provider_staff_payload(
    body: UpsertProviderStaffRequest,
) -> Result<ProviderStaffPayload, &'static str> {
    let first_name = normalize_optional(body.first_name);
    let last_name = normalize_optional(body.last_name);
    let display_name = normalize_optional(Some(body.display_name))
        .or_else(|| {
            let joined = [first_name.clone(), last_name.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            if joined.is_empty() {
                None
            } else {
                Some(joined)
            }
        })
        .ok_or("Staff display name is required")?;
    if display_name.len() > 255 {
        return Err("Staff display name is too long");
    }

    let role = normalize_optional(body.role).unwrap_or_else(|| "staff".to_string());
    if role.len() > 120 {
        return Err("Staff role is too long");
    }
    let gender = normalize_gender(body.gender)?;
    let opening_hours = normalize_optional(body.opening_hours);
    if opening_hours
        .as_ref()
        .is_some_and(|value| value.len() > 4000)
    {
        return Err("Opening hours are too long");
    }
    let status = normalize_optional(body.status).unwrap_or_else(|| "active".to_string());
    if !matches!(
        status.as_str(),
        "active" | "inactive" | "external" | "unknown"
    ) {
        return Err("Staff status is invalid");
    }
    let contacts = match body.contacts {
        Some(raw) => Some(normalize_person_contacts(raw)?),
        None => None,
    };

    Ok(ProviderStaffPayload {
        first_name,
        last_name,
        display_name,
        role,
        department: normalize_optional(body.department),
        gender,
        opening_hours,
        status: status.clone(),
        notes: normalize_optional(body.notes),
        is_active: status == "active",
        contacts,
    })
}

pub(super) fn normalize_provider_staff_role_payload(
    body: UpsertProviderStaffRoleRequest,
    allow_code: bool,
) -> Result<ProviderStaffRolePayload, &'static str> {
    let name_en =
        normalize_optional(Some(body.name_en)).ok_or("Provider staff role name is required")?;
    if name_en.len() > 120 {
        return Err("Provider staff role name is too long");
    }

    let name_de = normalize_optional(body.name_de);
    if name_de.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Provider staff role German name is too long");
    }
    let name_ru = normalize_optional(body.name_ru);
    if name_ru.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Provider staff role Russian name is too long");
    }

    let code = if allow_code {
        normalize_optional(body.code).map(|value| staff_role_code(&value))
    } else {
        None
    };
    if code.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Provider staff role code is too long");
    }

    Ok(ProviderStaffRolePayload {
        code,
        name_en,
        name_de,
        name_ru,
        sort_order: body.sort_order.unwrap_or(1000),
        is_active: body.is_active.unwrap_or(true),
    })
}

pub(super) const SPECIALIZATION_ANAMNESIS_TEMPLATE_MAX_CHARS: usize = 4000;

pub(super) fn normalize_specialization_payload(
    body: UpsertSpecializationRequest,
    allow_code: bool,
) -> Result<SpecializationPayload, &'static str> {
    let name_en =
        normalize_optional(Some(body.name_en)).ok_or("Specialization name is required")?;
    if name_en.len() > 120 {
        return Err("Specialization name is too long");
    }

    let name_de = normalize_optional(body.name_de);
    if name_de.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Specialization German name is too long");
    }
    let name_ru = normalize_optional(body.name_ru);
    if name_ru.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Specialization alternate name is too long");
    }
    let name_es = normalize_optional(body.name_es);
    if name_es.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Specialization Spanish name is too long");
    }

    let code = if allow_code {
        normalize_optional(body.code).map(|value| specialization_code(&value))
    } else {
        None
    };
    if code.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Specialization code is too long");
    }

    let anamnesis_template = body.anamnesis_template.map(|value| {
        value
            .map(|text| text.replace("\r\n", "\n").replace('\r', "\n"))
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
    });
    if anamnesis_template
        .as_ref()
        .and_then(Option::as_ref)
        .is_some_and(|value| value.chars().count() > SPECIALIZATION_ANAMNESIS_TEMPLATE_MAX_CHARS)
    {
        return Err("Specialization anamnesis template is too long");
    }

    Ok(SpecializationPayload {
        code,
        name_en,
        name_de,
        name_ru,
        name_es,
        sort_order: body.sort_order.unwrap_or(1000),
        is_active: body.is_active.unwrap_or(true),
        anamnesis_template,
    })
}

pub(super) fn normalize_specialization_work_type_payload(
    body: UpsertSpecializationWorkTypeRequest,
) -> Result<SpecializationWorkTypePayload, &'static str> {
    let name_de =
        normalize_optional(Some(body.name_de)).ok_or("Work type German name is required")?;
    let name_ru =
        normalize_optional(Some(body.name_ru)).ok_or("Work type Russian name is required")?;
    let name_en = normalize_optional(body.name_en);
    let name_es = normalize_optional(body.name_es);
    if name_de.chars().count() > 200
        || name_ru.chars().count() > 200
        || name_en
            .as_ref()
            .is_some_and(|value| value.chars().count() > 200)
        || name_es
            .as_ref()
            .is_some_and(|value| value.chars().count() > 200)
    {
        return Err("Work type name is too long");
    }

    let code = normalize_optional(body.code).map(|value| specialization_code(&value));
    if code.as_ref().is_some_and(|value| value.len() > 120) {
        return Err("Work type code is too long");
    }

    let specialization_ids = match body.specialization_ids {
        Some(ids) => {
            if ids.is_empty() {
                return Err("Work type must belong to at least one specialization");
            }
            if ids.len() > 100 {
                return Err("Work type cannot belong to more than 100 specializations");
            }
            let mut seen = HashSet::new();
            Some(
                ids.into_iter()
                    .filter(|specialization_id| seen.insert(*specialization_id))
                    .collect(),
            )
        }
        None => None,
    };

    let min_price_eur = body.min_price_eur.round_cents();
    let max_price_eur = body.max_price_eur.round_cents();
    let largest_supported_price = Decimal::new(999_999_999_999, 2);
    if min_price_eur < Decimal::ZERO || max_price_eur < Decimal::ZERO {
        return Err("Work type prices must be non-negative");
    }
    if max_price_eur < min_price_eur {
        return Err("Work type maximum price must be greater than or equal to minimum price");
    }
    if min_price_eur > largest_supported_price || max_price_eur > largest_supported_price {
        return Err("Work type price is too large");
    }
    let duration_hours = body.duration_hours.unwrap_or(1);
    if !(1..=100).contains(&duration_hours) {
        return Err("Work type duration must be between 1 and 100 hours");
    }

    if body.descriptions.len() > 100 {
        return Err("Work type cannot contain more than 100 descriptions");
    }
    let mut description_ids = HashSet::new();
    let mut descriptions = Vec::with_capacity(body.descriptions.len());
    for (index, description) in body.descriptions.into_iter().enumerate() {
        if let Some(description_id) = description.id
            && !description_ids.insert(description_id)
        {
            return Err("Work type description IDs must be unique");
        }

        let language_code = normalize_work_type_language_code(&description.language_code)?;
        let body = description.body.trim().to_string();
        if body.is_empty() {
            return Err("Work type description body is required");
        }
        if body.chars().count() > 20_000 {
            return Err("Work type description is too long");
        }
        descriptions.push(SpecializationWorkTypeDescriptionPayload {
            id: description.id,
            language_code,
            body,
            sort_order: description
                .sort_order
                .unwrap_or_else(|| i32::try_from(index).unwrap_or(i32::MAX).saturating_mul(10)),
            is_active: description.is_active.unwrap_or(true),
        });
    }

    Ok(SpecializationWorkTypePayload {
        code,
        specialization_ids,
        name_de,
        name_ru,
        name_en,
        name_es,
        min_price_eur,
        max_price_eur,
        duration_hours,
        sort_order: body.sort_order.unwrap_or(1000),
        is_active: body.is_active.unwrap_or(true),
        descriptions,
    })
}

pub(super) fn normalize_work_type_language_code(value: &str) -> Result<String, &'static str> {
    let normalized = value.trim().to_lowercase().replace('_', "-");
    if normalized.is_empty() || normalized.len() > 16 {
        return Err("Work type description language code is invalid");
    }
    let mut segments = normalized.split('-');
    let Some(primary) = segments.next() else {
        return Err("Work type description language code is invalid");
    };
    if !(2..=3).contains(&primary.len())
        || !primary
            .chars()
            .all(|character| character.is_ascii_lowercase())
    {
        return Err("Work type description language code is invalid");
    }
    if segments.any(|segment| {
        !(2..=8).contains(&segment.len())
            || !segment
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
    }) {
        return Err("Work type description language code is invalid");
    }
    Ok(normalized)
}

pub(super) fn normalize_person_contacts(
    raw_contacts: Vec<UpsertPersonContactRequest>,
) -> Result<Vec<PersonContactPayload>, &'static str> {
    let mut contacts = Vec::new();
    for raw in raw_contacts {
        let contact_kind = raw.contact_kind.trim().to_lowercase();
        if !matches!(contact_kind.as_str(), "phone" | "email") {
            return Err("Contact kind must be phone or email");
        }
        let contact_type = normalize_optional(raw.contact_type)
            .unwrap_or_else(|| "work".to_string())
            .to_lowercase();
        if !matches!(contact_type.as_str(), "work" | "private" | "other") {
            return Err("Contact type must be work, private or other");
        }
        let value = raw.value.trim().to_string();
        if value.is_empty() || value.len() > 255 {
            return Err("Contact value is required (max 255)");
        }
        if contact_kind == "email" && !crate::email_address::is_valid_email(&value) {
            return Err("Invalid email");
        }
        contacts.push(PersonContactPayload {
            contact_kind,
            contact_type,
            value,
            is_primary: raw.is_primary.unwrap_or(false),
            notes: normalize_optional(raw.notes),
        });
    }
    ensure_primary_contacts(&mut contacts);
    Ok(contacts)
}

pub(super) fn normalize_provider_contacts(
    raw_contacts: Vec<UpsertProviderContactRequest>,
) -> Result<Vec<ProviderContactPayload>, &'static str> {
    let mut contacts = Vec::new();
    for raw in raw_contacts {
        let contact_kind = raw.contact_kind.trim().to_lowercase();
        if !matches!(contact_kind.as_str(), "phone" | "email") {
            return Err("Contact kind must be phone or email");
        }
        let contact_type = normalize_optional(raw.contact_type)
            .unwrap_or_else(|| "work".to_string())
            .to_lowercase();
        if !matches!(contact_type.as_str(), "work" | "department" | "other") {
            return Err("Provider contact type must be work, department or other");
        }
        let value = raw.value.trim().to_string();
        if value.is_empty() || value.len() > 255 {
            return Err("Contact value is required (max 255)");
        }
        if contact_kind == "email" && !crate::email_address::is_valid_email(&value) {
            return Err("Invalid email");
        }
        let label = normalize_optional(raw.label);
        if label.as_ref().is_some_and(|value| value.len() > 120) {
            return Err("Contact label is too long");
        }
        let department = normalize_optional(raw.department);
        if department.as_ref().is_some_and(|value| value.len() > 120) {
            return Err("Contact department is too long");
        }
        contacts.push(ProviderContactPayload {
            contact_kind,
            contact_type,
            label,
            department,
            value,
            is_primary: raw.is_primary.unwrap_or(false),
            notes: normalize_optional(raw.notes),
        });
    }
    ensure_primary_provider_contacts(&mut contacts);
    Ok(contacts)
}

pub(super) fn normalize_gender(value: Option<String>) -> Result<String, &'static str> {
    let value = normalize_optional(value)
        .unwrap_or_else(|| "unknown".to_string())
        .to_lowercase();
    if matches!(value.as_str(), "male" | "female" | "unknown") {
        Ok(value)
    } else {
        Err("Gender must be male, female or unknown")
    }
}

pub(super) fn is_valid_doctor_role_code(value: &str) -> bool {
    matches!(
        value,
        "clinical_director" | "chefarzt" | "oberarzt" | "facharzt" | "assistenzarzt" | "other"
    )
}

pub(super) fn normalize_doctor_relationship_payload(
    body: UpsertDoctorRelationshipRequest,
) -> Result<DoctorRelationshipPayload, &'static str> {
    let relationship_type = normalize_optional(body.relationship_type)
        .unwrap_or_else(|| "professional".to_string())
        .to_lowercase();
    if !matches!(
        relationship_type.as_str(),
        "professional" | "referral" | "knows" | "approach_via" | "other"
    ) {
        return Err("Doctor relationship type is invalid");
    }
    let description = normalize_optional(body.description);
    if description.as_ref().is_some_and(|value| value.len() > 1000) {
        return Err("Doctor relationship description is too long");
    }
    let notes = normalize_optional(body.notes);
    if notes.as_ref().is_some_and(|value| value.len() > 2000) {
        return Err("Doctor relationship notes are too long");
    }
    Ok(DoctorRelationshipPayload {
        target_doctor_id: body.target_doctor_id,
        target_provider_id: body.target_provider_id,
        relationship_type,
        description,
        notes,
        is_active: body.is_active.unwrap_or(true),
    })
}

pub(super) async fn sync_doctor_relationship_row(
    tx: &mut Transaction<'_, Postgres>,
    source_doctor_id: Uuid,
    relationship: &DoctorRelationshipPayload,
) -> Result<Uuid, sqlx::Error> {
    if let Some(row) = sqlx::query(
        r#"WITH existing AS (
               SELECT id
               FROM provider_doctor_relationships
               WHERE source_doctor_id = $1
                 AND target_doctor_id = $2
                 AND relationship_type = $3
               ORDER BY is_active DESC, updated_at DESC
               LIMIT 1
               FOR UPDATE
           )
           UPDATE provider_doctor_relationships relationships
           SET description = $4,
               notes = $5,
               is_active = $6,
               updated_at = now()
           FROM existing
           WHERE relationships.id = existing.id
           RETURNING relationships.id"#,
    )
    .bind(source_doctor_id)
    .bind(relationship.target_doctor_id)
    .bind(&relationship.relationship_type)
    .bind(&relationship.description)
    .bind(&relationship.notes)
    .bind(relationship.is_active)
    .fetch_optional(&mut **tx)
    .await?
    {
        return row.try_get("id");
    }

    sqlx::query(
        r#"INSERT INTO provider_doctor_relationships (
                source_doctor_id, target_doctor_id, relationship_type,
                description, notes, is_active
           ) VALUES ($1, $2, $3, $4, $5, $6)
           ON CONFLICT (source_doctor_id, target_doctor_id, relationship_type)
               WHERE is_active
           DO UPDATE SET
               description = EXCLUDED.description,
               notes = EXCLUDED.notes,
               is_active = EXCLUDED.is_active,
               updated_at = now()
           RETURNING id"#,
    )
    .bind(source_doctor_id)
    .bind(relationship.target_doctor_id)
    .bind(&relationship.relationship_type)
    .bind(&relationship.description)
    .bind(&relationship.notes)
    .bind(relationship.is_active)
    .fetch_one(&mut **tx)
    .await?
    .try_get("id")
}

pub(super) fn legacy_contacts_from_fields(
    phone: Option<String>,
    email: Option<String>,
) -> Option<Vec<PersonContactPayload>> {
    let mut contacts = Vec::new();
    if let Some(value) = phone {
        contacts.push(PersonContactPayload {
            contact_kind: "phone".to_string(),
            contact_type: "work".to_string(),
            value,
            is_primary: true,
            notes: None,
        });
    }
    if let Some(value) = email {
        contacts.push(PersonContactPayload {
            contact_kind: "email".to_string(),
            contact_type: "work".to_string(),
            value,
            is_primary: true,
            notes: None,
        });
    }
    if contacts.is_empty() {
        None
    } else {
        Some(contacts)
    }
}

pub(super) fn legacy_provider_contacts_from_fields(
    phone: Option<String>,
    email: Option<String>,
) -> Vec<ProviderContactPayload> {
    let mut contacts = Vec::new();
    if let Some(value) = phone {
        contacts.push(ProviderContactPayload {
            contact_kind: "phone".to_string(),
            contact_type: "work".to_string(),
            label: None,
            department: None,
            value,
            is_primary: true,
            notes: None,
        });
    }
    if let Some(value) = email {
        contacts.push(ProviderContactPayload {
            contact_kind: "email".to_string(),
            contact_type: "work".to_string(),
            label: None,
            department: None,
            value,
            is_primary: true,
            notes: None,
        });
    }
    contacts
}

pub(super) fn ensure_primary_contacts(contacts: &mut [PersonContactPayload]) {
    for kind in ["phone", "email"] {
        let mut saw_primary = false;
        let mut saw_kind = false;
        for contact in contacts
            .iter_mut()
            .filter(|contact| contact.contact_kind == kind)
        {
            saw_kind = true;
            if contact.is_primary && !saw_primary {
                saw_primary = true;
            } else {
                contact.is_primary = false;
            }
        }
        if !saw_primary
            && saw_kind
            && let Some(contact) = contacts
                .iter_mut()
                .find(|contact| contact.contact_kind == kind)
        {
            contact.is_primary = true;
        }
    }
}

pub(super) fn ensure_primary_provider_contacts(contacts: &mut [ProviderContactPayload]) {
    for kind in ["phone", "email"] {
        let mut saw_primary = false;
        let mut saw_kind = false;
        for contact in contacts
            .iter_mut()
            .filter(|contact| contact.contact_kind == kind)
        {
            saw_kind = true;
            if contact.is_primary && !saw_primary {
                saw_primary = true;
            } else {
                contact.is_primary = false;
            }
        }
        if !saw_primary
            && saw_kind
            && let Some(contact) = contacts
                .iter_mut()
                .find(|contact| contact.contact_kind == kind)
        {
            contact.is_primary = true;
        }
    }
}

pub(super) fn normalize_provider_template_payload(
    body: UpsertProviderTemplateRequest,
) -> Result<ProviderTemplatePayload, &'static str> {
    let label = body.label.trim().to_string();
    if label.is_empty() || label.len() > 255 {
        return Err("Template label is required (max 255)");
    }

    let art =
        normalize_optional(body.art).unwrap_or_else(|| "provider_template_instruction".to_string());
    let category =
        normalize_optional(body.category).unwrap_or_else(|| "provider_template".to_string());
    let default_auto_name =
        normalize_optional(body.default_auto_name).unwrap_or_else(|| label.clone());
    if default_auto_name.len() > 255 {
        return Err("Default document name is too long");
    }

    let default_status =
        normalize_optional(body.default_status).unwrap_or_else(|| "draft".to_string());
    if !matches!(default_status.as_str(), "draft" | "active" | "archived") {
        return Err("Template default status must be draft, active or archived");
    }

    let default_visibility = normalize_optional(body.default_visibility)
        .unwrap_or_else(|| "patient_visible".to_string());
    if !matches!(
        default_visibility.as_str(),
        "internal" | "released_internal" | "released_external" | "patient_visible"
    ) {
        return Err("Template default visibility is invalid");
    }

    let supported_languages = normalize_provider_template_languages(body.supported_languages)?;

    let body_de = normalize_optional(body.body_de);
    let body_en = None;
    let body_uk = None;
    let body_ru = None;
    if body_de.is_none() {
        return Err("German provider document templates must have a German body");
    }

    Ok(ProviderTemplatePayload {
        label,
        description: normalize_optional(body.description),
        doctor_id: body.doctor_id,
        art,
        category,
        default_auto_name,
        default_status,
        default_visibility,
        is_medical: body.is_medical.unwrap_or(true),
        supported_languages,
        body_de,
        body_en,
        body_uk,
        body_ru,
        notes: normalize_optional(body.notes),
        is_active: body.is_active.unwrap_or(true),
        auto_send_on_confirmed_appointment: body
            .auto_send_on_confirmed_appointment
            .unwrap_or(false),
    })
}

pub(super) fn normalize_optional(value: Option<String>) -> Option<String> {
    value.and_then(|raw| {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

pub(super) fn normalize_doctor_title(value: Option<String>) -> Option<String> {
    normalize_optional(value).map(|raw| {
        raw.replace(',', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    })
}

pub(super) fn normalize_json(value: Option<Value>) -> Option<Value> {
    value.filter(|raw| !raw.is_null())
}

pub(super) fn normalize_taxonomy_attributes(
    value: Option<Value>,
) -> Result<Option<Value>, &'static str> {
    let Some(value) = normalize_json(value) else {
        return Ok(None);
    };
    if !value.is_object() {
        return Err("taxonomy_attributes must be an object");
    }
    Ok(Some(value))
}

pub(super) fn normalize_internal_rating(value: Option<f64>) -> Result<Option<f64>, &'static str> {
    match value {
        Some(raw) if raw.is_finite() && (0.0..=5.0).contains(&raw) => Ok(Some(raw)),
        Some(_) => Err("internal_rating must be between 0 and 5"),
        None => Ok(None),
    }
}

pub(super) fn internal_rating_json(value: Option<f64>) -> serde_json::Value {
    match value {
        Some(raw) if raw.fract() == 0.0 => json!(raw as i64),
        Some(raw) => json!(raw),
        None => Value::Null,
    }
}

pub(super) fn normalize_provider_taxonomy_input(
    taxonomy_node_id: Option<Uuid>,
    taxonomy_node_ids: Option<Vec<Uuid>>,
    primary_taxonomy_node_id: Option<Uuid>,
) -> (Option<Vec<Uuid>>, Option<Uuid>) {
    let explicit = taxonomy_node_id.is_some()
        || taxonomy_node_ids.is_some()
        || primary_taxonomy_node_id.is_some();
    if !explicit {
        return (None, None);
    }

    let primary = primary_taxonomy_node_id.or(taxonomy_node_id);
    let mut values = taxonomy_node_ids.unwrap_or_default();
    if let Some(value) = primary
        && !values.contains(&value)
    {
        values.insert(0, value);
    }

    let mut normalized = Vec::with_capacity(values.len());
    for value in values {
        if !normalized.contains(&value) {
            normalized.push(value);
        }
    }

    let primary = primary.or_else(|| normalized.first().copied());
    (Some(normalized), primary)
}

pub(super) fn normalize_money(
    value: Option<f64>,
) -> Result<Option<rust_decimal::Decimal>, &'static str> {
    match value {
        Some(raw) if raw.is_finite() && raw >= 0.0 => rust_decimal::Decimal::try_from(raw)
            .map(Some)
            .map_err(|_| "Service price must be a valid non-negative number"),
        Some(_) => Err("Service price must be a valid non-negative number"),
        None => Ok(None),
    }
}

pub(super) fn parse_date(
    value: Option<String>,
    field_name: &'static str,
) -> Result<Option<chrono::NaiveDate>, &'static str> {
    match normalize_optional(value) {
        Some(raw) => chrono::NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| match field_name {
                "valid_from" => "valid_from must be in YYYY-MM-DD format",
                "valid_to" => "valid_to must be in YYYY-MM-DD format",
                _ => "Date must be in YYYY-MM-DD format",
            }),
        None => Ok(None),
    }
}

pub(super) fn normalize_string_list(value: Option<Vec<String>>) -> Vec<String> {
    value
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
        .collect()
}

pub(super) fn normalize_insurance_provider_list(
    value: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, &'static str> {
    let Some(raw_items) = value else {
        return Ok(None);
    };
    let mut normalized = Vec::new();
    for item in raw_items {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.len() > 255 {
            return Err("Insurance provider name is too long");
        }
        let key = trimmed.to_lowercase();
        if normalized
            .iter()
            .any(|existing: &String| existing.to_lowercase() == key)
        {
            continue;
        }
        normalized.push(trimmed.to_string());
        if normalized.len() > 50 {
            return Err("Too many insurance providers");
        }
    }
    Ok(Some(normalized))
}

pub(super) fn normalize_csv_list(value: Option<String>) -> Vec<String> {
    let mut items = Vec::new();
    for item in value.unwrap_or_default().split(',') {
        let trimmed = item.trim();
        if trimmed.is_empty() || items.iter().any(|existing| existing == trimmed) {
            continue;
        }
        items.push(trimmed.to_string());
    }
    items
}

pub(super) fn normalize_provider_template_languages(
    value: Option<Vec<String>>,
) -> Result<Vec<String>, &'static str> {
    let mut normalized = Vec::new();
    for item in value.unwrap_or_default() {
        let Some(language) = normalize_provider_template_language(&item) else {
            return Err("Provider document templates currently support German only");
        };
        if language != "de" {
            return Err("Provider document templates currently support German only");
        }
        if !normalized.iter().any(|existing| existing == language) {
            normalized.push(language.to_string());
        }
    }
    if normalized.is_empty() {
        normalized.push("de".to_string());
    }
    Ok(normalized)
}

pub(super) fn normalize_provider_template_language(value: &str) -> Option<&'static str> {
    match value.trim().to_lowercase().as_str() {
        "de" | "de-de" | "de_at" | "de-at" | "de_ch" | "de-ch" => Some("de"),
        "en" | "en-gb" | "en-us" | "english" => Some("en"),
        "uk" | "uk-ua" | "ua" | "ukrainian" => Some("uk"),
        "ru" | "ru-ru" | "russian" => Some("ru"),
        _ => None,
    }
}

pub(super) fn is_valid_provider_type(value: &str) -> bool {
    matches!(value, "medical" | "non_medical")
}

pub(super) fn is_valid_organization_level(value: &str) -> bool {
    matches!(value, "organization" | "clinic" | "department" | "unit")
}
