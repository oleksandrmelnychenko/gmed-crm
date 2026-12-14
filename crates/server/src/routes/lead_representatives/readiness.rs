use super::*;

pub(super) fn field_filled(
    loaded: &Loaded,
    person: &Representative,
    field: &str,
    today: NaiveDate,
) -> bool {
    let extras = &person.extras;
    match field {
        "first_name" => !person.first_name.is_empty(),
        "last_name" => !person.last_name.is_empty(),
        "date_of_birth" => person.date_of_birth.is_some(),
        "birth_place" => extras.birth_place.is_some(),
        "citizenships" => !extras.citizenships.is_empty(),
        "street" => extras.street.is_some(),
        "zip" => extras.zip.is_some(),
        "city" => extras.city.is_some(),
        "country" => extras.country.is_some(),
        "email" => person.email.is_some(),
        "phone" => person.phone.is_some(),
        "id_document_type" => extras.id_document_type.is_some(),
        "id_document_number" => extras.id_document_number.is_some(),
        "id_issuing_authority" => extras.id_issuing_authority.is_some(),
        "id_issuing_country" => extras.id_issuing_country.is_some(),
        "id_valid_until" => extras.id_valid_until.is_some_and(|date| date >= today),
        "id_upload" => loaded.has_upload(person.id, UPLOAD_IDENTITY),
        "authority_upload" => loaded.has_upload(person.id, UPLOAD_AUTHORITY),
        _ => true,
    }
}

pub(crate) fn missing_for_submit(loaded: &Loaded, today: NaiveDate) -> Vec<String> {
    representation_missing(loaded, today, loaded.document_stage)
}

pub(crate) fn missing_for_contract(loaded: &Loaded, today: NaiveDate) -> Vec<String> {
    representation_missing(loaded, today, true)
}

pub(crate) fn missing_for_contract_party(
    loaded: &Loaded,
    today: NaiveDate,
    contract_parent_id: Option<Uuid>,
) -> Vec<String> {
    representation_missing_scoped(loaded, today, true, Some(contract_parent_id))
}

pub(crate) async fn contract_details_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let Some(loaded) = load(conn, lead_id).await? else {
        return Ok(Vec::new());
    };
    if !loaded.representation.minor {
        return Ok(Vec::new());
    }
    let contract_parent =
        crate::routes::documents::contracting_parent_contact(conn, lead_id).await?;
    Ok(missing_for_contract_party(
        &loaded,
        crate::app_time::today(),
        contract_parent,
    ))
}

pub(crate) async fn consent_details_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let Some(loaded) = load(conn, lead_id).await? else {
        return Ok(Vec::new());
    };
    if !loaded.representation.minor {
        return Ok(Vec::new());
    }
    Ok(missing_for_contract(&loaded, crate::app_time::today()))
}

pub(crate) async fn contract_subject_details_missing(
    conn: &mut PgConnection,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Vec<String>, sqlx::Error> {
    for lead_id in open_subject_leads(conn, lead_id, patient_id, order_id).await? {
        let missing = contract_details_missing(conn, lead_id).await?;
        if !missing.is_empty() {
            return Ok(missing);
        }
    }
    Ok(Vec::new())
}

pub(crate) async fn consent_subject_details_missing(
    conn: &mut PgConnection,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Vec<String>, sqlx::Error> {
    for lead_id in open_subject_leads(conn, lead_id, patient_id, order_id).await? {
        let missing = consent_details_missing(conn, lead_id).await?;
        if !missing.is_empty() {
            return Ok(missing);
        }
    }
    Ok(Vec::new())
}

pub(super) async fn subject_leads(
    conn: &mut PgConnection,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    subject_leads_where(conn, lead_id, patient_id, order_id, false).await
}

pub(super) async fn open_subject_leads(
    conn: &mut PgConnection,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    subject_leads_where(conn, lead_id, patient_id, order_id, true).await
}

pub(super) async fn subject_leads_where(
    conn: &mut PgConnection,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
    open_only: bool,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT l.id FROM leads l WHERE l.qualification_status <> 'deleted'
            AND (NOT $4 OR l.converted_patient_id IS NULL) AND (
            l.id=$1
            OR (l.qualification_status NOT IN ('archived','not_qualified') AND (
                EXISTS (SELECT 1 FROM orders o WHERE o.id=$3 AND o.source_lead_id=l.id)
                OR (l.repeat_patient_id IS NULL AND (
                    l.prospect_patient_id=$2 OR l.converted_patient_id=$2
                    OR EXISTS (SELECT 1 FROM orders o WHERE o.id=$3
                        AND (o.patient_id=l.prospect_patient_id OR o.patient_id=l.converted_patient_id))))))
        ) ORDER BY l.id FOR UPDATE"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(open_only)
    .fetch_all(&mut *conn)
    .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignatureDetails {
    Contract,
    FormParent,
    ConsentBothParents,
    Representative(Uuid),
    Patient,
    Nobody,
    PayerOrganisation,
    PayerPerson,
}

impl SignatureDetails {
    pub(crate) fn of_document(template: Option<&str>, art: &str, bindings: Option<&Value>) -> Self {
        if template == Some("enhanced_due_diligence") || art == "enhanced_due_diligence" {
            return Self::Nobody;
        }
        let gwg_sheet = match template {
            Some(template) => template == "gwg_identification",
            None => art == "gwg_identification",
        };
        if !gwg_sheet {
            use crate::document_signatures::defaults::{MinorSigners, minor_signers};
            return match minor_signers(template, art) {
                MinorSigners::BothParents => Self::ConsentBothParents,
                MinorSigners::ContractParty => Self::Contract,
                MinorSigners::FormParent => Self::FormParent,
            };
        }
        let binding = bindings.and_then(|bindings| bindings.get("gwg_identification"));
        let subject = binding
            .and_then(|binding| binding.get("subject"))
            .and_then(Value::as_str);
        if subject.map(str::trim) == Some("contract_partner") {
            return Self::Patient;
        }
        let form = binding
            .and_then(|binding| binding.get(crate::routes::documents::GWG_SHEET_FORM_KEY))
            .and_then(Value::as_str);
        if subject.map(str::trim) == Some("payer") {
            return if form == Some(crate::routes::documents::GWG_LEGAL_ENTITY_FORM) {
                Self::PayerOrganisation
            } else {
                Self::PayerPerson
            };
        }
        subject
            .and_then(subject_representative)
            .map_or(Self::Nobody, Self::Representative)
    }
}

pub(crate) fn form_parent_signer(
    representation: &Representation,
    chooser_emails: &[String],
    paying_parent: Option<Uuid>,
) -> Option<Uuid> {
    use crate::document_signatures::defaults;
    if representation.answers.custody() != CUSTODY_JOINT
        || !defaults::parents_represent(representation)
    {
        return None;
    }
    let preference =
        defaults::form_parent_preference(representation, chooser_emails, paying_parent);
    let signing = defaults::narrow_minor_signers(
        representation
            .representatives
            .iter()
            .filter(|person| person.slot.is_some())
            .collect::<Vec<_>>(),
        defaults::MinorSigners::FormParent,
        true,
        &preference,
        None,
        |person| Some(person.id),
        |person| person.email.as_deref(),
    );
    match signing.as_slice() {
        [signer] => Some(signer.id),
        _ => None,
    }
}

pub(crate) fn missing_for_form_parent(
    loaded: &Loaded,
    today: NaiveDate,
    contract_parent_id: Option<Uuid>,
    signer: Option<Uuid>,
) -> Vec<String> {
    let mut missing = missing_for_contract_party(loaded, today, contract_parent_id);
    if let Some(signer) = signer {
        for key in missing_for_contract_party(loaded, today, Some(signer)) {
            if !missing.contains(&key) {
                missing.push(key);
            }
        }
    }
    missing
}

pub(super) async fn form_parent_details_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
    chooser_emails: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    let Some(loaded) = load(conn, lead_id).await? else {
        return Ok(Vec::new());
    };
    if !loaded.representation.minor {
        return Ok(Vec::new());
    }
    let contract_parent =
        crate::routes::documents::contracting_parent_contact(conn, lead_id).await?;
    let paying_parent = crate::routes::documents::paying_parent_contact(conn, lead_id).await?;
    let signer = form_parent_signer(&loaded.representation, chooser_emails, paying_parent);
    Ok(missing_for_form_parent(
        &loaded,
        crate::app_time::today(),
        contract_parent,
        signer,
    ))
}

pub(crate) async fn signature_details_missing(
    conn: &mut PgConnection,
    details: SignatureDetails,
    bindings: Option<&Value>,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Vec<String>, sqlx::Error> {
    match details {
        SignatureDetails::Contract => {
            contract_subject_details_missing(conn, lead_id, patient_id, order_id).await
        }
        SignatureDetails::FormParent => {
            let chooser_emails = crate::document_signatures::defaults::chooser_emails(bindings);
            for lead_id in open_subject_leads(conn, lead_id, patient_id, order_id).await? {
                let missing = form_parent_details_missing(conn, lead_id, &chooser_emails).await?;
                if !missing.is_empty() {
                    return Ok(missing);
                }
            }
            Ok(Vec::new())
        }
        SignatureDetails::ConsentBothParents => {
            consent_subject_details_missing(conn, lead_id, patient_id, order_id).await
        }
        SignatureDetails::Nobody => Ok(Vec::new()),
        SignatureDetails::PayerOrganisation => {
            for lead_id in subject_leads(conn, lead_id, patient_id, order_id).await? {
                let missing =
                    crate::routes::documents::gwg_legal_entity_signature_missing(conn, lead_id)
                        .await?;
                if !missing.is_empty() {
                    return Ok(missing);
                }
            }
            Ok(Vec::new())
        }
        SignatureDetails::PayerPerson => {
            for lead_id in subject_leads(conn, lead_id, patient_id, order_id).await? {
                let missing =
                    crate::routes::lead_payer::payer_person_document_missing(conn, lead_id).await?;
                if !missing.is_empty() {
                    return Ok(missing);
                }
            }
            Ok(Vec::new())
        }
        SignatureDetails::Patient => {
            for lead_id in subject_leads(conn, lead_id, patient_id, order_id).await? {
                let missing =
                    patient_identity_missing(conn, lead_id, crate::app_time::today()).await?;
                if !missing.is_empty() {
                    return Ok(missing);
                }
            }
            Ok(Vec::new())
        }
        SignatureDetails::Representative(id) => {
            for lead_id in open_subject_leads(conn, lead_id, patient_id, order_id).await? {
                let Some(loaded) = load(conn, lead_id).await? else {
                    continue;
                };
                if loaded.representation.find(id).is_some() {
                    return Ok(missing_for_representative(
                        &loaded,
                        crate::app_time::today(),
                        id,
                    ));
                }
            }
            Ok(Vec::new())
        }
    }
}

pub(crate) async fn patient_identity_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
    today: NaiveDate,
) -> Result<Vec<String>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT l.date_of_birth, l.wizard_state->>'passport_expiry' AS legacy_valid_until,
                  g.id_document_type, g.id_document_number, g.id_issuing_authority,
                  g.id_issuing_country, g.id_issued_on, g.id_valid_until,
                  COALESCE(g.id_document_unreadable, false) AS id_document_unreadable
           FROM leads l
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
           WHERE l.id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Vec::new());
    };
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let (kind, number, authority, country) = (
        text("id_document_type"),
        text("id_document_number"),
        text("id_issuing_authority"),
        text("id_issuing_country"),
    );
    let valid_until = row
        .try_get::<Option<NaiveDate>, _>("id_valid_until")?
        .or_else(|| {
            text("legacy_valid_until")
                .and_then(|value| NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok())
        });
    let document = crate::services::identity_document::Document {
        kind: kind.as_deref(),
        number: number.as_deref(),
        authority: authority.as_deref(),
        country: country.as_deref(),
        issued_on: row.try_get("id_issued_on")?,
        valid_until,
        unreadable: row.try_get("id_document_unreadable")?,
    };
    Ok(crate::services::identity_document::problems(
        &document,
        row.try_get("date_of_birth")?,
        today,
    )
    .into_iter()
    .map(|problem| format!("patient_{problem}"))
    .collect())
}

pub(crate) async fn check_identity_confirmation(
    conn: &mut PgConnection,
    kind: &str,
    lead_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let Some(lead_id) = lead_id.filter(|_| kind == "identity") else {
        return Ok(());
    };
    match patient_identity_missing(conn, lead_id, crate::app_time::today()).await {
        Ok(missing) if missing.is_empty() => Ok(()),
        Ok(missing) => Err(signature_details_incomplete(
            SignatureDetails::Patient,
            &missing,
        )),
        Err(error) => {
            tracing::error!(error = %error, "check identity document data");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error":"Internal Server Error","message":"Failed"})),
            )
                .into_response())
        }
    }
}

pub(crate) fn missing_for_representative(
    loaded: &Loaded,
    today: NaiveDate,
    representative_id: Uuid,
) -> Vec<String> {
    let representation = &loaded.representation;
    let Some(person) = representation.find(representative_id) else {
        return Vec::new();
    };
    let Some(slot) = person.slot else {
        return Vec::new();
    };
    let mut missing = if representation.minor {
        let mut missing = place_missing(loaded, today, slot, &MINOR_REQUIRED);
        if slot == SLOT_REP1 && representation.answers.custody() == CUSTODY_GUARDIAN {
            missing.extend(place_missing(
                loaded,
                today,
                SLOT_REP1,
                &["authority_upload"],
            ));
        }
        missing
    } else {
        place_missing(loaded, today, slot, &ADULT_REQUIRED)
    };
    add_identity_problems(&mut missing, slot, person, today);
    missing.extend(pep_missing(slot, person));
    missing
}

pub(super) fn add_identity_problems(
    missing: &mut Vec<String>,
    slot: &str,
    person: &Representative,
    today: NaiveDate,
) {
    let extras = &person.extras;
    let document = crate::services::identity_document::Document {
        kind: extras.id_document_type.as_deref(),
        number: extras.id_document_number.as_deref(),
        authority: extras.id_issuing_authority.as_deref(),
        country: extras.id_issuing_country.as_deref(),
        issued_on: extras.id_issued_on,
        valid_until: extras.id_valid_until,
        unreadable: extras.id_document_unreadable,
    };
    let problems =
        crate::services::identity_document::problems(&document, person.date_of_birth, today);
    if problems.contains(&"id_document_expired") {
        let valid_until = format!("{slot}_id_valid_until");
        missing.retain(|key| key != &valid_until);
    }
    for problem in problems {
        let key = format!("{slot}_{problem}");
        if !missing.contains(&key) {
            missing.push(key);
        }
    }
}

pub(crate) fn contract_details_incomplete(missing: &[String]) -> axum::response::Response {
    intake::coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "representative_details_incomplete",
        "Complete the representative's details before creating a contract or inviting signatures",
        json!({"missing":missing, "scope":"contract"}),
    )
}

pub(crate) fn signature_details_incomplete(
    details: SignatureDetails,
    missing: &[String],
) -> axum::response::Response {
    if details == SignatureDetails::PayerOrganisation {
        return intake::coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payer_details_incomplete",
            "Complete the paying organisation's details before confirming the signature",
            json!({"missing":missing, "scope":"payer"}),
        );
    }
    if details == SignatureDetails::PayerPerson {
        return intake::coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payer_details_incomplete",
            "Enter the payer's identity document data before confirming the signature",
            json!({"missing":missing, "scope":"payer_person"}),
        );
    }
    if !matches!(
        details,
        SignatureDetails::Representative(_) | SignatureDetails::Patient
    ) {
        return contract_details_incomplete(missing);
    }
    intake::coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "representative_details_incomplete",
        "Complete this person's details before confirming the signature",
        json!({"missing":missing, "scope":"person"}),
    )
}

pub(super) fn place_missing(
    loaded: &Loaded,
    today: NaiveDate,
    slot: &str,
    required: &[&str],
) -> Vec<String> {
    let person = loaded.representation.in_slot(slot);
    let mut missing: Vec<_> = required
        .iter()
        .filter(|field| !person.is_some_and(|person| field_filled(loaded, person, field, today)))
        .map(|field| format!("{slot}_{field}"))
        .collect();
    if person.is_some_and(|person| {
        intake::name_needs_latin_spelling(&person.first_name)
            || intake::name_needs_latin_spelling(&person.last_name)
    }) {
        missing.push(format!("{slot}_name_latin"));
    }
    missing
}

pub(super) fn representation_missing(
    loaded: &Loaded,
    today: NaiveDate,
    full_minor: bool,
) -> Vec<String> {
    representation_missing_scoped(loaded, today, full_minor, None)
}

pub(super) fn representation_missing_scoped(
    loaded: &Loaded,
    today: NaiveDate,
    full_minor: bool,
    single_contract_parent: Option<Option<Uuid>>,
) -> Vec<String> {
    let representation = &loaded.representation;
    let place = |slot: &str, required: &[&str]| {
        let mut missing = place_missing(loaded, today, slot, required);
        if let Some(person) = representation.in_slot(slot) {
            missing.extend(pep_missing(slot, person));
        }
        missing
    };
    let mut missing = Vec::new();
    if representation.minor {
        if representation.answers.custody.is_none() {
            missing.push("custody".to_string());
        }
        let required: &[&str] = if full_minor {
            &MINOR_REQUIRED
        } else {
            &MINOR_INTAKE_REQUIRED
        };
        if let Some(contract_parent_id) = single_contract_parent {
            let slot = match representation.answers.custody() {
                CUSTODY_JOINT => {
                    let rep2_contracts = contract_parent_id.is_some_and(|id| {
                        representation
                            .in_slot(SLOT_REP2)
                            .is_some_and(|person| person.id == id)
                    });
                    if rep2_contracts { SLOT_REP2 } else { SLOT_REP1 }
                }
                _ => SLOT_REP1,
            };
            missing.extend(place(slot, required));
            if representation.answers.custody() == CUSTODY_GUARDIAN && full_minor {
                missing.extend(place_missing(
                    loaded,
                    today,
                    SLOT_REP1,
                    &["authority_upload"],
                ));
            }
            return missing;
        }
        missing.extend(place(SLOT_REP1, required));
        match representation.answers.custody() {
            CUSTODY_JOINT => missing.extend(place(SLOT_REP2, required)),
            CUSTODY_GUARDIAN if full_minor => missing.extend(place_missing(
                loaded,
                today,
                SLOT_REP1,
                &["authority_upload"],
            )),
            _ => {}
        }
        return missing;
    }
    let answers = &representation.answers;
    if answers.has_representative.is_none() {
        missing.push("has_representative".to_string());
    }
    if answers.has_representative == Some(true) && answers.under_guardianship.is_none() {
        missing.push("under_guardianship".to_string());
    }
    if answers.asks_adult_role(ROLE_AUTHORISED_REPRESENTATIVE)
        || representation.in_slot(SLOT_AGENT).is_some()
    {
        missing.extend(place(SLOT_AGENT, &ADULT_REQUIRED));
    }
    if answers.asks_adult_role(ROLE_LEGAL_GUARDIAN) {
        missing.extend(place(SLOT_GUARDIAN, &ADULT_REQUIRED));
    }
    missing
}
