use super::*;

pub(super) async fn update_lead(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<UpdateLeadRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsEdit) {
        return e;
    }
    if !lead_medical_visible(&auth) && !lead_update_medical_fields(&body).is_empty() {
        return err(
            StatusCode::FORBIDDEN,
            "Medical lead fields require medical access",
        );
    }

    let compliance_status = body.compliance_status.as_deref().map(str::to_lowercase);
    if let Some(ref value) = compliance_status
        && !is_valid_compliance_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid compliance_status",
        );
    }
    if let Some(value) = body.has_medical_records.as_deref()
        && !matches!(value, "yes" | "no" | "none")
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid has_medical_records",
        );
    }

    let legal_sex = body.legal_sex.as_deref().map(str::to_lowercase);
    if let Some(ref value) = legal_sex
        && !is_valid_legal_sex(value)
    {
        return field_err("legal_sex", "Invalid legal_sex");
    }

    let date_of_birth = match body.date_of_birth.as_deref() {
        Some(value) if !value.trim().is_empty() => {
            match NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d") {
                Ok(value) => match plausible_birth_date(value, crate::app_time::today()) {
                    Ok(value) => Some(value),
                    Err(message) => return field_err("date_of_birth", message),
                },
                Err(_) => {
                    return field_err("date_of_birth", "Invalid date_of_birth (YYYY-MM-DD)");
                }
            }
        }
        _ => None,
    };

    let trusted_contact_birth_date_supplied = body.trusted_contact_birth_date.is_some();
    let trusted_contact_birth_date = match body.trusted_contact_birth_date.as_deref() {
        Some(value) if !value.trim().is_empty() => {
            match NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d") {
                Ok(value) => Some(value),
                Err(_) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid trusted_contact_birth_date (YYYY-MM-DD)",
                    );
                }
            }
        }
        _ => None,
    };
    let trusted_contacts = match body.trusted_contacts.as_deref() {
        Some(contacts) => match normalize_trusted_contacts(contacts) {
            Ok(value) => Some(value),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
        None => None,
    };
    let contact_details = match (body.trusted_contacts.as_deref(), trusted_contacts.as_ref()) {
        (Some(sent), Some(normalized)) => {
            contact_details_edits(sent, normalized, body.trusted_contacts_base.as_deref())
        }
        _ => Vec::new(),
    };

    let insurance_type_supplied = body.insurance_type.is_some();
    let insurance_type = body
        .insurance_type
        .as_ref()
        .and_then(|value| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    if let Some(ref value) = insurance_type
        && !matches!(
            value.as_str(),
            "private" | "public" | "self_pay" | "foreign"
        )
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid insurance_type");
    }
    let insurance_covers_germany_supplied = body.insurance_covers_germany.is_some();
    let insurance_covers_germany = body
        .insurance_covers_germany
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    if let Some(ref value) = insurance_covers_germany
        && !matches!(value.as_str(), "yes" | "no" | "not_sure")
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid insurance_covers_germany",
        );
    }

    let primary_language = match body.primary_language.as_deref() {
        Some(value) if value.trim().is_empty() => Some(String::new()),
        Some(value) => match normalized_language_code(value) {
            Some(value) => Some(value.to_string()),
            None => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid primary_language");
            }
        },
        None => None,
    };

    let first_name = match body.first_name.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return field_err("first_name", "first_name cannot be empty");
        }
        Some(value) => Some(crate::services::person_fields::one_line(value)),
        None => None,
    };
    let last_name = match body.last_name.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return field_err("last_name", "last_name cannot be empty");
        }
        Some(value) => Some(crate::services::person_fields::one_line(value)),
        None => None,
    };
    if let Some(ref value) = body.requested_specialties
        && !value.is_array()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "requested_specialties must be a JSON array",
        );
    }
    if let Some(ref value) = body.wizard_state
        && !value.is_object()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "wizard_state must be a JSON object",
        );
    }
    if let Some(threshold) = body
        .wizard_state
        .as_ref()
        .and_then(|state| state.get("cost_threshold"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        && crate::money::parse_non_negative_amount(threshold).is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "cost_threshold must be a non-negative amount",
        );
    }
    let citizenships = match body
        .citizenships
        .as_deref()
        .map(crate::services::citizenships::normalize_citizenships)
        .transpose()
    {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let referrer_patient_id_supplied = body.referrer_patient_id.is_some();
    let referrer_patient_id = match body.referrer_patient_id.as_deref() {
        Some(value) if value.trim().is_empty() => None,
        Some(value) => match Uuid::parse_str(value.trim()) {
            Ok(id) => Some(id),
            Err(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid referrer_patient_id",
                );
            }
        },
        None => None,
    };
    if let Some(referrer_id) = referrer_patient_id {
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM patients WHERE id = $1)")
            .bind(referrer_id)
            .fetch_one(&state.db)
            .await
        {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Referrer patient not found",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, referrer_patient_id = %referrer_id, "validate lead referrer patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    if body.email.is_none()
        && body.phone.is_none()
        && body.country.is_none()
        && body.primary_language.is_none()
        && body.date_of_birth.is_none()
        && body.legal_sex.is_none()
        && body.compliance_status.is_none()
        && body.consent_healthcare.is_none()
        && body.consent_privacy_practices.is_none()
        && body.notes.is_none()
        && body.first_name.is_none()
        && body.middle_name.is_none()
        && body.last_name.is_none()
        && body.suffix.is_none()
        && body.address_supplement.is_none()
        && body.street_address.is_none()
        && body.city.is_none()
        && body.state.is_none()
        && body.zip_code.is_none()
        && body.whatsapp_number.is_none()
        && body.needs_interpreter.is_none()
        && body.primary_concern_text.is_none()
        && body.additional_concerns.is_none()
        && body.selected_program.is_none()
        && body.services.is_none()
        && body.has_medical_records.is_none()
        && body.has_insurance.is_none()
        && body.insurance_covers_germany.is_none()
        && body.insurance_provider.is_none()
        && body.insurance_number.is_none()
        && body.insurance_type.is_none()
        && body.trusted_contact_name.is_none()
        && body.trusted_contact_phone.is_none()
        && body.trusted_contact_email.is_none()
        && body.trusted_contact_relation.is_none()
        && body.trusted_contact_birth_date.is_none()
        && body.trusted_contact_address.is_none()
        && body.trusted_contacts.is_none()
        && body.requested_specialties.is_none()
        && body.wizard_state.is_none()
        && body.referrer_patient_id.is_none()
        && body.citizenships.is_none()
        && body.services_internal_note.is_none()
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "No lead changes supplied");
    }
    let services_internal_note = body.services_internal_note.as_deref().map(str::trim);
    if services_internal_note
        .is_some_and(|note| note.chars().count() > SERVICES_INTERNAL_NOTE_MAX_CHARS)
    {
        return field_err("services_internal_note", "Comment is too long");
    }

    let current_identity = match sqlx::query(
        r#"SELECT first_name, last_name, middle_name, city, date_of_birth, email, phone,
                  trusted_contacts, repeat_patient_id, prospect_patient_id,
                  converted_patient_id, qualification_status, compliance_status,
                  portal_user_id, consent_healthcare
             FROM leads WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => {
            tracing::error!(%error, %lead_id, "load lead contact identity");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate contact identity",
            );
        }
    };
    if current_identity
        .try_get::<String, _>("qualification_status")
        .is_ok_and(|status| status == "deleted")
    {
        return err(
            StatusCode::CONFLICT,
            "A deleted lead is anonymised and cannot be edited",
        );
    }
    if let Some(patient_id) = current_identity
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .ok()
        .flatten()
    {
        return lead_converted_response(patient_id);
    }
    let current_consent_healthcare = current_identity
        .try_get::<bool, _>("consent_healthcare")
        .unwrap_or(false);
    let consent_healthcare_changed = body
        .consent_healthcare
        .is_some_and(|value| value != current_consent_healthcare);
    if consent_healthcare_changed && !lead_medical_visible(&auth) {
        return err(
            StatusCode::FORBIDDEN,
            "Medical lead fields require medical access",
        );
    }
    let current_compliance_status = current_identity
        .try_get::<String, _>("compliance_status")
        .unwrap_or_default();
    let compliance_status =
        match manual_compliance_update(&current_compliance_status, compliance_status.as_deref()) {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
    let stored_text = |column: &str| {
        current_identity
            .try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
    };
    let (stored_first, stored_last, stored_middle) = (
        stored_text("first_name"),
        stored_text("last_name"),
        stored_text("middle_name"),
    );
    if let Some(field) = new_name_too_long(&[
        (
            "first_name",
            first_name.as_deref().unwrap_or_default(),
            first_name.as_ref().and(stored_first.as_deref()),
        ),
        (
            "last_name",
            last_name.as_deref().unwrap_or_default(),
            last_name.as_ref().and(stored_last.as_deref()),
        ),
        (
            "middle_name",
            body.middle_name.as_deref().unwrap_or_default(),
            body.middle_name.as_ref().and(stored_middle.as_deref()),
        ),
    ]) {
        return field_err(field, "Name is too long");
    }
    if new_city_too_long(body.city.as_deref(), stored_text("city").as_deref()) {
        return field_err("city", "City is too long");
    }
    let effective_first_name = first_name
        .clone()
        .unwrap_or_else(|| current_identity.get::<String, _>("first_name"));
    let effective_last_name = last_name
        .clone()
        .unwrap_or_else(|| current_identity.get::<String, _>("last_name"));
    let current_email = current_identity.get::<Option<String>, _>("email");
    let current_phone = current_identity.get::<Option<String>, _>("phone");
    let blank_is_none = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let email_sent = blank_is_none(body.email.as_deref());
    let phone_sent = blank_is_none(body.phone.as_deref());
    let changed_email = email_sent.clone().filter(|email| {
        normalized_identity_email(Some(email))
            != normalized_identity_email(current_email.as_deref())
    });
    let changed_phone = phone_sent.clone().filter(|phone| {
        normalized_identity_phone(Some(phone))
            != normalized_identity_phone(current_phone.as_deref())
    });
    let typed_change = |value: Option<&'_ str>, current: Option<&'_ str>| -> bool {
        value
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && Some(value) != current.map(str::trim))
    };
    if typed_change(body.email.as_deref(), current_email.as_deref())
        && let Some(email) = body.email.as_deref().map(str::trim)
    {
        if !crate::email_address::has_valid_format(email) {
            return field_err("email", "Invalid email");
        }
        if let Some(domain) =
            crate::email_address::no_mail_domain_of_change(current_email.as_deref(), email)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": crate::email_address::EMAIL_DOMAIN_NO_MAIL,
                    "code": crate::email_address::EMAIL_DOMAIN_NO_MAIL,
                    "message": "The domain of this e-mail address accepts no mail",
                    "field": "email",
                    "domain": domain,
                })),
            )
                .into_response();
        }
    }
    if typed_change(body.phone.as_deref(), current_phone.as_deref())
        && body
            .phone
            .as_deref()
            .is_some_and(|phone| !crate::services::person_fields::is_valid_phone(phone))
    {
        return field_err("phone", "Invalid phone");
    }
    let effective_birth_date = date_of_birth.or_else(|| {
        current_identity
            .try_get::<Option<NaiveDate>, _>("date_of_birth")
            .unwrap_or_default()
    });
    let current_guardians: Value = current_identity
        .try_get("trusted_contacts")
        .unwrap_or_else(|_| json!([]));
    let effective_guardians = trusted_contacts.as_ref().unwrap_or(&current_guardians);
    if let Some(contacts) = trusted_contacts.as_ref()
        && let Err(response) = check_changed_trusted_contacts(
            &state,
            Some(lead_id),
            contacts,
            &current_guardians,
            is_minor_on(effective_birth_date, crate::app_time::today()),
        )
        .await
    {
        return response;
    }
    let patient_ids = [
        current_identity
            .try_get::<Option<Uuid>, _>("repeat_patient_id")
            .unwrap_or_default(),
        current_identity
            .try_get::<Option<Uuid>, _>("prospect_patient_id")
            .unwrap_or_default(),
        current_identity
            .try_get::<Option<Uuid>, _>("converted_patient_id")
            .unwrap_or_default(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if let Err(response) = validate_lead_contact_identity(
        &state,
        &LeadContactIdentity {
            lead_id: Some(lead_id),
            patient_ids,
            first_name: &effective_first_name,
            last_name: &effective_last_name,
            date_of_birth: effective_birth_date,
            email: changed_email.as_deref(),
            phone: changed_phone.as_deref(),
            guardians: effective_guardians,
        },
    )
    .await
    {
        return response;
    }
    let portal_user_id: Option<Uuid> = current_identity
        .try_get("portal_user_id")
        .unwrap_or_default();
    let portal_email = match (portal_user_id, changed_email.as_deref()) {
        (Some(portal_user_id), Some(email)) => {
            let Some(email) =
                crate::routes::lead_portal_account::normalize_portal_email(Some(email))
            else {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "A valid email is required: it is the patient's login",
                );
            };
            match crate::routes::lead_portal_account::email_owner(
                &state.db,
                &email,
                Some(portal_user_id),
            )
            .await
            {
                Ok(None) => Some(email),
                Ok(Some(owner)) => {
                    return crate::routes::lead_portal_account::email_taken_response_for_caller(
                        &state, &auth, owner,
                    )
                    .await;
                }
                Err(error) => {
                    tracing::error!(%error, lead_id = %lead_id, "check lead portal email");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        _ => None,
    };
    let name_supplied = first_name.is_some() || last_name.is_some();

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "begin lead update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let locked_lead = match sqlx::query(
        "SELECT qualification_status, converted_patient_id FROM leads WHERE id = $1 FOR UPDATE",
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "lock lead for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if locked_lead
        .try_get::<String, _>("qualification_status")
        .is_ok_and(|status| status == "deleted")
    {
        return err(
            StatusCode::CONFLICT,
            "A deleted lead is anonymised and cannot be edited",
        );
    }
    if let Some(patient_id) = locked_lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .ok()
        .flatten()
    {
        return lead_converted_response(patient_id);
    }
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => {
                tracing::error!(%error, %lead_id, "load contracting parents");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    let compliance_changed = compliance_status
        .as_deref()
        .is_some_and(|value| value != current_compliance_status);
    let trusted_contacts_base = body
        .trusted_contacts_base
        .as_deref()
        .and_then(|base| normalize_trusted_contacts(base).ok());
    let trusted_contacts = match trusted_contacts {
        Some(incoming) => {
            match crate::routes::lead_representatives::keep_represented_contacts(
                &mut tx,
                lead_id,
                incoming,
                trusted_contacts_base.as_ref(),
            )
            .await
            {
                Ok(contacts) => Some(contacts),
                Err(error) => {
                    tracing::error!(%error, lead_id = %lead_id, "keep represented trusted contacts");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        None => None,
    };
    let representative_changed = trusted_contacts
        .as_ref()
        .is_some_and(|contacts| *contacts != current_guardians);
    let billing_before_contacts = if representative_changed {
        match crate::routes::lead_representatives::BillingRolesBefore::load_before_contacts(
            &mut tx, lead_id,
        )
        .await
        {
            Ok(roles) => roles,
            Err(error) => {
                tracing::error!(%error, lead_id = %lead_id, "load billing roles before contacts");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        None
    };
    let previous_pep_status_checked = if body.wizard_state.is_some() {
        match lead_pep_status_checked(&mut tx, lead_id).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, lead_id = %lead_id, "read lead PEP check");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        None
    };
    let (wizard_state, changed_pep_reviews) = match body.wizard_state.clone() {
        Some(mut next) => {
            let (previous_aml, reviewer_name) =
                match sqlx::query_as::<_, (Option<Value>, Option<String>)>(
                    r#"SELECT (SELECT wizard_state -> 'aml_enhanced_due_diligence'
                               FROM leads WHERE id = $1),
                              (SELECT name FROM users WHERE id = $2)"#,
                )
                .bind(lead_id)
                .bind(auth.user_id)
                .fetch_one(&mut *tx)
                .await
                {
                    Ok(row) => row,
                    Err(e) => {
                        tracing::error!(error = %e, lead_id = %lead_id, "read lead PEP reviews");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                };
            let changed = match next.get_mut("aml_enhanced_due_diligence") {
                Some(aml) if aml.is_object() => crate::services::pep_review::stamp_reviews(
                    previous_aml.as_ref().unwrap_or(&Value::Null),
                    aml,
                    crate::app_time::today(),
                    reviewer_name.as_deref().unwrap_or_default(),
                ),
                _ => Vec::new(),
            };
            (Some(next), changed)
        }
        None => (None, Vec::new()),
    };
    let update_result = sqlx::query(
        r#"UPDATE leads
           SET email = COALESCE($2, email),
               phone = COALESCE($3, phone),
               country = COALESCE($4, country),
               primary_language = COALESCE($5, primary_language),
               date_of_birth = COALESCE($6, date_of_birth),
               legal_sex = COALESCE($7, legal_sex),
               compliance_status = COALESCE($8, compliance_status),
               consent_healthcare = COALESCE($9, consent_healthcare),
               consent_privacy_practices = COALESCE($10, consent_privacy_practices),
               notes = COALESCE($11, notes),
               first_name = COALESCE($12, first_name),
               last_name = COALESCE($13, last_name),
               street_address = COALESCE($14, street_address),
               city = COALESCE($15, city),
               zip_code = COALESCE($16, zip_code),
               needs_interpreter = COALESCE($17, needs_interpreter),
               primary_concern_text = COALESCE($18, primary_concern_text),
               additional_concerns = COALESCE($19, additional_concerns),
               selected_program = COALESCE($20, selected_program),
               services = COALESCE($21, services),
               requested_specialties = COALESCE($22::jsonb, requested_specialties),
               wizard_state = COALESCE($23::jsonb, wizard_state),
               middle_name = COALESCE($24, middle_name),
               suffix = COALESCE($25, suffix),
               state = COALESCE($26, state),
               whatsapp_number = COALESCE($27, whatsapp_number),
               insurance_provider = COALESCE($28, insurance_provider),
               insurance_number = COALESCE($29, insurance_number),
               insurance_type = CASE WHEN $46 THEN $30 ELSE insurance_type END,
               trusted_contact_name = CASE
                   WHEN $41::jsonb IS NOT NULL THEN NULLIF($41::jsonb #>> '{0,name}', '')
                   ELSE COALESCE($31, trusted_contact_name)
               END,
               trusted_contact_phone = CASE
                   WHEN $41::jsonb IS NOT NULL THEN NULLIF($41::jsonb #>> '{0,phone}', '')
                   ELSE COALESCE($32, trusted_contact_phone)
               END,
               trusted_contact_relation = CASE
                   WHEN $41::jsonb IS NOT NULL THEN NULLIF($41::jsonb #>> '{0,relation}', '')
                   ELSE COALESCE($33, trusted_contact_relation)
               END,
               trusted_contact_birth_date = CASE
                   WHEN $41::jsonb IS NOT NULL THEN NULLIF($41::jsonb #>> '{0,birth_date}', '')::date
                   WHEN $34 THEN $35
                   ELSE trusted_contact_birth_date
               END,
               trusted_contact_address = CASE
                   WHEN $41::jsonb IS NOT NULL THEN NULLIF($41::jsonb #>> '{0,address}', '')
                   ELSE COALESCE($36, trusted_contact_address)
               END,
               trusted_contact_email = CASE
                   WHEN $41::jsonb IS NOT NULL THEN NULLIF($41::jsonb #>> '{0,email}', '')
                   ELSE COALESCE($37, trusted_contact_email)
               END,
               has_insurance = CASE WHEN $45 THEN $38 ELSE has_insurance END,
               insurance_covers_germany = CASE
                   WHEN $39 THEN $40
                   ELSE insurance_covers_germany
               END,
               trusted_contacts = COALESCE($41::jsonb, trusted_contacts),
               referrer_patient_id = CASE
                   WHEN $42 THEN $43
                   ELSE referrer_patient_id
               END,
               has_medical_records = COALESCE($44, has_medical_records),
               services_internal_note = CASE
                   WHEN $47::text IS NULL THEN services_internal_note
                   ELSE NULLIF($47::text, '')
               END,
               address_supplement = CASE
                   WHEN $48::text IS NULL THEN address_supplement
                   ELSE NULLIF(btrim($48::text), '')
               END
           WHERE id = $1 AND qualification_status <> 'deleted' AND converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .bind(email_sent.as_deref())
    .bind(phone_sent.as_deref())
    .bind(body.country.as_deref())
    .bind(primary_language.as_deref())
    .bind(date_of_birth)
    .bind(legal_sex)
    .bind(compliance_status.as_deref())
    .bind(body.consent_healthcare)
    .bind(body.consent_privacy_practices)
    .bind(body.notes.as_deref())
    .bind(first_name)
    .bind(last_name)
    .bind(body.street_address.as_deref())
    .bind(body.city.as_deref())
    .bind(body.zip_code.as_deref())
    .bind(body.needs_interpreter)
    .bind(body.primary_concern_text.as_deref())
    .bind(body.additional_concerns.as_deref())
    .bind(body.selected_program.as_deref())
    .bind(body.services.as_deref())
    .bind(
        body.requested_specialties
            .as_ref()
            .map(|value| value.to_string()),
    )
    .bind(wizard_state.as_ref().map(|value| value.to_string()))
    .bind(body.middle_name.as_deref().map(str::trim))
    .bind(body.suffix.as_deref().map(str::trim))
    .bind(body.state.as_deref().map(str::trim))
    .bind(body.whatsapp_number.as_deref().map(str::trim))
    .bind(body.insurance_provider.as_deref().map(str::trim))
    .bind(body.insurance_number.as_deref().map(str::trim))
    .bind(insurance_type.as_deref())
    .bind(body.trusted_contact_name.as_deref().map(str::trim))
    .bind(body.trusted_contact_phone.as_deref().map(str::trim))
    .bind(body.trusted_contact_relation.as_deref().map(str::trim))
    .bind(trusted_contact_birth_date_supplied)
    .bind(trusted_contact_birth_date)
    .bind(body.trusted_contact_address.as_deref().map(str::trim))
    .bind(body.trusted_contact_email.as_deref().map(str::trim))
    .bind(body.has_insurance.flatten())
    .bind(insurance_covers_germany_supplied)
    .bind(insurance_covers_germany.as_deref())
    .bind(trusted_contacts.as_ref().map(Value::to_string))
    .bind(referrer_patient_id_supplied)
    .bind(referrer_patient_id)
    .bind(body.has_medical_records.as_deref())
    .bind(body.has_insurance.is_some())
    .bind(insurance_type_supplied)
    .bind(services_internal_note)
    .bind(body.address_supplement.as_deref())
    .execute(&mut *tx)
    .await;
    match update_result {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "update lead");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let revoked_guardian_access = if trusted_contacts.is_some() {
        match crate::routes::lead_representatives::revoke_access_of_former_guardians(
            &mut tx,
            lead_id,
            auth.user_id,
        )
        .await
        {
            Ok(revoked) => revoked,
            Err(error) => {
                tracing::error!(%error, lead_id = %lead_id, "end access of former guardians");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        Vec::new()
    };
    if let Err(error) = crate::routes::lead_representatives::end_patient_access_after_staff_change(
        &mut tx,
        lead_id,
        &revoked_guardian_access,
        auth.user_id,
    )
    .await
    {
        tracing::error!(%error, lead_id = %lead_id, "end former guardians' patient access");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let representative_details_changed = if trusted_contacts.is_some() {
        match crate::routes::lead_representatives::sync_wizard_contacts(
            &mut tx,
            lead_id,
            &contact_details,
            auth.user_id,
        )
        .await
        {
            Ok(Ok(changed)) => changed,
            Ok(Err(response)) => return response,
            Err(error) => {
                tracing::error!(%error, lead_id = %lead_id, "sync representatives with contacts");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        false
    };
    if let Some(before) = billing_before_contacts.as_ref() {
        match before.contacts_refusal(&mut tx, lead_id).await {
            Ok(Some(refusal)) => return refusal,
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, lead_id = %lead_id, "check billing roles after contacts");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let previous_citizenships = match citizenships.as_deref() {
        Some(codes) => {
            match crate::routes::lead_payer::set_lead_citizenships(&mut tx, lead_id, codes).await {
                Ok(previous) => Some(previous),
                Err(error) => {
                    tracing::error!(%error, lead_id = %lead_id, "update lead citizenships");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        None => None,
    };
    if let Some(email) = portal_email.as_deref() {
        match crate::routes::lead_portal_account::sync_email_in_tx(&mut tx, lead_id, email).await {
            Ok(_) => {}
            Err(error) if crate::routes::lead_portal_account::is_unique_violation(&error) => {
                return err(StatusCode::CONFLICT, "Email already belongs to an account");
            }
            Err(error) => {
                tracing::error!(%error, lead_id = %lead_id, "sync lead portal email");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let renamed_login = if name_supplied {
        match crate::routes::lead_portal_account::sync_name_in_tx(&mut tx, lead_id).await {
            Ok(synced) => synced,
            Err(error) => {
                tracing::error!(%error, lead_id = %lead_id, "sync lead portal name");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        None
    };
    let renamed_guardian_logins = match trusted_contacts.as_ref() {
        Some(contacts) => {
            let renames = renamed_trusted_contacts(&current_guardians, contacts);
            if renames.is_empty() {
                Vec::new()
            } else {
                match crate::routes::lead_portal_account::sync_guardian_names_in_tx(
                    &mut tx, lead_id, &renames,
                )
                .await
                {
                    Ok(renamed) => renamed,
                    Err(error) => {
                        tracing::error!(%error, lead_id = %lead_id, "sync guardian login names");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
        None => Vec::new(),
    };
    let mut identity_fields: Vec<&str> = Vec::new();
    if body.date_of_birth.is_some() {
        identity_fields.push("date_of_birth");
    }
    if body.legal_sex.is_some() {
        identity_fields.push("legal_sex");
    }
    if previous_citizenships
        .as_ref()
        .is_some_and(|previous| citizenships.as_ref() != Some(previous))
    {
        identity_fields.push("citizenships");
    }
    let mut audit_context = json!({
        "compliance_status": compliance_status,
        "identity_fields": identity_fields,
        "contact_updated": email_sent.is_some() || phone_sent.is_some(),
        "trusted_contacts_count": body.trusted_contacts.as_ref().map(Vec::len),
        "consent_healthcare": body.consent_healthcare,
        "consent_privacy_practices": body.consent_privacy_practices,
        "referrer_patient_id": referrer_patient_id,
        "guardian_access_revoked": revoked_guardian_access,
        "services_internal_note_updated": services_internal_note.is_some(),
    });
    if compliance_changed {
        audit_context["previous_compliance_status"] = json!(current_compliance_status);
    }
    if renamed_login.is_some() {
        audit_context["portal_name_synced"] = json!(true);
    }
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "update_lead",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            audit_context,
        ),
    )
    .await
    {
        tracing::error!(error = %e, lead_id = %lead_id, "audit lead update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if consent_healthcare_changed
        && let Err(e) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                if body.consent_healthcare == Some(true) {
                    "lead_healthcare_consent_granted"
                } else {
                    "lead_healthcare_consent_revoked"
                },
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "lead_id": lead_id, "consent_healthcare": body.consent_healthcare }),
            ),
        )
        .await
    {
        tracing::error!(error = %e, lead_id = %lead_id, "audit lead consent change");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Some(previous) = previous_pep_status_checked {
        let current = match lead_pep_status_checked(&mut tx, lead_id).await {
            Ok(value) => value.unwrap_or(false),
            Err(e) => {
                tracing::error!(error = %e, lead_id = %lead_id, "read lead PEP check");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Some(action) = pep_status_audit_action(previous, current)
            && let Err(e) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    action,
                    Some(auth.user_id),
                    "lead",
                    Some(lead_id),
                    json!({ "lead_id": lead_id, "pep_status_checked": current }),
                ),
            )
            .await
        {
            tracing::error!(error = %e, lead_id = %lead_id, "audit lead PEP check");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    for change in &changed_pep_reviews {
        if let Err(e) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                change.audit_action(),
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({
                    "lead_id": lead_id,
                    "subject": change.subject,
                    "pep_status_checked": change.checked,
                    "is_pep": change.is_pep,
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %e, lead_id = %lead_id, "audit lead PEP review");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if (representative_changed || representative_details_changed)
        && let Err(error) = crate::risk::store::reassess(
            &mut tx,
            lead_id,
            crate::risk::store::Cause::Staff,
            Some(auth.user_id),
        )
        .await
    {
        tracing::error!(%error, %lead_id, "reassess risk after contacts");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let representative_invites = if representative_changed || representative_details_changed {
        match crate::document_signatures::invalidate_representative_identity(
            &mut tx,
            lead_id,
            auth.user_id,
        )
        .await
        {
            Ok((_, remote)) => remote,
            Err(error) => {
                tracing::error!(%error, %lead_id, "invalidate representative invitation");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        Vec::new()
    };
    if let Err(error) = crate::routes::lead_portal_guardians::auto_link_parent_logins_in_tx(
        &mut tx,
        lead_id,
        Some(auth.user_id),
    )
    .await
    {
        tracing::error!(%error, %lead_id, "link parents' logins after lead update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = crate::routes::lead_payer::outdate_framework_for_contracting_parents(
        &mut tx,
        lead_id,
        &contracting_before,
        Some(auth.user_id),
    )
    .await
    {
        tracing::error!(%error, %lead_id, "outdate framework contract after lead update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, lead_id = %lead_id, "commit lead update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let today = crate::app_time::today();
    if body.date_of_birth.is_some()
        && !is_minor_on(effective_birth_date, today)
        && let Err(error) =
            crate::services::coming_of_age::process_lead_and_notify(&state, lead_id, today).await
    {
        tracing::warn!(%error, %lead_id, "coming-of-age revocation after lead date_of_birth update failed");
    }
    crate::document_signatures::withdraw_invalidated_consents(&state, &representative_invites)
        .await;
    if !revoked_guardian_access.is_empty() {
        crate::routes::lead_representatives::notify_custody_access_ended(&state, lead_id).await;
    }
    if let Some(user_id) = renamed_login {
        crate::realtime::publish_user_profile_event(
            &state,
            Some(auth.user_id),
            user_id,
            json!({ "change": "name", "source": "lead", "lead_id": lead_id }),
        )
        .await;
    }
    for user_id in renamed_guardian_logins {
        crate::realtime::publish_user_profile_event(
            &state,
            Some(auth.user_id),
            user_id,
            json!({ "change": "name", "source": "lead_trusted_contact", "lead_id": lead_id }),
        )
        .await;
    }

    let readiness = match load_lead_conversion_readiness(&state, lead_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(resp) => return resp,
    };
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.updated",
        lead_id,
        json!({
            "compliance_status": compliance_status,
            "identity_fields": identity_fields,
            "contact_updated": email_sent.is_some() || phone_sent.is_some(),
            "trusted_contacts_count": body.trusted_contacts.as_ref().map(Vec::len),
            "consent_healthcare": body.consent_healthcare,
            "consent_privacy_practices": body.consent_privacy_practices,
            "referrer_patient_id": referrer_patient_id,
        }),
    )
    .await;

    Json(json!({
        "ok": true,
        "readiness": readiness.payload,
    }))
    .into_response()
}
