use super::*;

pub(super) async fn linked_representative_identity(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    patient_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let Some(loaded) = crate::routes::lead_representatives::load(conn, lead_id).await? else {
        return Ok(json!({}));
    };
    let active: HashSet<Uuid> = loaded
        .representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .map(|person| person.id)
        .collect();
    let identities = crate::services::lead_guardian_identity::load(conn, lead_id).await?;
    let mut result = Map::new();
    for identity in identities {
        if let Some(contact_id) = identity.contact_id
            && identity.related_patient_id == Some(patient_id)
            && active.contains(&contact_id)
        {
            result.insert(contact_id.to_string(), json!({
                "contact":identity.contact,"extras":identity.extras,
                "citizenships":identity.citizenships,"residences":identity.residences,"role":identity.role,
            }));
        }
    }
    Ok(Value::Object(result))
}

pub(super) async fn lock_linked_representative_identities(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
) -> Result<Vec<(Uuid, Value)>, sqlx::Error> {
    let leads: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT l.id FROM leads l
        WHERE l.qualification_status <> 'deleted' AND EXISTS (
            SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(l.trusted_contacts)='array'
                THEN l.trusted_contacts ELSE '[]'::jsonb END) contact
            WHERE lower(btrim(contact->>'related_patient_id'))=$1::text
        ) ORDER BY l.id FOR UPDATE OF l"#,
    )
    .bind(patient_id)
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query("SELECT id FROM patients WHERE id=$1 FOR UPDATE")
        .bind(patient_id)
        .fetch_optional(&mut *conn)
        .await?;
    let mut snapshots = Vec::new();
    for lead_id in leads {
        let snapshot = linked_representative_identity(conn, lead_id, patient_id).await?;
        if snapshot
            .as_object()
            .is_some_and(|object| !object.is_empty())
        {
            snapshots.push((lead_id, snapshot));
        }
    }
    Ok(snapshots)
}

pub(super) async fn update_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<UpdatePatientRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let current = match sqlx::query(
        r#"SELECT title, first_name, last_name, phone_primary, phone_secondary, email,
                  birth_date, gender,
                  nationality, residence_country, languages, functional_labels,
                  address_supplement, address_street, address_city, address_zip, address_country,
                  insurance_provider, insurance_number, insurance_type,
                  emergency_contact_name, emergency_contact_phone, emergency_contact_relation,
                  passport_number, passport_expiry,
                  id_document_type, id_issuing_authority, id_issuing_country, id_issued_on,
                  notes, clinical_warnings, citizenships, legal_status
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(r)) => r,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(e) => {
            tracing::error!(error = %e, "DB error");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient",
            );
        }
    };
    let stored_text = |key: &str| current.try_get::<Option<String>, _>(key).ok().flatten();
    let profile_before = json!({
        "title": stored_text("title"),
        "first_name": stored_text("first_name"),
        "last_name": stored_text("last_name"),
        "birth_date": current
            .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
            .ok()
            .flatten()
            .map(|date| date.to_string()),
        "gender": stored_text("gender"),
        "phone_primary": stored_text("phone_primary"),
        "phone_secondary": stored_text("phone_secondary"),
        "email": stored_text("email"),
        "nationality": stored_text("nationality"),
        "residence_country": stored_text("residence_country"),
        "languages": current.try_get::<Vec<String>, _>("languages").unwrap_or_default(),
        "functional_labels": current
            .try_get::<Vec<String>, _>("functional_labels")
            .unwrap_or_default(),
        "address_supplement": stored_text("address_supplement"),
        "address_street": stored_text("address_street"),
        "address_city": stored_text("address_city"),
        "address_zip": stored_text("address_zip"),
        "address_country": stored_text("address_country"),
        "insurance_provider": stored_text("insurance_provider"),
        "insurance_number": stored_text("insurance_number"),
        "insurance_type": stored_text("insurance_type"),
        "emergency_contact_name": stored_text("emergency_contact_name"),
        "emergency_contact_phone": stored_text("emergency_contact_phone"),
        "emergency_contact_relation": stored_text("emergency_contact_relation"),
        "passport_number": stored_text("passport_number"),
        "passport_expiry": current
            .try_get::<Option<chrono::NaiveDate>, _>("passport_expiry")
            .ok()
            .flatten()
            .map(|date| date.to_string()),
        "id_document_type": stored_text("id_document_type"),
        "id_issuing_authority": stored_text("id_issuing_authority"),
        "id_issuing_country": stored_text("id_issuing_country"),
        "id_issued_on": current
            .try_get::<Option<chrono::NaiveDate>, _>("id_issued_on")
            .ok()
            .flatten()
            .map(|date| date.to_string()),
        "notes": stored_text("notes"),
        "clinical_warnings": stored_text("clinical_warnings"),
        "citizenships": shown_citizenships(
            current
                .try_get::<Option<Vec<String>>, _>("citizenships")
                .ok()
                .flatten()
                .unwrap_or_default(),
            stored_text("nationality").as_deref(),
        ),
    });
    let stored_legal_status: Value = current
        .try_get::<Option<Value>, _>("legal_status")
        .ok()
        .flatten()
        .unwrap_or(Value::Null);

    let contacts_patch = body.contacts;
    let contacts_patch_supplied = contacts_patch.is_some();
    if let Some(contacts) = contacts_patch.as_ref() {
        for contact in contacts {
            if let Err(message) = validate_patient_contact_payload(contact) {
                return err(StatusCode::UNPROCESSABLE_ENTITY, message);
            }
        }
    }
    let emergency_contact_supplied = body.emergency_contact_name.is_some()
        || body.emergency_contact_phone.is_some()
        || body.emergency_contact_relation.is_some();

    let first = match body.first_name.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "first name required");
            }
            trimmed.to_string()
        }
        None => current.try_get("first_name").unwrap_or_default(),
    };
    let last = match body.last_name.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "last name required");
            }
            trimmed.to_string()
        }
        None => current.try_get("last_name").unwrap_or_default(),
    };
    let birth_date_supplied = body.birth_date.is_some();
    let birth_date: chrono::NaiveDate = match body.birth_date.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Birth date required");
            }
            match chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
                Ok(value) if value > crate::app_time::today() => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "birth_date cannot be in the future",
                    );
                }
                Ok(value) if value < earliest_birth_date() => {
                    return err(StatusCode::UNPROCESSABLE_ENTITY, BIRTH_DATE_TOO_EARLY);
                }
                Ok(value) => value,
                Err(_) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid birth_date format (YYYY-MM-DD)",
                    );
                }
            }
        }
        None => current.try_get("birth_date").unwrap_or_default(),
    };
    let gender_supplied = body.gender.is_some();
    let gender = match body.gender.as_deref() {
        Some(value) => match value.trim() {
            "male" => "male".to_string(),
            "female" => "female".to_string(),
            "diverse" => "diverse".to_string(),
            _ => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Gender must be male, female, or diverse",
                );
            }
        },
        None => current.try_get("gender").unwrap_or_default(),
    };
    let nationality_supplied = body.nationality.is_some();
    let residence_country_supplied = body.residence_country.is_some();
    let address_country_supplied = body.address_country.is_some();
    let title = match normalize_patient_text_patch(
        body.title,
        current.try_get("title").unwrap_or_default(),
        "title",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let phone_primary_supplied = body.phone_primary.is_some();
    let phone_secondary_supplied = body.phone_secondary.is_some();
    let email_supplied = body.email.is_some();
    let mut phone_primary = match normalize_patient_text_patch(
        body.phone_primary,
        current.try_get("phone_primary").unwrap_or_default(),
        "phone_primary",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut phone_secondary = match normalize_patient_text_patch(
        body.phone_secondary,
        current.try_get("phone_secondary").unwrap_or_default(),
        "phone_secondary",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut email = match normalize_patient_text_patch(
        body.email,
        current.try_get("email").unwrap_or_default(),
        "email",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !contacts_patch_supplied {
        let legacy_checks = [
            phone_primary_supplied
                .then(|| validate_optional_patient_phone(phone_primary.as_deref())),
            phone_secondary_supplied
                .then(|| validate_optional_patient_phone(phone_secondary.as_deref())),
            email_supplied.then(|| validate_optional_patient_email(email.as_deref())),
        ];
        if let Some(Err(message)) = legacy_checks.into_iter().flatten().find(Result::is_err) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
    }
    let normalized_contacts = contacts_patch.map(|contacts| {
        let contacts = normalize_patient_contacts(
            Some(contacts),
            phone_primary.as_deref(),
            phone_secondary.as_deref(),
            email.as_deref(),
        );
        let (derived_phone_primary, derived_phone_secondary, derived_email) =
            patient_contact_legacy_values(&contacts);
        phone_primary = derived_phone_primary;
        phone_secondary = derived_phone_secondary;
        email = derived_email;
        contacts
    });
    let current_nationality: Option<String> = current.try_get("nationality").unwrap_or_default();
    let nationality = match normalize_patient_text_patch(
        body.nationality,
        current_nationality.clone(),
        "nationality",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if nationality_supplied
        && let Err(message) = validate_optional_patient_select_update(
            nationality.as_deref(),
            current_nationality.as_deref(),
            &ALLOWED_PATIENT_NATIONALITIES,
            "nationality",
        )
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let current_residence_country: Option<String> =
        current.try_get("residence_country").unwrap_or_default();
    let residence_country = match normalize_patient_text_patch(
        body.residence_country,
        current_residence_country.clone(),
        "residence_country",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if residence_country_supplied
        && let Err(message) = validate_optional_patient_select_update(
            residence_country.as_deref(),
            current_residence_country.as_deref(),
            &ALLOWED_PATIENT_COUNTRIES,
            "residence_country",
        )
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let address_supplement = match normalize_patient_text_patch(
        body.address_supplement,
        current.try_get("address_supplement").unwrap_or_default(),
        "address_supplement",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let address_street = match normalize_patient_text_patch(
        body.address_street,
        current.try_get("address_street").unwrap_or_default(),
        "address_street",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let address_city = match normalize_patient_text_patch(
        body.address_city,
        current.try_get("address_city").unwrap_or_default(),
        "address_city",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let address_zip = match normalize_patient_text_patch(
        body.address_zip,
        current.try_get("address_zip").unwrap_or_default(),
        "address_zip",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let current_address_country: Option<String> =
        current.try_get("address_country").unwrap_or_default();
    let address_country = match normalize_patient_text_patch(
        body.address_country,
        current_address_country.clone(),
        "address_country",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if address_country_supplied
        && let Err(message) = validate_optional_patient_select_update(
            address_country.as_deref(),
            current_address_country.as_deref(),
            &ALLOWED_PATIENT_COUNTRIES,
            "address_country",
        )
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let insurance_provider = match normalize_patient_text_patch(
        body.insurance_provider,
        current.try_get("insurance_provider").unwrap_or_default(),
        "insurance_provider",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let insurance_number = match normalize_patient_text_patch(
        body.insurance_number,
        current.try_get("insurance_number").unwrap_or_default(),
        "insurance_number",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let insurance_type = match normalize_patient_insurance_type_patch(
        body.insurance_type,
        current.try_get("insurance_type").unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let emergency_contact_name = match normalize_patient_text_patch(
        body.emergency_contact_name,
        current
            .try_get("emergency_contact_name")
            .unwrap_or_default(),
        "emergency_contact_name",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let emergency_contact_phone = match normalize_patient_text_patch(
        body.emergency_contact_phone,
        current
            .try_get("emergency_contact_phone")
            .unwrap_or_default(),
        "emergency_contact_phone",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let emergency_contact_relation = match normalize_patient_text_patch(
        body.emergency_contact_relation,
        current
            .try_get("emergency_contact_relation")
            .unwrap_or_default(),
        "emergency_contact_relation",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if (birth_date_supplied || emergency_contact_supplied || contacts_patch_supplied)
        && is_minor_birth_date(birth_date, crate::app_time::today())
        && !has_guardian_or_parent_contact(
            emergency_contact_relation.as_deref(),
            emergency_contact_name.as_deref(),
            emergency_contact_phone.as_deref(),
        )
    {
        let has_existing_guardian_relation = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM patient_relations
                   WHERE patient_id = $1
                     AND relation_type IN ('guardian', 'parent', 'mother', 'father')
                     AND btrim(related_name) <> ''
               )"#,
        )
        .bind(patient_uuid)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(
                    error = %e,
                    patient_id = %patient_uuid,
                    "Failed to validate minor guardian relation"
                );
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate minor guardian relation",
                );
            }
        };

        if !has_existing_guardian_relation {
            return crate::routes::contracts::coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "minor_requires_guardian",
                MINOR_GUARDIAN_REQUIRED,
            );
        }
    }
    let notes = match normalize_patient_text_patch(
        body.notes,
        current.try_get("notes").unwrap_or_default(),
        "notes",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let current_languages: Vec<String> = current.try_get("languages").unwrap_or_default();
    let languages = if let Some(languages) = body.languages {
        match normalize_patient_language_values_for_update(languages, &current_languages) {
            Ok(values) => values,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    } else {
        current_languages
    };
    let functional_labels_supplied = body.functional_labels.is_some();
    let functional_labels = match normalize_functional_labels(body.functional_labels) {
        Ok(Some(labels)) => labels,
        Ok(None) => current.try_get("functional_labels").unwrap_or_default(),
        Err(response) => return response,
    };
    let passport_number = match normalize_patient_text_patch(
        body.passport_number,
        current.try_get("passport_number").unwrap_or_default(),
        "passport_number",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let passport_expiry: Option<chrono::NaiveDate> = match body.passport_expiry.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                match chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
                    Ok(parsed) => Some(parsed),
                    Err(_) => {
                        return err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "Invalid passport_expiry format (YYYY-MM-DD)",
                        );
                    }
                }
            }
        }
        None => current.try_get("passport_expiry").unwrap_or_default(),
    };
    let id_document_type = match normalize_patient_text_patch(
        body.id_document_type,
        current.try_get("id_document_type").unwrap_or_default(),
        "id_document_type",
    ) {
        Ok(Some(value)) => {
            let normalized = value.to_ascii_lowercase();
            if !matches!(
                normalized.as_str(),
                "passport" | "id_card" | "residence_permit"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "id_document_type must be passport, id_card, or residence_permit",
                );
            }
            Some(normalized)
        }
        Ok(None) => None,
        Err(response) => return response,
    };
    let id_issuing_authority = match normalize_patient_text_patch(
        body.id_issuing_authority,
        current.try_get("id_issuing_authority").unwrap_or_default(),
        "id_issuing_authority",
    ) {
        Ok(Some(value)) => {
            if value.chars().count() > 200 {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "id_issuing_authority is too long",
                );
            }
            Some(value)
        }
        Ok(None) => None,
        Err(response) => return response,
    };
    let id_issuing_country_supplied = body.id_issuing_country.is_some();
    let id_issuing_country = match normalize_patient_text_patch(
        body.id_issuing_country,
        current.try_get("id_issuing_country").unwrap_or_default(),
        "id_issuing_country",
    ) {
        Ok(Some(value)) if id_issuing_country_supplied => {
            match crate::services::identity_document::issuing_country(&value, "id_issuing_country")
            {
                Ok(normalized) => normalized,
                Err(field_error) => {
                    return crate::routes::contracts::coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        field_error.code,
                        field_error.message,
                    );
                }
            }
        }
        Ok(value) => value,
        Err(response) => return response,
    };
    let id_issued_on: Option<chrono::NaiveDate> = match body.id_issued_on.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                match chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
                    Ok(parsed) => Some(parsed),
                    Err(_) => {
                        return err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "Invalid id_issued_on format (YYYY-MM-DD)",
                        );
                    }
                }
            }
        }
        None => current.try_get("id_issued_on").unwrap_or_default(),
    };
    let identity_dates_changed = id_issued_on
        != current
            .try_get::<Option<chrono::NaiveDate>, _>("id_issued_on")
            .unwrap_or_default()
        || passport_expiry
            != current
                .try_get::<Option<chrono::NaiveDate>, _>("passport_expiry")
                .unwrap_or_default()
        || Some(birth_date)
            != current
                .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
                .unwrap_or_default();
    if identity_dates_changed
        && let Err(field_error) = crate::services::identity_document::check_dates(
            id_issued_on,
            passport_expiry,
            Some(birth_date),
            crate::app_time::today(),
        )
    {
        return crate::routes::contracts::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            field_error.code,
            field_error.message,
        );
    }
    let mut legal_status = match body.legal_status {
        Some(value) => {
            let refused = manual_document_bound_changes(&stored_legal_status, &value);
            match normalize_legal_status(value) {
                Ok(_) if !refused.is_empty() => {
                    return legal_status_requires_signed_document(&refused);
                }
                Ok(value) => Some(SqlxJson(without_document_bound_items(value))),
                Err(response) => return response,
            }
        }
        None => None,
    };
    if let Some(next) = legal_status.as_mut() {
        match crate::routes::contracts::effective_patient_contract_status(&state.db, patient_uuid)
            .await
        {
            Ok(Some(status)) => {
                if let Some(fields) = next.0.as_object_mut() {
                    fields.insert("contract_status".to_string(), json!(status));
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::error!(error = %e, "Failed to load patient contract status");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
        }
    }
    if let Some(next) = legal_status.as_ref()
        && next.0.get("compliance_completed").and_then(Value::as_bool) == Some(true)
        && stored_legal_status
            .get("compliance_completed")
            .and_then(Value::as_bool)
            != Some(true)
    {
        let revoked: Vec<&str> = active_consent_revocations(&stored_legal_status)
            .into_iter()
            .map(|(item, _)| item.key)
            .collect();
        if !revoked.is_empty() {
            return compliance_requires_active_consents(&revoked);
        }
    }
    let clinical_warnings_supplied = body.clinical_warnings.is_some();
    let clinical_warnings = match body.clinical_warnings {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.len() > 4000 {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "clinical_warnings too long",
                );
            }
            Some((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        None => None,
    };
    let legal_status_changed_keys = legal_status
        .as_ref()
        .map(|next| legal_status_changed_keys(&stored_legal_status, &next.0))
        .unwrap_or_default();
    let legal_status_updated = !legal_status_changed_keys.is_empty();
    let clinical_warnings_updated = clinical_warnings_supplied;
    let functional_labels_updated = functional_labels_supplied;
    let birth_date_updated = birth_date_supplied;
    let gender_updated = gender_supplied;
    let contract_status = legal_status
        .as_ref()
        .and_then(|value| value.0.get("contract_status"))
        .cloned()
        .unwrap_or(Value::Null);
    let compliance_completed = legal_status
        .as_ref()
        .and_then(|value| value.0.get("compliance_completed").and_then(Value::as_bool))
        .unwrap_or(false);
    let citizenships = match body
        .citizenships
        .as_deref()
        .map(crate::services::citizenships::normalize_citizenships)
        .transpose()
    {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut profile_after = json!({
        "title": &title,
        "first_name": &first,
        "last_name": &last,
        "birth_date": birth_date.to_string(),
        "gender": &gender,
        "phone_primary": &phone_primary,
        "phone_secondary": &phone_secondary,
        "email": &email,
        "nationality": &nationality,
        "residence_country": &residence_country,
        "languages": &languages,
        "functional_labels": &functional_labels,
        "address_supplement": &address_supplement,
        "address_street": &address_street,
        "address_city": &address_city,
        "address_zip": &address_zip,
        "address_country": &address_country,
        "insurance_provider": &insurance_provider,
        "insurance_number": &insurance_number,
        "insurance_type": &insurance_type,
        "emergency_contact_name": &emergency_contact_name,
        "emergency_contact_phone": &emergency_contact_phone,
        "emergency_contact_relation": &emergency_contact_relation,
        "passport_number": &passport_number,
        "passport_expiry": passport_expiry.map(|date| date.to_string()),
        "id_document_type": &id_document_type,
        "id_issuing_authority": &id_issuing_authority,
        "id_issuing_country": &id_issuing_country,
        "id_issued_on": id_issued_on.map(|date| date.to_string()),
        "notes": &notes,
    });
    if let Some(warnings) = clinical_warnings.as_ref() {
        profile_after["clinical_warnings"] = json!(warnings);
    }
    if let Some(codes) = citizenships.as_ref() {
        profile_after["citizenships"] = json!(codes);
    }
    let mut changed_fields = changed_profile_fields(&profile_before, &profile_after);
    if let Some(contacts) = normalized_contacts.as_ref() {
        match sqlx::query_as::<_, ProfileContact>(
            "SELECT contact_kind, contact_type, value, is_primary, notes
             FROM patient_contacts WHERE patient_id = $1",
        )
        .bind(patient_uuid)
        .fetch_all(&state.db)
        .await
        {
            Ok(stored) => {
                let stored: Vec<ProfileContact> = if stored.is_empty() {
                    let legacy = |key: &str| {
                        profile_before
                            .get(key)
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    };
                    normalize_patient_contacts(
                        None,
                        legacy("phone_primary").as_deref(),
                        legacy("phone_secondary").as_deref(),
                        legacy("email").as_deref(),
                    )
                    .into_iter()
                    .map(|contact| {
                        (
                            contact.contact_kind,
                            contact.contact_type,
                            contact.value,
                            contact.is_primary,
                            contact.notes,
                        )
                    })
                    .collect()
                } else {
                    stored
                };
                let next = contacts
                    .iter()
                    .map(|contact| {
                        (
                            contact.contact_kind.clone(),
                            contact.contact_type.clone(),
                            contact.value.clone(),
                            contact.is_primary,
                            contact.notes.clone(),
                        )
                    })
                    .collect::<Vec<_>>();
                if contact_list_changed_beyond_legacy_fields(
                    &stored,
                    &next,
                    &profile_before,
                    &profile_after,
                ) {
                    changed_fields.push("contacts".to_string());
                    changed_fields.sort();
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, patient_id = %patient_uuid, "Failed to compare patient contacts for the audit");
            }
        }
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to begin patient update transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient",
            );
        }
    };

    let inherited_identity_may_change = changed_fields.iter().any(|field| {
        matches!(
            field.as_str(),
            "first_name"
                | "last_name"
                | "birth_date"
                | "email"
                | "phone_primary"
                | "nationality"
                | "citizenships"
                | "residence_country"
                | "address_country"
                | "address_supplement"
                | "address_street"
                | "address_city"
                | "address_zip"
                | "passport_number"
                | "passport_expiry"
                | "id_document_type"
                | "id_issuing_authority"
                | "id_issuing_country"
                | "id_issued_on"
        )
    }) || legal_status_changed_keys
        .iter()
        .any(|key| key == "anonymized_at");
    let representative_before = if inherited_identity_may_change {
        match lock_linked_representative_identities(&mut tx, patient_uuid).await {
            Ok(snapshots) => snapshots,
            Err(error) => {
                tracing::error!(%error, %patient_uuid, "load linked contracting identities before profile update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
        }
    } else {
        Vec::new()
    };
    let result = sqlx::query(
        r#"UPDATE patients SET
            title = $2,
            first_name = $3, last_name = $4,
            birth_date = $5,
            gender = $6,
            phone_primary = $7,
            phone_secondary = $8,
            email = $9,
            nationality = $10,
            residence_country = $11,
            languages = $12,
            functional_labels = $13,
            address_supplement = $34,
            address_street = $14,
            address_city = $15,
            address_zip = $16,
            address_country = $17,
            insurance_provider = $18,
            insurance_number = $19,
            insurance_type = $20,
            emergency_contact_name = $21,
            emergency_contact_phone = $22,
            emergency_contact_relation = $23,
            legal_status = CASE WHEN $24::jsonb IS NULL THEN legal_status
                                -- Ticking "compliance completed" again drops the
                                -- note of the revocation that switched it off.
                                WHEN ($24::jsonb->'compliance_completed') = 'true'::jsonb
                                THEN (COALESCE(legal_status, '{}'::jsonb)
                                      - ARRAY['compliance_reopened_at',
                                              'compliance_reopened_reason',
                                              'compliance_reopened_items']::text[])
                                     || $24::jsonb
                                ELSE COALESCE(legal_status, '{}'::jsonb) || $24::jsonb END,
            notes = $25,
            clinical_warnings = CASE WHEN $26 THEN $27 ELSE clinical_warnings END,
            passport_number = $28,
            passport_expiry = $29,
            id_document_type = $30,
            id_issuing_authority = $31,
            id_issuing_country = $32,
            id_issued_on = $33,
            updated_at = now()
        WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .bind(title)
    .bind(&first)
    .bind(&last)
    .bind(birth_date)
    .bind(gender)
    .bind(phone_primary)
    .bind(phone_secondary)
    .bind(email)
    .bind(nationality)
    .bind(residence_country)
    .bind(languages)
    .bind(functional_labels)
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
    .bind(legal_status)
    .bind(notes)
    .bind(clinical_warnings_supplied)
    .bind(clinical_warnings.flatten())
    .bind(passport_number)
    .bind(passport_expiry)
    .bind(id_document_type)
    .bind(id_issuing_authority)
    .bind(id_issuing_country)
    .bind(id_issued_on)
    .bind(address_supplement)
    .execute(&mut *tx)
    .await;

    let audit_context = serde_json::json!({
        "changed_fields": changed_fields,
        "legal_status_changed_keys": legal_status_changed_keys,
        "legal_status_updated": legal_status_updated,
        "clinical_warnings_updated": clinical_warnings_updated,
        "functional_labels_updated": functional_labels_updated,
        "birth_date_updated": birth_date_updated,
        "gender_updated": gender_updated,
        "contract_status": contract_status,
        "compliance_completed": compliance_completed,
        "citizenships": citizenships,
    });

    match result {
        Ok(_) => {
            if let Some(contacts) = normalized_contacts.as_ref()
                && let Err(response) =
                    replace_patient_contacts_tx(&mut tx, patient_uuid, contacts).await
            {
                return response;
            }
            if let Some(codes) = citizenships.as_ref()
                && let Err(e) = sqlx::query(
                    "UPDATE patients
                     SET citizenships = $2, nationality = COALESCE($2[1], nationality),
                         updated_at = now()
                     WHERE id = $1",
                )
                .bind(patient_uuid)
                .bind(codes)
                .execute(&mut *tx)
                .await
            {
                tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to update patient citizenships");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
            if birth_date_supplied
                && let Err(e) = sqlx::query(
                    "UPDATE leads
                     SET date_of_birth = $2, updated_at = now()
                     WHERE converted_patient_id = $1
                       AND date_of_birth IS DISTINCT FROM $2",
                )
                .bind(patient_uuid)
                .bind(birth_date)
                .execute(&mut *tx)
                .await
            {
                tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to sync converted lead date_of_birth");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
            let mut representative_invites = Vec::new();
            for (lead_id, before) in representative_before {
                let result = async {
                    let after =
                        linked_representative_identity(&mut tx, lead_id, patient_uuid).await?;
                    if before != after {
                        crate::risk::store::reassess(
                            &mut tx,
                            lead_id,
                            crate::risk::store::Cause::Staff,
                            Some(auth.user_id),
                        )
                        .await?;
                        representative_invites.extend(
                            crate::document_signatures::invalidate_representative_identity(
                                &mut tx,
                                lead_id,
                                auth.user_id,
                            )
                            .await?
                            .1,
                        );
                    }
                    Ok::<_, sqlx::Error>(())
                }
                .await;
                if let Err(error) = result {
                    tracing::error!(%error, %patient_uuid, %lead_id, "invalidate changed linked contracting identity");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update patient",
                    );
                }
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to commit patient update transaction");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
            let today = crate::app_time::today();
            if birth_date_supplied
                && !is_minor_birth_date(birth_date, today)
                && let Err(error) = crate::services::coming_of_age::process_patient_and_notify(
                    &state,
                    patient_uuid,
                    today,
                )
                .await
            {
                tracing::warn!(%error, patient_id = %patient_uuid, "coming-of-age revocation after birth_date update failed");
            }
            crate::document_signatures::withdraw_invalidated_consents(
                &state,
                &representative_invites,
            )
            .await;
            state.audit_sender.try_send(audit::domain_event(
                "update_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_uuid),
                audit_context,
            ));
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "patient.updated",
                patient_uuid,
                serde_json::json!({}),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to update patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient",
            )
        }
    }
}
