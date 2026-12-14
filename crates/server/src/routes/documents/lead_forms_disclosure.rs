use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct LeadDisclosurePerson {
    pub(super) role: &'static str,
    pub(super) name: String,
    pub(super) email: Option<String>,
    pub(super) city: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) address: Option<String>,
    pub(super) identity_document: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct LeadDisclosurePayer {
    pub(super) self_payer: bool,
    pub(super) organisation: bool,
    pub(super) representative_role: Option<&'static str>,
    pub(super) payer_type: String,
    pub(super) name: Option<String>,
    pub(super) legal_form: Option<String>,
    pub(super) register_number: Option<String>,
    pub(super) contact_name: Option<String>,
    pub(super) relationship: Option<String>,
    pub(super) citizenships: Vec<String>,
    pub(super) country: Option<String>,
    pub(super) city: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) messenger: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct LeadDisclosureRecipient {
    pub(super) third_party: bool,
    pub(super) organisation: bool,
    pub(super) is_payer: Option<bool>,
    pub(super) name: Option<String>,
    pub(super) legal_form: Option<String>,
    pub(super) contact_name: Option<String>,
    pub(super) address: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) relationship: Option<String>,
    pub(super) payment_reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct LeadSelfDisclosure {
    pub(super) sign_place: Option<String>,
    pub(super) submitted_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) consent_choice: Option<crate::consent_choices::OwnConsentChoice>,
    pub(super) follow_up_sent_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) submitted_by_staff: Option<Option<String>>,
    pub(super) follow_up_by_staff: Option<Option<String>>,
    pub(super) salutation: Option<String>,
    pub(super) first_name: String,
    pub(super) middle_name: Option<String>,
    pub(super) last_name: String,
    pub(super) former_names: Option<String>,
    pub(super) date_of_birth: Option<NaiveDate>,
    pub(super) birth_place: Option<String>,
    pub(super) birth_country: Option<String>,
    pub(super) citizenships: Vec<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) habitual_residence_country: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) id_document_type: Option<String>,
    pub(super) id_document_number: Option<String>,
    pub(super) id_issuing_authority: Option<String>,
    pub(super) id_issuing_country: Option<String>,
    pub(super) id_issued_on: Option<NaiveDate>,
    pub(super) id_valid_until: Option<NaiveDate>,
    pub(super) legal_sex: Option<String>,
    pub(super) minor: bool,
    pub(super) custody: Option<String>,
    pub(super) has_representative: Option<bool>,
    pub(super) under_guardianship: Option<bool>,
    pub(super) acting_persons: Vec<LeadDisclosurePerson>,
    pub(super) signing_parent: Option<usize>,
    pub(super) invoice_recipient: Option<LeadDisclosureRecipient>,
    pub(super) payer: Option<LeadDisclosurePayer>,
    pub(super) payment_route: Option<GwgPaymentRoute>,
    pub(super) via_third_party_kind: Option<String>,
    pub(super) acts_on_own_account: Option<bool>,
    pub(super) beneficial_owner_name: Option<String>,
    pub(super) pep_self: Option<bool>,
    pub(super) pep_self_details: Option<String>,
    pub(super) pep_related: Option<bool>,
    pub(super) pep_related_details: Option<String>,
    pub(super) sanctions_links: Option<bool>,
    pub(super) sanctions_links_details: Option<String>,
    pub(super) pep_office: Option<String>,
    pub(super) pep_country: Option<String>,
    pub(super) pep_period: Option<String>,
    pub(super) pep_relationship: Option<String>,
    pub(super) pep_wealth_origin: Option<String>,
    pub(super) sanctions_link_name: Option<String>,
    pub(super) sanctions_link_kind: Option<String>,
    pub(super) sanctions_link_since_extent: Option<String>,
    pub(super) funds_source: Option<String>,
    pub(super) funds_description: Option<String>,
    pub(super) payer_funds_source: Option<String>,
    pub(super) payer_funds_description: Option<String>,
    pub(super) occupation: Option<String>,
    pub(super) sector: Option<String>,
    pub(super) payment_background: Option<String>,
    pub(super) relationship_since: Option<String>,
    pub(super) residence_since: Option<String>,
    pub(super) other_residences: Option<String>,
    pub(super) stay_reason: Option<String>,
    pub(super) stay_reason_details: Option<String>,
    pub(super) former_citizenships: Vec<String>,
}

impl LeadSelfDisclosure {
    pub(super) fn frame_emails(&self) -> Vec<Option<String>> {
        if self.one_parent_signs() {
            return vec![
                self.signing_parent()
                    .and_then(|person| person.email.clone()),
            ];
        }
        match self
            .acting_persons
            .iter()
            .find(|person| person.role == "Rechtliche/r Betreuer/in")
        {
            Some(betreuer) => vec![betreuer.email.clone()],
            None => self
                .acting_persons
                .iter()
                .map(|person| person.email.clone())
                .collect(),
        }
    }

    pub(super) fn one_parent_signs(&self) -> bool {
        self.minor
            && self.custody.as_deref()
                != Some(crate::routes::lead_representatives::CUSTODY_GUARDIAN)
            && !self
                .acting_persons
                .iter()
                .any(|person| person.role == "Vormund")
    }

    pub(super) fn signing_parent(&self) -> Option<&LeadDisclosurePerson> {
        self.signing_parent
            .and_then(|index| self.acting_persons.get(index))
            .or_else(|| self.acting_persons.first())
    }

    pub(super) fn full_name(&self) -> String {
        [
            Some(self.first_name.as_str()),
            self.middle_name.as_deref(),
            Some(self.last_name.as_str()),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
    }
}

pub(super) const GMED_RECORDED_LINE: &str =
    "Angaben aufgenommen durch GMED; sie werden mit der Unterschrift geprüft und bestätigt.";

pub(super) fn staff_confirmation_suffix(how: Option<&str>, before: &str, after: &str) -> String {
    let way = match how {
        Some("phone") => "telefonisch",
        Some("in_person") => "persönlich",
        Some("email") => "per E-Mail",
        Some("paper") => "auf Papier",
        _ => return String::new(),
    };
    format!("{before}{way}{after}")
}

pub(super) fn self_disclosure_source_ready(submitted: bool, fill_mode: Option<&str>) -> bool {
    submitted || fill_mode.map(str::trim) != Some("patient")
}

pub(crate) fn lead_single_form_group(template_id: &str) -> Option<&'static [&'static str]> {
    const CONSENT_FORMS: [&str; 3] = [
        "privacy_consents",
        "consent_data_release_child",
        "consent_data_release_single",
    ];
    match template_id {
        "privacy_consents" | "consent_data_release_child" | "consent_data_release_single" => {
            Some(&CONSENT_FORMS)
        }
        "confidentiality_release" => Some(&["confidentiality_release"]),
        "privacy_information" => Some(&["privacy_information"]),
        "lead_self_disclosure" => Some(&["lead_self_disclosure"]),
        _ => None,
    }
}

pub(super) async fn current_lead_form_document(
    db: &sqlx::PgPool,
    lead_id: Uuid,
    group: &[&str],
) -> Result<Option<(Uuid, i32)>, sqlx::Error> {
    sqlx::query_as::<_, (Uuid, i32)>(
        r#"SELECT d.id, d.version_number FROM documents d
           WHERE d.lead_id = $1 AND d.generated_template_id = ANY($2)
             AND d.status <> 'archived' AND d.file_deleted_at IS NULL
             AND NOT EXISTS (SELECT 1 FROM documents n WHERE n.replaces_document_id = d.id)
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .bind(group.iter().map(|id| id.to_string()).collect::<Vec<_>>())
    .fetch_optional(db)
    .await
}

pub(super) fn lead_form_version_exists(
    (document_id, version_number): (Uuid, i32),
) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "document_version_exists",
            "code": "document_version_exists",
            "message": "The document exists already; create a new version of it instead",
            "document_id": document_id,
            "version_number": version_number,
        })),
    )
        .into_response()
}

pub(super) fn lead_request_not_sent() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "lead_request_not_sent",
            "code": "lead_request_not_sent",
            "message": "The lead has not sent the request yet",
        })),
    )
        .into_response()
}

pub(super) async fn load_lead_self_disclosure(
    state: &AppState,
    lead_id: Uuid,
) -> Result<LeadSelfDisclosure, axum::response::Response> {
    let failed = |error: sqlx::Error, what: &'static str| {
        tracing::error!(%error, %lead_id, what, "load the lead's self-disclosure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the lead's answers",
        )
    };
    let mut conn = state
        .db
        .begin()
        .await
        .map_err(|error| failed(error, "transaction"))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *conn)
        .await
        .map_err(|error| failed(error, "snapshot"))?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT first_name, middle_name, last_name, date_of_birth, citizenships,
                  address_supplement, street_address, zip_code, city, country, email, phone, portal_submitted_at,
                  legal_sex,
                  ({}) AS changed_since_submit,
                  wizard_state->>'step1_fill_mode' AS fill_mode,
                  (SELECT u.role FROM users u WHERE u.id = l.portal_submitted_by)
                      AS submitted_by_role,
                  (SELECT a.context->'recorded_by_staff'->>'how' FROM audit_log a
                    WHERE a.entity_type = 'lead' AND a.entity_id = l.id
                      AND a.action = 'lead_portal_submit'
                    ORDER BY a.created_at DESC LIMIT 1) AS submitted_how,
                  (SELECT a.context->>'access_kind' FROM audit_log a
                    WHERE a.entity_type = 'lead' AND a.entity_id = l.id AND a.action = $2
                    ORDER BY a.created_at DESC LIMIT 1) AS follow_up_access_kind,
                  (SELECT a.context->'recorded_by_staff'->>'how' FROM audit_log a
                    WHERE a.entity_type = 'lead' AND a.entity_id = l.id AND a.action = $2
                    ORDER BY a.created_at DESC LIMIT 1) AS follow_up_how
           FROM leads l
           WHERE id = $1"#,
        crate::routes::lead_portal_intake::CHANGED_SINCE_SUBMIT_SQL,
    )))
    .bind(lead_id)
    .bind(crate::risk::cabinet::FOLLOW_UP_SUBMIT_ACTION)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| failed(error, "lead"))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Lead not found"))?;
    let submitted_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_submitted_at")
        .ok()
        .flatten();
    let optional_text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let submitted_by_staff = optional_text("submitted_by_role")
        .is_some_and(|role| role != "patient")
        .then(|| optional_text("submitted_how"));
    let follow_up_by_staff = (optional_text("follow_up_access_kind").as_deref() == Some("staff"))
        .then(|| optional_text("follow_up_how"));
    let fill_mode = row.try_get::<Option<String>, _>("fill_mode").ok().flatten();
    if !self_disclosure_source_ready(submitted_at.is_some(), fill_mode.as_deref()) {
        return Err(lead_request_not_sent());
    }
    if submitted_at.is_some()
        && crate::routes::lead_portal_intake::changes_await_send(
            &mut conn,
            lead_id,
            Uuid::nil(),
            row.try_get::<bool, _>("changed_since_submit")
                .map_err(|error| failed(error, "submission state"))?,
        )
        .await
        .map_err(|error| failed(error, "follow-up state"))?
    {
        return Err((StatusCode::CONFLICT, Json(json!({
            "error": "lead_request_changed_since_submit",
            "code": "lead_request_changed_since_submit",
            "message": "The lead must send the changed request before generating the patient form",
        }))).into_response());
    }
    let text = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let (statements, _) =
        crate::routes::lead_portal_intake::load_identification(&mut *conn, lead_id)
            .await
            .map_err(|error| failed(error, "statements"))?;
    let follow_up = crate::risk::cabinet::load_statements(&mut conn, lead_id)
        .await
        .map_err(|error| failed(error, "follow-up statements"))?;
    let follow_up = crate::risk::cabinet::declared_details(
        follow_up,
        statements.pep_self,
        statements.pep_related,
        statements.sanctions_links,
    );
    let declaration = crate::routes::lead_payer::load_declaration(&mut conn, lead_id)
        .await
        .map_err(|error| failed(error, "payer declaration"))?;
    let (organisation_mask, billing_extras) =
        crate::risk::cabinet::payer_extras(&mut conn, lead_id)
            .await
            .map_err(|error| failed(error, "organisation mask"))?;
    let represented = crate::routes::lead_representatives::load(&mut conn, lead_id)
        .await
        .map_err(|error| failed(error, "representation"))?
        .unwrap_or_default();
    let stored_recipient = crate::routes::lead_invoice_recipient::load_for_lead(&mut conn, lead_id)
        .await
        .map_err(|error| failed(error, "invoice recipient"))?;
    let follow_up_sent_at = sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
        "SELECT follow_up_answered_at FROM lead_risk_assessments WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| failed(error, "follow-up answers"))?
    .flatten()
    .filter(|answered_at| submitted_at.is_some_and(|submitted_at| *answered_at > submitted_at));
    let consent_choice = crate::consent_choices::current_for(&mut *conn, Some(lead_id), None)
        .await
        .map_err(|error| failed(error, "third-party disclosure"))?;
    let paying_parent = paying_parent_contact(&mut conn, lead_id)
        .await
        .map_err(|error| failed(error, "paying parent"))?;
    conn.commit()
        .await
        .map_err(|error| failed(error, "snapshot complete"))?;

    let representation = &represented.representation;
    let custody = representation.answers.custody();
    let signing_parent = crate::document_signatures::defaults::parents_represent(representation)
        .then(|| {
            let parents = representation
                .representatives
                .iter()
                .filter(|person| person.slot.is_some())
                .filter(|person| !person.name().is_empty())
                .collect::<Vec<_>>();
            let preference = crate::document_signatures::defaults::form_parent_preference(
                representation,
                &consent_choice
                    .as_ref()
                    .map(|choice| choice.chosen_by_emails.clone())
                    .unwrap_or_default(),
                paying_parent,
            );
            let signer = crate::document_signatures::defaults::narrow_minor_signers(
                parents.clone(),
                crate::document_signatures::defaults::MinorSigners::FormParent,
                true,
                &preference,
                paying_parent,
                |person| Some(person.id),
                |person| person.email.as_deref(),
            );
            match signer.as_slice() {
                [only] => parents.iter().position(|person| person.id == only.id),
                _ => None,
            }
        })
        .flatten();
    let acting_persons = representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .map(|person| LeadDisclosurePerson {
            role: if representation.minor {
                if person.is_guardian_of_minor(custody) {
                    "Vormund"
                } else {
                    "Elternteil"
                }
            } else if person.role == crate::routes::lead_representatives::ROLE_LEGAL_GUARDIAN {
                "Rechtliche/r Betreuer/in"
            } else {
                "Bevollmächtigte/r Vertreter/in"
            },
            name: person.name(),
            email: person.email.clone(),
            city: person
                .extras
                .city
                .as_deref()
                .map(str::trim)
                .filter(|city| !city.is_empty())
                .map(str::to_string),
            birth_date: person.date_of_birth,
            address: Some(gwg_address_line(
                person.extras.address_supplement.as_deref(),
                person.extras.street.as_deref(),
                person.extras.zip.as_deref(),
                person.extras.city.as_deref(),
                person.extras.country.as_deref(),
            ))
            .filter(|line| !line.is_empty()),
            identity_document: Some(gwg_identity_document_line(GwgIdentityDocument {
                kind: person.extras.id_document_type.as_deref(),
                number: person.extras.id_document_number.as_deref(),
                authority: person.extras.id_issuing_authority.as_deref(),
                country: person.extras.id_issuing_country.as_deref(),
                issued_on: person.extras.id_issued_on,
                valid_until: person.extras.id_valid_until,
            }))
            .filter(|line| !line.is_empty()),
        })
        .filter(|person| !person.name.is_empty())
        .collect();
    let mask = |key: &str| {
        organisation_mask[key]
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let paying_representative = crate::routes::lead_representatives::payer_same_person(
        representation,
        declaration.as_ref(),
    )
    .and_then(|id| representation.find(id))
    .map(|person| {
        if person.is_guardian_of_minor(custody) {
            "Vormund"
        } else {
            "Elternteil"
        }
    });
    let payer = declaration.as_ref().map(|declaration| {
        let declaration = &declaration.with_representative(representation);
        let organisation = declaration.is_organisation();
        LeadDisclosurePayer {
            self_payer: !declaration.is_third_party() && !declaration.is_representative(),
            organisation,
            representative_role: paying_representative,
            payer_type: declaration
                .payer_type
                .clone()
                .unwrap_or_else(|| crate::routes::lead_payer::PAYER_TYPE_PERSON.to_string()),
            name: declaration.payer_name(),
            legal_form: mask("organisation_legal_form").filter(|_| organisation),
            register_number: mask("organisation_register_number").filter(|_| organisation),
            contact_name: mask("organisation_contact_name").filter(|_| organisation),
            relationship: payer_relationship_label(
                declaration.relationship_kind.as_deref(),
                declaration.relationship.as_deref(),
            ),
            citizenships: declaration.citizenships.clone(),
            country: declaration.country.clone(),
            city: declaration.city.clone(),
            email: declaration.email.clone(),
            phone: declaration.phone.clone(),
            messenger: declaration.messenger.clone(),
        }
    });
    let recipient = stored_recipient
        .map(|recipient| recipient.answers)
        .unwrap_or_default();
    let invoice_recipient = recipient.recipient.is_some().then(|| {
        let organisation = recipient.is_organisation();
        let paying = recipient.is_payer == Some(true);
        let party = |value: &Option<String>| {
            value
                .clone()
                .filter(|_| recipient.is_third_party() && !paying)
        };
        let address = gwg_address_line(
            recipient.address_supplement.as_deref(),
            recipient.street.as_deref(),
            recipient.zip.as_deref(),
            recipient.city.as_deref(),
            recipient.country.as_deref(),
        );
        LeadDisclosureRecipient {
            third_party: recipient.is_third_party(),
            organisation,
            is_payer: recipient.is_payer,
            name: recipient
                .name()
                .filter(|name| !name.trim().is_empty())
                .filter(|_| {
                    recipient.is_third_party() || recipient.representative_contact_id.is_some()
                }),
            legal_form: party(&recipient.legal_form),
            contact_name: party(&recipient.contact_name),
            address: Some(address)
                .filter(|line| !line.is_empty() && recipient.is_third_party() && !paying),
            email: recipient.email.clone(),
            phone: party(&recipient.phone),
            relationship: payer_relationship_label(
                recipient.relationship_kind.as_deref(),
                recipient.relationship.as_deref(),
            )
            .filter(|_| recipient.is_third_party() && !paying),
            payment_reason: party(&recipient.payment_reason),
        }
    });
    let own_account = declaration
        .as_ref()
        .filter(|declaration| declaration.own_account_answered);
    let patient_side_pays = declaration.as_ref().is_some_and(|declaration| {
        !declaration.is_third_party() || paying_representative.is_some()
    });
    let payment_route = declaration
        .as_ref()
        .filter(|_| patient_side_pays)
        .map(GwgPaymentRoute::from_declaration)
        .filter(|route| route.method.is_some() || route.via_third_party.is_some());
    let funds = crate::routes::lead_funds::lead_funds(declaration.as_ref(), None);
    let patient_about_payer = funds.payer_stated_by_patient.as_ref();
    Ok(LeadSelfDisclosure {
        sign_place: None,
        submitted_at,
        consent_choice,
        follow_up_sent_at,
        submitted_by_staff,
        follow_up_by_staff,
        invoice_recipient,
        payment_route,
        via_third_party_kind: billing_extras["via_third_party_kind"]
            .as_str()
            .filter(|_| patient_side_pays)
            .map(str::to_string),
        salutation: statements.salutation,
        first_name: text("first_name").unwrap_or_default(),
        middle_name: text("middle_name"),
        last_name: text("last_name").unwrap_or_default(),
        former_names: statements.former_names,
        date_of_birth: row
            .try_get::<Option<NaiveDate>, _>("date_of_birth")
            .ok()
            .flatten(),
        birth_place: statements.birth_place,
        birth_country: statements.birth_country,
        citizenships: row
            .try_get::<Vec<String>, _>("citizenships")
            .unwrap_or_default(),
        address_supplement: text("address_supplement"),
        street: text("street_address"),
        zip: text("zip_code"),
        city: text("city"),
        country: text("country"),
        habitual_residence_country: statements.habitual_residence_country,
        email: text("email"),
        phone: text("phone"),
        id_document_type: statements.id_document_type,
        id_document_number: statements.id_document_number,
        id_issuing_authority: statements.id_issuing_authority,
        id_issuing_country: statements.id_issuing_country,
        id_issued_on: statements.id_issued_on,
        id_valid_until: statements.id_valid_until,
        legal_sex: text("legal_sex"),
        minor: representation.minor,
        custody: representation.answers.custody.clone(),
        has_representative: representation.answers.has_representative,
        under_guardianship: representation.answers.under_guardianship,
        acting_persons,
        signing_parent,
        acts_on_own_account: own_account.map(|declaration| declaration.acts_on_own_account),
        beneficial_owner_name: own_account
            .and_then(|declaration| declaration.beneficial_owner_name.clone()),
        pep_self: statements.pep_self,
        pep_self_details: statements.pep_self_details,
        pep_related: statements.pep_related,
        pep_related_details: statements.pep_related_details,
        sanctions_links: statements.sanctions_links,
        sanctions_links_details: statements.sanctions_links_details,
        pep_office: follow_up.pep_office,
        pep_country: follow_up.pep_country,
        pep_period: follow_up.pep_period,
        pep_relationship: follow_up.pep_relationship,
        pep_wealth_origin: follow_up.pep_wealth_origin,
        sanctions_link_name: follow_up.sanctions_link_name,
        sanctions_link_kind: follow_up.sanctions_link_kind,
        sanctions_link_since_extent: follow_up.sanctions_link_since_extent,
        funds_source: funds.patient.sources.first().cloned(),
        funds_description: funds.patient.description.clone(),
        payer_funds_source: patient_about_payer.and_then(|stated| stated.sources.first().cloned()),
        payer_funds_description: patient_about_payer.and_then(|stated| stated.description.clone()),
        payer,
        occupation: statements.occupation,
        sector: statements.sector,
        payment_background: statements.payment_background,
        relationship_since: follow_up.relationship_since,
        residence_since: follow_up.residence_since,
        other_residences: follow_up.other_residences,
        stay_reason: follow_up.stay_reason,
        stay_reason_details: follow_up.stay_reason_details,
        former_citizenships: follow_up.former_citizenships,
    })
}

pub(super) fn german_country_list(codes: &[String]) -> Option<String> {
    Some(
        codes
            .iter()
            .map(|code| german_document_country(code))
            .collect::<Vec<_>>()
            .join(", "),
    )
    .filter(|line| !line.is_empty())
}

pub(super) fn lead_funds_source_label(source: &str) -> &str {
    match source {
        "income" => "Einkommen",
        "savings" => "Ersparnisse",
        "asset_sale" => "Verkauf von Vermögenswerten",
        "inheritance_gift" => "Erbschaft / Schenkung",
        "other" => "Sonstiges",
        other => other,
    }
}

pub(super) fn lead_disclosure_section(
    layout: &mut TreatmentPlanPdfLayout,
    section: &mut PayerSectionCounter,
    title: &str,
    rows: &[(&str, Option<String>)],
) {
    let rows = rows
        .iter()
        .filter_map(|(label, value)| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| (*label, value))
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return;
    }
    layout.ensure_space(26.0);
    section.heading(layout, title);
    for (label, value) in rows {
        layout.ensure_space(16.0);
        aml_labeled_value(layout, label, Some(value));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PatientNoun {
    Female,
    Male,
    Unknown,
}

impl PatientNoun {
    pub(super) fn of(legal_sex: Option<&str>) -> Self {
        match legal_sex.map(str::trim) {
            Some("female") => Self::Female,
            Some("male") => Self::Male,
            _ => Self::Unknown,
        }
    }

    pub(super) fn nominative(self) -> &'static str {
        match self {
            Self::Female => "Die Patientin",
            Self::Male => "Der Patient",
            Self::Unknown => "Die Patientin / der Patient",
        }
    }

    pub(super) fn genitive(self) -> &'static str {
        match self {
            Self::Female => "der Patientin",
            Self::Male => "des Patienten",
            Self::Unknown => "der Patientin / des Patienten",
        }
    }

    pub(super) fn to_dative(self) -> &'static str {
        match self {
            Self::Female => "zur Patientin",
            Self::Male => "zum Patienten",
            Self::Unknown => "zur Patientin / zum Patienten",
        }
    }

    pub(super) fn minor_accusative(self) -> &'static str {
        match self {
            Self::Female => "die minderjährige Patientin",
            Self::Male => "den minderjährigen Patienten",
            Self::Unknown => "die minderjährige Patientin / den minderjährigen Patienten",
        }
    }
}

pub(super) fn build_lead_self_disclosure_pdf(
    data: &LeadSelfDisclosure,
    agency: &AgencyContractSettings,
    order_number: Option<&str>,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let date = |value: Option<NaiveDate>| value.map(|date| date.format("%d.%m.%Y").to_string());
    let country = |value: Option<&str>| value.map(german_document_country);
    let yes_no =
        |answer: Option<bool>, details: Option<&str>| answer.map(|_| payer_yes_no(answer, details));
    let patient_name = data.full_name();
    let sent = data.submitted_at.map(payer_date_time);
    let minor = data.minor;
    let patient_noun = PatientNoun::of(data.legal_sex.as_deref());

    layout.text_block_centered(
        "Patientenformular",
        16.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    layout.text_block_centered(
        "Angaben und Erklärungen – freiwillige GwG-Sorgfaltsmaßnahmen",
        10.0,
        false,
        TreatmentPlanPdfColor::Muted,
        0.0,
        3.0,
    );
    let follow_up_sent = data.follow_up_sent_at.map(payer_date_time);
    let sent_line = match &sent {
        Some((sent_on, sent_at)) => {
            let request = match &data.submitted_by_staff {
                Some(how) => format!(
                    "Angaben aus dem Patientenformular, erfasst von GMED-Mitarbeitenden und am {sent_on} um {sent_at} übermittelt{}",
                    staff_confirmation_suffix(how.as_deref(), "; Bestätigung der Angaben: ", ""),
                ),
                None => format!(
                    "Angaben aus dem Patientenformular, übermittelt am {sent_on} um {sent_at} über das Patientenportal"
                ),
            };
            match &follow_up_sent {
                Some((follow_up_on, follow_up_at)) => match &data.follow_up_by_staff {
                    Some(how) => format!(
                        "{request}; ergänzende Angaben von GMED-Mitarbeitenden erfasst und am {follow_up_on} um {follow_up_at} übermittelt{}.",
                        staff_confirmation_suffix(how.as_deref(), " (Bestätigung: ", ")"),
                    ),
                    None => format!(
                        "{request}; ergänzende Angaben übermittelt am {follow_up_on} um {follow_up_at}."
                    ),
                },
                None => format!("{request}."),
            }
        }
        None => GMED_RECORDED_LINE.to_string(),
    };
    admin_block(
        &mut layout,
        &if minor {
            format!(
                "{sent_line} Für {} machen die gesetzlichen Vertreter die Angaben und bestätigen sie.",
                patient_noun.minor_accusative()
            )
        } else {
            sent_line
        },
        0.0,
        3.0,
    );
    let mut meta = vec![
        (
            "Patient/in",
            aml_binding_value(Some(patient_name.as_str())).to_string(),
        ),
        (
            "Geburtsdatum",
            date(data.date_of_birth).unwrap_or_else(|| "—".to_string()),
        ),
    ];
    if let Some(order_number) = order_number
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        meta.push(("Auftrags-Nr.", order_number.to_string()));
    }
    match &sent {
        Some((sent_on, sent_at)) => {
            meta.push(("Anfrage gesendet", format!("{sent_on} {sent_at}")));
        }
        None => meta.push(("Angaben aufgenommen", "durch GMED".to_string())),
    }
    if let Some((follow_up_on, follow_up_at)) = &follow_up_sent {
        meta.push((
            "Ergänzende Angaben gesendet",
            format!("{follow_up_on} {follow_up_at}"),
        ));
    }
    legal_meta_grid(&mut layout, &meta);
    let betreuer_person = (!minor)
        .then(|| {
            data.acting_persons
                .iter()
                .find(|person| person.role == "Rechtliche/r Betreuer/in")
                .filter(|person| !person.name.trim().is_empty())
        })
        .flatten();
    let betreuer = betreuer_person.map(|person| person.name.trim().to_string());
    if let Some(betreuer) = betreuer.as_deref() {
        layout.text_block(
            &format!("gesetzlich vertreten durch die/den rechtliche(n) Betreuer/in {betreuer}"),
            10.5,
            false,
            0.0,
            TreatmentPlanPdfColor::Body,
            1.0,
            2.0,
        );
    }

    let mut section = PayerSectionCounter(0);
    let birth_place = match (
        data.birth_place
            .as_deref()
            .map(str::trim)
            .filter(|place| !place.is_empty()),
        country(data.birth_country.as_deref()),
    ) {
        (Some(place), Some(country)) => Some(format!("{place} ({country})")),
        (Some(place), None) => Some(place.to_string()),
        (None, country) => country,
    };
    let given_names = [Some(data.first_name.as_str()), data.middle_name.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let address = Some(gwg_address_line(
        data.address_supplement.as_deref(),
        data.street.as_deref(),
        data.zip.as_deref(),
        data.city.as_deref(),
        data.country.as_deref(),
    ))
    .filter(|line| !line.is_empty());
    let residence = data
        .habitual_residence_country
        .as_deref()
        .filter(|code| {
            data.country
                .as_deref()
                .is_none_or(|own| !own.trim().eq_ignore_ascii_case(code.trim()))
        })
        .map(german_document_country);
    lead_disclosure_section(
        &mut layout,
        &mut section,
        "Angaben zur Person",
        &[
            (
                "Anrede",
                data.salutation
                    .as_deref()
                    .and_then(|salutation| match salutation {
                        "mr" => Some("Herr"),
                        "ms" => Some("Frau"),
                        _ => None,
                    })
                    .map(str::to_string),
            ),
            ("Vorname(n)", Some(given_names)),
            ("Nachname", Some(data.last_name.clone())),
            ("Frühere Namen", data.former_names.clone()),
            ("Geburtsdatum", date(data.date_of_birth)),
            ("Geburtsort (Land)", birth_place),
            (
                "Staatsangehörigkeit(en)",
                german_country_list(&data.citizenships),
            ),
            ("Anschrift", address),
            ("Gewöhnlicher Aufenthalt (falls abweichend)", residence),
            ("E-Mail", data.email.clone()),
            ("Telefon", data.phone.clone()),
        ],
    );

    let identity_known = [
        data.id_document_type.as_deref(),
        data.id_document_number.as_deref(),
        data.id_issuing_authority.as_deref(),
        data.id_issuing_country.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|value| !value.trim().is_empty())
        || data.id_issued_on.is_some()
        || data.id_valid_until.is_some();
    let identity_rows: Vec<(&str, Option<String>)> = if identity_known {
        vec![
            (
                "Art",
                data.id_document_type.as_deref().map(|kind| {
                    match kind {
                        "passport" => "Reisepass",
                        "id_card" => "Personalausweis",
                        "residence_permit" => "Aufenthaltstitel",
                        other => other,
                    }
                    .to_string()
                }),
            ),
            ("Nummer", data.id_document_number.clone()),
            ("Ausstellende Behörde", data.id_issuing_authority.clone()),
            (
                "Ausstellungsstaat",
                country(data.id_issuing_country.as_deref()),
            ),
            ("Ausgestellt am", date(data.id_issued_on)),
            ("Gültig bis", date(data.id_valid_until)),
        ]
    } else {
        vec![("Ausweisdokument", Some("wird von GMED erfasst".to_string()))]
    };
    lead_disclosure_section(&mut layout, &mut section, "Ausweisdokument", &identity_rows);

    let names_with_roles = data
        .acting_persons
        .iter()
        .map(|person| format!("{} ({})", person.name, person.role))
        .collect::<Vec<_>>()
        .join(", ");
    let acting = |role: &str| {
        data.acting_persons
            .iter()
            .find(|person| person.role == role)
            .map(|person| person.name.as_str())
    };
    let person_rows = data
        .acting_persons
        .iter()
        .flat_map(|person| {
            [
                (
                    format!("Geburtsdatum ({})", person.name),
                    date(person.birth_date),
                ),
                (
                    format!("Anschrift ({})", person.name),
                    person.address.clone(),
                ),
                (
                    format!("Ausweisdokument ({})", person.name),
                    person.identity_document.clone(),
                ),
            ]
        })
        .collect::<Vec<_>>();
    let (title, fixed_rows) = if minor {
        (
            "Gesetzliche Vertretung",
            vec![
                (
                    "Gesetzliche Vertreter/innen",
                    Some(names_with_roles).filter(|line| !line.is_empty()),
                ),
                (
                    "Sorgerecht",
                    data.custody.as_deref().and_then(|custody| match custody {
                        "joint" => Some("gemeinsames Sorgerecht beider Elternteile".to_string()),
                        "sole_parent" => {
                            Some("alleiniges Sorgerecht eines Elternteils".to_string())
                        }
                        "guardian" => Some("Vormundschaft".to_string()),
                        _ => None,
                    }),
                ),
            ],
        )
    } else {
        (
            "Vertretung",
            vec![
                (
                    "Eine andere Person handelt in meinem Namen",
                    yes_no(
                        data.has_representative,
                        acting("Bevollmächtigte/r Vertreter/in")
                            .or_else(|| acting("Rechtliche/r Betreuer/in")),
                    ),
                ),
                (
                    "Gerichtlich bestellte Vertretung (rechtliche Betreuung)",
                    yes_no(data.under_guardianship, acting("Rechtliche/r Betreuer/in")),
                ),
            ],
        )
    };
    let representation_rows = fixed_rows
        .into_iter()
        .chain(
            person_rows
                .iter()
                .map(|(label, value)| (label.as_str(), value.clone())),
        )
        .collect::<Vec<_>>();
    lead_disclosure_section(&mut layout, &mut section, title, &representation_rows);

    let relationship_label = format!("Beziehung {}", patient_noun.to_dative());
    let mut rows: Vec<(&str, Option<String>)> = Vec::new();
    if let Some(recipient) = data.invoice_recipient.as_ref() {
        let name = recipient.name.clone().unwrap_or_default();
        rows.push((
            "Wer ist Rechnungsempfänger?",
            Some(if !recipient.third_party {
                if minor {
                    match recipient.name.as_deref() {
                        Some(parent) => format!("{parent} (gesetzliche Vertretung)"),
                        None => {
                            format!("Die gesetzlichen Vertreter {}", patient_noun.genitive())
                        }
                    }
                } else if betreuer.is_some() {
                    format!("{} (über mich als Vertretung)", patient_noun.nominative())
                } else {
                    "Ich selbst".to_string()
                }
            } else if recipient.organisation {
                format!("Eine Organisation: {name}")
            } else {
                format!("Eine andere Person: {name}")
            }),
        ));
        rows.push((
            "Der Rechnungsempfänger ist auch der Zahler",
            recipient
                .is_payer
                .map(|_| payer_yes_no(recipient.is_payer, None)),
        ));
        rows.extend([
            ("Rechtsform", recipient.legal_form.clone()),
            ("Ansprechpartner/in", recipient.contact_name.clone()),
            (
                "Anschrift des Rechnungsempfängers",
                recipient.address.clone(),
            ),
            (relationship_label.as_str(), recipient.relationship.clone()),
            (
                "Grund der Rechnung an die Organisation",
                recipient.payment_reason.clone(),
            ),
            ("E-Mail für Rechnungen", recipient.email.clone()),
            ("Telefon des Rechnungsempfängers", recipient.phone.clone()),
        ]);
    }
    if let Some(payer) = data.payer.as_ref() {
        let residence = [payer.city.clone(), country(payer.country.as_deref())]
            .into_iter()
            .flatten()
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let residence = Some(residence).filter(|line| !line.is_empty());
        if payer.self_payer {
            rows.push((
                "Wer zahlt?",
                Some(if minor {
                    format!("{} zahlt selbst.", patient_noun.nominative())
                } else if betreuer.is_some() {
                    format!(
                        "{} zahlt selbst (über mich als Vertretung).",
                        patient_noun.nominative()
                    )
                } else {
                    "Ich zahle selbst.".to_string()
                }),
            ));
        } else if let Some(role) = payer.representative_role {
            rows.extend([
                (
                    "Wer zahlt?",
                    Some(if role == "Vormund" {
                        "Der Vormund (gesetzliche Vertretung)".to_string()
                    } else {
                        "Ein Elternteil (gesetzliche Vertretung)".to_string()
                    }),
                ),
                ("Name", payer.name.clone()),
            ]);
        } else if payer.organisation {
            rows.extend([
                (
                    "Wer zahlt?",
                    Some(match payer_type_label(&payer.payer_type) {
                        "Organisation" => "Eine Organisation".to_string(),
                        label => format!("Eine Organisation ({label})"),
                    }),
                ),
                ("Name", payer.name.clone()),
                ("Rechtsform", payer.legal_form.clone()),
                ("Registernummer", payer.register_number.clone()),
                ("Ansprechpartner/in", payer.contact_name.clone()),
                ("Sitz", residence),
                ("E-Mail", payer.email.clone()),
                ("Telefon", payer.phone.clone()),
            ]);
        } else {
            rows.extend([
                ("Wer zahlt?", Some("Eine andere Person".to_string())),
                ("Name", payer.name.clone()),
                (relationship_label.as_str(), payer.relationship.clone()),
                (
                    "Staatsangehörigkeit(en)",
                    german_country_list(&payer.citizenships),
                ),
                ("Wohnsitz", residence),
                ("E-Mail", payer.email.clone()),
                ("Telefon", payer.phone.clone()),
                ("Messenger / WhatsApp", payer.messenger.clone()),
            ]);
        }
        let own_account = data.acts_on_own_account.map(|own| {
            if own {
                "ja".to_string()
            } else {
                let owner = [data.beneficial_owner_name.as_deref()]
                    .into_iter()
                    .flatten()
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" – ");
                if owner.is_empty() {
                    "nein".to_string()
                } else {
                    format!("nein – wirtschaftlich berechtigt: {owner}")
                }
            }
        });
        rows.push(("Handeln im eigenen wirtschaftlichen Interesse", own_account));
        if let Some(route) = data.payment_route.as_ref() {
            rows.push((
                "Bevorzugte Zahlungsart für Rechnungen",
                route.method.as_ref().map(|_| route.line()),
            ));
            rows.push((
                "Zahlung über Dritte / Zahlungsdienstleister",
                route.via_third_party.map(|_| route.third_party_line()),
            ));
            if route.via_third_party == Some(true) {
                rows.push((
                    "Zahlung erfolgt über",
                    data.via_third_party_kind
                        .as_deref()
                        .and_then(|kind| match kind {
                            "person" => Some("Privatperson".to_string()),
                            "psp" => Some("Zahlungsdienstleister".to_string()),
                            _ => None,
                        }),
                ));
            }
        }
    }
    lead_disclosure_section(&mut layout, &mut section, "Rechnung und Zahlung", &rows);

    let (pep_self_label, pep_related_label, sanctions_label) = if minor {
        let patient = patient_noun.nominative();
        (
            format!("{patient} ist eine politisch exponierte Person (PEP)"),
            format!(
                "{patient} ist Familienmitglied einer politisch exponierten Person oder ihr bekanntermaßen nahestehend"
            ),
            format!(
                "{patient} hat Verbindungen zu Personen oder Organisationen, gegen die Sanktionen verhängt wurden"
            ),
        )
    } else {
        (
            "Ich bin eine politisch exponierte Person (PEP)".to_string(),
            "Ich bin Familienmitglied einer politisch exponierten Person oder ihr bekanntermaßen nahestehend".to_string(),
            "Ich habe Verbindungen zu Personen oder Organisationen, gegen die Sanktionen verhängt wurden".to_string(),
        )
    };
    let declared =
        data.pep_self.is_some() || data.pep_related.is_some() || data.sanctions_links.is_some();
    if declared {
        lead_disclosure_section(
            &mut layout,
            &mut section,
            "Erklärungen",
            &[
                (
                    pep_self_label.as_str(),
                    Some(payer_yes_no(
                        data.pep_self,
                        data.pep_self_details.as_deref(),
                    )),
                ),
                (
                    pep_related_label.as_str(),
                    Some(payer_yes_no(
                        data.pep_related,
                        data.pep_related_details.as_deref(),
                    )),
                ),
                (
                    sanctions_label.as_str(),
                    Some(payer_yes_no(
                        data.sanctions_links,
                        data.sanctions_links_details.as_deref(),
                    )),
                ),
                (
                    "Amt / Funktion der politisch exponierten Person",
                    data.pep_office.clone(),
                ),
                ("Staat des Amtes", country(data.pep_country.as_deref())),
                ("Zeitraum des Amtes", data.pep_period.clone()),
                (
                    "Beziehung zur politisch exponierten Person",
                    data.pep_relationship.clone(),
                ),
                ("Herkunft des Vermögens", data.pep_wealth_origin.clone()),
                (
                    "Name der Person / Organisation",
                    data.sanctions_link_name.clone(),
                ),
                (
                    "Art der Verbindung",
                    data.sanctions_link_kind
                        .as_deref()
                        .map(|kind| match kind {
                            "family" => "familiär",
                            "business" => "geschäftlich",
                            "ownership" => "Beteiligung / Eigentum",
                            "other" => "sonstige",
                            other => other,
                        })
                        .map(str::to_string),
                ),
                (
                    "Seit wann / Umfang",
                    data.sanctions_link_since_extent.clone(),
                ),
            ],
        );
    }

    let stay_reason = data.stay_reason.as_deref().map(|reason| {
        let label = match reason {
            "citizenship_or_birth" => "Staatsangehörigkeit / dort geboren",
            "work" => "Arbeit",
            "study" => "Studium",
            "family" => "Familie",
            "other" => "Sonstiges",
            other => other,
        };
        match data
            .stay_reason_details
            .as_deref()
            .map(str::trim)
            .filter(|details| !details.is_empty())
        {
            Some(details) => format!("{label} – {details}"),
            None => label.to_string(),
        }
    });
    let self_pays = data.payer.as_ref().is_some_and(|payer| payer.self_payer);
    let third_party_pays = data.payer.as_ref().is_some_and(|payer| !payer.self_payer);
    let other_person_pays = third_party_pays
        && data
            .payer
            .as_ref()
            .is_some_and(|payer| payer.representative_role.is_none());
    let funds_label =
        |source: Option<&String>| source.map(|source| lead_funds_source_label(source).to_string());
    lead_disclosure_section(
        &mut layout,
        &mut section,
        "Ergänzende Angaben",
        &[
            (
                "Herkunft der Mittel",
                funds_label(data.funds_source.as_ref()).filter(|_| self_pays),
            ),
            (
                "Beschreibung der Mittelherkunft",
                data.funds_description.clone().filter(|_| self_pays),
            ),
            (
                "Herkunft der Mittel der zahlenden Person – Angabe des Patienten (soweit bekannt)",
                funds_label(data.payer_funds_source.as_ref()).filter(|_| third_party_pays),
            ),
            (
                "Beschreibung der Mittel der zahlenden Person – Angabe des Patienten",
                data.payer_funds_description
                    .clone()
                    .filter(|_| third_party_pays),
            ),
            ("Beruf", data.occupation.clone()),
            ("Branche", data.sector.clone()),
            (
                "Warum zahlt eine andere Person?",
                data.payment_background
                    .clone()
                    .filter(|_| other_person_pays),
            ),
            (
                "Beziehung zur zahlenden Person seit",
                data.relationship_since
                    .clone()
                    .filter(|_| other_person_pays),
            ),
            ("Wohnsitz seit", data.residence_since.clone()),
            ("Weitere Wohnsitze", data.other_residences.clone()),
            ("Grund des Aufenthalts", stay_reason),
            (
                "Frühere Staatsangehörigkeiten",
                german_country_list(&data.former_citizenships),
            ),
        ],
    );

    if let Some(choice) = data
        .consent_choice
        .as_ref()
        .filter(|choice| choice.disclosure.is_none())
    {
        let recipients = choice.recipient_lines();
        if !recipients.is_empty() {
            layout.ensure_space(20.0);
            layout.text_block(
                "Empfänger der Datenübermittlung",
                12.0,
                true,
                0.0,
                TreatmentPlanPdfColor::Body,
                3.0,
                2.0,
            );
            for line in recipients {
                fc_body(&mut layout, &line);
            }
        }
    }
    append_third_party_disclosure_pdf(
        &mut layout,
        &mut section,
        data.consent_choice.as_ref(),
        minor,
        Some(
            data.custody
                .as_deref()
                .unwrap_or(crate::routes::lead_representatives::CUSTODY_JOINT),
        ),
        data.has_representative == Some(true) || data.under_guardianship == Some(true),
    );

    let representatives = data
        .acting_persons
        .iter()
        .map(|person| (person.name.clone(), person.city.clone()))
        .collect::<Vec<_>>();
    let signers: Vec<(String, Option<String>)> = if let Some(betreuer_person) = betreuer_person {
        vec![(
            betreuer_person.name.trim().to_string(),
            betreuer_person.city.clone(),
        )]
    } else if minor && data.one_parent_signs() {
        let signing_parent = data.signing_parent();
        vec![(
            signing_parent
                .map(|person| person.name.clone())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "____________________".to_string()),
            signing_parent.and_then(|person| person.city.clone()),
        )]
    } else if minor {
        if representatives.is_empty() {
            let count = if data
                .custody
                .as_deref()
                .is_none_or(|custody| custody == "joint")
            {
                2
            } else {
                1
            };
            vec![("____________________".to_string(), None); count]
        } else {
            let mut signers = representatives;
            if data
                .custody
                .as_deref()
                .is_none_or(|custody| custody == "joint")
                && signers.len() < 2
            {
                signers.push(("____________________".to_string(), None));
            }
            signers
        }
    } else {
        vec![(
            Some(patient_name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "____________________".to_string()),
            data.city
                .as_deref()
                .map(str::trim)
                .filter(|city| !city.is_empty())
                .map(str::to_string),
        )]
    };
    let declaration = if betreuer.is_some() {
        "Ich versichere als rechtliche/r Betreuer/in der oben bezeichneten Person, dass die Angaben richtig und vollständig sind. Änderungen teile ich der GMED unverzüglich mit. Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
    } else if !minor {
        "Ich versichere, dass meine Angaben richtig und vollständig sind. Änderungen teile ich der GMED unverzüglich mit. Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
    } else if signers.len() > 1 {
        "Wir versichern als gesetzliche Vertreter, dass unsere Angaben richtig und vollständig sind. Änderungen teilen wir der GMED unverzüglich mit. Wir bestätigen, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Uns ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
    } else {
        "Ich versichere als gesetzliche/r Vertreter/in, dass meine Angaben richtig und vollständig sind. Änderungen teile ich der GMED unverzüglich mit. Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
    };
    let closing_mm = 14.0 + admin_block_height_mm(&layout, declaration, 0.0, 2.0);
    keep_closing_with_signature_rows(&mut layout, closing_mm, signers.len());
    section.heading(&mut layout, "Versicherung");
    admin_block(&mut layout, declaration, 0.0, 2.0);
    let anchors = (0..signers.len())
        .map(|index| format!("guardian_{}", index + 1))
        .collect::<Vec<_>>();
    let represented_signer = minor || betreuer.is_some();
    let explicit_sign_place = if represented_signer {
        explicit_representative_sign_place(data.sign_place.as_deref(), data.city.as_deref())
    } else {
        data.sign_place
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let parties = signers
        .iter()
        .enumerate()
        .map(|(index, (name, signer_city))| AdminSignatureParty {
            place: explicit_sign_place.or_else(|| {
                signer_city
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            }),
            date: None,
            name: name.as_str(),
            role: if betreuer.is_some() {
                "Betreuer/in (ges. Vertreter)"
            } else if minor {
                "gesetzl. Vertreter/in"
            } else {
                "Patient/in"
            },
            anchor: Some(if represented_signer {
                anchors[index].as_str()
            } else {
                "client"
            }),
        })
        .collect::<Vec<_>>();
    admin_signature_rows(&mut layout, parties);
    Ok(finalize_generated_pdf(document, layout))
}
