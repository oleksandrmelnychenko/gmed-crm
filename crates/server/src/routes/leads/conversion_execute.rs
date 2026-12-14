use super::*;

pub(super) async fn convert_lead(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsConvert) {
        return e;
    }

    let preflight = match sqlx::query(
        "SELECT converted_patient_id, failed_outcome_status FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "preflight lead conversion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(patient_id) = preflight
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .unwrap_or_default()
    {
        return lead_converted_response(patient_id);
    }
    if preflight
        .try_get::<String, _>("failed_outcome_status")
        .unwrap_or_else(|_| "none".to_string())
        != "none"
    {
        return err(
            StatusCode::CONFLICT,
            "Failed leads cannot be converted into patients",
        );
    }

    if let Err(response) = import_lead_attachments_internal(&state, lead_id, auth.user_id).await {
        return response;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "begin lead conversion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let lead = match sqlx::query(
        r#"SELECT id, first_name, middle_name, last_name, suffix,
                  email, email_consent, phone, phones, whatsapp_number, whatsapp_consent,
                  source, intake_source, flow, submitted_at,
                  country, primary_language, locale, needs_interpreter,
                  location, location_detailed, wants_membership, selected_program,
                  can_travel, has_medical_records, records_in_accepted_language,
                  has_travel_documents, currently_in_treatment, has_health_risk_for_travel,
                  services, has_insurance, insurance_covers_germany,
                  insurance_provider, insurance_number, insurance_type,
                  trusted_contact_name, trusted_contact_phone, trusted_contact_email,
                  trusted_contact_relation,
                  trusted_contact_birth_date, trusted_contact_address, trusted_contacts,
                  preferred_location, visit_timing, message,
                  date_of_birth, legal_sex, qualification_status, converted_patient_id,
                  failed_outcome_status, address_supplement, street_address, city, zip_code, notes,
                  intake_model, prospect_patient_id,
                  wizard_state, citizenships, to_jsonb(leads) AS lead_snapshot
           FROM leads WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(l)) => l,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, "convert lead");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let converted_patient_id: Option<Uuid> = lead.try_get("converted_patient_id").ok().flatten();
    if let Some(patient_id) = converted_patient_id {
        return lead_converted_response(patient_id);
    }
    let failed_outcome_status: String = lead
        .try_get("failed_outcome_status")
        .unwrap_or_else(|_| "none".to_string());
    if failed_outcome_status != "none" {
        return err(
            StatusCode::CONFLICT,
            "Failed leads cannot be converted into patients",
        );
    }

    match crate::routes::lead_representatives::contract_details_missing(&mut tx, lead_id).await {
        Ok(missing) if !missing.is_empty() => {
            return crate::routes::lead_representatives::contract_details_incomplete(&missing);
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "validate representatives before conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to check representatives",
            );
        }
    }

    if sqlx::query("SELECT id FROM orders WHERE source_lead_id=$1 FOR UPDATE")
        .bind(lead_id)
        .fetch_all(&mut *tx)
        .await
        .is_err()
    {
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to lock order for confirmation",
        );
    }

    let readiness = match load_lead_conversion_readiness(&state, lead_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(resp) => return resp,
    };
    if !readiness.conversion_ready {
        use crate::routes::lead_payer::PayerReason;
        for coded in [
            PayerReason::PayerNotIdentified,
            PayerReason::PayerDocumentDataMissing,
            PayerReason::PayerDocumentExpired,
        ] {
            if readiness
                .conversion_reasons
                .iter()
                .any(|reason| reason == coded.message())
            {
                return lead_gate_err_coded(
                    coded.code(),
                    "Lead is not conversion-ready",
                    &readiness.conversion_reasons,
                    &readiness.payload,
                );
            }
        }
        return lead_gate_err(
            "Lead is not conversion-ready",
            &readiness.conversion_reasons,
            &readiness.payload,
        );
    }

    let date_of_birth: Option<NaiveDate> = lead.try_get("date_of_birth").ok().flatten();
    let Some(birth_date) = date_of_birth else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Lead is missing date_of_birth; cannot convert to patient",
        );
    };

    let legal_sex: Option<String> = lead.try_get("legal_sex").ok().flatten();
    let gender = match legal_sex.as_deref() {
        Some("female") => "female",
        Some("male") => "male",
        Some("diverse") | Some("no_entry") => "diverse",
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Lead is missing legal_sex; cannot convert to patient",
            );
        }
    };

    let intake_model: String = lead
        .try_get("intake_model")
        .unwrap_or_else(|_| "legacy".to_string());
    let prospect_patient_id: Option<Uuid> = lead.try_get("prospect_patient_id").ok().flatten();
    if intake_model == "patient_first" && prospect_patient_id.is_none() {
        return err(
            StatusCode::CONFLICT,
            "Patient-first lead requires a prospect patient before conversion",
        );
    }
    let activation_patient_id = match intake_model.as_str() {
        "patient_first" => prospect_patient_id,
        _ => None,
    };
    if let Some(prospect_id) = activation_patient_id {
        let existing = match sqlx::query_scalar::<_, String>(
            "SELECT lifecycle_status FROM patients WHERE id = $1",
        )
        .bind(prospect_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(status) => {
                status.is_some_and(|status| matches!(status.as_str(), "active" | "inactive"))
            }
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, "load lifecycle for conversion");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if existing
            && let Err(response) = require_repeat_patient_access(&state, &auth, prospect_id).await
        {
            return response;
        }
    }

    let first_name = [
        lead.try_get::<String, _>("first_name").unwrap_or_default(),
        lead.try_get::<Option<String>, _>("middle_name")
            .unwrap_or_default()
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|value| !value.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let last_name = [
        lead.try_get::<String, _>("last_name").unwrap_or_default(),
        lead.try_get::<Option<String>, _>("suffix")
            .unwrap_or_default()
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|value| !value.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let email: Option<String> = lead.try_get("email").ok().flatten();
    let email_consent: Option<bool> = lead.try_get("email_consent").ok().flatten();
    let phone: Option<String> = lead.try_get("phone").ok().flatten();
    let phones: Value = lead.try_get("phones").unwrap_or_else(|_| json!([]));
    let whatsapp_number: Option<String> = lead.try_get("whatsapp_number").ok().flatten();
    let whatsapp_consent: Option<bool> = lead.try_get("whatsapp_consent").ok().flatten();
    let lead_country: Option<String> = lead.try_get("country").ok().flatten();
    let country = patient_country(lead_country.as_deref());
    let primary_language: Option<String> = lead.try_get("primary_language").ok().flatten();
    let locale: Option<String> = lead.try_get("locale").ok().flatten();
    let languages: Vec<String> =
        converted_patient_languages(primary_language.as_deref(), locale.as_deref());
    let has_insurance: Option<bool> = lead.try_get("has_insurance").ok().flatten();
    let explicit_insurance_type: Option<String> = lead
        .try_get::<Option<String>, _>("insurance_type")
        .ok()
        .flatten();
    let insurance_type = match has_insurance {
        Some(false) => Some("self_pay".to_string()),
        Some(true) => explicit_insurance_type
            .or_else(|| (country.as_deref() != Some("Germany")).then(|| "foreign".to_string())),
        None => explicit_insurance_type,
    };
    let insurance_provider: Option<String> = lead
        .try_get::<Option<String>, _>("insurance_provider")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let insurance_number: Option<String> = lead
        .try_get::<Option<String>, _>("insurance_number")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let trusted_contact_name: Option<String> = lead
        .try_get::<Option<String>, _>("trusted_contact_name")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let trusted_contact_phone: Option<String> = lead
        .try_get::<Option<String>, _>("trusted_contact_phone")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let trusted_contact_email: Option<String> = lead
        .try_get::<Option<String>, _>("trusted_contact_email")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let trusted_contact_relation: Option<String> = lead
        .try_get::<Option<String>, _>("trusted_contact_relation")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let trusted_contact_birth_date: Option<NaiveDate> =
        lead.try_get("trusted_contact_birth_date").ok().flatten();
    let trusted_contact_address: Option<String> = lead
        .try_get::<Option<String>, _>("trusted_contact_address")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let stored_trusted_contacts = lead
        .try_get::<Value, _>("trusted_contacts")
        .unwrap_or_else(|_| json!([]));
    let trusted_contacts = if stored_trusted_contacts
        .as_array()
        .is_some_and(|contacts| !contacts.is_empty())
    {
        stored_trusted_contacts
    } else if let Some(name) = trusted_contact_name.as_ref() {
        json!([{
            "id": lead_id,
            "name": name,
            "phone": trusted_contact_phone,
            "email": trusted_contact_email,
            "relation": trusted_contact_relation,
            "birth_date": trusted_contact_birth_date.map(|value| value.to_string()),
            "address": trusted_contact_address,
        }])
    } else {
        json!([])
    };
    let (emergency_contact_name, emergency_contact_phone, emergency_contact_relation) =
        emergency_contact_for_patient(
            &trusted_contacts,
            (
                trusted_contact_name.clone(),
                trusted_contact_phone.clone(),
                trusted_contact_relation.clone(),
            ),
        );
    let address_supplement: Option<String> = lead.try_get("address_supplement").ok().flatten();
    let street_address: Option<String> = lead.try_get("street_address").ok().flatten();
    let city: Option<String> = lead.try_get("city").ok().flatten();
    let zip_code: Option<String> = lead.try_get("zip_code").ok().flatten();
    let lead_notes: Option<String> = lead.try_get("notes").ok().flatten();
    let wizard_state: Value = lead.try_get("wizard_state").unwrap_or_else(|_| json!({}));
    let nationality = lead_nationality(&lead, &wizard_state);
    let identity_document = match load_staff_identity_document(&mut tx, lead_id, &wizard_state)
        .await
    {
        Ok(document) => document,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load identity document for conversion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let passport_expiry = identity_document.valid_until;
    let selected_work_type_ids = wizard_state
        .get("selected_specialization_work_type_ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|value| Uuid::parse_str(value).ok())
        .collect::<Vec<_>>();
    let selected_work_types = if selected_work_type_ids.is_empty() {
        json!([])
    } else {
        match sqlx::query_scalar::<_, Value>(
            r#"SELECT COALESCE(
                     jsonb_agg(
                         jsonb_build_object(
                             'id', wt.id,
                             'code', wt.code,
                             'name_de', wt.name_de,
                             'name_ru', wt.name_ru,
                             'name_en', wt.name_en,
                             'name_es', wt.name_es,
                             'duration_hours', wt.duration_hours,
                             'min_price_eur', wt.min_price_eur,
                             'max_price_eur', wt.max_price_eur,
                             'specialization_ids', COALESCE((
                                 SELECT jsonb_agg(assignment.specialization_id ORDER BY assignment.specialization_id)
                                 FROM medical_specialization_work_type_assignments assignment
                                 WHERE assignment.work_type_id = wt.id
                             ), '[]'::jsonb)
                         )
                         ORDER BY wt.sort_order, wt.name_de, wt.id
                     ),
                     '[]'::jsonb
                 )
               FROM medical_specialization_work_types wt
               WHERE wt.id = ANY($1::uuid[])
                 AND wt.deleted_at IS NULL"#,
        )
        .bind(&selected_work_type_ids)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(items) => items,
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, "load selected work types for lead conversion");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    };
    let requested_work_type_language = wizard_state
        .get("cost_estimate_additional_language")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let lead_snapshot: Value = lead.try_get("lead_snapshot").unwrap_or_else(|_| json!({}));
    let snapshot_value = |key: &str| lead_snapshot.get(key).cloned().unwrap_or(Value::Null);
    let consent_given = |column: &str, cabinet_key: &str| -> Value {
        let staff = snapshot_value(column).as_bool().unwrap_or(false);
        let cabinet = readiness.payload["cabinet_consents"][cabinet_key]
            .as_bool()
            .unwrap_or(false);
        json!(staff || cabinet)
    };
    let consent_way = |column: &str, cabinet_key: &str| -> Value {
        let cabinet = &readiness.payload["cabinet_consents"];
        if cabinet[cabinet_key].as_bool().unwrap_or(false) {
            let recorded = &cabinet[format!("{cabinet_key}_recorded").as_str()];
            if recorded.is_object() {
                json!({ "via": "staff", "how": recorded["how"], "note": recorded["note"] })
            } else {
                json!({ "via": "cabinet" })
            }
        } else if snapshot_value(column).as_bool().unwrap_or(false) {
            json!({ "via": "paper" })
        } else {
            Value::Null
        }
    };
    let source: Option<String> = lead.try_get("source").ok().flatten();
    let intake_source: Option<String> = lead.try_get("intake_source").ok().flatten();
    let flow: Option<String> = lead.try_get("flow").ok().flatten();
    let lead_type = lead_type_from_origin(
        false,
        intake_source.as_deref(),
        source.as_deref(),
        flow.as_deref(),
    );
    let intake_profile = json!({
        "lead_type": lead_type,
        "source": source,
        "intake_source": intake_source,
        "flow": flow,
        "locale": locale,
        "primary_language": primary_language,
        "country": snapshot_value("country"),
        "state": snapshot_value("state"),
        "submitted_at": lead
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("submitted_at")
            .unwrap_or_default()
            .map(|value| value.to_rfc3339()),
        "email": email.clone(),
        "email_consent": email_consent,
        "phone": phone.clone(),
        "phones": phones.clone(),
        "primary_phone_type": snapshot_value("primary_phone_type"),
        "whatsapp_number": whatsapp_number.clone(),
        "whatsapp_consent": whatsapp_consent,
        "needs_interpreter": lead.try_get::<Option<bool>, _>("needs_interpreter").unwrap_or_default(),
        "location": lead.try_get::<Option<String>, _>("location").unwrap_or_default(),
        "location_detailed": lead.try_get::<Option<String>, _>("location_detailed").unwrap_or_default(),
        "preferred_location": lead.try_get::<Option<String>, _>("preferred_location").unwrap_or_default(),
        "visit_timing": lead.try_get::<Option<String>, _>("visit_timing").unwrap_or_default(),
        "wants_membership": lead.try_get::<Option<bool>, _>("wants_membership").unwrap_or_default(),
        "selected_program": lead.try_get::<Option<String>, _>("selected_program").unwrap_or_default(),
        "can_travel": lead.try_get::<Option<bool>, _>("can_travel").unwrap_or_default(),
        "has_medical_records": lead.try_get::<Option<String>, _>("has_medical_records").unwrap_or_default(),
        "records_in_accepted_language": lead.try_get::<Option<bool>, _>("records_in_accepted_language").unwrap_or_default(),
        "has_travel_documents": lead.try_get::<Option<bool>, _>("has_travel_documents").unwrap_or_default(),
        "currently_in_treatment": lead.try_get::<Option<bool>, _>("currently_in_treatment").unwrap_or_default(),
        "has_health_risk_for_travel": lead.try_get::<Option<bool>, _>("has_health_risk_for_travel").unwrap_or_default(),
        "services": lead.try_get::<Vec<String>, _>("services").unwrap_or_default(),
        "service_comments": wizard_state.get("service_comments").cloned().unwrap_or_else(|| json!({})),
        "primary_concern_text": snapshot_value("primary_concern_text"),
        "additional_concerns": snapshot_value("additional_concerns"),
        "requested_specialties": snapshot_value("requested_specialties"),
        "selected_work_types": selected_work_types,
        "cost_estimate_additional_language": requested_work_type_language.clone(),
        "program_date_from": wizard_state.get("program_date_from").cloned().unwrap_or(Value::Null),
        "program_date_to": wizard_state.get("program_date_to").cloned().unwrap_or(Value::Null),
        "nationality": nationality.clone(),
        "passport_expiry": passport_expiry.map(|value| value.to_string()),
        "passport_number": identity_document.number.clone(),
        "id_document_type": identity_document.document_type.clone(),
        "id_issuing_authority": identity_document.issuing_authority.clone(),
        "id_issuing_country": identity_document.issuing_country.clone(),
        "id_issued_on": identity_document.issued_on.map(|value| value.to_string()),
        "notes": lead_notes.clone(),
        "has_insurance": has_insurance,
        "insurance_covers_germany": lead.try_get::<Option<String>, _>("insurance_covers_germany").unwrap_or_default(),
        "message": lead.try_get::<Option<String>, _>("message").unwrap_or_default(),
        "consent_automated_contact": snapshot_value("consent_automated_contact"),
        "consent_healthcare": consent_given("consent_healthcare", "healthcare"),
        "consent_opt_out": snapshot_value("consent_opt_out"),
        "consent_privacy_practices": consent_given("consent_privacy_practices", "privacy_practices"),
        "consent_healthcare_way": consent_way("consent_healthcare", "healthcare"),
        "consent_privacy_practices_way": consent_way("consent_privacy_practices", "privacy_practices"),
        "discovery_source": wizard_state.get("discovery_source").cloned().unwrap_or(Value::Null),
        "discovery_source_other": wizard_state.get("discovery_source_other").cloned().unwrap_or(Value::Null),
        "referrer": wizard_state.get("referrer").cloned().unwrap_or(Value::Null),
        "trusted_contact": {
            "name": trusted_contact_name.clone(),
            "phone": trusted_contact_phone.clone(),
            "email": trusted_contact_email.clone(),
            "relation": trusted_contact_relation.clone(),
            "birth_date": trusted_contact_birth_date.map(|value| value.to_string()),
            "address": trusted_contact_address.clone(),
        },
        "trusted_contacts": trusted_contacts.clone(),
    });
    let contacts = lead_patient_contacts(
        email.as_deref(),
        email_consent,
        phone.as_deref(),
        &phones,
        whatsapp_number.as_deref(),
        whatsapp_consent,
    );
    let phone_secondary = contacts
        .iter()
        .find(|contact| contact.contact_kind == "phone" && !contact.is_primary)
        .map(|contact| contact.value.as_str());

    let enhanced_check_required = match crate::routes::lead_enhanced_check::enhanced_check_triggers(
        &mut tx, lead_id,
    )
    .await
    {
        Ok(check) => check.required,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load lead enhanced check for conversion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let legal_checks = readiness
        .payload
        .get("legal_checks")
        .unwrap_or(&readiness.payload["checks"]);
    let legal_passed = |key: &str| {
        legal_checks.as_array().is_some_and(|checks| {
            checks
                .iter()
                .any(|check| check["key"] == key && check["passed"] == true)
        })
    };
    let legal_status = json!({
        "dsgvo_signed": legal_passed("dsgvo_document_signed"),
        "confidentiality_release_signed": legal_passed("confidentiality_release_signed"),
        "identity_verified": legal_passed("identity_document_verified"),
        "document_pack_complete": legal_passed("dsgvo_document_signed") && legal_passed("confidentiality_release_signed") && legal_passed("identity_document_verified"),
        "compliance_completed": legal_passed("compliance_completed"),
        "contract_status": if legal_passed("contract_signed") { "signed" } else { "unsigned" },
        "demo_onboarding": readiness.payload.get("demo_onboarding"),
        "aml_enhanced_due_diligence_required": enhanced_check_required,
        "aml_enhanced_due_diligence": wizard_state
            .get("aml_enhanced_due_diligence")
            .cloned()
            .unwrap_or_else(|| json!({})),
        "notes": null,
    });

    let mut repeat_legal_status = legal_status.clone();
    if !aml_form_has_answers(&repeat_legal_status["aml_enhanced_due_diligence"]) {
        repeat_legal_status["aml_enhanced_due_diligence"] = json!({});
    }

    let (patient_id, pid) = match activation_patient_id {
        Some(prospect_id) => {
            let patient_lifecycle = match sqlx::query(
                "SELECT patient_id, lifecycle_status FROM patients WHERE id = $1 FOR UPDATE",
            )
            .bind(prospect_id)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(Some(row)) => row,
                Ok(None) => {
                    return err(StatusCode::CONFLICT, "Prospect patient no longer exists");
                }
                Err(e) => {
                    tracing::error!(error = %e, patient_id = %prospect_id, "lock prospect patient");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            let lifecycle_status: String = patient_lifecycle
                .try_get("lifecycle_status")
                .unwrap_or_default();
            let activated_pid = if lifecycle_status == "prospective" {
                match sqlx::query_scalar::<_, String>(
                    r#"UPDATE patients
                       SET first_name = $2, last_name = $3, birth_date = $4, gender = $5,
                           email = $6, phone_primary = $7, phone_secondary = $8,
                           residence_country = $9, languages = $10,
                           address_supplement = $33,
                           address_street = $11, address_city = $12, address_zip = $13,
                           address_country = $14, insurance_provider = $15,
                           insurance_number = $16, insurance_type = $17,
                           emergency_contact_name = $18, emergency_contact_phone = $19,
                           emergency_contact_relation = $20, intake_profile = $21,
                           legal_status = (COALESCE(legal_status, '{}'::jsonb) || $22::jsonb)
                               - (CASE WHEN $22::jsonb->>'dsgvo_signed' = 'true'
                                       THEN ARRAY['dsgvo_revoked_at'] ELSE ARRAY[]::text[] END
                                  || CASE WHEN $22::jsonb->>'confidentiality_release_signed' = 'true'
                                          THEN ARRAY['confidentiality_release_revoked_at'] ELSE ARRAY[]::text[] END),
                           notes = COALESCE(NULLIF(btrim(notes), ''), $23),
                           source_lead_id = $24, lead_snapshot = $25,
                           nationality = $26, passport_expiry = $27,
                           passport_number = COALESCE($28, passport_number),
                           id_document_type = COALESCE($29, id_document_type),
                           id_issuing_authority = COALESCE($30, id_issuing_authority),
                           id_issuing_country = COALESCE($31, id_issuing_country),
                           id_issued_on = COALESCE($32, id_issued_on),
                           lifecycle_status = 'active', is_active = true, updated_at = now()
                       WHERE id = $1 AND lifecycle_status = 'prospective'
                       RETURNING patient_id"#,
                )
                .bind(prospect_id)
                .bind(&first_name)
                .bind(&last_name)
                .bind(birth_date)
                .bind(gender)
                .bind(email)
                .bind(phone.as_deref())
                .bind(phone_secondary)
                .bind(country.as_deref())
                .bind(&languages)
                .bind(street_address)
                .bind(city)
                .bind(zip_code)
                .bind(country.as_deref())
                .bind(insurance_provider)
                .bind(insurance_number)
                .bind(insurance_type)
                .bind(&emergency_contact_name)
                .bind(&emergency_contact_phone)
                .bind(&emergency_contact_relation)
                .bind(&intake_profile)
                .bind(&legal_status)
                .bind(lead_notes.as_deref())
                .bind(lead_id)
                .bind(&lead_snapshot)
                .bind(nationality.as_deref())
                .bind(passport_expiry)
                .bind(identity_document.number.as_deref())
                .bind(identity_document.document_type.as_deref())
                .bind(identity_document.issuing_authority.as_deref())
                .bind(identity_document.issuing_country.as_deref())
                .bind(identity_document.issued_on)
                .bind(address_supplement.as_deref())
                .fetch_optional(&mut *tx)
                .await
                {
                    Ok(Some(value)) => value,
                    Ok(None) => {
                        return err(
                            StatusCode::CONFLICT,
                            "Prospect patient changed concurrently",
                        );
                    }
                    Err(e) => {
                        tracing::error!(error = %e, patient_id = %prospect_id, "activate prospect patient");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            } else if matches!(lifecycle_status.as_str(), "active" | "inactive") {
                match sqlx::query_scalar::<_, String>(
                    r#"UPDATE patients
                       SET lifecycle_status = 'active',
                           is_active = true,
                           -- an active file has no retention clock running
                           inactive_since = NULL,
                           intake_profile = jsonb_set(
                               COALESCE(intake_profile, '{}'::jsonb),
                               '{lead_intakes}',
                               CASE
                                   WHEN jsonb_typeof(intake_profile->'lead_intakes') = 'array'
                                   THEN intake_profile->'lead_intakes'
                                   ELSE '[]'::jsonb
                               END
                                   || jsonb_build_array(jsonb_build_object(
                                       'lead_id', $2,
                                       'captured_at', now(),
                                       'profile', $3::jsonb,
                                       'snapshot', $4::jsonb
                                   )),
                               true
                           ),
                           -- Only a real renewed signature ends a revocation;
                           -- DEV test onboarding preserves these markers.
                           -- The record's notes and AML data stay: only this lead's own
                           -- AML data are added, and a required check stays required.
                           legal_status = (COALESCE(legal_status, '{}'::jsonb)
                                   || ($5::jsonb - 'notes' - 'aml_enhanced_due_diligence'
                                       - 'aml_enhanced_due_diligence_required')
                                   || CASE WHEN $5::jsonb->'aml_enhanced_due_diligence' <> '{}'::jsonb
                                           THEN jsonb_build_object('aml_enhanced_due_diligence',
                                                $5::jsonb->'aml_enhanced_due_diligence')
                                           ELSE '{}'::jsonb END
                                   || jsonb_build_object('aml_enhanced_due_diligence_required',
                                        COALESCE((legal_status->>'aml_enhanced_due_diligence_required')::boolean, false)
                                        OR COALESCE(($5::jsonb->>'aml_enhanced_due_diligence_required')::boolean, false)))
                               - (CASE WHEN $5::jsonb->>'dsgvo_signed' = 'true'
                                       THEN ARRAY['dsgvo_revoked_at'] ELSE ARRAY[]::text[] END
                                  || CASE WHEN $5::jsonb->>'confidentiality_release_signed' = 'true'
                                          THEN ARRAY['confidentiality_release_revoked_at'] ELSE ARRAY[]::text[] END),
                           notes = COALESCE(NULLIF(btrim(notes), ''), $6),
                           nationality = COALESCE($7, nationality),
                           passport_expiry = COALESCE($8, passport_expiry),
                           passport_number = COALESCE($9, passport_number),
                           id_document_type = COALESCE($10, id_document_type),
                           id_issuing_authority = COALESCE($11, id_issuing_authority),
                           id_issuing_country = COALESCE($12, id_issuing_country),
                           id_issued_on = COALESCE($13, id_issued_on),
                           address_supplement = COALESCE($14, address_supplement),
                           updated_at = now()
                       WHERE id = $1 AND lifecycle_status IN ('active', 'inactive')
                       RETURNING patient_id"#,
                )
                .bind(prospect_id)
                .bind(lead_id)
                .bind(&intake_profile)
                .bind(&lead_snapshot)
                .bind(&repeat_legal_status)
                .bind(lead_notes.as_deref())
                .bind(nationality.as_deref())
                .bind(passport_expiry)
                .bind(identity_document.number.as_deref())
                .bind(identity_document.document_type.as_deref())
                .bind(identity_document.issuing_authority.as_deref())
                .bind(identity_document.issuing_country.as_deref())
                .bind(identity_document.issued_on)
                .bind(address_supplement.as_deref())
                .fetch_optional(&mut *tx)
                .await
                {
                    Ok(Some(value)) => value,
                    Ok(None) => {
                        return err(
                            StatusCode::CONFLICT,
                            "Attached patient changed concurrently",
                        );
                    }
                    Err(e) => {
                        tracing::error!(error = %e, patient_id = %prospect_id, "activate attached patient");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            } else {
                return err(
                    StatusCode::CONFLICT,
                    "Patient is not convertible from this lead",
                );
            };
            (prospect_id, activated_pid)
        }
        None => {
            let seq: i64 = match sqlx::query_scalar::<_, i64>(r#"SELECT nextval('patient_id_seq')"#)
                .fetch_one(&mut *tx)
                .await
            {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, lead_id = %lead_id, "allocate patient id");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            let pid = format!("P-{}-{:04}", crate::app_time::today().format("%Y%m%d"), seq);
            let inserted = match sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender,
                                         email, phone_primary, phone_secondary, residence_country,
                                         languages, address_supplement, address_street, address_city, address_zip,
                                         address_country, insurance_provider, insurance_number,
                                         insurance_type, emergency_contact_name, emergency_contact_phone,
                                         emergency_contact_relation, intake_profile, legal_status, notes,
                                         source_lead_id, lead_snapshot, created_by,
                                         nationality, passport_expiry, passport_number,
                                         id_document_type, id_issuing_authority,
                                         id_issuing_country, id_issued_on)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $34, $11, $12, $13, $14,
                           $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26,
                           $27, $28, $29, $30, $31, $32, $33)
                   RETURNING id"#,
            )
            .bind(&pid)
            .bind(&first_name)
            .bind(&last_name)
            .bind(birth_date)
            .bind(gender)
            .bind(email)
            .bind(phone.as_deref())
            .bind(phone_secondary)
            .bind(country.as_deref())
            .bind(&languages)
            .bind(street_address)
            .bind(city)
            .bind(zip_code)
            .bind(country.as_deref())
            .bind(insurance_provider)
            .bind(insurance_number)
            .bind(insurance_type)
            .bind(&emergency_contact_name)
            .bind(&emergency_contact_phone)
            .bind(&emergency_contact_relation)
            .bind(intake_profile)
            .bind(legal_status)
            .bind(lead_notes.as_deref())
            .bind(lead_id)
            .bind(lead_snapshot)
            .bind(auth.user_id)
            .bind(nationality)
            .bind(passport_expiry)
            .bind(identity_document.number.as_deref())
            .bind(identity_document.document_type.as_deref())
            .bind(identity_document.issuing_authority.as_deref())
            .bind(identity_document.issuing_country.as_deref())
            .bind(identity_document.issued_on)
            .bind(address_supplement.as_deref())
            .fetch_one(&mut *tx)
            .await
            {
                Ok(id) => id,
                Err(e) => {
                    tracing::error!(error = %e, "create patient from lead");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            (inserted, pid)
        }
    };
    if let Err(error) =
        crate::routes::lead_payer::carry_over_to_patient(&mut tx, lead_id, patient_id, true).await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "carry over citizenships and payer declaration");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) =
        crate::routes::lead_payer_link::revoke_for_conversion(&mut tx, lead_id, auth.user_id).await
    {
        tracing::error!(error = %error, lead_id = %lead_id, "revoke payer link on conversion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(response) = transfer_lead_contacts_and_relations_in_tx(
        &mut tx,
        lead_id,
        patient_id,
        auth.user_id,
        &contacts,
        &trusted_contacts,
    )
    .await
    {
        return response;
    }

    let previous_status: String = lead.try_get("qualification_status").unwrap_or_default();
    if let Err(response) = transfer_lead_artifacts_in_tx(
        &mut tx,
        &LeadConversionTransfer {
            lead_id,
            patient_id,
            actor_id: auth.user_id,
            pid: &pid,
            previous_status: &previous_status,
            lead_notes: lead_notes.as_deref(),
            selected_work_type_ids: &selected_work_type_ids,
            requested_work_type_language: requested_work_type_language.as_deref(),
            email_consent,
            whatsapp_consent,
            demo_onboarding: readiness.payload.get("demo_onboarding"),
        },
    )
    .await
    {
        return response;
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "commit lead conversion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let order_ids = match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM orders WHERE source_lead_id = $1",
    )
    .bind(lead_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(order_ids) => order_ids,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load converted lead orders after conversion");
            Vec::new()
        }
    };
    for order_id in order_ids {
        if let Err(response) =
            crate::routes::orders::ensure_created_order_state(&state, order_id, auth.user_id).await
        {
            tracing::error!(order_id=%order_id, status=%response.status(), "failed to initialize converted order");
        }
        if let Err(error) =
            crate::routes::orders::carry_lead_needs_into_order_planning(&state, order_id, lead_id)
                .await
        {
            tracing::error!(error = %error, order_id = %order_id, lead_id = %lead_id, "failed to carry lead needs into order planning");
        }
        if crate::routes::workflow_checklists::ensure_default_order_workflow(
            &state,
            order_id,
            Some(auth.user_id),
        )
        .await
        .is_err()
        {
            tracing::error!(lead_id = %lead_id, patient_id = %patient_id, order_id = %order_id, "failed to create default order workflow after conversion");
        }
    }

    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.converted",
        lead_id,
        json!({
            "patient_id": patient_id,
            "patient_pid": pid.clone(),
        }),
    )
    .await;
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.created",
        patient_id,
        json!({
            "patient_pid": pid.clone(),
            "source_lead_id": lead_id,
        }),
    )
    .await;

    tracing::info!(by = %auth.user_id, lead = %lead_id, patient = %patient_id, "Lead converted to patient");

    Json(json!({
        "patient_id": patient_id,
        "patient_pid": pid,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct WizardConvertLeadRequest {
    pub(super) confirmed: bool,
}

pub(super) async fn wizard_convert_lead(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<WizardConvertLeadRequest>,
) -> axum::response::Response {
    if !body.confirmed {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Lead conversion must be explicitly confirmed",
        );
    }
    convert_lead(State(state), Extension(auth), Path(lead_id)).await
}
