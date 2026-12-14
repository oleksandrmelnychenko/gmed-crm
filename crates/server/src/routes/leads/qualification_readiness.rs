use super::*;

pub(super) const COST_ESTIMATE_WORK_TYPES_MISSING: &str = "Medical work types are not selected";

pub(super) const SELF_DISCLOSURE_UNSIGNED: &str = "Patient form is not signed";

pub(super) fn lead_cost_estimate_work_types_selected(wizard_state: &Value) -> bool {
    wizard_state
        .get("selected_specialization_work_type_ids")
        .or_else(|| wizard_state.get("selectedSpecializationWorkTypeIds"))
        .and_then(Value::as_array)
        .is_some_and(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .any(|id| Uuid::parse_str(id.trim()).is_ok())
        })
}

#[derive(Default)]
pub(super) struct LeadConversionReadinessInput {
    pub(super) qualification_status: String,
    pub(super) compliance_status: String,
    pub(super) converted_patient_id: Option<Uuid>,
    pub(super) date_of_birth: Option<NaiveDate>,
    pub(super) legal_sex: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) street_address: Option<String>,
    pub(super) city: Option<String>,
    pub(super) zip_code: Option<String>,
    pub(super) address_country: Option<String>,
    pub(super) requested_specialties: Value,
    pub(super) consent_privacy_practices: bool,
    pub(super) consent_healthcare: bool,
    pub(super) cabinet_consent_privacy: bool,
    pub(super) cabinet_consent_healthcare: bool,
    pub(super) cabinet_consent_privacy_recorded: Value,
    pub(super) cabinet_consent_healthcare_recorded: Value,
    pub(super) identity_document_verified: bool,
    pub(super) dsgvo_document_signed: bool,
    pub(super) confidentiality_release_signed: bool,
    pub(super) enhanced_due_diligence_required: bool,
    pub(super) enhanced_due_diligence_document_generated: bool,
    pub(super) enhanced_due_diligence_document_signed: bool,
    pub(super) payer_gwg_sheet_unsigned: bool,
    pub(super) contract_signed: bool,
    pub(super) contract_terminated: bool,
    pub(super) framework_document_generated: bool,
    pub(super) order_exists: bool,
    pub(super) order_service_ready: bool,
    pub(super) order_document_generated: bool,
    pub(super) order_cost_estimate_document_generated: bool,
    pub(super) order_signed_patient: bool,
    pub(super) order_signed_agency: bool,
    pub(super) quote_accepted: bool,
    pub(super) cost_estimate_catalog_available: bool,
    pub(super) cost_estimate_work_types_selected: bool,
    pub(super) cost_estimate_document_generated: bool,
    pub(super) prepayment_ready: bool,
    pub(super) debt_attention: bool,
    pub(super) debt_attention_reason: Option<String>,
    pub(super) package_covered: bool,
    pub(super) payer: crate::routes::lead_payer::PayerReadiness,
    pub(super) risk_assessment_held: bool,
    pub(super) guardian_contact_present: bool,
    pub(super) self_disclosure: crate::lead_self_disclosure::Status,
    pub(super) contract_details_missing: Vec<String>,
    pub(super) sanctions_confirmed: bool,
    pub(super) uncounted_parents_unacknowledged: Vec<String>,
}

pub(super) const ADDRESS_COUNTRY_MISSING: &str = "Address country is missing";

pub(super) fn evaluate_lead_conversion_readiness(
    input: &LeadConversionReadinessInput,
) -> LeadConversionReadiness {
    let lead_qualified = input.qualification_status == "qualified";
    let compliance_signed = input.compliance_status == "signed";
    let compliance_completed = compliance_signed && !input.payer_gwg_sheet_unsigned;
    let birth_date_present = input.date_of_birth.is_some();
    let legal_sex_present = input.legal_sex.as_deref().is_some_and(is_valid_legal_sex);
    let primary_contact_present = input
        .email
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || input
            .phone
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        || (input.guardian_contact_present
            && is_minor_on(input.date_of_birth, crate::app_time::today()));
    let address_present = [&input.street_address, &input.city, &input.zip_code]
        .into_iter()
        .all(|value| {
            value
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
        });
    let address_ready = !input.consent_healthcare || address_present;
    let address_country_present = input
        .address_country
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    let specialties_present = match &input.requested_specialties {
        Value::Array(items) => items.iter().any(|value| match value {
            Value::String(value) => !value.trim().is_empty(),
            Value::Object(_) => true,
            _ => false,
        }),
        Value::Object(items) => !items.is_empty(),
        _ => false,
    };
    let master_data_ready =
        birth_date_present && legal_sex_present && primary_contact_present && address_ready;
    let medical_ready = true;
    let service_ready = specialties_present;
    let self_disclosure_ready = !input.self_disclosure.required || input.self_disclosure.signed;
    let uncounted_parents_acknowledged = input.uncounted_parents_unacknowledged.is_empty();
    let documents_ready = compliance_completed
        && !input.sanctions_confirmed
        && uncounted_parents_acknowledged
        && !input.risk_assessment_held
        && input.consent_privacy_practices
        && input.consent_healthcare
        && input.identity_document_verified
        && input.dsgvo_document_signed
        && input.confidentiality_release_signed
        && (!input.enhanced_due_diligence_required
            || (input.enhanced_due_diligence_document_generated
                && input.enhanced_due_diligence_document_signed))
        && self_disclosure_ready
        && input.payer.ready_for_conversion();
    let cost_estimate_ready = !input.cost_estimate_catalog_available
        || (input.cost_estimate_work_types_selected && input.cost_estimate_document_generated);
    let commercial_ready = input.contract_signed
        && input.framework_document_generated
        && input.order_exists
        && input.order_service_ready
        && input.order_document_generated
        && (input.package_covered || input.order_cost_estimate_document_generated)
        && input.order_signed_patient
        && input.order_signed_agency
        && (input.package_covered || input.quote_accepted)
        && (input.package_covered || cost_estimate_ready);

    let risk_assessment_released = !input.risk_assessment_held;
    let mut checks = vec![
        json!({
            "key": "sanctions_clear",
            "label": "No confirmed sanctions match",
            "passed": !input.sanctions_confirmed,
            "blocking_for": "qualification",
            "stage": "documents",
        }),
        json!({
            "key": "lead_qualified",
            "label": "Lead qualified",
            "passed": lead_qualified,
            "blocking_for": "conversion",
            "stage": "service",
        }),
        json!({
            "key": "compliance_completed",
            "label": "Compliance completed",
            "passed": compliance_completed,
            "blocking_for": "qualification",
            "stage": "documents",
        }),
        json!({
            "key": "risk_assessment_released",
            "label": "Risk assessment released",
            "passed": risk_assessment_released,
            "blocking_for": "qualification",
            "stage": "documents",
        }),
        json!({
            "key": "birth_date_present",
            "label": "Birth date captured",
            "passed": birth_date_present,
            "blocking_for": "qualification",
            "stage": "master_data",
        }),
        json!({
            "key": "legal_sex_present",
            "label": "Legal sex captured",
            "passed": legal_sex_present,
            "blocking_for": "qualification",
            "stage": "master_data",
        }),
        json!({
            "key": "primary_contact_present",
            "label": "Primary contact available",
            "passed": primary_contact_present,
            "blocking_for": "qualification",
            "stage": "master_data",
        }),
        json!({
            "key": "privacy_consent",
            "label": "Inquiry processing consent given",
            "passed": input.consent_privacy_practices,
            "blocking_for": "qualification",
            "stage": "documents",
        }),
        json!({
            "key": "healthcare_consent",
            "label": "Healthcare consent captured",
            "passed": input.consent_healthcare,
            "blocking_for": "qualification",
            "stage": "documents",
        }),
        json!({
            "key": "address_present",
            "label": "Address captured when healthcare consent exists",
            "passed": address_ready,
            "blocking_for": "conversion",
            "stage": "master_data",
        }),
        json!({
            "key": "address_country_present",
            "label": "Address country captured",
            "passed": address_country_present,
            "blocking_for": "conversion",
            "stage": "master_data",
            "field": "country",
        }),
        json!({
            "key": "specialties_present",
            "label": "Requested specialty selected",
            "passed": specialties_present,
            "blocking_for": "conversion",
            "stage": "service",
        }),
        json!({
            "key": "identity_document_verified",
            "label": "Identity document verified",
            "passed": input.identity_document_verified,
            "blocking_for": "conversion",
            "stage": "documents",
        }),
        json!({
            "key": "dsgvo_document_signed",
            "label": "DSGVO document signed",
            "passed": input.dsgvo_document_signed,
            "blocking_for": "conversion",
            "stage": "documents",
        }),
        json!({
            "key": "self_disclosure_signed",
            "label": "Patient form signed (first onboarding of a new patient)",
            "passed": self_disclosure_ready,
            "required": input.self_disclosure.required,
            "blocking_for": "conversion",
            "stage": "documents",
        }),
        json!({
            "key": "confidentiality_release_signed",
            "label": "Confidentiality release signed",
            "passed": input.confidentiality_release_signed,
            "blocking_for": "conversion",
            "stage": "documents",
        }),
        json!({
            "key": "enhanced_due_diligence_document_generated",
            "label": "Enhanced due diligence documented when required",
            "passed": !input.enhanced_due_diligence_required
                || input.enhanced_due_diligence_document_generated,
            "blocking_for": "conversion",
            "stage": "documents",
        }),
        json!({
            "key": "enhanced_due_diligence_document_signed",
            "label": "Enhanced due diligence document signed when required",
            "passed": !input.enhanced_due_diligence_required
                || input.enhanced_due_diligence_document_signed,
            "blocking_for": "conversion",
            "stage": "documents",
        }),
        json!({
            "key": "contract_signed",
            "label": "Framework contract signed",
            "passed": input.contract_signed,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "framework_document_generated",
            "label": "Framework contract document generated",
            "passed": input.framework_document_generated,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "order_exists",
            "label": "Order created",
            "passed": input.order_exists,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "order_service_ready",
            "label": "Order service configured",
            "passed": input.order_service_ready,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "order_document_generated",
            "label": "Order document generated",
            "passed": input.order_document_generated,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "order_cost_estimate_document_generated",
            "label": "Order cost estimate document generated",
            "passed": input.package_covered || input.order_cost_estimate_document_generated,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "order_signed_patient",
            "label": "Order signed by customer",
            "passed": input.order_signed_patient,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "order_signed_agency",
            "label": "Order signed by agency",
            "passed": input.order_signed_agency,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "quote_accepted",
            "label": "Quote accepted",
            "passed": input.package_covered || input.quote_accepted,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "cost_estimate_document_generated",
            "label": "Cost estimate document generated",
            "passed": cost_estimate_ready,
            "blocking_for": "conversion",
            "stage": "commercial",
        }),
        json!({
            "key": "debt_clear",
            "label": "No overdue invoices",
            "passed": !input.debt_attention,
            "blocking_for": null,
            "stage": "commercial",
        }),
        json!({
            "key": "prepayment_ready",
            "label": "Required prepayment received",
            "passed": input.prepayment_ready,
            "blocking_for": null,
            "stage": "commercial",
        }),
    ];
    if !uncounted_parents_acknowledged {
        checks.push(json!({
            "key": "uncounted_parents_acknowledged",
            "label": "Parent who is not counted acknowledged by the CEO or Sales",
            "passed": false,
            "blocking_for": "conversion",
            "stage": "documents",
            "names": input.uncounted_parents_unacknowledged,
        }));
    }

    let mut qualification_reasons = Vec::new();
    if input.sanctions_confirmed {
        qualification_reasons.push(SANCTIONS_CONFIRMED.to_string());
    }
    if !compliance_signed {
        qualification_reasons.push("Compliance is not signed yet".to_string());
    }
    if input.payer_gwg_sheet_unsigned {
        qualification_reasons.push("Payer GwG sheet is not signed".to_string());
    }
    if !birth_date_present {
        qualification_reasons.push("Birth date is missing".to_string());
    }
    if !legal_sex_present {
        qualification_reasons.push("Legal sex is missing".to_string());
    }
    if !primary_contact_present {
        qualification_reasons.push("Email or phone is required".to_string());
    }
    if !input.consent_privacy_practices {
        qualification_reasons.push("Privacy practices consent is missing".to_string());
    }
    if !input.consent_healthcare {
        qualification_reasons.push("Healthcare consent is missing".to_string());
    }
    if !risk_assessment_released {
        qualification_reasons.push("Risk assessment waits for a staff decision".to_string());
    }

    let qualification_ready = qualification_reasons.is_empty();
    let mut conversion_reasons = qualification_reasons.clone();
    if !lead_qualified {
        conversion_reasons.push("Lead must be qualified before conversion".to_string());
    }
    if input.consent_healthcare && !address_present {
        conversion_reasons.push("Complete street, city and postal code".to_string());
    }
    if !address_country_present {
        conversion_reasons.push(ADDRESS_COUNTRY_MISSING.to_string());
    }
    if !specialties_present {
        conversion_reasons.push("Requested specialty is missing".to_string());
    }
    if !input.identity_document_verified {
        conversion_reasons.push("Identity document is not verified".to_string());
    }
    if !input.dsgvo_document_signed {
        conversion_reasons.retain(|reason| reason != "Compliance is not signed yet");
        conversion_reasons.push("Signed DSGVO document is missing".to_string());
    }
    if !input.confidentiality_release_signed {
        conversion_reasons.push("Signed confidentiality release is missing".to_string());
    }
    if !self_disclosure_ready {
        conversion_reasons.push(SELF_DISCLOSURE_UNSIGNED.to_string());
    }
    if input.enhanced_due_diligence_required && !input.enhanced_due_diligence_document_generated {
        conversion_reasons.push("Enhanced due diligence document is missing".to_string());
    } else if input.enhanced_due_diligence_required && !input.enhanced_due_diligence_document_signed
    {
        conversion_reasons.push("Enhanced due diligence document is not signed".to_string());
    }
    input.payer.extend(&mut checks, &mut conversion_reasons);
    if !input.contract_signed {
        if input.contract_terminated {
            conversion_reasons
                .push("Framework contract was terminated; create a new contract".to_string());
        } else {
            conversion_reasons.push("Framework contract is not signed".to_string());
        }
    }
    if !input.framework_document_generated {
        conversion_reasons.push("Framework contract document is missing".to_string());
    }
    if !input.order_exists {
        conversion_reasons.push("Onboarding order is missing".to_string());
    }
    if !input.order_service_ready {
        conversion_reasons.push("Order needs at least one valid service".to_string());
    }
    if !input.order_document_generated {
        conversion_reasons.push("Order document is missing".to_string());
    }
    if !input.package_covered && !input.order_cost_estimate_document_generated {
        conversion_reasons.push("Order cost estimate document is missing".to_string());
    }
    if !input.order_signed_patient {
        conversion_reasons.push("Customer order signature is missing".to_string());
    }
    if !input.order_signed_agency {
        conversion_reasons.push("Agency order signature is missing".to_string());
    }
    if !input.package_covered && !input.quote_accepted {
        conversion_reasons.push("Quote is not accepted".to_string());
    }
    let cost_estimate_required = !input.package_covered && input.cost_estimate_catalog_available;
    if cost_estimate_required && !input.cost_estimate_work_types_selected {
        conversion_reasons.push(COST_ESTIMATE_WORK_TYPES_MISSING.to_string());
    } else if cost_estimate_required && !input.cost_estimate_document_generated {
        conversion_reasons.push("Preliminary cost calculation document is missing".to_string());
    }
    if !input.contract_details_missing.is_empty() {
        conversion_reasons.push(CONTRACT_DETAILS_MISSING.to_string());
    }
    if !uncounted_parents_acknowledged {
        conversion_reasons.push(UNCOUNTED_PARENT_UNACKNOWLEDGED.to_string());
    }
    if input.converted_patient_id.is_some() {
        conversion_reasons.push("Lead is already converted".to_string());
    }
    let conversion_ready = conversion_reasons.is_empty();

    let mut payload = json!({
        "qualification_ready": qualification_ready,
        "conversion_ready": conversion_ready,
        "qualification_reasons": qualification_reasons,
        "blocking_reasons": conversion_reasons,
        "checks": checks,
        "cabinet_consents": {
            "privacy_practices": input.cabinet_consent_privacy,
            "healthcare": input.cabinet_consent_healthcare,
            "privacy_practices_recorded": input.cabinet_consent_privacy_recorded,
            "healthcare_recorded": input.cabinet_consent_healthcare_recorded,
        },
        "steps": [
            { "key": "master_data", "label": "Stammdaten", "ready": master_data_ready },
            { "key": "medical", "label": "Medizinische Merkmale", "ready": medical_ready },
            { "key": "service", "label": "Servicehistorie", "ready": service_ready },
            { "key": "documents", "label": "Unterlagen", "ready": documents_ready },
            { "key": "commercial", "label": "Vertrag & Auftrag", "ready": commercial_ready },
            { "key": "release", "label": "Freigabe", "ready": conversion_ready }
        ],
    });
    if !input.contract_details_missing.is_empty() {
        payload["contract_details_missing"] = json!(input.contract_details_missing);
    }

    LeadConversionReadiness {
        qualification_ready,
        conversion_ready,
        qualification_reasons,
        conversion_reasons,
        payload,
    }
}

pub(super) const CONTRACT_DETAILS_MISSING: &str =
    "Contract details of the representatives are missing";

pub(super) const SANCTIONS_CONFIRMED: &str =
    "Confirmed sanctions match: work with this person is stopped";

pub(super) const UNCOUNTED_PARENT_UNACKNOWLEDGED: &str =
    "A parent who is not counted waits for the acknowledgement of the CEO or Sales";

pub(super) fn recorded_by_staff(row: &sqlx::postgres::PgRow, column: &str) -> Value {
    match row.try_get::<Option<Value>, _>(column).ok().flatten() {
        Some(recorded) if recorded["how"].is_string() => {
            json!({ "how": recorded["how"], "note": recorded["note"] })
        }
        _ => Value::Null,
    }
}

pub(super) fn lead_conversion_readiness_input(
    row: &sqlx::postgres::PgRow,
) -> LeadConversionReadinessInput {
    let wizard_state = row
        .try_get::<Value, _>("wizard_state")
        .unwrap_or_else(|_| json!({}));
    let quote_line_items = row
        .try_get::<Value, _>("quote_line_items")
        .unwrap_or_else(|_| json!([]));
    let order_service_line_items = row
        .try_get::<Value, _>("order_service_line_items")
        .unwrap_or_else(|_| json!([]));
    let quote_matches_order = !readiness_line_signatures(&quote_line_items).is_empty()
        && readiness_line_signatures(&quote_line_items)
            == readiness_line_signatures(&order_service_line_items);
    let cabinet_consent_privacy: bool = row.try_get("cabinet_consent_privacy").unwrap_or(false);
    let cabinet_consent_healthcare: bool =
        row.try_get("cabinet_consent_healthcare").unwrap_or(false);
    LeadConversionReadinessInput {
        qualification_status: row.try_get("qualification_status").unwrap_or_default(),
        compliance_status: row.try_get("compliance_status").unwrap_or_default(),
        converted_patient_id: row.try_get("converted_patient_id").unwrap_or_default(),
        date_of_birth: row.try_get("date_of_birth").unwrap_or_default(),
        legal_sex: row.try_get("legal_sex").unwrap_or_default(),
        email: row.try_get("email").unwrap_or_default(),
        phone: row.try_get("phone").unwrap_or_default(),
        street_address: row.try_get("street_address").unwrap_or_default(),
        city: row.try_get("city").unwrap_or_default(),
        zip_code: row.try_get("zip_code").unwrap_or_default(),
        address_country: row.try_get("country").unwrap_or_default(),
        requested_specialties: row
            .try_get("requested_specialties")
            .unwrap_or_else(|_| json!([])),
        consent_privacy_practices: row.try_get("consent_privacy_practices").unwrap_or(false)
            || cabinet_consent_privacy,
        consent_healthcare: row.try_get("consent_healthcare").unwrap_or(false)
            || cabinet_consent_healthcare,
        cabinet_consent_privacy,
        cabinet_consent_healthcare,
        cabinet_consent_privacy_recorded: recorded_by_staff(
            row,
            "cabinet_consent_privacy_recorded",
        ),
        cabinet_consent_healthcare_recorded: recorded_by_staff(
            row,
            "cabinet_consent_healthcare_recorded",
        ),
        identity_document_verified: row.try_get("identity_document_verified").unwrap_or(false),
        dsgvo_document_signed: row.try_get("dsgvo_document_signed").unwrap_or(false),
        confidentiality_release_signed: row
            .try_get("confidentiality_release_signed")
            .unwrap_or(false),
        enhanced_due_diligence_required: false,
        enhanced_due_diligence_document_generated: row
            .try_get("enhanced_due_diligence_document_generated")
            .unwrap_or(false),
        enhanced_due_diligence_document_signed: row
            .try_get("enhanced_due_diligence_document_signed")
            .unwrap_or(false),
        payer_gwg_sheet_unsigned: row.try_get("payer_gwg_sheet_unsigned").unwrap_or(false),
        contract_signed: row.try_get("contract_signed").unwrap_or(false),
        contract_terminated: false,
        framework_document_generated: row.try_get("framework_document_generated").unwrap_or(false),
        order_exists: row.try_get("order_exists").unwrap_or(false),
        order_service_ready: row.try_get("order_service_ready").unwrap_or(false),
        order_document_generated: row.try_get("order_document_generated").unwrap_or(false),
        order_cost_estimate_document_generated: row
            .try_get("order_cost_estimate_document_generated")
            .unwrap_or(false),
        order_signed_patient: row.try_get("order_signed_patient").unwrap_or(false),
        order_signed_agency: row.try_get("order_signed_agency").unwrap_or(false),
        quote_accepted: row.try_get("quote_accepted").unwrap_or(false) && quote_matches_order,
        cost_estimate_catalog_available: row
            .try_get("cost_estimate_catalog_available")
            .unwrap_or(false),
        cost_estimate_work_types_selected: lead_cost_estimate_work_types_selected(&wizard_state),
        cost_estimate_document_generated: row
            .try_get("cost_estimate_document_generated")
            .unwrap_or(false),
        prepayment_ready: row.try_get("prepayment_ready").unwrap_or(false),
        debt_attention: false,
        debt_attention_reason: None,
        package_covered: false,
        payer: Default::default(),
        risk_assessment_held: false,
        guardian_contact_present: guardian_contact_present(
            &row.try_get::<Value, _>("trusted_contacts")
                .unwrap_or_else(|_| json!([])),
        ),
        self_disclosure: Default::default(),
        contract_details_missing: Vec::new(),
        sanctions_confirmed: row.try_get("sanctions_confirmed").unwrap_or(false),
        uncounted_parents_unacknowledged: Vec::new(),
    }
}

pub(super) fn guardian_contact_present(contacts: &Value) -> bool {
    let has = |contact: &Value, key: &str| {
        contact
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|value| !value.trim().is_empty())
    };
    contacts.as_array().is_some_and(|contacts| {
        contacts.iter().any(|contact| {
            is_parent_or_guardian_relation(contact.get("relation").and_then(Value::as_str))
                && has(contact, "name")
                && (has(contact, "email") || has(contact, "phone"))
        })
    })
}

const LIST_READINESS_CONCURRENCY: usize = 8;

const READINESS_ROW_SQL: &str = r#"SELECT id,
                  intake_model,
                  prospect_patient_id,
                  qualification_status,
                  compliance_status,
                  converted_patient_id,
                  date_of_birth,
                  legal_sex,
                  email,
                  phone,
                  trusted_contacts,
                  street_address,
                  city,
                  zip_code,
                  requested_specialties,
                  country,
                  wizard_state,
                  consent_privacy_practices,
                  consent_healthcare,
                  -- A confirmed sanctions match of the lead (the person, the
                  -- people and the bank screened with it) or of its patient
                  -- record: final, the gate refuses every guarded action.
                  EXISTS (
                      SELECT 1 FROM sanctions_hits h
                      WHERE h.status = 'confirmed'
                        AND (h.lead_id = leads.id
                             OR h.patient_id IN (leads.prospect_patient_id,
                                                 leads.converted_patient_id))
                  ) AS sanctions_confirmed,
                  -- The consents given in the cabinet count like the staff's
                  -- record of a paper consent (owner 2026-10-20): an active
                  -- record of the adult lead, or of a parent / guardian.
                  -- A minor's own login never counts: only a parent's or the
                  -- guardian's record (`access_kind = guardian`).
                  EXISTS (
                      SELECT 1 FROM consent_records cr
                      WHERE cr.lead_id = leads.id
                        AND cr.consent_type = 'lead_inquiry_processing'
                        AND cr.granted AND cr.revoked_at IS NULL
                        AND (cr.expires_at IS NULL OR cr.expires_at > now())
                        AND (cr.context->>'access_kind' = 'guardian'
                             OR cr.context ? 'recorded_by_staff'
                             OR leads.date_of_birth IS NULL
                             OR leads.date_of_birth
                                <= ((now() AT TIME ZONE 'Europe/Berlin')::date - INTERVAL '18 years'))
                  ) AS cabinet_consent_privacy,
                  EXISTS (
                      SELECT 1 FROM consent_records cr
                      WHERE cr.lead_id = leads.id
                        AND cr.consent_type = 'health_data_processing'
                        AND cr.granted AND cr.revoked_at IS NULL
                        AND (cr.expires_at IS NULL OR cr.expires_at > now())
                        AND (cr.context->>'access_kind' = 'guardian'
                             OR cr.context ? 'recorded_by_staff'
                             OR leads.date_of_birth IS NULL
                             OR leads.date_of_birth
                                <= ((now() AT TIME ZONE 'Europe/Berlin')::date - INTERVAL '18 years'))
                  ) AS cabinet_consent_healthcare,
                  -- How the client gave the newest active consent staff
                  -- recorded in the client's form (owner 2026-10-30): the
                  -- wizard and the patient card say «Записал сотрудник ·
                  -- лично» instead of «в кабинете» / «на бумаге».
                  (SELECT cr.context->'recorded_by_staff'
                     FROM consent_records cr
                    WHERE cr.lead_id = leads.id
                      AND cr.consent_type = 'lead_inquiry_processing'
                      AND cr.granted AND cr.revoked_at IS NULL
                      AND (cr.expires_at IS NULL OR cr.expires_at > now())
                    ORDER BY cr.granted_at DESC LIMIT 1) AS cabinet_consent_privacy_recorded,
                  (SELECT cr.context->'recorded_by_staff'
                     FROM consent_records cr
                    WHERE cr.lead_id = leads.id
                      AND cr.consent_type = 'health_data_processing'
                      AND cr.granted AND cr.revoked_at IS NULL
                      AND (cr.expires_at IS NULL OR cr.expires_at > now())
                    ORDER BY cr.granted_at DESC LIMIT 1) AS cabinet_consent_healthcare_recorded,
                  -- Repeat intakes (patient_first) reuse the compliance evidence
                  -- already stored on the patient instead of demanding new copies.
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE (
                              d.lead_id = leads.id
                              OR (leads.prospect_patient_id IS NOT NULL
                                  AND d.patient_id = leads.prospect_patient_id)
                            )
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        AND d.compliance_kind = 'identity'
                        AND d.signed_at IS NOT NULL
                  ) AS identity_document_verified,
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE (
                              d.lead_id = leads.id
                              OR (leads.prospect_patient_id IS NOT NULL
                                  AND d.patient_id = leads.prospect_patient_id)
                            )
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        AND d.compliance_kind = 'dsgvo'
                        AND d.signed_at IS NOT NULL
                        -- After the patient revoked the consent only one signed
                        -- later counts (owner decision 2026-10-12).
                        AND d.signed_at > COALESCE(
                            (SELECT (rp.legal_status->>'dsgvo_revoked_at')::timestamptz
                             FROM patients rp WHERE rp.id = leads.prospect_patient_id),
                            '-infinity'::timestamptz)
                  ) AS dsgvo_document_signed,
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE (
                              d.lead_id = leads.id
                              OR (leads.prospect_patient_id IS NOT NULL
                                  AND d.patient_id = leads.prospect_patient_id)
                            )
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        -- The Einverständniserklärung for a minor carries the
                        -- Schweigepflichtsentbindung too (owner decision 2026-10-12).
                        AND (d.compliance_kind = 'confidentiality_release'
                             OR (d.compliance_kind = 'dsgvo'
                                 AND COALESCE(NULLIF(btrim(d.generated_template_id), ''), btrim(d.art))
                                     IN ('consent_data_release_child',
                                         'consent_data_release_single',
                                         'consent_data_release')))
                        AND d.signed_at IS NOT NULL
                        AND d.signed_at > COALESCE(
                            (SELECT (rp.legal_status->>'confidentiality_release_revoked_at')::timestamptz
                             FROM patients rp WHERE rp.id = leads.prospect_patient_id),
                            '-infinity'::timestamptz)
                  ) AS confidentiality_release_signed,
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = leads.id
                        AND d.generated_template_id = 'enhanced_due_diligence'
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                   ) AS enhanced_due_diligence_document_generated,
                   EXISTS (
                       SELECT 1 FROM documents d
                       WHERE d.lead_id = leads.id
                         AND d.generated_template_id = 'enhanced_due_diligence'
                         AND d.status = 'active'
                         AND d.file_deleted_at IS NULL
                         AND d.compliance_kind = 'enhanced_due_diligence'
                         AND d.signed_at IS NOT NULL
                   ) AS enhanced_due_diligence_document_signed,
                   EXISTS (
                       SELECT 1 FROM documents d
                       WHERE d.lead_id = leads.id
                         AND d.generated_template_id = 'gwg_identification'
                         AND d.status = 'active'
                         AND d.file_deleted_at IS NULL
                         -- The payer's sheet: a person's (subject "payer") or an
                         -- organisation's (the legal-entity form).
                         AND (d.generated_bindings -> 'gwg_identification' ->> 'subject' = 'payer'
                              OR d.generated_bindings -> 'gwg_identification' ->> 'form' = 'legal_entity')
                         AND d.signed_at IS NULL
                         -- A paper or QES signature is a new version of it.
                         AND NOT EXISTS (
                             SELECT 1 FROM documents n WHERE n.replaces_document_id = d.id
                         )
                         -- Only while a third party pays: a payer changed to
                         -- the patient or a parent leaves that sheet behind.
                         AND EXISTS (
                             SELECT 1 FROM lead_payer_declarations p
                             WHERE p.lead_id = leads.id AND p.payer_kind = 'third_party'
                         )
                   ) AS payer_gwg_sheet_unsigned,
                  -- A repeat intake may inherit the patient's signed framework
                  -- contract (wizard_state.framework_contract_id); that contract
                  -- and its already generated document count as done.
                  EXISTS (
                      SELECT 1 FROM framework_contracts fc
                      WHERE (
                              fc.lead_id = leads.id
                              OR (leads.prospect_patient_id IS NOT NULL
                                  AND fc.patient_id = leads.prospect_patient_id
                                  AND fc.id::text = leads.wizard_state->>'framework_contract_id')
                            )
                        AND fc.status = 'signed'
                        AND fc.signed_at IS NOT NULL
                  ) AS contract_signed,
                  (
                    EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = leads.id
                        AND d.generated_template_id = 'framework_contract'
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        -- one naming a parent who no longer contracts (W2 N1)
                        AND document_terms_current(d.id) IS NOT FALSE
                    )
                    OR EXISTS (
                      SELECT 1 FROM framework_contracts fc
                      WHERE leads.prospect_patient_id IS NOT NULL
                        AND fc.patient_id = leads.prospect_patient_id
                        AND fc.id::text = leads.wizard_state->>'framework_contract_id'
                        AND fc.status = 'signed'
                    )
                  ) AS framework_document_generated,
                  EXISTS (
                      SELECT 1 FROM orders o
                      WHERE o.source_lead_id = leads.id AND o.status <> 'cancelled'
                  ) AS order_exists,
                  EXISTS (
                      SELECT 1
                      FROM orders o
                      JOIN order_leistungen ol ON ol.order_id = o.id
                      WHERE o.source_lead_id = leads.id
                        AND o.status <> 'cancelled'
                        AND ol.status <> 'cancelled'
                        AND length(trim(ol.description)) > 0
                        AND ol.quantity > 0
                        AND ol.unit_price_snapshot >= 0
                  ) AS order_service_ready,
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = leads.id
                        AND d.generated_template_id = 'single_order'
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        -- one made before the last change of the terms or the
                        -- payer says what no longer holds (Z2 BUG-1)
                        AND document_terms_current(d.id) IS NOT FALSE
                  ) AS order_document_generated,
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = leads.id
                        AND d.generated_template_id = 'order_cost_estimate'
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        -- an estimate printed before the prepayment terms changed is stale
                        AND document_terms_current(d.id) IS NOT FALSE
                  ) AS order_cost_estimate_document_generated,
                  COALESCE((
                      SELECT o.signed_patient
                      FROM orders o
                      WHERE o.source_lead_id = leads.id
                      ORDER BY o.created_at DESC, o.id DESC
                      LIMIT 1
                  ), false) AS order_signed_patient,
                  COALESCE((
                      SELECT o.signed_agency
                      FROM orders o
                      WHERE o.source_lead_id = leads.id
                      ORDER BY o.created_at DESC, o.id DESC
                      LIMIT 1
                  ), false) AS order_signed_agency,
                  COALESCE((
                      -- The quote's total against the order's services as the
                      -- quote prices them (per line: net rounded to cents, VAT
                      -- of the rounded net, none on a pass-through; invoiced
                      -- and cancelled lines left out like the line check
                      -- below), not the stored `total_estimated` a wizard save
                      -- writes from its own state: a save that raced the
                      -- confirmation left a just-accepted estimate "not
                      -- matching the current order" (DEV QA 2026-10-25, F-F5).
                      SELECT q.status = 'accepted'
                             AND q.total_gross = COALESCE((
                                 SELECT sum(
                                     order_line_net(ol.quantity, ol.unit_price_snapshot, ol.discount_percent)
                                     + CASE WHEN ol.is_cost_passthrough THEN 0
                                            ELSE round(order_line_net(ol.quantity, ol.unit_price_snapshot, ol.discount_percent)
                                                       * ol.vat_rate_snapshot / 100, 2)
                                       END)
                                 FROM order_leistungen ol
                                 WHERE ol.order_id = o.id
                                   AND ol.status NOT IN ('invoiced', 'cancelled')
                             ), o.total_estimated)
                      FROM orders o
                      JOIN LATERAL (
                          SELECT status, total_gross
                          FROM quotes
                          WHERE order_id = o.id
                            AND status <> 'superseded'
                          ORDER BY created_at DESC, id DESC
                          LIMIT 1
                      ) q ON true
                      WHERE o.source_lead_id = leads.id
                      ORDER BY o.created_at DESC, o.id DESC
                      LIMIT 1
                  ), false) AS quote_accepted,
                  COALESCE((
                      SELECT q.line_items
                      FROM orders o
                      JOIN LATERAL (
                          SELECT line_items
                          FROM quotes
                          WHERE order_id = o.id
                            AND status <> 'superseded'
                          ORDER BY created_at DESC, id DESC
                          LIMIT 1
                      ) q ON true
                      WHERE o.source_lead_id = leads.id
                      ORDER BY o.created_at DESC, o.id DESC
                      LIMIT 1
                  ), '[]'::jsonb) AS quote_line_items,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object(
                              'description', ol.description,
                              'quantity', round(ol.quantity, 4),
                              'unit_price', round(ol.unit_price_snapshot, 2),
                              'vat_rate', round(CASE
                                  WHEN ol.is_cost_passthrough THEN 0
                                  ELSE ol.vat_rate_snapshot
                              END, 2),
                              'discount_percent', round(ol.discount_percent, 2)
                          )
                          ORDER BY ol.created_at, ol.id
                      )
                      FROM order_leistungen ol
                      WHERE ol.order_id = (
                          SELECT o.id
                          FROM orders o
                          WHERE o.source_lead_id = leads.id
                          ORDER BY o.created_at DESC, o.id DESC
                          LIMIT 1
                      )
                        -- Keep readiness on the same commercial scope used by quote creation.
                        AND ol.status NOT IN ('invoiced', 'cancelled')
                  ), '[]'::jsonb) AS order_service_line_items,
                  -- Only a VKS that records the medical work types it lists counts.
                  -- Older versions may list agency services and must be recreated.
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = leads.id
                        AND d.generated_template_id = 'cost_estimate'
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        AND jsonb_typeof(d.generated_bindings -> '_cost_estimate_work_type_ids') = 'array'
                        AND d.generated_bindings -> '_cost_estimate_work_type_ids' <> '[]'::jsonb
                  ) AS cost_estimate_document_generated,
                  -- The VKS is required only once the catalog has medical work
                  -- types for one of the requested specialisations.
                  EXISTS (
                      SELECT 1
                      FROM jsonb_array_elements(
                               CASE WHEN jsonb_typeof(leads.requested_specialties) = 'array'
                                    THEN leads.requested_specialties
                                    ELSE '[]'::jsonb END
                           ) requested(value)
                      JOIN medical_specializations specialization
                        ON specialization.is_active
                       AND lower(COALESCE(requested.value ->> 'code', requested.value #>> '{}'))
                           IN (lower(specialization.code), lower(specialization.name_en))
                      JOIN medical_specialization_work_type_assignments assignment
                        ON assignment.specialization_id = specialization.id
                      JOIN medical_specialization_work_types work_type
                        ON work_type.id = assignment.work_type_id
                       AND work_type.is_active
                       AND work_type.deleted_at IS NULL
                  ) AS cost_estimate_catalog_available,
                  COALESCE((
                      SELECT CASE
                          WHEN NOT o.prepayment_required THEN true
                          ELSE COALESCE((
                              SELECT order_recorded_cash_paid(o.id) >= COALESCE(
                                         NULLIF(o.prepayment_amount, 0),
                                         q.total_gross
                                     )
                              FROM quotes q
                              WHERE q.order_id = o.id
                                AND q.status <> 'superseded'
                              ORDER BY q.created_at DESC, q.id DESC
                              LIMIT 1
                          ), false)
                      END
                      FROM orders o
                      WHERE o.source_lead_id = leads.id
                      ORDER BY o.created_at DESC, o.id DESC
                      LIMIT 1
                  ), false) AS prepayment_ready
           FROM leads
           WHERE id = ANY($1)"#;

fn lead_readiness_db_error(
    lead_id: Uuid,
    context: &'static str,
    error: sqlx::Error,
) -> axum::response::Response {
    tracing::error!(error = %error, lead_id = %lead_id, "{context}");
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to load lead readiness",
    )
}

fn lead_row_needs_repeat_check(row: &sqlx::postgres::PgRow) -> bool {
    row.try_get::<String, _>("intake_model").ok().as_deref() == Some("patient_first")
        && row
            .try_get::<Option<Uuid>, _>("prospect_patient_id")
            .ok()
            .flatten()
            .is_some()
}

#[derive(Default)]
struct MinorReadiness {
    identified: bool,
    contract_details_missing: Vec<String>,
    uncounted_parents_unacknowledged: Vec<String>,
}

struct RepeatPatientReadiness {
    identity_verified: bool,
    dsgvo_signed: bool,
    confidentiality_release_signed: bool,
    compliance_completed: bool,
    contract_signed: bool,
    contract_terminated: bool,
    inherited: bool,
    order_document_generated: bool,
    order_cost_estimate_document_generated: bool,
    package_covered: bool,
    debt_attention: bool,
    debt_attention_reason: Option<String>,
}

async fn load_minor_representatives_check(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    check_identity: bool,
    today: NaiveDate,
) -> Result<(bool, Vec<String>), sqlx::Error> {
    let Some(loaded) = crate::routes::lead_representatives::load_on(conn, lead_id, today).await?
    else {
        return Ok((false, Vec::new()));
    };
    let minor_identified = check_identity && loaded.minor_representatives_identified();
    if !loaded.representation.minor {
        return Ok((minor_identified, Vec::new()));
    }
    let contract_parent =
        crate::routes::documents::contracting_parent_contact(conn, lead_id).await?;
    let contract_details_missing = crate::routes::lead_representatives::missing_for_contract_party(
        &loaded,
        today,
        contract_parent,
    );
    Ok((minor_identified, contract_details_missing))
}

async fn load_demo_onboarding_proofs(
    state: &AppState,
    lead_id: Uuid,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    if !state.dev_demo_onboarding {
        return Ok(Vec::new());
    }
    crate::document_signatures::demo_onboarding::current_documents(state, lead_id)
        .await
        .map_err(|code| {
            tracing::error!(code, %lead_id, "load DEV demo onboarding evidence");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load test signature evidence",
            )
        })
}

async fn load_self_disclosures_batch(
    db: &gmed_db::DbPool,
    lead_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, crate::lead_self_disclosure::Status>, sqlx::Error> {
    if lead_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let rows: Vec<(Uuid, Option<Uuid>, Option<Uuid>, bool)> = sqlx::query_as(
        r#"SELECT l.id,
                  l.converted_patient_id,
                  l.repeat_patient_id,
                  EXISTS(
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = l.id
                        AND d.generated_template_id = $2
                        AND d.status = 'active'
                        AND d.file_deleted_at IS NULL
                        AND d.signed_at IS NOT NULL
                        AND NOT (
                            l.portal_submitted_at IS NOT NULL
                            AND COALESCE((d.generated_bindings ->> $3)::boolean, false)
                        )
                  )
           FROM leads l
           WHERE l.id = ANY($1)"#,
    )
    .bind(lead_ids)
    .bind(crate::lead_self_disclosure::TEMPLATE)
    .bind(crate::lead_self_disclosure::RECORDED_BY_GMED_KEY)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, converted, repeat, signed)| {
            (
                id,
                crate::lead_self_disclosure::Status {
                    required: converted.is_none() && repeat.is_none(),
                    signed,
                },
            )
        })
        .collect())
}

async fn finalize_lead_conversion_readiness(
    state: &AppState,
    lead_id: Uuid,
    mut input: LeadConversionReadinessInput,
    proofs: Vec<sqlx::postgres::PgRow>,
) -> Result<LeadConversionReadiness, axum::response::Response> {
    let legal_readiness = evaluate_lead_conversion_readiness(&input);
    if !state.dev_demo_onboarding {
        return Ok(legal_readiness);
    }
    for document in &proofs {
        let template: Option<String> = document
            .try_get("generated_template_id")
            .unwrap_or_default();
        match template.as_deref() {
            Some("framework_contract") if !input.contract_terminated => {
                input.contract_signed = true
            }
            Some("single_order") => {
                input.order_signed_patient = true;
                input.order_signed_agency = true;
            }
            Some("privacy_consents") => input.dsgvo_document_signed = true,
            Some("confidentiality_release") => input.confidentiality_release_signed = true,
            Some(crate::lead_self_disclosure::TEMPLATE) => input.self_disclosure.signed = true,
            Some(
                "consent_data_release_child"
                | "consent_data_release_single"
                | "consent_data_release",
            ) => {
                input.dsgvo_document_signed = true;
                input.confidentiality_release_signed = true;
            }
            Some("enhanced_due_diligence") => input.enhanced_due_diligence_document_signed = true,
            Some("cost_coverage_declaration") => {
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                let payer = crate::routes::lead_payer::load_payer_state(&mut conn, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))?;
                if payer.cost_assumption.current
                    && payer.cost_assumption.document_id == Some(document.get("id"))
                {
                    input.payer.reasons.retain(|reason| {
                        !matches!(
                            reason,
                            crate::routes::lead_payer::PayerReason::CostAssumptionUnsigned
                        )
                    });
                }
            }
            _ => {}
        }
    }
    if input.dsgvo_document_signed && input.confidentiality_release_signed && !proofs.is_empty() {
        input.compliance_status = "signed".into();
    }
    let mut readiness = evaluate_lead_conversion_readiness(&input);
    let credited_checks: Vec<Value> = readiness.payload["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|check| {
            check["passed"] == true
                && legal_readiness.payload["checks"]
                    .as_array()
                    .is_some_and(|checks| {
                        checks
                            .iter()
                            .any(|legal| legal["key"] == check["key"] && legal["passed"] == false)
                    })
        })
        .map(|check| check["key"].clone())
        .collect();
    let request_ids: std::collections::BTreeSet<Uuid> = proofs
        .iter()
        .map(|document| document.get("demo_request_id"))
        .collect();
    readiness.payload["legal_checks"] = legal_readiness.payload["checks"].clone();
    readiness.payload["demo_onboarding"] = json!({
        "enabled": true, "applied": !credited_checks.is_empty(),
        "credited_checks": credited_checks, "request_ids": request_ids,
    });
    Ok(readiness)
}

pub(super) async fn load_lead_conversion_readiness(
    state: &AppState,
    lead_id: Uuid,
) -> Result<Option<LeadConversionReadiness>, axum::response::Response> {
    let (row, payer, enhanced_due_diligence_required, risk_assessment_held, self_disclosure) =
        tokio::try_join!(
            Box::pin(async {
                let ids = [lead_id];
                sqlx::query(READINESS_ROW_SQL)
                    .bind(ids.as_slice())
                    .fetch_optional(&state.db)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead readiness", e))
            }),
            Box::pin(async {
                crate::routes::lead_payer::load_payer_readiness(&state.db, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead payer readiness", e))
            }),
            Box::pin(async {
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id)
                    .await
                    .map(|check| check.required)
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))
            }),
            Box::pin(async {
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                crate::risk::store::readiness_held(&mut conn, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))
            }),
            Box::pin(async {
                crate::lead_self_disclosure::status(&state.db, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))
            }),
        )?;

    let Some(row) = row else { return Ok(None) };
    let mut input = lead_conversion_readiness_input(&row);
    input.payer = payer;
    input.enhanced_due_diligence_required = enhanced_due_diligence_required;
    input.risk_assessment_held = risk_assessment_held;
    input.self_disclosure = self_disclosure;

    let today = crate::app_time::today();
    let is_minor = is_minor_on(input.date_of_birth, today);
    let check_minor_identity = is_minor && !input.identity_document_verified;
    let has_repeat_patient_check = lead_row_needs_repeat_check(&row);

    let demo_proofs = if is_minor || has_repeat_patient_check || state.dev_demo_onboarding {
        let (
            (minor_identified, contract_details_missing),
            uncounted_parents_unacknowledged,
            repeat_patient,
            demo_proofs,
        ) = tokio::try_join!(
            Box::pin(async {
                if !is_minor {
                    return Ok((false, Vec::new()));
                }
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                load_minor_representatives_check(&mut conn, lead_id, check_minor_identity, today)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))
            }),
            Box::pin(async {
                if !is_minor {
                    return Ok(Vec::new());
                }
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                crate::routes::lead_risk::unacknowledged_uncounted_parents(&mut conn, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))
            }),
            Box::pin(async {
                if !has_repeat_patient_check {
                    return Ok(None);
                }
                load_repeat_patient_readiness(state, lead_id, true).await
            }),
            Box::pin(load_demo_onboarding_proofs(state, lead_id)),
        )?;
        if minor_identified {
            input.identity_document_verified = true;
        }
        input.contract_details_missing = contract_details_missing;
        input.uncounted_parents_unacknowledged = uncounted_parents_unacknowledged;
        if let Some(repeat_patient) = repeat_patient {
            apply_loaded_repeat_patient_readiness(repeat_patient, &mut input);
        }
        demo_proofs
    } else {
        Vec::new()
    };

    Box::pin(finalize_lead_conversion_readiness(
        state,
        lead_id,
        input,
        demo_proofs,
    ))
    .await
    .map(Some)
}

async fn complete_lead_conversion_readiness_from_row(
    state: &AppState,
    lead_id: Uuid,
    row: sqlx::postgres::PgRow,
    self_disclosure: crate::lead_self_disclosure::Status,
    parallel_subqueries: bool,
) -> Result<LeadConversionReadiness, axum::response::Response> {
    let mut input = lead_conversion_readiness_input(&row);
    input.self_disclosure = self_disclosure;

    let today = crate::app_time::today();
    let is_minor = is_minor_on(input.date_of_birth, today);
    let check_minor_identity = is_minor && !input.identity_document_verified;
    let has_repeat_patient_check = lead_row_needs_repeat_check(&row);

    let demo_proofs = if parallel_subqueries {
        let (
            payer,
            enhanced_due_diligence_required,
            risk_assessment_held,
            minor,
            repeat_patient,
            demo_proofs,
        ) = tokio::try_join!(
            Box::pin(async {
                crate::routes::lead_payer::load_payer_readiness(&state.db, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead payer readiness", e))
            }),
            Box::pin(async {
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id)
                    .await
                    .map(|check| check.required)
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))
            }),
            Box::pin(async {
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                crate::risk::store::readiness_held(&mut conn, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))
            }),
            Box::pin(async {
                if !is_minor {
                    return Ok(MinorReadiness::default());
                }
                let mut conn =
                    state.db.acquire().await.map_err(|e| {
                        lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                    })?;
                let (identified, contract_details_missing) = load_minor_representatives_check(
                    &mut conn,
                    lead_id,
                    check_minor_identity,
                    today,
                )
                .await
                .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))?;
                let uncounted_parents_unacknowledged =
                    crate::routes::lead_risk::unacknowledged_uncounted_parents(&mut conn, lead_id)
                        .await
                        .map_err(|e| {
                            lead_readiness_db_error(lead_id, "load lead enhanced check", e)
                        })?;
                Ok(MinorReadiness {
                    identified,
                    contract_details_missing,
                    uncounted_parents_unacknowledged,
                })
            }),
            Box::pin(async {
                if !has_repeat_patient_check {
                    return Ok(None);
                }
                load_repeat_patient_readiness(state, lead_id, false).await
            }),
            Box::pin(load_demo_onboarding_proofs(state, lead_id)),
        )?;
        input.payer = payer;
        input.enhanced_due_diligence_required = enhanced_due_diligence_required;
        input.risk_assessment_held = risk_assessment_held;
        if minor.identified {
            input.identity_document_verified = true;
        }
        input.contract_details_missing = minor.contract_details_missing;
        input.uncounted_parents_unacknowledged = minor.uncounted_parents_unacknowledged;
        if let Some(repeat_patient) = repeat_patient {
            apply_loaded_repeat_patient_readiness(repeat_patient, &mut input);
        }
        demo_proofs
    } else {
        input.payer = crate::routes::lead_payer::load_payer_readiness(&state.db, lead_id)
            .await
            .map_err(|e| lead_readiness_db_error(lead_id, "load lead payer readiness", e))?;
        let mut conn = state
            .db
            .acquire()
            .await
            .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))?;
        input.enhanced_due_diligence_required =
            crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id)
                .await
                .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))?
                .required;
        input.risk_assessment_held = crate::risk::store::readiness_held(&mut conn, lead_id)
            .await
            .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))?;
        if is_minor {
            let (minor_identified, contract_details_missing) =
                load_minor_representatives_check(&mut conn, lead_id, check_minor_identity, today)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))?;
            if minor_identified {
                input.identity_document_verified = true;
            }
            input.contract_details_missing = contract_details_missing;
            input.uncounted_parents_unacknowledged =
                crate::routes::lead_risk::unacknowledged_uncounted_parents(&mut conn, lead_id)
                    .await
                    .map_err(|e| lead_readiness_db_error(lead_id, "load lead enhanced check", e))?;
        }
        drop(conn);
        if has_repeat_patient_check
            && let Some(repeat_patient) =
                load_repeat_patient_readiness(state, lead_id, false).await?
        {
            apply_loaded_repeat_patient_readiness(repeat_patient, &mut input);
        }
        load_demo_onboarding_proofs(state, lead_id).await?
    };

    Box::pin(finalize_lead_conversion_readiness(
        state,
        lead_id,
        input,
        demo_proofs,
    ))
    .await
}

fn unwrap_readiness_task(
    joined: Result<Result<(Uuid, bool, bool), axum::response::Response>, tokio::task::JoinError>,
    tasks: &mut tokio::task::JoinSet<Result<(Uuid, bool, bool), axum::response::Response>>,
) -> Result<(Uuid, bool, bool), axum::response::Response> {
    match joined {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(response)) => {
            tasks.abort_all();
            Err(response)
        }
        Err(error) => {
            tasks.abort_all();
            tracing::error!(%error, "join lead readiness task");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load lead readiness",
            ))
        }
    }
}

pub(super) async fn load_leads_conversion_readiness_flags(
    state: &AppState,
    lead_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, (bool, bool)>, axum::response::Response> {
    if lead_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let (base_rows, mut self_disclosures) = tokio::try_join!(
        Box::pin(async {
            sqlx::query(READINESS_ROW_SQL)
                .bind(lead_ids)
                .fetch_all(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "load lead readiness batch");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load lead readiness",
                    )
                })
        }),
        Box::pin(async {
            load_self_disclosures_batch(&state.db, lead_ids)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "load lead self disclosure batch");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load lead readiness",
                    )
                })
        }),
    )?;

    let mut flags = std::collections::HashMap::with_capacity(base_rows.len());
    let mut tasks: tokio::task::JoinSet<Result<(Uuid, bool, bool), axum::response::Response>> =
        tokio::task::JoinSet::new();
    let parallel_subqueries = base_rows.len() <= 2;

    for row in base_rows {
        while tasks.len() >= LIST_READINESS_CONCURRENCY {
            let Some(joined) = tasks.join_next().await else {
                break;
            };
            let (lead_id, qualification_ready, conversion_ready) =
                unwrap_readiness_task(joined, &mut tasks)?;
            flags.insert(lead_id, (qualification_ready, conversion_ready));
        }
        let lead_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let self_disclosure = self_disclosures.remove(&lead_id).unwrap_or_default();
        let state = state.clone();
        tasks.spawn(async move {
            let readiness = Box::pin(complete_lead_conversion_readiness_from_row(
                &state,
                lead_id,
                row,
                self_disclosure,
                parallel_subqueries,
            ))
            .await?;
            Ok((
                lead_id,
                readiness.qualification_ready,
                readiness.conversion_ready,
            ))
        });
    }
    while let Some(joined) = tasks.join_next().await {
        let (lead_id, qualification_ready, conversion_ready) =
            unwrap_readiness_task(joined, &mut tasks)?;
        flags.insert(lead_id, (qualification_ready, conversion_ready));
    }
    Ok(flags)
}

async fn load_repeat_patient_readiness(
    state: &AppState,
    lead_id: Uuid,
    include_debt: bool,
) -> Result<Option<RepeatPatientReadiness>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT p.id AS patient_id, p.legal_status, p.passport_expiry,
                  fc.patient_id AS contract_patient_id, fc.lead_id AS contract_lead_id,
                  fc.status AS contract_status, fc.signed_at,
                  o.package_coverage_status,
                  COALESCE(o.order_document_generated, false) AS order_document_generated,
                  COALESCE(o.order_cost_estimate_document_generated, false)
                      AS order_cost_estimate_document_generated
           FROM leads l
           JOIN patients p ON p.id = l.prospect_patient_id
           -- The current order of the lead, as the main readiness reads it;
           -- a lead with several orders must not answer with an older one.
           LEFT JOIN LATERAL (
               SELECT o.contract_id,
                      o.package_coverage_status,
                      EXISTS(
                          SELECT 1 FROM documents d
                          WHERE d.order_id = o.id
                            AND d.generated_template_id = 'single_order'
                            AND d.status = 'active'
                            AND d.file_deleted_at IS NULL
                            AND d.order_intake_context = repeat_order_document_context(o.id)
                            AND document_terms_current(d.id) IS NOT FALSE
                            AND NOT EXISTS(
                                SELECT 1 FROM documents n WHERE n.replaces_document_id = d.id
                            )
                      ) AS order_document_generated,
                      EXISTS(
                          SELECT 1 FROM documents d
                          WHERE d.order_id = o.id
                            AND d.generated_template_id = 'order_cost_estimate'
                            AND d.status = 'active'
                            AND d.file_deleted_at IS NULL
                            AND d.order_intake_context = repeat_order_document_context(o.id)
                            AND document_terms_current(d.id) IS NOT FALSE
                            AND NOT EXISTS(
                                SELECT 1 FROM documents n WHERE n.replaces_document_id = d.id
                            )
                      ) AS order_cost_estimate_document_generated
               FROM orders o
               WHERE o.source_lead_id = l.id
               ORDER BY o.created_at DESC, o.id DESC
               LIMIT 1
           ) o ON true
           LEFT JOIN framework_contracts fc ON fc.id = o.contract_id
           WHERE l.id = $1 AND l.intake_model = 'patient_first'
             AND p.lifecycle_status IN ('active', 'inactive')"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, lead_id = %lead_id, "load repeat patient document checks");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to check patient documents",
        )
    })?;
    let Some(row) = row else { return Ok(None) };
    let legal: Value = row.try_get("legal_status").unwrap_or_else(|_| json!({}));
    let document_expired = row
        .try_get::<Option<NaiveDate>, _>("passport_expiry")
        .ok()
        .flatten()
        .is_some_and(|valid_until| valid_until < crate::app_time::today());
    let patient_id: Uuid = row.try_get("patient_id").unwrap_or_default();
    let inherited = row
        .try_get::<Option<Uuid>, _>("contract_patient_id")
        .ok()
        .flatten()
        == Some(patient_id);
    let own_contract = row
        .try_get::<Option<Uuid>, _>("contract_lead_id")
        .ok()
        .flatten()
        == Some(lead_id);
    let signed_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("signed_at").ok().flatten();
    let contract_linked = (inherited || own_contract) && signed_at.is_some();
    let contract_status = row
        .try_get::<Option<String>, _>("contract_status")
        .ok()
        .flatten()
        .unwrap_or_default();
    let contract_signed =
        contract_linked && crate::routes::order_intakes::contract_usable(&contract_status);
    let contract_terminated = (inherited || own_contract) && contract_status == "terminated";
    let order_document_generated = row.try_get("order_document_generated").unwrap_or(false);
    let order_cost_estimate_document_generated = row
        .try_get("order_cost_estimate_document_generated")
        .unwrap_or(false);
    let package_covered = row
        .try_get::<Option<String>, _>("package_coverage_status")
        .ok()
        .flatten()
        .as_deref()
        == Some("covered");
    let (debt_attention, debt_attention_reason) = if include_debt {
        let debt =
            crate::routes::debt_management::load_patient_debt_management_state(state, patient_id)
                .await?;
        (
            debt.overdue_invoice_count > 0,
            debt.payload
                .get("attention_reason")
                .and_then(Value::as_str)
                .map(str::to_string),
        )
    } else {
        (false, None)
    };
    Ok(Some(RepeatPatientReadiness {
        identity_verified: legal["identity_verified"] == true && !document_expired,
        dsgvo_signed: legal["dsgvo_signed"] == true,
        confidentiality_release_signed: legal["confidentiality_release_signed"] == true,
        compliance_completed: legal["compliance_completed"] == true,
        contract_signed,
        contract_terminated,
        inherited,
        order_document_generated,
        order_cost_estimate_document_generated,
        package_covered,
        debt_attention,
        debt_attention_reason,
    }))
}

fn apply_loaded_repeat_patient_readiness(
    repeat: RepeatPatientReadiness,
    input: &mut LeadConversionReadinessInput,
) {
    input.identity_document_verified |= repeat.identity_verified;
    input.dsgvo_document_signed |= repeat.dsgvo_signed;
    input.confidentiality_release_signed |= repeat.confidentiality_release_signed;
    if repeat.compliance_completed || input.dsgvo_document_signed {
        input.compliance_status = "signed".to_string();
    }
    input.contract_signed = repeat.contract_signed;
    input.contract_terminated = repeat.contract_terminated;
    input.order_document_generated = repeat.order_document_generated;
    input.order_cost_estimate_document_generated = repeat.order_cost_estimate_document_generated;
    if repeat.inherited && input.contract_signed {
        input.framework_document_generated = true;
    }
    input.package_covered = repeat.package_covered;
    input.debt_attention = repeat.debt_attention;
    input.debt_attention_reason = repeat.debt_attention_reason;
}
